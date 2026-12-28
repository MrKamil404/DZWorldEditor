//! Mask modifiers: layers of surfaces laid over the surface mask.
//!
//! They work like the satellite modifiers. A modifier owns the pixels it sets, in tiles, and
//! the mask as it was painted is kept under every tile a modifier touches. The mask shown and
//! exported is the painted one with the enabled modifiers over it in order, so hiding or
//! deleting a modifier brings back what was painted there.
use crate::terrain::Rect;
use crate::world::World;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Side of a tile in pixels.
pub const TILE: usize = 128;
/// A pixel of a modifier that leaves the mask as it is.
pub const NONE: u8 = 255;
pub type Key = (u16, u16);
pub type Tile = Arc<Vec<u8>>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MaskKind {
    /// A surface stamped under objects.
    UnderObjects,
    /// The ground under the trees of a forest generator.
    Forest,
    /// The result of a surface painting generator.
    Paint,
    /// Strokes of the surface brush.
    Strokes,
    /// Surfaces read from the colours of the satellite image; see `satgen`.
    Satellite,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MaskModifier {
    pub id: u32,
    pub name: String,
    pub kind: MaskKind,
    pub enabled: bool,
    pub tiles: HashMap<Key, Tile>,
}

#[derive(Clone, Default)]
pub struct MaskLayers {
    pub modifiers: Vec<MaskModifier>,
    base: HashMap<Key, Tile>,
    next_id: u32,
}

impl MaskLayers {
    pub fn is_empty(&self) -> bool {
        self.modifiers.is_empty()
    }
    pub fn position(&self, id: u32) -> Option<usize> {
        self.modifiers.iter().position(|m| m.id == id)
    }
    pub fn keys_of(list: &[MaskModifier]) -> BTreeSet<Key> {
        list.iter().flat_map(|m| m.tiles.keys().copied()).collect()
    }
    /// Layers made of `modifiers`, with the painted mask under them still to be kept.
    pub fn from_modifiers(modifiers: Vec<MaskModifier>) -> Self {
        let next_id = modifiers.iter().map(|m| m.id.saturating_add(1)).max().unwrap_or(1);
        MaskLayers { modifiers, base: HashMap::new(), next_id }
    }
    /// The modifier just under `id` that it can be merged into: both of brush strokes and
    /// shown, so the merged one looks the same.
    pub fn merge_target(&self, id: u32) -> Option<u32> {
        let at = self.position(id)?;
        let (lower, upper) = (self.modifiers.get(at.checked_sub(1)?)?, &self.modifiers[at]);
        (lower.kind == MaskKind::Strokes && upper.kind == MaskKind::Strokes && lower.enabled && upper.enabled).then_some(lower.id)
    }
    /// Adds an empty modifier and returns its id.
    pub fn add(&mut self, kind: MaskKind, name: String) -> u32 {
        // Random, so that two people working on copies of one map do not make the same id.
        let id = free_id(|id| self.modifiers.iter().any(|m| m.id == id));
        self.next_id = self.next_id.max(id.saturating_add(1));
        self.modifiers.push(MaskModifier { id, name, kind, enabled: true, tiles: HashMap::new() });
        id
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let cap = 17
            + self.base.values().map(|t| 4 + t.len()).sum::<usize>()
            + self
                .modifiers
                .iter()
                .map(|m| 14 + m.name.len() + m.tiles.values().map(|t| 4 + t.len()).sum::<usize>())
                .sum::<usize>();
        let mut b = Vec::with_capacity(cap);
        b.extend_from_slice(b"DZMM1");
        b.extend_from_slice(&self.next_id.to_le_bytes());
        let tiles = |b: &mut Vec<u8>, map: &HashMap<Key, Tile>| {
            b.extend_from_slice(&(map.len() as u32).to_le_bytes());
            let mut keys: Vec<&Key> = map.keys().collect();
            keys.sort();
            for k in keys {
                b.extend_from_slice(&k.0.to_le_bytes());
                b.extend_from_slice(&k.1.to_le_bytes());
                b.extend_from_slice(&map[k]);
            }
        };
        tiles(&mut b, &self.base);
        b.extend((self.modifiers.len() as u32).to_le_bytes());
        for m in &self.modifiers {
            b.extend(m.id.to_le_bytes());
            b.push(match m.kind {
                MaskKind::UnderObjects => 0,
                MaskKind::Forest => 1,
                MaskKind::Paint => 2,
                MaskKind::Strokes => 3,
                // Older versions read it as surface painting.
                MaskKind::Satellite => 4,
            });
            b.push(m.enabled as u8);
            b.extend((m.name.len() as u32).to_le_bytes());
            b.extend(m.name.as_bytes());
            tiles(&mut b, &m.tiles);
        }
        b
    }

    pub fn from_bytes(b: &[u8]) -> anyhow::Result<Self> {
        Self::from_reader(b)
    }

    pub fn from_file(path: &std::path::Path) -> anyhow::Result<Self> {
        let f = std::fs::File::open(path)?;
        Self::from_reader(std::io::BufReader::with_capacity(1 << 20, f))
    }

    pub fn from_reader(mut r: impl std::io::Read) -> anyhow::Result<Self> {
        use anyhow::Context;
        let mut magic = [0u8; 5];
        r.read_exact(&mut magic).context("Mask modifier file is cut short")?;
        anyhow::ensure!(&magic == b"DZMM1", "Not a mask modifier file");
        fn int(r: &mut impl std::io::Read) -> anyhow::Result<u32> {
            let mut buf = [0u8; 4];
            r.read_exact(&mut buf).context("Mask modifier file is cut short")?;
            Ok(u32::from_le_bytes(buf))
        }
        fn tiles(r: &mut impl std::io::Read) -> anyhow::Result<HashMap<Key, Tile>> {
            let n = int(r)? as usize;
            let mut map = HashMap::with_capacity(n.min(1 << 16));
            for _ in 0..n {
                let mut k = [0u8; 4];
                r.read_exact(&mut k).context("Mask modifier file is cut short")?;
                let key = (u16::from_le_bytes([k[0], k[1]]), u16::from_le_bytes([k[2], k[3]]));
                let mut data = vec![0u8; TILE * TILE];
                r.read_exact(&mut data).context("Mask modifier file is cut short")?;
                map.insert(key, Arc::new(data));
            }
            Ok(map)
        }
        let next_id = int(&mut r)?;
        let base = tiles(&mut r)?;
        let count = int(&mut r)? as usize;
        let mut modifiers = Vec::with_capacity(count.min(4096));
        for _ in 0..count {
            let id = int(&mut r)?;
            let mut head = [0u8; 2];
            r.read_exact(&mut head).context("Mask modifier file is cut short")?;
            let kind = match head[0] {
                0 => MaskKind::UnderObjects,
                1 => MaskKind::Forest,
                3 => MaskKind::Strokes,
                4 => MaskKind::Satellite,
                _ => MaskKind::Paint,
            };
            let enabled = head[1] != 0;
            let len = int(&mut r)? as usize;
            let mut name_buf = vec![0u8; len];
            r.read_exact(&mut name_buf).context("Mask modifier file is cut short")?;
            let name = String::from_utf8_lossy(&name_buf).into_owned();
            modifiers.push(MaskModifier { id, name, kind, enabled, tiles: tiles(&mut r)? });
        }
        Ok(Self { modifiers, base, next_id })
    }
}

/// A random id of a modifier that `taken` does not know, above the small ids of older projects.
pub fn free_id(taken: impl Fn(u32) -> bool) -> u32 {
    loop {
        let id = rand::random::<u32>() | 0x0100_0000;
        if id != u32::MAX && !taken(id) {
            return id;
        }
    }
}

fn tile_rect(key: Key, w: usize, h: usize) -> Option<Rect> {
    let (x0, y0) = (key.0 as usize * TILE, key.1 as usize * TILE);
    (x0 < w && y0 < h).then(|| Rect { x0, y0, x1: (x0 + TILE).min(w) - 1, y1: (y0 + TILE).min(h) - 1 })
}

fn union(a: Option<Rect>, b: Rect) -> Option<Rect> {
    Some(a.map_or(b, |a| a.union(b)))
}

/// How the surface numbers of a mask change when layer `index` goes and its ground becomes
/// layer `into`: the layers after it move down by one.
pub fn layer_remap(index: usize, into: usize) -> impl Fn(u8) -> u8 + Copy + Send + Sync {
    let (i, to) = (index as u8, if into > index { into - 1 } else { into } as u8);
    move |v: u8| if v == NONE { v } else if v == i { to } else if v > i { v - 1 } else { v }
}

impl World {
    /// Removes surface layer `index`: what was painted with it becomes layer `into`, and the
    /// layers after it move down by one, in the mask and in its modifiers alike.
    pub fn remove_surface_layer(&mut self, index: usize, into: usize) -> bool {
        let n = self.layers.len();
        if n < 2 || index >= n || into >= n || into == index {
            return false;
        }
        let map = layer_remap(index, into);
        use rayon::prelude::*;
        self.mask.data.par_chunks_mut(1 << 16).for_each(|c| c.iter_mut().for_each(|v| *v = map(*v)));
        let fix = |t: &mut Tile| Arc::make_mut(t).iter_mut().for_each(|v| *v = map(*v));
        self.mask_mods.base.values_mut().for_each(fix);
        for m in &mut self.mask_mods.modifiers {
            m.tiles.values_mut().for_each(fix);
        }
        self.layers.remove(index);
        true
    }

    /// The mask as painted, without what the modifiers lay over it.
    pub fn mask_original(&self) -> crate::terrain::MaskMap {
        let mut m = self.mask.clone();
        for (key, base) in &self.mask_mods.base {
            let Some(r) = tile_rect(*key, m.width, m.height) else { continue };
            for y in r.y0..=r.y1 {
                let n = r.x1 - r.x0 + 1;
                m.data[y * m.width + r.x0..y * m.width + r.x0 + n].copy_from_slice(&base[(y - r.y0) * TILE..(y - r.y0) * TILE + n]);
            }
        }
        m
    }

    /// Keeps the painted mask of a tile before a modifier first writes to it.
    fn mask_keep(&mut self, key: Key) {
        if self.mask_mods.base.contains_key(&key) {
            return;
        }
        let Some(r) = tile_rect(key, self.mask.width, self.mask.height) else { return };
        let mut t = vec![0u8; TILE * TILE];
        for y in r.y0..=r.y1 {
            let n = r.x1 - r.x0 + 1;
            t[(y - r.y0) * TILE..(y - r.y0) * TILE + n].copy_from_slice(&self.mask.data[y * self.mask.width + r.x0..y * self.mask.width + r.x0 + n]);
        }
        self.mask_mods.base.insert(key, Arc::new(t));
    }

    /// Lays the enabled modifiers over the painted mask of the given tiles again.
    pub fn mask_recompose(&mut self, keys: impl IntoIterator<Item = Key>) -> Option<Rect> {
        use rayon::prelude::*;
        let keys: Vec<Key> = keys.into_iter().collect();
        if keys.is_empty() {
            return None;
        }
        for &key in &keys {
            self.mask_keep(key);
        }
        let width = self.mask.width;
        let height = self.mask.height;
        let compose = |key: Key| -> Option<(Rect, Vec<u8>)> {
            let base = self.mask_mods.base.get(&key)?;
            let r = tile_rect(key, width, height)?;
            let layers: Vec<&Tile> = self.mask_mods.modifiers.iter().filter(|m| m.enabled).filter_map(|m| m.tiles.get(&key)).collect();
            let rw = r.x1 - r.x0 + 1;
            let rh = r.y1 - r.y0 + 1;
            let mut out = vec![0u8; rw * rh];
            for ly in 0..rh {
                let row_base = ly * TILE;
                let row_out = ly * rw;
                for lx in 0..rw {
                    let t = row_base + lx;
                    let mut v = base[t];
                    for l in &layers {
                        if l[t] != NONE {
                            v = l[t];
                        }
                    }
                    out[row_out + lx] = v;
                }
            }
            Some((r, out))
        };
        let done: Vec<(Rect, Vec<u8>)> = if keys.len() > 4 {
            keys.par_iter().filter_map(|&k| compose(k)).collect()
        } else {
            keys.iter().filter_map(|&k| compose(k)).collect()
        };
        let mut touched = None;
        for (r, out) in done {
            let rw = r.x1 - r.x0 + 1;
            for (ly, y) in (r.y0..=r.y1).enumerate() {
                self.mask.data[y * width + r.x0..y * width + r.x0 + rw].copy_from_slice(&out[ly * rw..(ly + 1) * rw]);
            }
            touched = union(touched, r);
        }
        touched
    }

    /// After the mask was painted on directly: what was painted becomes the mask under the
    /// modifiers, and where a modifier lies over it the modifier still shows.
    pub fn mask_painted(&mut self, area: Rect) -> Option<Rect> {
        if self.mask_mods.base.is_empty() {
            return None;
        }
        let (kx0, ky0, kx1, ky1) = (area.x0 / TILE, area.y0 / TILE, area.x1 / TILE, area.y1 / TILE);
        let keys: Vec<Key> = self.mask_mods.base.keys().copied().filter(|k| (kx0..=kx1).contains(&(k.0 as usize)) && (ky0..=ky1).contains(&(k.1 as usize))).collect();
        for key in &keys {
            let Some(r) = tile_rect(*key, self.mask.width, self.mask.height) else { continue };
            let layers: Vec<Tile> = self.mask_mods.modifiers.iter().filter(|m| m.enabled).filter_map(|m| m.tiles.get(key).cloned()).collect();
            let width = self.mask.width;
            let base = Arc::make_mut(self.mask_mods.base.get_mut(key).unwrap());
            for y in r.y0.max(area.y0)..=r.y1.min(area.y1) {
                for x in r.x0.max(area.x0)..=r.x1.min(area.x1) {
                    let t = (y - r.y0) * TILE + (x - r.x0);
                    if layers.iter().all(|l| l[t] == NONE) {
                        base[t] = self.mask.data[y * width + x];
                    }
                }
            }
        }
        self.mask_recompose(keys)
    }

    /// Replaces the list of modifiers and returns the pixels that changed.
    pub fn mask_set_modifiers(&mut self, list: &mut Vec<MaskModifier>) -> Option<Rect> {
        let mut keys = MaskLayers::keys_of(&self.mask_mods.modifiers);
        keys.extend(MaskLayers::keys_of(list));
        std::mem::swap(list, &mut self.mask_mods.modifiers);
        self.mask_recompose(keys)
    }

    pub fn mask_remove(&mut self, id: u32) -> Option<Rect> {
        let at = self.mask_mods.position(id)?;
        let gone = self.mask_mods.modifiers.remove(at);
        self.mask_recompose(gone.tiles.keys().copied().collect::<Vec<_>>())
    }

    /// [`MaskLayers::merge_target`], and in team work only when both are this person's own:
    /// merging takes the upper one away, which would take it from its maker's copy too.
    pub fn mask_merge_target(&self, id: u32) -> Option<u32> {
        let mine = |id: u32| self.team_me.is_empty() || self.mask_mod_author(id) == self.team_me;
        self.mask_mods.merge_target(id).filter(|lower| mine(id) && mine(*lower))
    }

    /// Merges a modifier of brush strokes into the one under it (see
    /// [`World::mask_merge_target`]); the lower one keeps its name and place. Tells whether
    /// they were merged.
    pub fn mask_merge_down(&mut self, id: u32) -> (bool, Option<Rect>) {
        let Some(lower) = self.mask_merge_target(id) else { return (false, None) };
        let (lo, up) = (self.mask_mods.position(lower).unwrap(), self.mask_mods.position(id).unwrap());
        let upper = self.mask_mods.modifiers.remove(up);
        let l = &mut self.mask_mods.modifiers[lo];
        for (key, top) in &upper.tiles {
            let mut t = l.tiles.get(key).map_or_else(|| vec![NONE; TILE * TILE], |t| t.to_vec());
            for (v, u) in t.iter_mut().zip(top.iter()) {
                if *u != NONE {
                    *v = *u;
                }
            }
            l.tiles.insert(*key, Arc::new(t));
        }
        (true, self.mask_recompose(upper.tiles.keys().copied().collect::<Vec<_>>()))
    }

    /// Merges every modifier of brush strokes into the one under it where it can be, so each
    /// run of neighbouring ones becomes one. Tells how many went into others.
    pub fn mask_merge_brushes(&mut self) -> (usize, Option<Rect>) {
        let (mut merged, mut touched) = (0, None);
        let mut at = self.mask_mods.modifiers.len();
        while at > 1 {
            at -= 1;
            let id = self.mask_mods.modifiers[at].id;
            if let (true, r) = self.mask_merge_down(id) {
                merged += 1;
                if let Some(r) = r {
                    touched = union(touched, r);
                }
            }
        }
        (merged, touched)
    }

    pub fn mask_set_enabled(&mut self, id: u32, enabled: bool) -> Option<Rect> {
        let at = self.mask_mods.position(id)?;
        self.mask_mods.modifiers[at].enabled = enabled;
        let keys: Vec<Key> = self.mask_mods.modifiers[at].tiles.keys().copied().collect();
        self.mask_recompose(keys)
    }

    /// Gives a modifier new tiles in place of the ones it had.
    pub fn mask_replace_tiles(&mut self, id: u32, tiles: HashMap<Key, Tile>) -> Option<Rect> {
        let at = self.mask_mods.position(id)?;
        let mut keys: BTreeSet<Key> = self.mask_mods.modifiers[at].tiles.keys().copied().collect();
        keys.extend(tiles.keys().copied());
        for k in &keys {
            self.mask_keep(*k);
        }
        self.mask_mods.modifiers[at].tiles = tiles;
        self.mask_recompose(keys)
    }

    /// After a dab of the brush painted the mask in `r`, with `before` the mask of `r` as it was
    /// (row by row): what changed goes into modifier `id`, over what was there, and not into the
    /// mask as painted under the modifiers.
    pub fn mask_paint_into(&mut self, id: u32, r: Rect, before: &[u8]) -> Option<Rect> {
        let at = self.mask_mods.position(id)?;
        let (width, rw) = (self.mask.width, r.x1 - r.x0 + 1);
        let changed: Vec<(usize, usize, u8)> = (r.y0..=r.y1).flat_map(|y| (r.x0..=r.x1).map(move |x| (x, y))).filter_map(|(x, y)| {
            let now = self.mask.data[y * width + x];
            (now != before[(y - r.y0) * rw + x - r.x0]).then_some((x, y, now))
        }).collect();
        if changed.is_empty() {
            return None;
        }
        let keys: BTreeSet<Key> = changed.iter().map(|(x, y, _)| ((x / TILE) as u16, (y / TILE) as u16)).collect();
        // A tile no modifier touched yet keeps the mask as it was before the dab under it.
        for key in &keys {
            if self.mask_mods.base.contains_key(key) {
                continue;
            }
            self.mask_keep(*key);
            let Some(t) = tile_rect(*key, self.mask.width, self.mask.height) else { continue };
            let base = Arc::make_mut(self.mask_mods.base.get_mut(key).unwrap());
            for y in t.y0.max(r.y0)..=t.y1.min(r.y1) {
                for x in t.x0.max(r.x0)..=t.x1.min(r.x1) {
                    base[(y - t.y0) * TILE + x - t.x0] = before[(y - r.y0) * rw + x - r.x0];
                }
            }
        }
        let tiles = &mut self.mask_mods.modifiers[at].tiles;
        for (x, y, v) in changed {
            let tile = Arc::make_mut(tiles.entry(((x / TILE) as u16, (y / TILE) as u16)).or_insert_with(|| Arc::new(vec![NONE; TILE * TILE])));
            tile[(y % TILE) * TILE + x % TILE] = v;
        }
        self.mask_recompose(keys)
    }

    /// Takes what modifier `id` sets off the mask within `radius` pixels of `center`, so what is
    /// under it shows again.
    pub fn mask_erase_into(&mut self, id: u32, center: [f32; 2], radius: f32) -> Option<Rect> {
        let at = self.mask_mods.position(id)?;
        let r = radius.max(0.5);
        let (w, h) = (self.mask.width, self.mask.height);
        let (x0, y0) = ((center[0] - r).floor().max(0.0) as usize, (center[1] - r).floor().max(0.0) as usize);
        let (x1, y1) = (((center[0] + r).ceil().max(0.0) as usize).min(w.saturating_sub(1)), ((center[1] + r).ceil().max(0.0) as usize).min(h.saturating_sub(1)));
        let mut keys = BTreeSet::new();
        let tiles = &mut self.mask_mods.modifiers[at].tiles;
        for y in y0..=y1 {
            for x in x0..=x1 {
                if (x as f32 + 0.5 - center[0]).hypot(y as f32 + 0.5 - center[1]) > r {
                    continue;
                }
                let key = ((x / TILE) as u16, (y / TILE) as u16);
                let Some(tile) = tiles.get_mut(&key) else { continue };
                let p = (y % TILE) * TILE + x % TILE;
                if tile[p] != NONE {
                    Arc::make_mut(tile)[p] = NONE;
                    keys.insert(key);
                }
            }
        }
        // A tile left with nothing in it goes (check only the touched tiles).
        for k in &keys {
            if tiles.get(k).is_some_and(|t| t.iter().all(|&v| v == NONE)) {
                tiles.remove(k);
            }
        }
        if keys.is_empty() {
            return None;
        }
        self.mask_recompose(keys)
    }

    /// True where the modifier `id` sets a pixel of the mask.
    pub fn mask_covered(&self, id: u32, x: usize, y: usize) -> bool {
        self.mask_mods.position(id).and_then(|at| self.mask_mods.modifiers[at].tiles.get(&((x / TILE) as u16, (y / TILE) as u16))).is_some_and(|t| t[(y % TILE) * TILE + x % TILE] != NONE)
    }

    /// The tiles of modifier `id` as they are once what it was painted for has moved by `m`.
    /// What leaves the map is lost.
    pub fn mask_moved_tiles(&self, id: u32, m: &crate::world::Motion) -> Option<HashMap<Key, Tile>> {
        use rayon::prelude::*;
        let old = &self.mask_mods.modifiers[self.mask_mods.position(id)?].tiles;
        let (w, h, size) = (self.mask.width, self.mask.height, self.meta.size_m());
        let (sx, sy) = (w as f32 / size, h as f32 / size);
        let pixel = |p: [f32; 2]| [p[0] * sx, (size - p[1]) * sy];
        let place = |x: f32, y: f32| [x / sx, size - y / sy];
        let mut keys: BTreeSet<Key> = BTreeSet::new();
        for (kx, ky) in old.keys() {
            let (x, y, t) = (*kx as f32 * TILE as f32, *ky as f32 * TILE as f32, TILE as f32);
            let c = [[x, y], [x + t, y], [x, y + t], [x + t, y + t]].map(|c| pixel(m.apply(place(c[0], c[1]))));
            let span = |a: usize, max: usize| {
                let (lo, hi) = c.iter().fold((f32::MAX, f32::MIN), |s, p| (s.0.min(p[a]), s.1.max(p[a])));
                (lo.max(0.0) as usize / TILE, hi.min(max as f32 - 1.0))
            };
            let ((x0, x1), (y0, y1)) = (span(0, w), span(1, h));
            if x1 >= 0.0 && y1 >= 0.0 {
                keys.extend((y0..=y1 as usize / TILE).flat_map(|y| (x0..=x1 as usize / TILE).map(move |x| (x as u16, y as u16))));
            }
        }
        let back = m.back();
        Some(keys.into_par_iter().filter_map(|(kx, ky)| {
            let mut tile = vec![NONE; TILE * TILE];
            for (k, v) in tile.iter_mut().enumerate() {
                let (x, y) = (kx as usize * TILE + k % TILE, ky as usize * TILE + k / TILE);
                if x >= w || y >= h {
                    continue;
                }
                let from = pixel(back.apply(place(x as f32 + 0.5, y as f32 + 0.5)));
                if from[0] < 0.0 || from[1] < 0.0 {
                    continue;
                }
                let (fx, fy) = (from[0] as usize, from[1] as usize);
                if let Some(t) = old.get(&((fx / TILE) as u16, (fy / TILE) as u16)) {
                    *v = t[(fy % TILE) * TILE + fx % TILE];
                }
            }
            tile.iter().any(|v| *v != NONE).then(|| ((kx, ky), Arc::new(tile)))
        }).collect())
    }

    /// Copies modifier `id` and puts the copy right over it, so the map looks the same.
    pub fn mask_copy(&mut self, id: u32, name: String) -> Option<u32> {
        let m = self.mask_mods.modifiers[self.mask_mods.position(id)?].clone();
        let copy = self.mask_mods.add(m.kind, name);
        let made = MaskModifier { enabled: m.enabled, tiles: m.tiles, ..self.mask_mods.modifiers.pop()? };
        let at = self.mask_mods.position(id)?;
        self.mask_mods.modifiers.insert(at + 1, made);
        Some(copy)
    }

    /// Moves mask modifier `id` to `to_index` in the stacking order (0 = bottom, len-1 = top)
    /// and recomposes every affected tile.
    pub fn mask_move(&mut self, id: u32, to_index: usize) -> Option<Rect> {
        let from = self.mask_mods.position(id)?;
        let len = self.mask_mods.modifiers.len();
        if len < 2 {
            return None;
        }
        let to = to_index.min(len - 1);
        if from == to {
            return None;
        }
        let (lo, hi) = (from.min(to), from.max(to));
        let mut keys = BTreeSet::new();
        for m in &self.mask_mods.modifiers[lo..=hi] {
            keys.extend(m.tiles.keys().copied());
        }
        let item = self.mask_mods.modifiers.remove(from);
        self.mask_mods.modifiers.insert(to, item);
        self.mask_recompose(keys)
    }

    /// Converts a generated/stamped mask modifier into a regular editable brush (`MaskKind::Strokes`)
    /// modifier, keeping all of its painted tiles and detaching any generator that owned it.
    pub fn mask_convert_to_brush(&mut self, id: u32) -> bool {
        let Some(at) = self.mask_mods.position(id) else { return false };
        if self.mask_mods.modifiers[at].kind == MaskKind::Strokes {
            return false;
        }
        self.mask_mods.modifiers[at].kind = MaskKind::Strokes;
        for g in &mut self.generators {
            if g.mask_modifier == Some(id) {
                g.mask_modifier = None;
            }
        }
        true
    }
}

/// Shape of the patch stamped under an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StampShape {
    Circle,
    Square,
    Diamond,
    /// A circle with an uneven edge, which reads best under trees.
    #[default]
    Blob,
    /// The outline of the model seen from above, grown by the patch size.
    Geometry,
}
impl StampShape {
    pub const ALL: [StampShape; 5] = [StampShape::Blob, StampShape::Circle, StampShape::Square, StampShape::Diamond, StampShape::Geometry];
    pub fn name(self) -> &'static str {
        match self {
            StampShape::Circle => "Circle",
            StampShape::Square => "Square",
            StampShape::Diamond => "Diamond",
            StampShape::Blob => "Blob",
            StampShape::Geometry => "Object geometry",
        }
    }
}

