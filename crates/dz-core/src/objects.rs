//! Placed objects: compact storage with a uniform grid index for very large maps.
use crate::terrain::Heightmap;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Grid cell side of the spatial index in metres.
pub const GRID_CELL: f32 = 128.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obj {
    pub x: f32,
    pub z: f32,
    /// Height above the terrain of the model origin.
    pub elevation: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub scale: f32,
    pub model: u32,
    pub flags: u32,
}
pub const FLAG_UNDERGROUND: u32 = 1;
pub const FLAG_ABSOLUTE: u32 = 2;
/// Set when a modifier is attached to the object.
pub const FLAG_LOCKED: u32 = 4;
/// Set on the signs with the names of places put at the roads by the editor, which it replaces
/// when it makes them again; those placed by hand do not have it (see `town_signs`).
pub const FLAG_TOWN_SIGN: u32 = 8;
/// The object layer is kept in the upper half of `flags`.
pub const LAYER_SHIFT: u32 = 16;

impl Obj {
    #[inline]
    pub fn layer(&self) -> u16 {
        (self.flags >> LAYER_SHIFT) as u16
    }
    #[inline]
    pub fn set_layer(&mut self, layer: u16) {
        self.flags = self.flags & ((1 << LAYER_SHIFT) - 1) | (layer as u32) << LAYER_SHIFT;
    }
}

/// One model used on the map, interned so every object stores just an index.
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct ModelRef {
    /// Path as written in the WRP, e.g. `dz\plants\tree\t_x.p3d`.
    pub path: String,
}

#[derive(Default, Clone)]
pub struct ObjectStore {
    pub models: Vec<ModelRef>,
    by_path: HashMap<String, u32>,
    /// Objects by id; `None` marks a removed object. Slots are not reused, so an id and the
    /// identity in `uids` stay with one object through undo and redo.
    slots: Vec<Option<Obj>>,
    /// Identity of the object in each slot that lasts across saves and copies of the project,
    /// so the work of several people can be merged. Kept after removal for undo.
    uids: Vec<u64>,
    alive: usize,
    grid: HashMap<(i32, i32), Vec<u32>>,
    /// Bumped on every change; lets views refresh lazily.
    pub revision: u64,
    /// Bumped only when a road part object (`\roads\parts\`) is added, removed, moved, or
    /// compacted, so road join stretching skips rebuilding when trees or props change.
    pub road_parts_rev: u64,
}

#[inline]
/// Rivers, ponds and streams; not the beds under them or buildings named after water.
pub fn is_water_model(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    ((p.contains("\\water\\") || p.contains("\\water_")) && !p.contains("streambed") && !p.contains("\\ice_sea\\"))
        || crate::ponds::is_generated_pond(&p)
}

/// Decals laid on the ground: models named after decals (`Decal_*`, `Wreck_Decal_Small1`,
/// `ShellCrater2_Decal`, ...) that lie flat. Signs and wall decals stand upright and stay models.
pub fn is_decal_model(path: &str, info: &crate::model_info::ModelInfo) -> bool {
    let file = path.rsplit('\\').next().unwrap_or(path).to_ascii_lowercase();
    let named = path.to_ascii_lowercase().contains("\\decals\\") || file.contains("decal");
    if !named {
        return false;
    }
    if !info.known {
        return !path.to_ascii_lowercase().contains("\\signs\\") && !file.starts_with("sign_");
    }
    let (dx, dy, dz) = (info.max[0] - info.min[0], info.max[1] - info.min[1], info.max[2] - info.min[2]);
    dy <= 0.25 && dx.min(dz) >= dy * 3.0
}

/// A random identity, never 0.
pub fn new_uid() -> u64 {
    loop {
        let v: u64 = rand::random();
        if v != 0 {
            return v;
        }
    }
}

pub fn grid_key(x: f32, z: f32) -> (i32, i32) {
    ((x / GRID_CELL).floor() as i32, (z / GRID_CELL).floor() as i32)
}