/// How patches are stamped under objects: the settings DayZ Forests has for its tree layer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StampSettings {
    /// Radius of a patch in metres.
    pub size_m: f32,
    pub shape: StampShape,
    /// Share by which the size of each patch varies, 0 to 1.
    pub randomize_size: f32,
    /// Turns squares and diamonds by a random angle.
    pub randomize_rotation: bool,
    /// Scales the patch with the object.
    pub follow_scale: bool,
    pub seed: u64,
}
impl Default for StampSettings {
    fn default() -> Self {
        Self { size_m: 3.2, shape: StampShape::Blob, randomize_size: 0.35, randomize_rotation: false, follow_scale: true, seed: 1 }
    }
}

/// One patch to stamp.
#[derive(Clone, Debug)]
pub struct Stamp {
    pub x: f32,
    pub z: f32,
    pub surface: u8,
    /// Scale of the object.
    pub scale: f32,
    /// Half width, half depth and yaw of the object's footprint, to fill that instead of a patch.
    pub footprint: Option<[f32; 3]>,
    /// The outline of the model and the object's yaw, to follow its geometry.
    pub geometry: Option<(Arc<crate::satmod::Silhouette>, f32)>,
    /// A triangle of the map to fill instead of a patch: the ground of a generated road.
    pub area: Option<[[f32; 2]; 3]>,
}

fn hash(x: f32, z: f32, seed: u64) -> f32 {
    let mut h = (x.to_bits() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (z.to_bits() as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ seed.wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    (h & 0xFF_FFFF) as f32 / 16_777_216.0
}

/// Distance from a point to a triangle; 0 inside it.
fn distance_to(t: &[[f32; 2]; 3], p: [f32; 2]) -> f32 {
    let (mut near, mut left, mut right) = (f32::MAX, false, false);
    for k in 0..3 {
        let (a, b) = (t[k], t[(k + 1) % 3]);
        let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
        let turn = ab[0] * ap[1] - ab[1] * ap[0];
        left |= turn > 0.0;
        right |= turn < 0.0;
        let along = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-9)).clamp(0.0, 1.0);
        near = near.min((ap[0] - ab[0] * along).hypot(ap[1] - ab[1] * along));
    }
    if left && right { near } else { 0.0 }
}

/// Draws the patches into tiles of a `width` by `height` mask covering a map `size` metres across.
pub fn stamp_tiles(stamps: &[Stamp], s: &StampSettings, width: usize, height: usize, size: f32) -> HashMap<Key, Tile> {
    let mut tiles: HashMap<Key, Vec<u8>> = HashMap::new();
    let (sx, sy) = (width as f32 / size, height as f32 / size);
    let mut set = |x: i64, y: i64, v: u8| {
        if x < 0 || y < 0 || x >= width as i64 || y >= height as i64 {
            return;
        }
        let (x, y) = (x as usize, y as usize);
        tiles.entry(((x / TILE) as u16, (y / TILE) as u16)).or_insert_with(|| vec![NONE; TILE * TILE])[(y % TILE) * TILE + x % TILE] = v;
    };
    for o in stamps {
        let (cx, cy) = (o.x * sx, (size - o.z) * sy);
        if let Some(t) = &o.area {
            // Every pixel within the patch size of it.
            let reach = |k: usize, far: fn(f32, f32) -> f32| far(far(t[0][k], t[1][k]), t[2][k]);
            let (x0, x1) = (((reach(0, f32::min) - s.size_m) * sx).floor() as i64, ((reach(0, f32::max) + s.size_m) * sx).ceil() as i64);
            let (y0, y1) = (((size - reach(1, f32::max) - s.size_m) * sy).floor() as i64, ((size - reach(1, f32::min) + s.size_m) * sy).ceil() as i64);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    if distance_to(t, [(x as f32 + 0.5) / sx, size - (y as f32 + 0.5) / sy]) <= s.size_m {
                        set(x, y, o.surface);
                    }
                }
            }
            continue;
        }
        if let Some((sil, yaw)) = &o.geometry {
            // Every pixel within the patch size of the model's outline.
            let scale = o.scale.max(0.01);
            let m = crate::objects::rotation(*yaw, 0.0, 0.0, 1.0);
            let reach = ((sil.reach() * scale + s.size_m) * sx.max(sy)).ceil() as i64 + 1;
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let (wx, wz) = ((cx as i64 + dx) as f32 + 0.5, (cy as i64 + dy) as f32 + 0.5);
                    let (ex, ez) = (wx / sx - o.x, size - wz / sy - o.z);
                    let (px, pz) = ((m[0][0] * ex + m[0][2] * ez) / scale, (m[2][0] * ex + m[2][2] * ez) / scale);
                    if sil.distance(px, pz) * scale <= s.size_m {
                        set(cx as i64 + dx, cy as i64 + dy, o.surface);
                    }
                }
            }
            continue;
        }
        if let Some([hx, hz, yaw]) = o.footprint {
            // The footprint of the object, grown by the size setting.
            let (hx, hz) = ((hx + s.size_m) * sx, (hz + s.size_m) * sy);
            let (sin, cos) = yaw.to_radians().sin_cos();
            let reach = (hx * hx + hz * hz).sqrt().ceil() as i64;
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    // Image rows run south, so the turn is mirrored.
                    let (lx, lz) = (dx as f32 * cos + dy as f32 * sin, -(dx as f32) * sin + dy as f32 * cos);
                    if lx.abs() <= hx && lz.abs() <= hz {
                        set(cx as i64 + dx, cy as i64 + dy, o.surface);
                    }
                }
            }
            continue;
        }
        let vary = if s.randomize_size > 0.0 { 1.0 + (hash(o.x, o.z, s.seed) - 0.5) * 2.0 * s.randomize_size } else { 1.0 };
        let r = (s.size_m * sx * vary * if s.follow_scale { o.scale.max(0.1) } else { 1.0 }).max(0.5);
        let angle = if s.randomize_rotation {
            hash(o.x + 1000.0, o.z + 1000.0, s.seed) * std::f32::consts::TAU
        } else if s.shape == StampShape::Diamond {
            std::f32::consts::FRAC_PI_4
        } else {
            0.0
        };
        let (sin, cos) = angle.sin_cos();
        let (p1, p2) = (hash(o.x + 11.0, o.z + 17.0, s.seed) * std::f32::consts::TAU, hash(o.x + 91.0, o.z + 33.0, s.seed) * std::f32::consts::TAU);
        let reach = (r * 1.4).ceil() as i64;
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let (rx, ry) = (dx as f32 * cos - dy as f32 * sin, dx as f32 * sin + dy as f32 * cos);
                let inside = match s.shape {
                    // A model without an outline gets a circle.
                    StampShape::Circle | StampShape::Geometry => rx * rx + ry * ry <= r * r,
                    StampShape::Square => rx.abs() <= r && ry.abs() <= r,
                    StampShape::Diamond => rx.abs() + ry.abs() <= r,
                    StampShape::Blob => {
                        let a = ry.atan2(rx);
                        let wobble = 0.30 * (a * 3.0 + p1).sin() + 0.18 * (a * 5.0 + p2).cos() + 0.12 * (a * 7.0 - p1 * 0.5).sin();
                        (rx * rx + ry * ry).sqrt() <= r * (1.0 + wobble).clamp(0.65, 1.35)
                    }
                };
                if inside {
                    set(cx as i64 + dx, cy as i64 + dy, o.surface);
                }
            }
        }
    }
    tiles.into_iter().map(|(k, t)| (k, Arc::new(t))).collect()
}