impl ObjectStore {
    pub fn len(&self) -> usize {
        self.alive
    }
    pub fn is_empty(&self) -> bool {
        self.alive == 0
    }
    /// The path without a drive letter, so a model of `P:` or of `D:` is the same model.
    /// Models are kept relative to the work drive, whichever letter the drive has.
    pub fn strip_drive(path: &str) -> &str {
        let b = path.as_bytes();
        if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') { &path[3..] } else { path }
    }
    pub fn normalize_path(path: &str) -> String {
        path.trim().replace('/', "\\").trim_start_matches('\\').to_ascii_lowercase()
    }
    /// The index of a model already in the store.
    pub fn index_of(&self, path: &str) -> Option<u32> {
        self.by_path.get(&Self::normalize_path(path)).copied()
    }
    pub fn intern(&mut self, path: &str) -> u32 {
        let key = Self::normalize_path(path);
        if let Some(&i) = self.by_path.get(&key) {
            return i;
        }
        let i = self.models.len() as u32;
        self.models.push(ModelRef { path: key.clone() });
        self.by_path.insert(key, i);
        i
    }
    /// Lasting identity of the object `id`; 0 when there is none.
    pub fn uid(&self, id: u32) -> u64 {
        if self.get(id).is_some() { self.uids[id as usize] } else { 0 }
    }
    /// Ids by lasting identity, of the objects on the map.
    pub fn ids_by_uid(&self) -> HashMap<u64, u32> {
        self.iter().map(|(id, _)| (self.uids[id as usize], id)).collect()
    }
    pub fn get(&self, id: u32) -> Option<&Obj> {
        self.slots.get(id as usize).and_then(|s| s.as_ref())
    }
    #[inline]
    fn is_road_part(&self, model: u32) -> bool {
        self.models.get(model as usize).is_some_and(|m| m.path.contains("\\roads\\parts\\"))
    }
    pub fn insert(&mut self, o: Obj) -> u32 {
        self.insert_with_uid(o, 0)
    }
    /// Adds an object with a known identity; 0 gives it a new one.
    pub fn insert_with_uid(&mut self, o: Obj, uid: u64) -> u32 {
        self.slots.push(Some(o));
        self.uids.push(if uid == 0 { new_uid() } else { uid });
        let id = self.slots.len() as u32 - 1;
        self.index(id, &o);
        self.alive += 1;
        self.revision += 1;
        if self.is_road_part(o.model) {
            self.road_parts_rev += 1;
        }
        id
    }
    /// Adds many objects in one batch, pre-allocating slots and bumping revisions once.
    pub fn insert_many(&mut self, objects: impl IntoIterator<Item = Obj>, hint: usize) -> Vec<(u32, Obj)> {
        use rand::Rng;
        let mut rng = rand::thread_rng();
        self.slots.reserve(hint);
        self.uids.reserve(hint);
        let mut added = Vec::with_capacity(hint);
        let mut road_changed = false;
        for o in objects {
            let mut uid: u64 = rng.gen();
            while uid == 0 {
                uid = rng.gen();
            }
            self.slots.push(Some(o));
            self.uids.push(uid);
            let id = self.slots.len() as u32 - 1;
            self.index(id, &o);
            self.alive += 1;
            if !road_changed && self.is_road_part(o.model) {
                road_changed = true;
            }
            added.push((id, o));
        }
        if !added.is_empty() {
            self.revision += 1;
            if road_changed {
                self.road_parts_rev += 1;
            }
        }
        added
    }
    /// Restores an object under a known id (undo).
    pub fn insert_at(&mut self, id: u32, o: Obj) {
        let i = id as usize;
        if i >= self.slots.len() {
            self.slots.resize(i + 1, None);
            self.uids.resize(i + 1, 0);
        } else if self.slots[i].is_some() {
            self.remove(id);
        }
        if self.uids[i] == 0 {
            self.uids[i] = new_uid();
        }
        self.slots[i] = Some(o);
        self.index(id, &o);
        self.alive += 1;
        self.revision += 1;
        if self.is_road_part(o.model) {
            self.road_parts_rev += 1;
        }
    }
    fn index(&mut self, id: u32, o: &Obj) {
        self.grid.entry(grid_key(o.x, o.z)).or_default().push(id);
    }
    fn unindex(&mut self, id: u32, o: &Obj) {
        let key = grid_key(o.x, o.z);
        if let Some(cell) = self.grid.get_mut(&key) {
            if let Some(p) = cell.iter().position(|v| *v == id) {
                cell.swap_remove(p);
            }
            if cell.is_empty() {
                self.grid.remove(&key);
            }
        }
    }
    pub fn remove(&mut self, id: u32) -> Option<Obj> {
        let o = self.slots.get_mut(id as usize)?.take()?;
        self.unindex(id, &o);
        self.alive -= 1;
        self.revision += 1;
        if self.is_road_part(o.model) {
            self.road_parts_rev += 1;
        }
        Some(o)
    }
    /// Removes many objects in one pass over each touched grid cell, avoiding O(cell^2) scans
    /// when a large generator replaces hundreds of thousands of objects.
    pub fn remove_many(&mut self, ids: &[u32]) -> Vec<(u32, Obj)> {
        let mut removed = Vec::with_capacity(ids.len());
        let mut touched: HashSet<(i32, i32)> = HashSet::new();
        let mut road_changed = false;
        for &id in ids {
            let Some(o) = self.slots.get_mut(id as usize).and_then(Option::take) else { continue };
            touched.insert(grid_key(o.x, o.z));
            if !road_changed && self.is_road_part(o.model) {
                road_changed = true;
            }
            removed.push((id, o));
        }
        if removed.is_empty() {
            return removed;
        }
        for key in touched {
            let empty = if let Some(cell) = self.grid.get_mut(&key) {
                cell.retain(|&id| self.slots[id as usize].is_some());
                cell.is_empty()
            } else {
                false
            };
            if empty {
                self.grid.remove(&key);
            }
        }
        self.alive -= removed.len();
        self.revision += 1;
        if road_changed {
            self.road_parts_rev += 1;
        }
        removed
    }
    /// Number of removed (tombstone) slots currently kept in `slots`.
    pub fn dead_slots(&self) -> usize {
        self.slots.len().saturating_sub(self.alive)
    }
    /// Compacts removed slots out of `slots`/`uids` and rebuilds the spatial grid.
    /// Returns a table mapping each old id to `Some(new_id)` (or `None` if removed).
    /// Call only when no active undo/redo entry references old object slot ids.
    pub fn compact(&mut self) -> Vec<Option<u32>> {
        let old_len = self.slots.len();
        if self.dead_slots() == 0 {
            return (0..old_len as u32).map(Some).collect();
        }
        let mut remap = vec![None; old_len];
        let mut new_slots = Vec::with_capacity(self.alive);
        let mut new_uids = Vec::with_capacity(self.alive);
        self.grid.clear();
        for (old_id, (slot, uid)) in self.slots.drain(..).zip(self.uids.drain(..)).enumerate() {
            if let Some(o) = slot {
                let new_id = new_slots.len() as u32;
                remap[old_id] = Some(new_id);
                new_slots.push(Some(o));
                new_uids.push(uid);
                self.grid.entry(grid_key(o.x, o.z)).or_default().push(new_id);
            }
        }
        self.slots = new_slots;
        self.uids = new_uids;
        self.alive = self.slots.len();
        self.revision += 1;
        self.road_parts_rev += 1;
        remap
    }
    pub fn update(&mut self, id: u32, o: Obj) {
        let Some(old) = self.get(id).copied() else { return };
        if grid_key(old.x, old.z) != grid_key(o.x, o.z) {
            self.unindex(id, &old);
            self.index(id, &o);
        }
        self.slots[id as usize] = Some(o);
        self.revision += 1;
        if self.is_road_part(old.model) || self.is_road_part(o.model) {
            self.road_parts_rev += 1;
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = (u32, &Obj)> {
        self.slots.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|o| (i as u32, o)))
    }
    /// Ids of objects whose grid cell touches the rectangle.
    pub fn for_each_in(&self, x0: f32, z0: f32, x1: f32, z1: f32, mut f: impl FnMut(u32, &Obj)) {
        let (a, b) = grid_key(x0, z0);
        let (c, d) = grid_key(x1, z1);
        // A huge query is cheaper over the occupied cells than over every possible one.
        if ((c - a + 1) as i64) * ((d - b + 1) as i64) > self.grid.len() as i64 {
            for ((gx, gz), cell) in &self.grid {
                if *gx >= a && *gx <= c && *gz >= b && *gz <= d {
                    for &id in cell {
                        if let Some(o) = self.get(id) {
                            f(id, o);
                        }
                    }
                }
            }
            return;
        }
        for gz in b..=d {
            for gx in a..=c {
                if let Some(cell) = self.grid.get(&(gx, gz)) {
                    for &id in cell {
                        if let Some(o) = self.get(id) {
                            f(id, o);
                        }
                    }
                }
            }
        }
    }
    pub fn cell(&self, key: (i32, i32)) -> &[u32] {
        self.grid.get(&key).map(|v| v.as_slice()).unwrap_or(&[])
    }
    pub fn model_path(&self, o: &Obj) -> &str {
        &self.models[o.model as usize].path
    }
    /// Y of the model origin in world space.
    #[inline]
    pub fn origin_y(o: &Obj, ground: &Heightmap) -> f32 {
        if o.flags & FLAG_ABSOLUTE != 0 {
            o.elevation
        } else {
            ground.sample(o.x, o.z) + o.elevation
        }
    }
    /// Objects per layer; `layers` is the length of the result.
    pub fn layer_counts(&self, layers: usize) -> Vec<usize> {
        let mut n = vec![0usize; layers];
        for (_, o) in self.iter() {
            if let Some(c) = n.get_mut(o.layer() as usize) {
                *c += 1;
            }
        }
        n
    }
    /// Counts per model, most used first.
    pub fn histogram(&self) -> Vec<(u32, usize)> {
        let mut n = vec![0usize; self.models.len()];
        for (_, o) in self.iter() {
            n[o.model as usize] += 1;
        }
        let mut v: Vec<_> = n.into_iter().enumerate().filter(|(_, c)| *c > 0).map(|(i, c)| (i as u32, c)).collect();
        v.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
        v
    }