/// Leaves out the pixels of a modifier that would bring a texture tile of the terrain over
/// the number of surfaces the project allows, as the paint brush does: there the mask keeps
/// what it has. The tiles are checked against the mask as it is now, other modifiers
/// included, in the order of the pixels. Returns how many pixels were left out.
///
/// A surface the modifier paints over completely takes no place on its tile, so only tiles
/// that end up over the limit are looked at pixel by pixel.
pub fn keep_tile_limit(w: &World, tiles: &mut HashMap<Key, Tile>) -> usize {
    if tiles.is_empty() {
        return 0;
    }
    let (width, height) = (w.mask.width, w.mask.height);
    let mut after = w.mask.clone();
    for (key, t) in tiles.iter() {
        let bx = key.0 as usize * TILE;
        let by = key.1 as usize * TILE;
        for (i, &v) in t.iter().enumerate() {
            if v != NONE {
                let (x, y) = (bx + i % TILE, by + i / TILE);
                if x < width && y < height {
                    after.data[y * width + x] = v;
                }
            }
        }
    }
    let mut over = HashSet::new();
    let mut dropped = 0;
    loop {
        // What is left out keeps its old surface, which can bring the next tile over.
        let more: Vec<_> = crate::mask_limit::newly_over(w, &after).into_iter().filter(|t| !over.contains(t)).collect();
        if more.is_empty() { return dropped; }
        over.extend(more);
        dropped += leave_out(w, tiles, &mut after.data, &over);
    }
}

/// Leaves out the pixels on the texture tiles `over` that bring a surface more than they may hold.
fn leave_out(w: &World, tiles: &mut HashMap<Key, Tile>, after: &mut [u8], over: &HashSet<(i32, i32)>) -> usize {
    let mut guard = crate::mask_limit::TileGuard::new(w);
    let (width, height) = (w.mask.width, w.mask.height);
    let mut keys: Vec<Key> = tiles.keys().copied().collect();
    keys.sort_by_key(|k| (k.1, k.0));
    let mut dropped = 0;
    for key in keys {
        let Some(tile) = tiles.get_mut(&key) else { continue };
        let t = Arc::make_mut(tile);
        let bx = key.0 as usize * TILE;
        let by = key.1 as usize * TILE;
        for (i, v) in t.iter_mut().enumerate() {
            if *v == NONE {
                continue;
            }
            let (x, y) = (bx + i % TILE, by + i / TILE);
            if x >= width || y >= height {
                continue;
            }
            let idx = y * width + x;
            // A pixel that keeps the surface already there changes nothing on its tile.
            if w.mask.data[idx] != *v && guard.within(over, x, y) && !guard.allow(&w.mask, x, y, *v) {
                *v = NONE;
                after[idx] = w.mask.data[idx];
                dropped += 1;
            }
        }
    }
    tiles.retain(|_, t| t.iter().any(|v| *v != NONE));
    dropped
}