    // Binary persistence: compact and fast for millions of objects.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + self.alive * 36 + self.models.len() * 48);
        out.extend_from_slice(b"DZOB\x02\0\0\0");
        out.extend_from_slice(&(self.models.len() as u32).to_le_bytes());
        for m in &self.models {
            out.extend_from_slice(&(m.path.len() as u32).to_le_bytes());
            out.extend_from_slice(m.path.as_bytes());
        }
        out.extend_from_slice(&(self.alive as u32).to_le_bytes());
        for (_, o) in self.iter() {
            for v in [o.x, o.z, o.elevation, o.yaw, o.pitch, o.roll, o.scale] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend_from_slice(&o.model.to_le_bytes());
            out.extend_from_slice(&o.flags.to_le_bytes());
        }
        // Identities follow the objects, in the same order.
        for (id, _) in self.iter() {
            out.extend_from_slice(&self.uids[id as usize].to_le_bytes());
        }
        out
    }
    pub fn from_bytes(b: &[u8]) -> anyhow::Result<Self> {
        use anyhow::{ensure, Context};
        ensure!(b.starts_with(b"DZOB\x01") || b.starts_with(b"DZOB\x02"), "Unsupported object file");
        let with_uids = b[4] == 2;
        let u = |p: usize| -> anyhow::Result<u32> {
            Ok(u32::from_le_bytes(b.get(p..p + 4).context("Truncated object file")?.try_into()?))
        };
        let mut p = 8;
        let mut s = ObjectStore::default();
        let n = u(p)? as usize;
        p += 4;
        for _ in 0..n {
            let l = u(p)? as usize;
            p += 4;
            let name = std::str::from_utf8(b.get(p..p + l).context("Truncated object file")?)?;
            s.intern(name);
            p += l;
        }
        let n = u(p)? as usize;
        p += 4;
        ensure!(b.len() >= p + n * 36, "Truncated object file");
        let uids_off = p + n * 36;
        if with_uids {
            ensure!(b.len() >= uids_off + n * 8, "Truncated object file");
        }
        s.slots.reserve(n);
        s.uids.reserve(n);
        let is_road: Vec<bool> = s.models.iter().map(|m| m.path.contains("\\roads\\parts\\")).collect();
        let mut road_changed = false;
        let mut rng = rand::thread_rng();
        for i in 0..n {
            let f = |k: usize| f32::from_le_bytes(b[p + k * 4..p + k * 4 + 4].try_into().unwrap());
            let o = Obj {
                x: f(0), z: f(1), elevation: f(2), yaw: f(3), pitch: f(4), roll: f(5), scale: f(6),
                model: u32::from_le_bytes(b[p + 28..p + 32].try_into().unwrap()),
                flags: u32::from_le_bytes(b[p + 32..p + 36].try_into().unwrap()),
            };
            // Older files have none, so their objects get new identities; v2 avoids generating unused random UIDs.
            let mut uid = if with_uids { u64::from_le_bytes(b[uids_off + i * 8..uids_off + i * 8 + 8].try_into().unwrap()) } else { 0 };
            if uid == 0 {
                use rand::Rng;
                while uid == 0 {
                    uid = rng.gen();
                }
            }
            let id = i as u32;
            s.slots.push(Some(o));
            s.uids.push(uid);
            s.index(id, &o);
            if !road_changed && is_road.get(o.model as usize).copied().unwrap_or(false) {
                road_changed = true;
            }
            p += 36;
        }
        s.alive = n;
        if n > 0 {
            s.revision = 1;
            if road_changed {
                s.road_parts_rev = 1;
            }
        }
        Ok(s)
    }
}

/// Rotation matrix columns (right, up, dir) of Terrain Builder angles in degrees.
pub fn rotation(yaw: f32, pitch: f32, roll: f32, scale: f32) -> [[f32; 3]; 3] {
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (sp, cp) = pitch.to_radians().sin_cos();
    let (sr, cr) = roll.to_radians().sin_cos();
    // R = Ry(yaw) * Rx(pitch) * Rz(roll), with yaw clockwise seen from above.
    let right = [cy * cr + sy * sp * sr, cp * sr, -sy * cr + cy * sp * sr];
    let up = [-cy * sr + sy * sp * cr, cp * cr, sy * sr + cy * sp * cr];
    let dir = [sy * cp, -sp, cy * cp];
    [
        [right[0] * scale, right[1] * scale, right[2] * scale],
        [up[0] * scale, up[1] * scale, up[2] * scale],
        [dir[0] * scale, dir[1] * scale, dir[2] * scale],
    ]
}

/// Editor angles of an orientation written by Terrain Builder, whose rotation is
/// Rz(-roll) * Rx(-pitch) * Ry(yaw): the tilts are about world axes, applied after the yaw.
pub fn from_terrain_builder(yaw: f32, pitch: f32, roll: f32) -> (f32, f32, f32) {
    if pitch == 0.0 && roll == 0.0 {
        return (yaw, 0.0, 0.0);
    }
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (sp, cp) = (-pitch).to_radians().sin_cos();
    let (sr, cr) = (-roll).to_radians().sin_cos();
    let right = [cr * cy - sr * sp * sy, sr * cy + cr * sp * sy, -cp * sy];
    let up = [-sr * cp, cr * cp, sp];
    let dir = [cr * sy + sr * sp * cy, sr * sy - cr * sp * cy, cp * cy];
    let (a, b, c, _) = angles(&[right, up, dir]);
    (a, b, c)
}

/// Inverse of [`from_terrain_builder`].
pub fn to_terrain_builder(yaw: f32, pitch: f32, roll: f32) -> (f32, f32, f32) {
    if pitch == 0.0 && roll == 0.0 {
        return (yaw, 0.0, 0.0);
    }
    let m = rotation(yaw, pitch, roll, 1.0);
    let sp = m[1][2].clamp(-1.0, 1.0);
    ((-m[0][2]).atan2(m[2][2]).to_degrees(), -sp.asin().to_degrees(), m[1][0].atan2(m[1][1]).to_degrees())
}

/// Inverse of [`rotation`]: (yaw, pitch, roll, scale).
pub fn angles(m: &[[f32; 3]; 3]) -> (f32, f32, f32, f32) {
    let len = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let scale = len(m[2]);
    if scale <= 1e-6 {
        return (0.0, 0.0, 0.0, 1.0);
    }
    let d = [m[2][0] / scale, m[2][1] / scale, m[2][2] / scale];
    let pitch = (-d[1]).clamp(-1.0, 1.0).asin();
    if pitch.cos() < 1e-3 {
        // Facing straight up or down, the direction says nothing of the yaw: with no roll,
        // the right side is [cos yaw, 0, -sin yaw].
        return ((-m[0][2]).atan2(m[0][0]).to_degrees(), pitch.to_degrees(), 0.0, scale);
    }
    let yaw = d[0].atan2(d[2]);
    let roll = m[0][1].atan2(m[1][1]);
    (yaw.to_degrees(), pitch.to_degrees(), roll.to_degrees(), scale)
}

/// How copies of objects are laid in a row, as walls and fences are laid end to end: along
/// the long side of the first object, forwards along its own axis or back against it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// Where the objects end on that side, on the line through the first object: the joint the
    /// row starts from and turns about.
    pub joint: [f32; 2],
    /// The way the row goes, of length 1.
    pub dir: [f32; 2],
    /// How far the objects reach together along that side, so copies touch each other.
    pub step: f32,
}

/// The row of copies of `items`, each an object with its model's box, going `ahead` along the
/// long side of the first object or back.
pub fn row_of(items: &[(Obj, crate::model_info::ModelInfo)], ahead: bool) -> Option<Row> {
    row_of_turned(items, ahead, 0.0)
}

/// [`row_of`] with the way the row goes turned by `angle` degrees (clockwise seen from above,
/// as yaw) from the long side of the first object: 90 runs it along the short side, 180 the
/// other way along the long side. For models whose copies belong another way than their long
/// side. The step is how far the objects reach together that way.
pub fn row_of_turned(items: &[(Obj, crate::model_info::ModelInfo)], ahead: bool, angle: f32) -> Option<Row> {
    let (lead, info) = items.first()?;
    let along_x = info.max[0] - info.min[0] >= info.max[2] - info.min[2];
    let m = rotation(lead.yaw, lead.pitch, lead.roll, 1.0);
    let k = if along_x { 0 } else { 2 };
    let (sin, cos) = angle.to_radians().sin_cos();
    let (lx, lz) = (m[k][0], m[k][2]);
    let (ax, az) = (lx * cos + lz * sin, -lx * sin + lz * cos);
    let len = ax.hypot(az);
    if len < 1e-4 {
        return None;
    }
    let (ax, az) = if ahead { (ax / len, az / len) } else { (-ax / len, -az / len) };
    // How far the boxes of all the objects reach along the side.
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for (o, i) in items {
        let r = rotation(o.yaw, o.pitch, o.roll, o.scale);
        for c in 0..8 {
            let p = [if c & 1 == 0 { i.min[0] } else { i.max[0] }, if c & 2 == 0 { i.min[1] } else { i.max[1] }, if c & 4 == 0 { i.min[2] } else { i.max[2] }];
            let x = o.x + p[0] * r[0][0] + p[1] * r[1][0] + p[2] * r[2][0];
            let z = o.z + p[0] * r[0][2] + p[1] * r[1][2] + p[2] * r[2][2];
            let d = x * ax + z * az;
            (lo, hi) = (lo.min(d), hi.max(d));
        }
    }
    // A model with no box still steps on by a metre.
    let step = if hi > lo { (hi - lo).max(0.1) } else { 1.0 };
    let along = hi - (lead.x * ax + lead.z * az);
    Some(Row { joint: [lead.x + ax * along, lead.z + az * along], dir: [ax, az], step })
}