/// Takes the pixels under the modifiers `over` out of `tiles` and gives them back as tiles of
/// their own.
pub fn split_hidden(w: &World, tiles: &mut HashMap<Key, Tile>, over: &[u32]) -> HashMap<Key, Tile> {
    let mut hidden = HashMap::new();
    let above: Vec<&MaskModifier> = w.mask_mods.modifiers.iter().filter(|m| m.enabled && over.contains(&m.id)).collect();
    for (key, tile) in tiles.iter_mut() {
        let covers: Vec<&Tile> = above.iter().filter_map(|m| m.tiles.get(key)).collect();
        if covers.is_empty() {
            continue;
        }
        let mut under = vec![NONE; TILE * TILE];
        let t = Arc::make_mut(tile);
        for i in 0..t.len() {
            if t[i] != NONE && covers.iter().any(|c| c[i] != NONE) {
                under[i] = std::mem::replace(&mut t[i], NONE);
            }
        }
        if under.iter().any(|v| *v != NONE) {
            hidden.insert(*key, Arc::new(under));
        }
    }
    tiles.retain(|_, t| t.iter().any(|v| *v != NONE));
    hidden
}

/// Adds the pixels of `more` to `tiles`.
pub fn join_tiles(tiles: &mut HashMap<Key, Tile>, more: HashMap<Key, Tile>) {
    for (key, tile) in more {
        match tiles.get_mut(&key) {
            Some(t) => Arc::make_mut(t).iter_mut().zip(tile.iter()).filter(|(_, v)| **v != NONE).for_each(|(a, v)| *a = *v),
            None => {
                tiles.insert(key, tile);
            }
        }
    }
}

impl World {
    /// The mask modifiers of generators that work on a place, a shape or a road and not on the
    /// whole map, in their order.
    pub fn local_masks(&self) -> Vec<u32> {
        self.mask_mods.modifiers.iter().map(|m| m.id).filter(|id| self.generators.iter().any(|g| g.mask_modifier == Some(*id) && g.target != crate::library::GenTarget::Map)).collect()
    }

    /// Lays the modifiers `ids` over the mask as it is.
    pub fn mask_lay(&mut self, ids: &[u32]) {
        let (width, height) = (self.mask.width, self.mask.height);
        for m in self.mask_mods.modifiers.iter().filter(|m| m.enabled && ids.contains(&m.id)) {
            for (key, tile) in &m.tiles {
                let Some(r) = tile_rect(*key, width, height) else { continue };
                for y in r.y0..=r.y1 {
                    for x in r.x0..=r.x1 {
                        let v = tile[(y - r.y0) * TILE + (x - r.x0)];
                        if v != NONE {
                            self.mask.data[y * width + x] = v;
                        }
                    }
                }
            }
        }
    }

    /// Puts what generator `id` of the whole map painted under what those of a place, a shape or
    /// a road did. Gives what changed on the mask and the satellite.
    pub fn under_local(&mut self, id: u64) -> (Option<Rect>, Option<crate::satmod::PixelRect>) {
        let map = crate::library::GenTarget::Map;
        let Some(g) = self.generators.iter().find(|g| g.id == id && g.target == map) else { return (None, None) };
        let (mask, sat) = (g.mask_modifier, g.sat_modifier);
        let masks = self.local_masks();
        let sats: Vec<u32> = self.generators.iter().filter(|g| g.target != map).filter_map(|g| g.sat_modifier).collect();
        let first = self.mask_mods.modifiers.iter().position(|m| masks.contains(&m.id));
        let a = mask.zip(first).filter(|(m, f)| self.mask_mods.position(*m).is_some_and(|p| p > *f)).and_then(|(m, f)| self.mask_move(m, f));
        let first = self.sat.modifiers.iter().position(|m| sats.contains(&m.id));
        let b = sat.zip(first).filter(|(m, f)| self.sat.position(*m).is_some_and(|p| p > *f)).and_then(|(m, f)| self.sat_move(m, f));
        (a, b)
    }
}