/// `count` copies of `items` laid in `row`, the whole row turned by `turn` degrees (clockwise
/// seen from above, as yaw) about its joint: the first `items.len()` objects are the first
/// copy, and so on.
pub fn row_copies(items: &[(Obj, crate::model_info::ModelInfo)], row: &Row, count: usize, turn: f32) -> Vec<Obj> {
    let (sin, cos) = turn.to_radians().sin_cos();
    let mut out = Vec::with_capacity(items.len() * count);
    for k in 1..=count {
        let shift = row.step * k as f32;
        for (o, _) in items {
            let (rx, rz) = (o.x + row.dir[0] * shift - row.joint[0], o.z + row.dir[1] * shift - row.joint[1]);
            out.push(Obj { x: row.joint[0] + rx * cos + rz * sin, z: row.joint[1] - rx * sin + rz * cos, yaw: o.yaw + turn, ..*o });
        }
    }
    out
}

/// The number of copies and the turn of a row whose end is dragged to `to`: as many copies as
/// fit up to it, turned towards it. Turns under `dead` degrees are none, so a row runs
/// straight unless it is pulled clearly aside; `snap` turns by whole steps of degrees.
pub fn row_to(row: &Row, to: [f32; 2], snap: Option<f32>, dead: f32) -> (usize, f32) {
    let (dx, dz) = (to[0] - row.joint[0], to[1] - row.joint[1]);
    let len = dx.hypot(dz);
    if len < 1e-3 {
        return (0, 0.0);
    }
    let mut turn = (dx.atan2(dz) - row.dir[0].atan2(row.dir[1])).to_degrees();
    turn = (turn + 180.0).rem_euclid(360.0) - 180.0;
    if let Some(s) = snap.filter(|s| *s > 0.0) {
        turn = (turn / s).round() * s;
    } else if turn.abs() < dead {
        turn = 0.0;
    }
    ((len / row.step).round() as usize, turn)
}

/// Where the objects join a neighbour in a row: of the two ends of the objects (0 ahead, 1
/// behind, see [`row_of`]) the one nearest to an end of one of `others`, each an object with
/// its model's box, if they are under `reach` metres apart. Gives that end of the objects and
/// the end of the neighbour it joins.
pub fn link_to(items: &[(Obj, crate::model_info::ModelInfo)], others: &[(Obj, crate::model_info::ModelInfo)], reach: f32) -> Option<(usize, [f32; 2], [f32; 2])> {
    link_to_turned(items, others, reach, 0.0)
}

/// [`link_to`] with the ends of the objects taken along a row turned as in [`row_of_turned`].
pub fn link_to_turned(items: &[(Obj, crate::model_info::ModelInfo)], others: &[(Obj, crate::model_info::ModelInfo)], reach: f32, angle: f32) -> Option<(usize, [f32; 2], [f32; 2])> {
    let ours = [row_of_turned(items, true, angle)?.joint, row_of_turned(items, false, angle)?.joint];
    let mut best: Option<(f32, usize, [f32; 2], [f32; 2])> = None;
    for other in others {
        let one = std::slice::from_ref(other);
        for theirs in [row_of(one, true), row_of(one, false)].into_iter().flatten().map(|r| r.joint) {
            for (k, mine) in ours.iter().enumerate() {
                let d = (mine[0] - theirs[0]).hypot(mine[1] - theirs[1]);
                if d < reach && best.is_none_or(|b| d < b.0) {
                    best = Some((d, k, *mine, theirs));
                }
            }
        }
    }
    best.map(|(_, k, mine, theirs)| (k, mine, theirs))
}

/// The objects moved by `shift` and then turned by `turn` degrees (clockwise seen from above,
/// as yaw) about `pivot`.
pub fn shift_and_turn(objects: &[Obj], shift: [f32; 2], pivot: [f32; 2], turn: f32) -> Vec<Obj> {
    let (sin, cos) = turn.to_radians().sin_cos();
    objects.iter().map(|o| {
        let (rx, rz) = (o.x + shift[0] - pivot[0], o.z + shift[1] - pivot[1]);
        Obj { x: pivot[0] + rx * cos + rz * sin, z: pivot[1] - rx * sin + rz * cos, yaw: o.yaw + turn, ..*o }
    }).collect()
}

/// Turns objects at random about their own middle, so a row does not look laid by a machine:
/// with `flip` about half of them by 180°, and each by up to `range` degrees either way.
/// `info` gives each object its model's box (by index, again from the start when shorter).
/// The same `seed` turns them the same way.
pub fn random_turns(objects: &mut [Obj], info: &[crate::model_info::ModelInfo], flip: bool, range: f32, seed: u64) {
    use rand::{Rng, SeedableRng};
    if (!flip && range <= 0.0) || info.is_empty() {
        return;
    }
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    for (k, o) in objects.iter_mut().enumerate() {
        let mut turn = if flip && rng.gen_bool(0.5) { 180.0 } else { 0.0 };
        if range > 0.0 {
            turn += rng.gen_range(-range..=range);
        }
        if turn == 0.0 {
            continue;
        }
        // Where the middle of the box lies from the origin, before and after the turn.
        let i = &info[k % info.len()];
        let c = [(i.min[0] + i.max[0]) * 0.5, (i.min[2] + i.max[2]) * 0.5];
        let at = |yaw: f32| {
            let m = rotation(yaw, o.pitch, o.roll, o.scale);
            [c[0] * m[0][0] + c[1] * m[2][0], c[0] * m[0][2] + c[1] * m[2][2]]
        };
        let (before, after) = (at(o.yaw), at(o.yaw + turn));
        o.x += before[0] - after[0];
        o.z += before[1] - after[1];
        o.yaw += turn;
    }
}