/// The pixels where `after` differs from `before`, or that `keep` names, as tiles of a modifier.
pub fn diff_tiles(before: &[u8], after: &[u8], width: usize, height: usize, keep: impl Fn(usize, usize) -> bool + Sync) -> HashMap<Key, Tile> {
    use rayon::prelude::*;
    let tx_count = width.div_ceil(TILE);
    let ty_count = height.div_ceil(TILE);
    (0..ty_count * tx_count)
        .into_par_iter()
        .filter_map(|k| {
            let tx = k % tx_count;
            let ty = k / tx_count;
            let x0 = tx * TILE;
            let y0 = ty * TILE;
            let x1 = (x0 + TILE).min(width);
            let y1 = (y0 + TILE).min(height);
            let mut tile: Option<Vec<u8>> = None;
            for y in y0..y1 {
                let row = y * width;
                let ty_off = (y - y0) * TILE;
                for x in x0..x1 {
                    let i = row + x;
                    if after[i] != before[i] || keep(x, y) {
                        let buf = tile.get_or_insert_with(|| vec![NONE; TILE * TILE]);
                        buf[ty_off + (x - x0)] = after[i];
                    }
                }
            }
            tile.map(|t| ((tx as u16, ty as u16), Arc::new(t)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    fn world() -> World {
        let mut w = World::new(WorldMeta::new("t", 64, 4.0), 10.0);
        w.mask = crate::terrain::MaskMap { width: 256, height: 256, data: vec![1; 256 * 256] };
        w
    }
    fn at(w: &World, x: usize, y: usize) -> u8 {
        w.mask.data[y * 256 + x]
    }

    #[test]
    fn paint_goes_with_what_it_was_painted_for() {
        use crate::world::Motion;
        let mut w = world();
        let id = w.mask_mods.add(MaskKind::Paint, "Yards".into());
        // An L of 40 by 40 pixels in the middle of the map; a pixel is a metre.
        let mut t = vec![NONE; TILE * TILE];
        for y in 10..50 {
            for x in 60..100 {
                if x < 70 || y >= 40 { t[y * TILE + x] = 3; }
            }
        }
        w.mask_replace_tiles(id, HashMap::from([((0, 0), Arc::new(t))]));
        let before = w.mask.data.clone();
        let count = |w: &World| w.mask.data.iter().filter(|v| **v == 3).count();
        let all = count(&w);
        // 100 m to the east and 30 to the south, over the edge of a tile.
        let there = Motion { pivot: [80.0, 200.0], yaw: 0.0, shift: [100.0, -30.0] };
        let tiles = w.mask_moved_tiles(id, &there).unwrap();
        w.mask_replace_tiles(id, tiles);
        assert_eq!((at(&w, 60, 10), at(&w, 160, 40), at(&w, 199, 79), at(&w, 199, 60)), (1, 3, 3, 1));
        assert_eq!(count(&w), all);
        let tiles = w.mask_moved_tiles(id, &there.back()).unwrap();
        w.mask_replace_tiles(id, tiles);
        assert_eq!(w.mask.data, before);
        // A quarter turn about its middle keeps its size; objects turn the same way.
        let turn = Motion { pivot: [80.0, 226.0], yaw: 90.0, shift: [0.0, 0.0] };
        let tiles = w.mask_moved_tiles(id, &turn).unwrap();
        w.mask_replace_tiles(id, tiles);
        assert!(count(&w).abs_diff(all) < 60, "{} of {all}", count(&w));
        let to = turn.apply([65.0, 256.0 - 15.0]);
        assert_eq!(at(&w, to[0] as usize, (256.0 - to[1]) as usize), 3);
        // Off the map nothing is left of it.
        assert!(w.mask_moved_tiles(id, &Motion { pivot: [0.0; 2], yaw: 0.0, shift: [900.0, 0.0] }).unwrap().is_empty());
    }

    #[test]
    fn a_copy_of_a_modifier_lies_over_it() {
        let mut w = world();
        let one = w.mask_mods.add(MaskKind::Paint, "One".into());
        let top = w.mask_mods.add(MaskKind::Strokes, "Top".into());
        w.mask_replace_tiles(one, HashMap::from([((0, 0), Arc::new(vec![3; TILE * TILE]))]));
        w.mask_replace_tiles(top, HashMap::from([((0, 0), Arc::new(vec![5; TILE * TILE]))]));
        let copy = w.mask_copy(one, "Copy".into()).unwrap();
        assert_eq!(w.mask_mods.modifiers.iter().map(|m| m.id).collect::<Vec<_>>(), vec![one, copy, top]);
        assert_eq!(w.mask_mods.modifiers[1].tiles, w.mask_mods.modifiers[0].tiles);
        assert_eq!(at(&w, 5, 5), 5);
    }

    #[test]
    fn neighbouring_brush_modifiers_merge_into_one_that_looks_the_same() {
        let mut w = world();
        let paint = |w: &mut World, id: u32, x0: usize, v: u8| {
            let r = Rect { x0, y0: 5, x1: x0 + 9, y1: 5 };
            let before: Vec<u8> = w.mask.data[5 * 256 + x0..5 * 256 + x0 + 10].to_vec();
            for x in x0..x0 + 10 { w.mask.data[5 * 256 + x] = v; }
            w.mask_paint_into(id, r, &before);
        };
        let a = w.mask_mods.add(MaskKind::Strokes, "a".into());
        paint(&mut w, a, 0, 2);
        let b = w.mask_mods.add(MaskKind::Strokes, "b".into());
        paint(&mut w, b, 5, 3);
        let c = w.mask_mods.add(MaskKind::Satellite, "c".into());
        let shown = w.mask.data.clone();
        // Not into another kind, and not a modifier with nothing under it.
        assert_eq!(w.mask_mods.merge_target(c), None);
        assert_eq!(w.mask_mods.merge_target(a), None);
        assert_eq!(w.mask_merge_brushes().0, 1);
        assert_eq!(w.mask_mods.modifiers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!(w.mask.data, shown);
        // Hidden, the merged one takes both strokes away.
        w.mask_set_enabled(a, false);
        assert_eq!((at(&w, 2, 5), at(&w, 12, 5)), (1, 1));
    }

    #[test]
    fn in_team_work_only_your_own_brush_modifiers_merge() {
        let mut w = world();
        w.team_me = "anna".into();
        w.note_authors();
        let ids: Vec<u32> = (0..4).map(|i| w.mask_mods.add(MaskKind::Strokes, format!("s{i}"))).collect();
        w.note_authors();
        // s1 is Bob's: neither s1 into s0 nor s2 into s1.
        w.set_author(crate::world::MASK_MOD_AUTHOR | ids[1] as u64, "bob");
        assert_eq!(w.mask_merge_target(ids[1]), None);
        assert_eq!(w.mask_merge_target(ids[2]), None);
        assert_eq!(w.mask_merge_target(ids[3]), Some(ids[2]));
        assert_eq!(w.mask_merge_brushes().0, 1);
        assert_eq!(w.mask_mods.modifiers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["s0", "s1", "s2"]);
    }

    #[test]
    fn brush_strokes_go_into_a_modifier_and_can_be_erased_from_it() {
        let mut w = world(); // surface 1 everywhere
        let id = w.mask_mods.add(MaskKind::Strokes, "s".into());
        // A dab painted surface 4 over x 10..=19 of row 20.
        let r = Rect { x0: 10, y0: 20, x1: 19, y1: 20 };
        let before: Vec<u8> = w.mask.data[20 * 256 + 10..20 * 256 + 20].to_vec();
        for x in 10..20 { w.mask.data[20 * 256 + x] = 4; }
        w.mask_paint_into(id, r, &before);
        assert_eq!(at(&w, 15, 20), 4);
        // It is the modifier's: hidden, what was painted under it shows.
        w.mask_set_enabled(id, false);
        assert_eq!(at(&w, 15, 20), 1);
        w.mask_set_enabled(id, true);
        // Painting straight on the mask later goes under the stroke.
        w.mask.data[20 * 256 + 15] = 7;
        w.mask.data[20 * 256 + 30] = 7;
        w.mask_painted(Rect { x0: 15, y0: 20, x1: 30, y1: 20 });
        assert_eq!((at(&w, 15, 20), at(&w, 30, 20)), (4, 7));
        // Erased round x 12: the mask under it again, the rest of the stroke stays.
        w.mask_erase_into(id, [12.5, 20.5], 2.0);
        assert_eq!((at(&w, 12, 20), at(&w, 18, 20)), (1, 4));
        // Saved with its kind; all erased, it holds no tiles.
        let back = MaskLayers::from_bytes(&w.mask_mods.to_bytes()).unwrap();
        assert_eq!(back.modifiers[0].kind, MaskKind::Strokes);
        w.mask_erase_into(id, [15.0, 20.5], 10.0);
        assert!(w.mask_mods.modifiers[0].tiles.is_empty());
        assert_eq!(at(&w, 18, 20), 1);
    }

    #[test]
    fn removing_a_layer_moves_its_pixels_and_those_after_it() {
        let mut w = world();
        w.layers = (0..4).map(|k| crate::world::SurfaceLayer { name: format!("l{k}"), texture: String::new(), material: String::new(), color: [0; 3] }).collect();
        for (k, v) in w.mask.data.iter_mut().enumerate() {
            *v = (k % 4) as u8;
        }
        let before = w.mask.data.clone();
        assert!(!w.remove_surface_layer(1, 1));
        assert!(w.remove_surface_layer(1, 3));
        assert_eq!(w.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["l0", "l2", "l3"]);
        for (a, b) in before.iter().zip(&w.mask.data) {
            assert_eq!(*b, [0, 2, 1, 2][*a as usize]);
        }
    }

    #[test]
    fn a_stamp_sets_the_surface_and_its_removal_restores_the_mask() {
        let mut w = world();
        // The map is 256 m across, so a metre is a pixel; north is up.
        let tiles = stamp_tiles(&[Stamp { x: 130.0, z: 196.0, surface: 5, scale: 1.0, footprint: None, geometry: None, area: None }], &StampSettings { size_m: 6.0, shape: StampShape::Circle, randomize_size: 0.0, ..Default::default() }, 256, 256, 256.0);
        assert!(tiles.len() >= 2, "the patch spans two tiles");
        let id = w.mask_mods.add(MaskKind::UnderObjects, "m".into());
        let r = w.mask_replace_tiles(id, tiles).unwrap();
        assert!(r.x0 <= 130 && r.x1 >= 130);
        assert_eq!(at(&w, 130, 60), 5);
        assert_eq!(at(&w, 130, 70), 1);
        // The mask as painted, for an export without the modifiers.
        let painted = w.mask_original();
        assert_eq!(painted.data[60 * 256 + 130], 1);
        assert_eq!(painted.data.iter().filter(|v| **v != 1).count(), w.mask.data.iter().filter(|v| **v != 1 && **v != 5).count());
        w.mask_set_enabled(id, false);
        assert_eq!(at(&w, 130, 60), 1);
        w.mask_set_enabled(id, true);
        w.mask_remove(id);
        assert_eq!(at(&w, 130, 60), 1);
    }

    #[test]
    fn painting_beside_a_modifier_stays_and_the_modifier_keeps_its_place() {
        let mut w = world();
        let tiles = stamp_tiles(&[Stamp { x: 40.0, z: 216.0, surface: 5, scale: 1.0, footprint: None, geometry: None, area: None }], &StampSettings { size_m: 4.0, shape: StampShape::Square, randomize_size: 0.0, ..Default::default() }, 256, 256, 256.0);
        let id = w.mask_mods.add(MaskKind::UnderObjects, "m".into());
        w.mask_replace_tiles(id, tiles);
        // A stroke of the paint tool over the patch and beside it.
        for x in 36..60 {
            w.mask.data[40 * 256 + x] = 7;
        }
        w.mask_painted(Rect { x0: 36, y0: 40, x1: 59, y1: 40 });
        assert_eq!(at(&w, 40, 40), 5, "the modifier stays on top");
        assert_eq!(at(&w, 55, 40), 7);
        // Where the modifier lies, the mask under it stays as it was before the modifier.
        w.mask_remove(id);
        assert_eq!(at(&w, 40, 40), 1);
        assert_eq!(at(&w, 55, 40), 7, "what was painted beside it stays");
    }

    #[test]
    fn a_footprint_is_filled_and_layers_survive_saving() {
        let mut w = world();
        let tiles = stamp_tiles(&[Stamp { x: 100.0, z: 156.0, surface: 3, scale: 1.0, footprint: Some([10.0, 4.0, 0.0]), geometry: None, area: None }], &StampSettings { size_m: 1.0, ..Default::default() }, 256, 256, 256.0);
        let id = w.mask_mods.add(MaskKind::Forest, "f".into());
        w.mask_replace_tiles(id, tiles);
        assert_eq!(at(&w, 109, 100), 3);
        assert_eq!(at(&w, 100, 106), 1, "beyond the short side");
        let back = MaskLayers::from_bytes(&w.mask_mods.to_bytes()).unwrap();
        assert_eq!((back.modifiers[0].kind, back.modifiers[0].name.as_str(), back.modifiers[0].tiles.len()), (MaskKind::Forest, "f", w.mask_mods.modifiers[0].tiles.len()));
    }

    #[test]
    fn a_stamp_keeps_the_surfaces_a_texture_tile_may_hold() {
        let mut w = world();
        w.meta.max_tile_surfaces = 2;
        // One surface already lies on the whole mask; a second may come, a third may not.
        w.mask.data.iter_mut().for_each(|v| *v = 0);
        // A triangle of a road, grown by a metre.
        let area = Some([[100.0, 100.0], [110.0, 100.0], [100.0, 110.0]]);
        let one = StampSettings { size_m: 1.0, ..Default::default() };
        let tiles = stamp_tiles(&[Stamp { x: 100.0, z: 100.0, surface: 4, scale: 1.0, footprint: None, geometry: None, area }], &one, 256, 256, 256.0);
        let got = |x: usize, z: usize| tiles.get(&((x / TILE) as u16, ((255 - z) / TILE) as u16)).map_or(NONE, |t| t[((255 - z) % TILE) * TILE + x % TILE]);
        assert_eq!((got(102, 102), got(99, 103), got(97, 103), got(108, 108)), (4, 4, NONE, NONE));
        let stamp = |surface, x: f32| Stamp { x, z: 128.0, surface, scale: 1.0, footprint: None, geometry: None, area: None };
        let s = StampSettings { size_m: 3.0, shape: StampShape::Square, randomize_size: 0.0, ..Default::default() };
        let mut tiles = stamp_tiles(&[stamp(1, 40.0), stamp(2, 50.0)], &s, 256, 256, 256.0);
        let dropped = keep_tile_limit(&w, &mut tiles);
        assert!(dropped > 0);
        let id = w.mask_mods.add(MaskKind::UnderObjects, "m".into());
        w.mask_replace_tiles(id, tiles);
        assert_eq!(at(&w, 40, 128), 1, "the second surface is let in");
        assert_eq!(at(&w, 50, 128), 0, "the third keeps what was there");
        assert!(crate::mask_limit::scan(&w).is_empty());
    }

    #[test]
    fn a_surface_painted_over_completely_takes_no_place_on_its_tile() {
        let mut w = world();
        w.meta.max_tile_surfaces = 2;
        w.mask.data.iter_mut().for_each(|v| *v = 0);
        // The whole mask gets two other surfaces.
        let (mw, mh) = (w.mask.width, w.mask.height);
        let after: Vec<u8> = (0..mw * mh).map(|i| 1 + (i % mw % 2) as u8).collect();
        let mut tiles = diff_tiles(&w.mask.data, &after, mw, mh, |_, _| false);
        assert_eq!(keep_tile_limit(&w, &mut tiles), 0);
        let id = w.mask_mods.add(MaskKind::Paint, "m".into());
        w.mask_replace_tiles(id, tiles);
        assert!(w.mask.data == after);
        assert!(crate::mask_limit::scan(&w).is_empty());
    }

    #[test]
    fn a_generator_result_becomes_the_pixels_it_changed() {
        let before = vec![1u8; 256 * 256];
        let mut after = before.clone();
        after[10 * 256 + 10] = 4;
        let tiles = diff_tiles(&before, &after, 256, 256, |x, y| (x, y) == (200, 200));
        assert_eq!(tiles.len(), 2);
        assert_eq!(tiles[&(0, 0)][10 * TILE + 10], 4);
        assert_eq!(tiles[&(1, 1)][(200 % TILE) * TILE + 200 % TILE], 1);
        assert_eq!(tiles[&(0, 0)][0], NONE);
    }

    #[test]
    fn reordering_mask_modifiers_changes_stacking_and_converting_keeps_tiles() {
        let mut w = world();
        let a = w.mask_mods.add(MaskKind::UnderObjects, "a".into());
        let b = w.mask_mods.add(MaskKind::Forest, "b".into());
        let mut ta = vec![NONE; TILE * TILE];
        let mut tb = vec![NONE; TILE * TILE];
        ta[10 * TILE + 10] = 1;
        tb[10 * TILE + 10] = 2;
        w.mask_replace_tiles(a, HashMap::from([((0, 0), Arc::new(ta))]));
        w.mask_replace_tiles(b, HashMap::from([((0, 0), Arc::new(tb))]));
        // `b` is on top of `a`.
        assert_eq!(at(&w, 10, 10), 2);
        // Move `a` above `b`: now `a` wins.
        assert!(w.mask_move(a, 1).is_some());
        assert_eq!(at(&w, 10, 10), 1);
        // Convert `a` from UnderObjects to brush (Strokes) keeping its pixels.
        assert!(w.mask_convert_to_brush(a));
        assert_eq!(w.mask_mods.modifiers[1].kind, MaskKind::Strokes);
        assert_eq!(at(&w, 10, 10), 1);
        assert!(!w.mask_convert_to_brush(a));
    }
}