/// Gives each object a model drawn from `choices` (model index and weight): a row of fence
/// copies with now and then a broken one. The same `seed` draws the same models.
pub fn pick_models(objects: &mut [Obj], choices: &[(u32, f32)], seed: u64) {
    use rand::{Rng, SeedableRng};
    let total: f32 = choices.iter().map(|c| c.1.max(0.0)).sum();
    if total <= 0.0 {
        return;
    }
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed ^ 0x9e37_79b9_7f4a_7c15);
    for o in objects {
        let mut at = rng.gen_range(0.0..total);
        for (model, weight) in choices {
            let w = weight.max(0.0);
            if at < w {
                o.model = *model;
                break;
            }
            at -= w;
        }
    }
}

/// One copy of the objects laid right next to them, ahead or behind; see [`row_of`].
pub fn copies_along(items: &[(Obj, crate::model_info::ModelInfo)], ahead: bool) -> Vec<Obj> {
    row_of(items, ahead).map(|r| row_copies(items, &r, 1, 0.0)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_drawn_by_their_weights() {
        let mut objects = vec![Obj { x: 0.0, z: 0.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 9, flags: 0 }; 1000];
        pick_models(&mut objects, &[(1, 9.0), (2, 1.0)], 3);
        let broken = objects.iter().filter(|o| o.model == 2).count();
        assert!(objects.iter().all(|o| o.model == 1 || o.model == 2));
        assert!((60..140).contains(&broken), "{broken}");
        let mut again = vec![objects[0]; 1000];
        pick_models(&mut again, &[(1, 9.0), (2, 1.0)], 3);
        assert_eq!(again.iter().filter(|o| o.model == 2).count(), broken);
    }

    #[test]
    fn copies_along_touch_the_originals() {
        use crate::model_info::ModelInfo;
        // A wall 6 m long along x, 0.4 m thick, turned 90° so its length runs along the world's x... or z.
        let wall = ModelInfo { min: [-3.0, 0.0, -0.2], max: [3.0, 2.0, 0.2], known: true, ..Default::default() };
        let o = Obj { x: 100.0, z: 200.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let ahead = copies_along(&[(o, wall)], true);
        let back = copies_along(&[(o, wall)], false);
        // Unturned, the model's x is the world's x.
        assert!((ahead[0].x - 106.0).abs() < 1e-3 && (ahead[0].z - 200.0).abs() < 1e-3, "{:?}", ahead[0]);
        assert!((back[0].x - 94.0).abs() < 1e-3, "{:?}", back[0]);
        // Scaled up, the step grows with it; turned, it follows the wall.
        let big = Obj { scale: 1.5, yaw: 90.0, ..o };
        let c = copies_along(&[(big, wall)], true)[0];
        assert!(((c.x - 100.0).hypot(c.z - 200.0) - 9.0).abs() < 1e-3, "{c:?}");
        assert!((c.yaw - 90.0).abs() < 1e-6 && c.scale == 1.5);
        // Two walls in a row step on by both of them.
        let next = Obj { x: 106.0, ..o };
        let two = copies_along(&[(o, wall), (next, wall)], true);
        assert!((two[0].x - 112.0).abs() < 1e-3 && (two[1].x - 118.0).abs() < 1e-3, "{two:?}");
    }

    #[test]
    fn a_wall_finds_where_it_joins_its_neighbour_and_turns_about_it() {
        use crate::model_info::ModelInfo;
        let wall = ModelInfo { min: [-3.0, 0.0, -0.2], max: [3.0, 2.0, 0.2], known: true, ..Default::default() };
        let first = Obj { x: 100.0, z: 200.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        // The next wall was turned about its own middle, so its back end left the first wall's end.
        let next = Obj { x: 106.0, yaw: 20.0, ..first };
        let (end, mine, theirs) = link_to(&[(next, wall)], &[(first, wall)], 3.0).unwrap();
        assert_eq!(end, 1);
        assert!((theirs[0] - 103.0).abs() < 1e-3 && (theirs[1] - 200.0).abs() < 1e-3, "{theirs:?}");
        // Moved back so its end meets the joint, then turned about it, it still meets it.
        let shift = [theirs[0] - mine[0], theirs[1] - mine[1]];
        let moved = shift_and_turn(&[next], shift, theirs, 15.0)[0];
        let (_, back, _) = link_to(&[(moved, wall)], &[(first, wall)], 3.0).unwrap();
        assert!((back[0] - 103.0).abs() < 1e-3 && (back[1] - 200.0).abs() < 1e-3, "{back:?}");
        assert!((moved.yaw - 35.0).abs() < 1e-4);
        // Nothing near: no joint.
        assert!(link_to(&[(Obj { x: 200.0, ..first }, wall)], &[(first, wall)], 3.0).is_none());
    }

    #[test]
    fn a_row_can_go_another_way_and_turn_copies_at_random() {
        use crate::model_info::ModelInfo;
        // A box 6 m along x, its middle 1 m off the origin.
        let wall = ModelInfo { min: [-2.0, 0.0, -0.2], max: [4.0, 2.0, 0.2], known: true, ..Default::default() };
        let o = Obj { x: 100.0, z: 200.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let items = [(o, wall)];
        // A quarter turn runs the row along the short side (z), half a turn back along x.
        let q1 = row_of_turned(&items, true, 90.0).unwrap();
        assert!(q1.dir[0].abs() < 1e-4 && (q1.dir[1].abs() - 1.0).abs() < 1e-4 && (q1.step - 0.4).abs() < 1e-3, "{q1:?}");
        let (q2, q0b) = (row_of_turned(&items, true, 180.0).unwrap(), row_of(&items, false).unwrap());
        assert!((q2.joint[0] - q0b.joint[0]).abs() < 1e-3 && (q2.dir[0] - q0b.dir[0]).abs() < 1e-4 && (q2.step - q0b.step).abs() < 1e-3, "{q2:?} {q0b:?}");
        // Any angle: 45° runs the row on the diagonal, as far as the box reaches that way.
        let d = row_of_turned(&items, true, 45.0).unwrap();
        assert!((d.dir[0] - d.dir[1].abs()).abs() < 1e-4 && d.step > 4.0 && d.step < 6.0, "{d:?}");
        // Flipped by 180°, an object keeps its middle where it was.
        let mut many = vec![o; 40];
        random_turns(&mut many, &[wall], true, 0.0, 7);
        let flipped: Vec<_> = many.iter().filter(|m| (m.yaw - 180.0).abs() < 1e-3).collect();
        assert!(!flipped.is_empty() && flipped.len() < 40);
        for m in &flipped {
            // The middle (1 m along x from the origin) stays at x 101.
            let r = rotation(m.yaw, 0.0, 0.0, 1.0);
            assert!((m.x + 1.0 * r[0][0] - 101.0).abs() < 1e-3 && (m.z + 1.0 * r[0][2] - 200.0).abs() < 1e-3, "{m:?}");
        }
        // A range keeps every turn within it; the same seed gives the same turns.
        let mut a = vec![o; 20];
        random_turns(&mut a, &[wall], false, 5.0, 3);
        assert!(a.iter().all(|m| m.yaw.abs() <= 5.0 + 1e-4) && a.iter().any(|m| m.yaw != 0.0));
        let mut b = vec![o; 20];
        random_turns(&mut b, &[wall], false, 5.0, 3);
        assert_eq!(a, b);
    }

    #[test]
    fn a_row_turns_about_its_joint() {
        use crate::model_info::ModelInfo;
        let wall = ModelInfo { min: [-3.0, 0.0, -0.2], max: [3.0, 2.0, 0.2], known: true, ..Default::default() };
        let o = Obj { x: 100.0, z: 200.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let row = row_of(&[(o, wall)], true).unwrap();
        assert!((row.joint[0] - 103.0).abs() < 1e-3 && (row.joint[1] - 200.0).abs() < 1e-3 && (row.step - 6.0).abs() < 1e-3, "{row:?}");
        // Dragged 20 m on along the wall: three copies, no turn.
        assert_eq!(row_to(&row, [123.5, 200.4], None, 3.0), (3, 0.0));
        // Dragged off at a right angle: the row turns 90° about the joint, so the first copy
        // starts there and runs the new way.
        let (n, turn) = row_to(&row, [103.0, 212.0], None, 3.0);
        assert_eq!(n, 2);
        assert!((turn.abs() - 90.0).abs() < 1e-3, "{turn}");
        let c = row_copies(&[(o, wall)], &row, n, turn);
        assert!((c[0].x - 103.0).abs() < 1e-3 && (c[0].z - 203.0).abs() < 1e-3, "{:?}", c[0]);
        assert!((c[1].z - 209.0).abs() < 1e-3 && (c[1].yaw - turn).abs() < 1e-3, "{:?}", c[1]);
        // With a step of 45° a turn of 50° goes to 45°.
        let (_, t) = row_to(&row, [103.0 + 10.0 * 50f32.to_radians().cos(), 200.0 + 10.0 * 50f32.to_radians().sin()], Some(45.0), 3.0);
        assert!((t.abs() - 45.0).abs() < 1e-3, "{t}");
        // Back the other way the joint is at the other end.
        let back = row_of(&[(o, wall)], false).unwrap();
        assert!((back.joint[0] - 97.0).abs() < 1e-3 && (back.dir[0] + 1.0).abs() < 1e-3);
    }
    #[test]
    fn a_drive_letter_is_dropped_from_a_model_path() {
        assert_eq!(ObjectStore::strip_drive("p:\\dz\\a.p3d"), "dz\\a.p3d");
        assert_eq!(ObjectStore::strip_drive("D:/dz/a.p3d"), "dz/a.p3d");
        assert_eq!(ObjectStore::strip_drive("dz\\a.p3d"), "dz\\a.p3d");
        assert_eq!(ObjectStore::strip_drive("a:b"), "a:b");
    }
    fn obj(x: f32, z: f32) -> Obj {
        Obj { x, z, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 }
    }
    #[test]
    fn angles_invert_rotation() {
        for (y, p, r, s) in [(30.0, 10.0, -5.0, 1.0), (-120.0, -20.0, 40.0, 2.5), (0.0, 0.0, 0.0, 1.0)] {
            let (a, b, c, d) = angles(&rotation(y, p, r, s));
            assert!((a - y).abs() < 1e-3 && (b - p).abs() < 1e-3 && (c - r).abs() < 1e-3 && (d - s).abs() < 1e-3, "{a} {b} {c} {d}");
        }
        // Facing straight up or down, yaw and roll turn about the same axis: the turn comes back
        // the same, read as a yaw (a wall of a canal in Livonia).
        for (y, p) in [(0.0, -90.0), (35.0, 90.0), (-150.0, -90.0)] {
            let m = rotation(y, p, 0.0, 1.17);
            let (a, b, c, d) = angles(&m);
            let back = rotation(a, b, c, d);
            assert!(m.iter().flatten().zip(back.iter().flatten()).all(|(u, v)| (u - v).abs() < 1e-3), "{y} {p}: {a} {b} {c}");
        }
    }
    #[test]
    fn terrain_builder_angles_convert_both_ways() {
        // Read from a real layer and the world built from it.
        let (y, p, r) = from_terrain_builder(19.981888, 2.786426, 358.9851);
        let m = rotation(y, p, r, 1.0);
        let (ty, tp, tr) = to_terrain_builder(y, p, r);
        assert!((ty - 19.981888).abs() < 1e-3 && (tp - 2.786426).abs() < 1e-3 && (tr.rem_euclid(360.0) - 358.9851).abs() < 1e-3, "{ty} {tp} {tr}");
        assert!((p + 2.965).abs() < 0.01 && r.abs() < 0.05, "{p} {r}");
        assert!((m[1][1] - p.to_radians().cos() * r.to_radians().cos()).abs() < 1e-5);
        assert_eq!(from_terrain_builder(33.0, 0.0, 0.0), (33.0, 0.0, 0.0));
    }
    #[test]
    fn matches_terrain_builder_yaw_in_a_real_wrp() {
        // Matrix read from dolinabobru.wrp: right, up, dir.
        let m = rotation(-86.5, 0.0, 0.0, 1.0);
        assert!((m[0][0] - 0.061).abs() < 0.002 && (m[0][2] - 0.998).abs() < 0.002);
        assert!((m[2][0] + 0.998).abs() < 0.002 && (m[2][2] - 0.061).abs() < 0.002);
    }
    #[test]
    fn store_keeps_ids_and_grid_in_sync() {
        let mut s = ObjectStore::default();
        let a = s.insert(obj(10.0, 10.0));
        let b = s.insert(obj(500.0, 500.0));
        assert_eq!(s.len(), 2);
        s.remove(a);
        let mut found = vec![];
        s.for_each_in(0.0, 0.0, 1000.0, 1000.0, |id, _| found.push(id));
        assert_eq!(found, vec![b]);
        s.update(b, obj(900.0, 20.0));
        let mut found = 0;
        s.for_each_in(896.0, 0.0, 1000.0, 100.0, |_, _| found += 1);
        assert_eq!(found, 1);
        assert_ne!(s.insert(obj(1.0, 1.0)), a, "ids are not reused");
    }
    #[test]
    fn identities_survive_undo_and_saving() {
        let mut s = ObjectStore::default();
        let a = s.insert(obj(10.0, 10.0));
        let b = s.insert(obj(20.0, 10.0));
        let (ua, ub) = (s.uid(a), s.uid(b));
        assert!(ua != 0 && ub != 0 && ua != ub);
        let o = s.remove(a).unwrap();
        assert_eq!(s.uid(a), 0);
        s.insert(obj(30.0, 10.0));
        s.insert_at(a, o);
        assert_eq!(s.uid(a), ua, "undo brings back the same identity");
        let t = ObjectStore::from_bytes(&s.to_bytes()).unwrap();
        let mut uids: Vec<u64> = t.iter().map(|(id, _)| t.uid(id)).collect();
        uids.sort();
        let mut want: Vec<u64> = s.iter().map(|(id, _)| s.uid(id)).collect();
        want.sort();
        assert_eq!(uids, want);
    }
    #[test]
    fn layer_shares_flags_without_touching_them() {
        let mut o = Obj { flags: FLAG_UNDERGROUND | FLAG_ABSOLUTE, ..obj(0.0, 0.0) };
        assert_eq!(o.layer(), 0);
        o.set_layer(513);
        assert_eq!((o.layer(), o.flags & 0xffff), (513, FLAG_UNDERGROUND | FLAG_ABSOLUTE));
        o.flags ^= FLAG_ABSOLUTE;
        o.set_layer(7);
        assert_eq!((o.layer(), o.flags & 0xffff), (7, FLAG_UNDERGROUND));
    }
    #[test]
    fn binary_round_trip() {
        let mut s = ObjectStore::default();
        let m = s.intern("DZ/plants/tree.p3d");
        s.insert(Obj { model: m, flags: FLAG_UNDERGROUND, ..obj(1.5, 2.5) });
        let t = ObjectStore::from_bytes(&s.to_bytes()).unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t.models[0].path, "dz\\plants\\tree.p3d");
        assert_eq!(t.iter().next().unwrap().1.flags, FLAG_UNDERGROUND);
    }
    #[test]
    fn batch_insert_remove_and_road_parts_rev() {
        let mut s = ObjectStore::default();
        let tree = s.intern(r"dz\plants\tree\t_picea.p3d");
        let road = s.intern(r"dz\structures\roads\parts\asf1_6.p3d");
        let added = s.insert_many((0..50).map(|i| Obj { model: tree, ..obj(i as f32 * 2.0, 10.0) }), 50);
        assert_eq!(s.len(), 50);
        assert_eq!(s.road_parts_rev, 0, "trees do not bump road_parts_rev");
        let r_id = s.insert(Obj { model: road, ..obj(10.0, 10.0) });
        assert_eq!(s.road_parts_rev, 1);
        let to_drop: Vec<u32> = added.iter().step_by(2).map(|(id, _)| *id).collect();
        let dropped = s.remove_many(&to_drop);
        assert_eq!(dropped.len(), 25);
        assert_eq!(s.len(), 26);
        assert_eq!(s.road_parts_rev, 1, "removing trees does not bump road_parts_rev");
        let mut seen = Vec::new();
        s.for_each_in(0.0, 0.0, 200.0, 200.0, |id, _| seen.push(id));
        assert_eq!(seen.len(), 26);
        assert!(seen.contains(&r_id));
        s.remove_many(&[r_id]);
        assert_eq!(s.road_parts_rev, 2, "removing a road part bumps road_parts_rev");
    }
}
