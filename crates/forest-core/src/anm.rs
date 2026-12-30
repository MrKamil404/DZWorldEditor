//! Enfusion binary skeleton (`XOB6`, `.xob`) and animation (`ANIMSET6`, `.anm`) readers,
//! skeletal pose blending, and linear-blend CPU skinning for DayZ character P3D models.
//!
//! File format notes (verified against DayZ 1.26–1.30 `P:\DZ\characters\bodies\player_testing.xob`
//! and `P:\DZ\anims\anm\player\...`):
//! - `XOB6` is an IFF container (`FORM` + big-endian size + `XOB6`) with a `HEAD` chunk holding
//!   the null-terminated string table and 36-byte bone records `(name_idx, flags, pos[3], quat[4],
//!   next_sibling, first_child)` in local bind-pose coordinates.
//! - `ANIMSET6` is an IFF container (`FORM` + big-endian size + `ANIM` + `SET6`) containing:
//!   - `FPS ` (u32 LE, typically 30 or 60),
//!   - `HEAD` (one 34-byte + name record per animated bone with scalar min/range quantisation
//!     for position, quaternion rotation, and optional scale, plus key counts),
//!   - `DATA` (per bone: `pos_frames[u16]`, `pos_vals[[u16; 3]]`, optional `scale_frames[u16]`,
//!     `scale_vals[[u16; 3]]`, then `rot_frames[u16]`, `rot_vals[[u16; 4]]`),
//!   - optional `EVNT` chunk.

use anyhow::{Context, Result, ensure};
use std::collections::HashMap;

pub type Vec3 = [f32; 3];
/// Unit quaternion `[x, y, z, w]`.
pub type Quat = [f32; 4];

pub const QUAT_ID: Quat = [0.0, 0.0, 0.0, 1.0];

#[inline]
pub fn q_norm(q: Quat) -> Quat {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l < 1e-8 { QUAT_ID } else { [q[0] / l, q[1] / l, q[2] / l, q[3] / l] }
}

#[inline]
pub fn q_conj(q: Quat) -> Quat {
    [-q[0], -q[1], -q[2], q[3]]
}

#[inline]
pub fn q_mul(a: Quat, b: Quat) -> Quat {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

#[inline]
pub fn q_rot(q: Quat, v: Vec3) -> Vec3 {
    let tx = 2.0 * (q[1] * v[2] - q[2] * v[1]);
    let ty = 2.0 * (q[2] * v[0] - q[0] * v[2]);
    let tz = 2.0 * (q[0] * v[1] - q[1] * v[0]);
    [
        v[0] + q[3] * tx + (q[1] * tz - q[2] * ty),
        v[1] + q[3] * ty + (q[2] * tx - q[0] * tz),
        v[2] + q[3] * tz + (q[0] * ty - q[1] * tx),
    ]
}

#[inline]
pub fn q_from_axis_angle(axis: Vec3, angle: f32) -> Quat {
    let l = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    if l < 1e-8 {
        return QUAT_ID;
    }
    let (s, c) = (angle * 0.5).sin_cos();
    let k = s / l;
    [axis[0] * k, axis[1] * k, axis[2] * k, c]
}

#[inline]
pub fn q_nlerp(a: Quat, b: Quat, t: f32) -> Quat {
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let s = if dot < 0.0 { -1.0 } else { 1.0 };
    let u = 1.0 - t;
    q_norm([
        a[0] * u + b[0] * s * t,
        a[1] * u + b[1] * s * t,
        a[2] * u + b[2] * s * t,
        a[3] * u + b[3] * s * t,
    ])
}

/// Rigid bone transform (translation + unit quaternion).
#[derive(Clone, Copy, Debug)]
pub struct BoneXf {
    pub pos: Vec3,
    pub rot: Quat,
}

impl Default for BoneXf {
    fn default() -> Self {
        Self { pos: [0.0; 3], rot: QUAT_ID }
    }
}

impl BoneXf {
    #[inline]
    pub fn mul(self, child: Self) -> Self {
        let p = q_rot(self.rot, child.pos);
        Self {
            pos: [self.pos[0] + p[0], self.pos[1] + p[1], self.pos[2] + p[2]],
            rot: q_norm(q_mul(self.rot, child.rot)),
        }
    }

    #[inline]
    pub fn inverse(self) -> Self {
        let inv_r = q_conj(self.rot);
        let p = q_rot(inv_r, [-self.pos[0], -self.pos[1], -self.pos[2]]);
        Self { pos: p, rot: inv_r }
    }

    #[inline]
    pub fn transform_point(self, p: Vec3) -> Vec3 {
        let r = q_rot(self.rot, p);
        [r[0] + self.pos[0], r[1] + self.pos[1], r[2] + self.pos[2]]
    }

    #[inline]
    pub fn transform_normal(self, n: Vec3) -> Vec3 {
        q_rot(self.rot, n)
    }

    #[inline]
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let u = 1.0 - t;
        Self {
            pos: [
                self.pos[0] * u + other.pos[0] * t,
                self.pos[1] * u + other.pos[1] * t,
                self.pos[2] * u + other.pos[2] * t,
            ],
            rot: q_nlerp(self.rot, other.rot, t),
        }
    }
}

/// One bone in a parsed `XOB6` skeleton.
#[derive(Clone, Debug)]
pub struct SkeletonBone {
    pub name: String,
    pub parent: Option<usize>,
    pub local_bind: BoneXf,
    pub world_bind: BoneXf,
    pub inv_world_bind: BoneXf,
}

/// Character skeleton read from an Enfusion `.xob` (`XOB6`) file.
#[derive(Clone, Debug)]
pub struct Skeleton {
    pub bones: Vec<SkeletonBone>,
    /// Lowercase bone name -> index into `bones`.
    pub by_name: HashMap<String, usize>,
    /// Topological traversal order (parents always precede children).
    pub order: Vec<usize>,
}

impl Skeleton {
    /// Parses a binary `XOB6` file (e.g. `P:\DZ\characters\bodies\player_testing.xob`).
    pub fn from_xob(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() >= 20 && &bytes[0..4] == b"FORM" && &bytes[8..12] == b"XOB6", "Not an XOB6 file");
        let head = find_iff_chunk(&bytes[12..], b"HEAD").context("Missing HEAD chunk in XOB6")?;
        ensure!(head.len() >= 60, "Truncated XOB6 HEAD");
        let bone_count = le16(head, 46) as usize;
        let str_len = le32(head, 56) as usize;
        ensure!(bone_count > 0 && bone_count <= 4096, "Invalid XOB6 bone count {bone_count}");
        let str_end = 60usize.checked_add(str_len).context("XOB6 string table overflow")?;
        ensure!(str_end + 2 + bone_count * 36 <= head.len(), "Truncated XOB6 bone table");

        let names: Vec<String> = head[60..str_end]
            .split(|&c| c == 0)
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();

        let table = &head[str_end + 2..];
        let mut raw_names = Vec::with_capacity(bone_count);
        let mut locals = Vec::with_capacity(bone_count);
        let mut next_sib = Vec::with_capacity(bone_count);
        let mut first_child = Vec::with_capacity(bone_count);

        for i in 0..bone_count {
            let o = i * 36;
            let name_idx = le16(table, o) as usize;
            let pos = [f32_le(table, o + 4), f32_le(table, o + 8), f32_le(table, o + 12)];
            let rot = q_norm([f32_le(table, o + 16), f32_le(table, o + 20), f32_le(table, o + 24), f32_le(table, o + 28)]);
            let ns = i16::from_le_bytes([table[o + 32], table[o + 33]]);
            let fc = i16::from_le_bytes([table[o + 34], table[o + 35]]);
            raw_names.push(names.get(name_idx).cloned().unwrap_or_default());
            locals.push(BoneXf { pos, rot });
            next_sib.push(if ns >= 0 && (ns as usize) < bone_count { Some(ns as usize) } else { None });
            first_child.push(if fc >= 0 && (fc as usize) < bone_count { Some(fc as usize) } else { None });
        }

        // Reconstruct parent pointers from (first_child, next_sibling).
        let mut parent = vec![None; bone_count];
        for p in 0..bone_count {
            let mut c = first_child[p];
            let mut guard = 0;
            while let Some(ci) = c {
                if ci == p || guard > bone_count {
                    break;
                }
                parent[ci] = Some(p);
                c = next_sib[ci];
                guard += 1;
            }
        }

        // Compute topological order starting from roots.
        let mut order = Vec::with_capacity(bone_count);
        let mut visited = vec![false; bone_count];
        let mut stack = Vec::new();
        for i in 0..bone_count {
            if parent[i].is_none() {
                stack.push(i);
            }
        }
        while let Some(idx) = stack.pop() {
            if visited[idx] {
                continue;
            }
            visited[idx] = true;
            order.push(idx);
            // Push children in reverse sibling order so first_child is processed first.
            let mut kids = Vec::new();
            let mut c = first_child[idx];
            while let Some(ci) = c {
                if visited[ci] || kids.len() > bone_count {
                    break;
                }
                kids.push(ci);
                c = next_sib[ci];
            }
            for ci in kids.into_iter().rev() {
                stack.push(ci);
            }
        }
        for i in 0..bone_count {
            if !visited[i] {
                order.push(i);
            }
        }

        let mut world_bind = vec![BoneXf::default(); bone_count];
        for &i in &order {
            world_bind[i] = match parent[i] {
                Some(p) => world_bind[p].mul(locals[i]),
                None => locals[i],
            };
        }

        let mut by_name = HashMap::with_capacity(bone_count);
        let mut bones = Vec::with_capacity(bone_count);
        for i in 0..bone_count {
            by_name.insert(raw_names[i].to_ascii_lowercase(), i);
            bones.push(SkeletonBone {
                name: raw_names[i].clone(),
                parent: parent[i],
                local_bind: locals[i],
                world_bind: world_bind[i],
                inv_world_bind: world_bind[i].inverse(),
            });
        }
        Ok(Self { bones, by_name, order })
    }

    pub fn bone_index(&self, name: &str) -> Option<usize> {
        self.by_name.get(&name.to_ascii_lowercase()).copied()
    }

    /// Returns the bind-pose local transforms (one per bone).
    pub fn bind_pose(&self) -> Vec<BoneXf> {
        self.bones.iter().map(|b| b.local_bind).collect()
    }

    /// Evaluates skinning transforms `world_pose * inv_world_bind` for every bone,
    /// given local transforms for every bone.
    pub fn compute_skinning(&self, local_pose: &[BoneXf]) -> Vec<BoneXf> {
        let n = self.bones.len();
        let mut world = vec![BoneXf::default(); n];
        for &i in &self.order {
            let loc = local_pose.get(i).copied().unwrap_or(self.bones[i].local_bind);
            world[i] = match self.bones[i].parent {
                Some(p) => world[p].mul(loc),
                None => loc,
            };
        }
        let mut skin = vec![BoneXf::default(); n];
        for i in 0..n {
            skin[i] = world[i].mul(self.bones[i].inv_world_bind);
        }
        skin
    }

    /// Evaluates world-space transforms for every bone in `local_pose`.
    pub fn compute_world(&self, local_pose: &[BoneXf]) -> Vec<BoneXf> {
        let n = self.bones.len();
        let mut world = vec![BoneXf::default(); n];
        for &i in &self.order {
            let loc = local_pose.get(i).copied().unwrap_or(self.bones[i].local_bind);
            world[i] = match self.bones[i].parent {
                Some(p) => world[p].mul(loc),
                None => loc,
            };
        }
        world
    }
}

/// Decoded animation track for a single bone in an `ANIMSET6` clip.
#[derive(Clone, Debug)]
pub struct AnimTrack {
    pub bone_name: String,
    pub pos_frames: Vec<u16>,
    pub pos_values: Vec<Vec3>,
    pub rot_frames: Vec<u16>,
    pub rot_values: Vec<Quat>,
}

impl AnimTrack {
    pub fn sample_pos(&self, frame: f32) -> Vec3 {
        if self.pos_values.is_empty() {
            return [0.0; 3];
        }
        if self.pos_values.len() == 1 || frame <= self.pos_frames[0] as f32 {
            return self.pos_values[0];
        }
        let last = self.pos_frames.len() - 1;
        if frame >= self.pos_frames[last] as f32 {
            return self.pos_values[last];
        }
        let idx = self.pos_frames.partition_point(|&f| (f as f32) <= frame);
        let i1 = idx.min(last);
        let i0 = i1.saturating_sub(1);
        let f0 = self.pos_frames[i0] as f32;
        let f1 = self.pos_frames[i1] as f32;
        let t = if (f1 - f0).abs() < 1e-6 { 0.0 } else { ((frame - f0) / (f1 - f0)).clamp(0.0, 1.0) };
        let a = self.pos_values[i0];
        let b = self.pos_values[i1];
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
    }

    pub fn sample_rot(&self, frame: f32) -> Quat {
        if self.rot_values.is_empty() {
            return QUAT_ID;
        }
        if self.rot_values.len() == 1 || frame <= self.rot_frames[0] as f32 {
            return self.rot_values[0];
        }
        let last = self.rot_frames.len() - 1;
        if frame >= self.rot_frames[last] as f32 {
            return self.rot_values[last];
        }
        let idx = self.rot_frames.partition_point(|&f| (f as f32) <= frame);
        let i1 = idx.min(last);
        let i0 = i1.saturating_sub(1);
        let f0 = self.rot_frames[i0] as f32;
        let f1 = self.rot_frames[i1] as f32;
        let t = if (f1 - f0).abs() < 1e-6 { 0.0 } else { ((frame - f0) / (f1 - f0)).clamp(0.0, 1.0) };
        q_nlerp(self.rot_values[i0], self.rot_values[i1], t)
    }
}

/// Decoded DayZ Enfusion animation clip (`ANIMSET6`, `.anm`).
#[derive(Clone, Debug)]
pub struct AnimClip {
    pub fps: f32,
    pub num_frames: u16,
    pub tracks: Vec<AnimTrack>,
    /// Root motion displacement of `EntityPosition` from first frame to last frame (metres).
    pub root_delta: Vec3,
    /// Index of each track into a bound skeleton (filled by [`AnimClip::bind`]).
    bone_map: Vec<Option<usize>>,
}

impl AnimClip {
    /// Parses a binary `ANIMSET6` `.anm` file.
    pub fn from_anm(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() >= 20 && &bytes[0..4] == b"FORM" && &bytes[8..16] == b"ANIMSET6",
            "Not an ANIMSET6 .anm file"
        );
        let inner = &bytes[20..];
        let fps_chunk = find_iff_chunk(inner, b"FPS\0")
            .or_else(|| find_iff_chunk(inner, b"FPS "))
            .context("Missing FPS chunk in .anm")?;
        ensure!(fps_chunk.len() >= 4, "Truncated FPS chunk");
        let fps = le32(fps_chunk, 0).max(1) as f32;

        let head = find_iff_chunk(inner, b"HEAD").context("Missing HEAD chunk in .anm")?;
        let data = find_iff_chunk(inner, b"DATA").context("Missing DATA chunk in .anm")?;

        struct RawHeader {
            name: String,
            pos_min: f32,
            pos_range: f32,
            rot_min: f32,
            rot_range: f32,
            num_frames: u16,
            pos_keys: usize,
            rot_keys: usize,
            scale_keys: usize,
        }

        let mut headers = Vec::new();
        let mut p = 0usize;
        let mut max_frames = 1u16;
        while p + 34 <= head.len() {
            let pos_min = f32_le(head, p);
            let pos_range = f32_le(head, p + 4);
            let rot_min = f32_le(head, p + 8);
            let rot_range = f32_le(head, p + 12);
            // f4, f5 at p+16, p+20 are scale_min / scale_range
            let num_frames = le16(head, p + 24);
            let pos_keys = le16(head, p + 26) as usize;
            let rot_keys = le16(head, p + 28) as usize;
            let scale_keys = le16(head, p + 30) as usize;
            let name_len = head[p + 33] as usize;
            ensure!(p + 34 + name_len <= head.len(), "Truncated bone name in .anm HEAD");
            let name = String::from_utf8_lossy(&head[p + 34..p + 34 + name_len]).into_owned();
            max_frames = max_frames.max(num_frames);
            headers.push(RawHeader {
                name,
                pos_min,
                pos_range,
                rot_min,
                rot_range,
                num_frames,
                pos_keys,
                rot_keys,
                scale_keys,
            });
            p += 34 + name_len;
        }

        let mut dp = 0usize;
        let mut tracks = Vec::with_capacity(headers.len());
        let mut root_delta = [0.0f32; 3];

        for h in headers {
            let need = h.pos_keys * 8 + h.rot_keys * 10 + h.scale_keys * 8;
            ensure!(dp + need <= data.len(), "Truncated .anm DATA at bone {}", h.name);

            let mut pos_frames = Vec::with_capacity(h.pos_keys);
            for k in 0..h.pos_keys {
                pos_frames.push(le16(data, dp + k * 2));
            }
            dp += h.pos_keys * 2;

            let mut pos_values = Vec::with_capacity(h.pos_keys);
            for k in 0..h.pos_keys {
                let o = dp + k * 6;
                let deq = |v: u16| h.pos_min + (v as f32 / 65535.0) * h.pos_range;
                pos_values.push([deq(le16(data, o)), deq(le16(data, o + 2)), deq(le16(data, o + 4))]);
            }
            dp += h.pos_keys * 6;

            // Optional scale track (`scale_frames[u16]` + `scale_vals[[u16; 3]]`) sits between
            // position and rotation in `ANIMSET6` `DATA`.
            dp += h.scale_keys * 8;

            let mut rot_frames = Vec::with_capacity(h.rot_keys);
            for k in 0..h.rot_keys {
                rot_frames.push(le16(data, dp + k * 2));
            }
            dp += h.rot_keys * 2;

            let mut rot_values = Vec::with_capacity(h.rot_keys);
            for k in 0..h.rot_keys {
                let o = dp + k * 8;
                let deq = |v: u16| h.rot_min + (v as f32 / 65535.0) * h.rot_range;
                rot_values.push(q_norm([
                    deq(le16(data, o)),
                    deq(le16(data, o + 2)),
                    deq(le16(data, o + 4)),
                    deq(le16(data, o + 6)),
                ]));
            }
            dp += h.rot_keys * 8;

            if h.name.eq_ignore_ascii_case("EntityPosition") && pos_values.len() >= 2 {
                let first = pos_values[0];
                let last = *pos_values.last().unwrap();
                root_delta = [last[0] - first[0], last[1] - first[1], last[2] - first[2]];
            }

            let _ = h.num_frames;
            tracks.push(AnimTrack { bone_name: h.name, pos_frames, pos_values, rot_frames, rot_values });
        }

        let bone_map = vec![None; tracks.len()];
        Ok(Self { fps, num_frames: max_frames, tracks, root_delta, bone_map })
    }

    /// Pre-binds track bone names to indices in `skeleton`.
    pub fn bind(&mut self, skeleton: &Skeleton) {
        self.bone_map = self
            .tracks
            .iter()
            .map(|t| {
                // Skip root-motion / helper tracks so character position is driven by physics.
                if t.bone_name.eq_ignore_ascii_case("EntityPosition")
                    || t.bone_name.eq_ignore_ascii_case("Collision")
                    || t.bone_name.eq_ignore_ascii_case("Scene_Root")
                {
                    None
                } else {
                    skeleton.bone_index(&t.bone_name)
                }
            })
            .collect();
    }

    /// Clip duration in seconds.
    pub fn duration(&self) -> f32 {
        (self.num_frames.saturating_sub(1).max(1) as f32) / self.fps
    }

    /// Natural root-motion speed (metres/second) measured from `EntityPosition`.
    pub fn root_speed(&self) -> f32 {
        let d = self.root_delta;
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() / self.duration().max(1e-4)
    }

    /// Samples the `EntityPosition` root-motion track at `time_sec`, returning `[0, 0, 0]` if absent.
    pub fn sample_root_pos(&self, time_sec: f32) -> Vec3 {
        let Some(track) = self.tracks.iter().find(|t| t.bone_name.eq_ignore_ascii_case("EntityPosition")) else {
            return [0.0; 3];
        };
        let max_f = self.num_frames.saturating_sub(1) as f32;
        let frame = if max_f <= 0.0 { 0.0 } else { (time_sec * self.fps).clamp(0.0, max_f) };
        track.sample_pos(frame)
    }

    /// Returns the starting `EntityPosition` at frame 0 (`[0, 0, 0]` if absent).
    pub fn root_start(&self) -> Vec3 {
        self.tracks
            .iter()
            .find(|t| t.bone_name.eq_ignore_ascii_case("EntityPosition"))
            .and_then(|t| t.pos_values.first().copied())
            .unwrap_or([0.0; 3])
    }

    /// Samples this clip at `time_sec` (wrapping if `looping`, clamping otherwise) into `out_pose`
    /// (initialized to the skeleton's bind pose).
    pub fn sample_into(&self, skeleton: &Skeleton, time_sec: f32, looping: bool, out_pose: &mut [BoneXf]) {
        for (i, b) in skeleton.bones.iter().enumerate() {
            if let Some(slot) = out_pose.get_mut(i) {
                *slot = b.local_bind;
            }
        }
        let max_f = self.num_frames.saturating_sub(1) as f32;
        let frame = if max_f <= 0.0 {
            0.0
        } else if looping {
            (time_sec * self.fps).rem_euclid(max_f)
        } else {
            (time_sec * self.fps).clamp(0.0, max_f)
        };
        for (ti, track) in self.tracks.iter().enumerate() {
            let Some(bi) = self.bone_map.get(ti).copied().flatten() else { continue };
            if let Some(slot) = out_pose.get_mut(bi) {
                if !track.pos_values.is_empty() {
                    slot.pos = track.sample_pos(frame);
                }
                if !track.rot_values.is_empty() {
                    slot.rot = track.sample_rot(frame);
                }
            }
        }
    }
}

/// Blends `target` over `base` in-place with factor `weight` (`0.0..=1.0`).
pub fn blend_poses(base: &mut [BoneXf], target: &[BoneXf], weight: f32) {
    let w = weight.clamp(0.0, 1.0);
    if w <= 1e-4 {
        return;
    }
    if w >= 1.0 - 1e-4 {
        for (a, b) in base.iter_mut().zip(target) {
            *a = *b;
        }
        return;
    }
    for (a, b) in base.iter_mut().zip(target) {
        *a = a.lerp(*b, w);
    }
}

/// Up to 4 bone influences per vertex for linear-blend skinning.
#[derive(Clone, Copy, Debug)]
pub struct SkinWeights {
    pub bones: [u16; 4],
    pub weights: [f32; 4],
}

impl Default for SkinWeights {
    fn default() -> Self {
        Self { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0] }
    }
}

/// Builds per-vertex bone weights for an ODOL LOD by matching either its binarized
/// `VertexBoneRef` table (mapped through `model_bones`) or its named selections against `skeleton`.
pub fn build_lod_skin_weights(
    lod: &crate::odol::Lod,
    model_bones: &[(String, String)],
    skeleton: &Skeleton,
) -> Vec<SkinWeights> {
    let n = lod.vertices.len();
    let fallback_bone = skeleton.bone_index("Pelvis").unwrap_or(0) as u16;
    // Preferred path: exact binarized per-vertex skin weights from ODOL `VertexBoneRef`.
    if lod.vertex_bones.len() == n && !model_bones.is_empty() {
        let map: Vec<u16> = model_bones
            .iter()
            .map(|(name, _)| skeleton.bone_index(name).map(|i| i as u16).unwrap_or(fallback_bone))
            .collect();
        return lod
            .vertex_bones
            .iter()
            .map(|pairs| {
                let mut bones = [fallback_bone; 4];
                let mut weights = [0.0f32; 4];
                let mut sum = 0.0f32;
                let mut count = 0usize;
                for &(mb, w) in pairs {
                    if w == 0 {
                        continue;
                    }
                    let wf = w as f32 / 255.0;
                    bones[count] = map.get(mb as usize).copied().unwrap_or(fallback_bone);
                    weights[count] = wf;
                    sum += wf;
                    count += 1;
                }
                if count == 0 || sum <= 1e-6 {
                    SkinWeights { bones: [fallback_bone, 0, 0, 0], weights: [1.0, 0.0, 0.0, 0.0] }
                } else {
                    let inv = 1.0 / sum;
                    for w in weights.iter_mut().take(count) {
                        *w *= inv;
                    }
                    SkinWeights { bones, weights }
                }
            })
            .collect();
    }
    // Fallback path: named selections (vertices or faces).
    let mut acc: Vec<Vec<(u16, f32)>> = vec![Vec::new(); n];
    for (si, (name, indices)) in lod.selections.iter().enumerate() {
        let Some(bone_idx) = skeleton.bone_index(name) else { continue };
        let w_arr = lod.selection_weights.get(si).map(|v| v.as_slice()).unwrap_or(&[]);
        for (k, &vi) in indices.iter().enumerate() {
            let vi = vi as usize;
            if vi >= n {
                continue;
            }
            let w = if w_arr.is_empty() {
                1.0
            } else {
                w_arr.get(k).copied().unwrap_or(255) as f32 / 255.0
            };
            if w > 1e-4 {
                acc[vi].push((bone_idx as u16, w));
            }
        }
    }
    acc.into_iter()
        .map(|mut list| {
            if list.is_empty() {
                return SkinWeights { bones: [fallback_bone, 0, 0, 0], weights: [1.0, 0.0, 0.0, 0.0] };
            }
            list.sort_by(|a, b| b.1.total_cmp(&a.1));
            list.truncate(4);
            let sum: f32 = list.iter().map(|e| e.1).sum();
            let inv = if sum > 1e-6 { 1.0 / sum } else { 1.0 };
            let mut bones = [fallback_bone; 4];
            let mut weights = [0.0f32; 4];
            for (k, (bi, w)) in list.into_iter().enumerate() {
                bones[k] = bi;
                weights[k] = w * inv;
            }
            SkinWeights { bones, weights }
        })
        .collect()
}

/// Applies linear-blend skinning to a vertex position and normal.
#[inline]
pub fn skin_vertex(pos: Vec3, normal: Vec3, sw: SkinWeights, skin_mats: &[BoneXf]) -> (Vec3, Vec3) {
    let mut op = [0.0f32; 3];
    let mut on = [0.0f32; 3];
    for k in 0..4 {
        let w = sw.weights[k];
        if w <= 0.0 {
            continue;
        }
        let xf = skin_mats.get(sw.bones[k] as usize).copied().unwrap_or_default();
        let tp = xf.transform_point(pos);
        let tn = xf.transform_normal(normal);
        op[0] += tp[0] * w;
        op[1] += tp[1] * w;
        op[2] += tp[2] * w;
        on[0] += tn[0] * w;
        on[1] += tn[1] * w;
        on[2] += tn[2] * w;
    }
    let nl = (on[0] * on[0] + on[1] * on[1] + on[2] * on[2]).sqrt();
    if nl > 1e-6 {
        on = [on[0] / nl, on[1] / nl, on[2] / nl];
    }
    (op, on)
}

fn find_iff_chunk<'a>(mut buf: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    while buf.len() >= 8 {
        let cur = &buf[0..4];
        let size = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
        let payload = buf.get(8..8 + size)?;
        if cur == tag {
            return Some(payload);
        }
        buf = buf.get(8 + size..)?;
    }
    None
}

#[inline]
fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
#[inline]
fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
#[inline]
fn f32_le(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `XOB6` skeleton hierarchy, bind-pose heights, `ANIMSET6` decoding, and
    /// character P3D skin weights against real DayZ files when `P:\` is mounted.
    #[test]
    fn parses_real_dayz_skeleton_and_animations() {
        let Ok(xob_bytes) = std::fs::read("P:/DZ/characters/bodies/player_testing.xob") else { return };
        let skel = Skeleton::from_xob(&xob_bytes).unwrap();
        assert_eq!(skel.bones.len(), 148);
        let pelvis = skel.bone_index("Pelvis").unwrap();
        let head = skel.bone_index("Head").unwrap();
        let lfoot = skel.bone_index("LeftFoot").unwrap();
        let rfoot = skel.bone_index("RightFoot").unwrap();
        // Verify human proportions in world bind pose: pelvis ~1.0m, head ~1.5-1.75m, feet near ground ~0.05-0.15m.
        let py = skel.bones[pelvis].world_bind.pos[1];
        let hy = skel.bones[head].world_bind.pos[1];
        let lfy = skel.bones[lfoot].world_bind.pos[1];
        let rfy = skel.bones[rfoot].world_bind.pos[1];
        assert!((py - 1.0).abs() < 0.05, "pelvis y={py}");
        assert!((1.45..=1.80).contains(&hy), "head y={hy}");
        assert!((0.02..=0.20).contains(&lfy), "lfoot y={lfy}");
        assert!((0.02..=0.20).contains(&rfy), "rfoot y={rfy}");

        let Ok(walk_bytes) = std::fs::read("P:/DZ/anims/anm/player/moves/unarmed/p_erc_walkF.anm") else { return };
        let mut walk = AnimClip::from_anm(&walk_bytes).unwrap();
        walk.bind(&skel);
        assert_eq!(walk.fps as u32, 30);
        let speed = walk.root_speed();
        assert!((1.1..=2.0).contains(&speed), "walk speed={speed}");

        let mut pose = skel.bind_pose();
        walk.sample_into(&skel, 0.5, true, &mut pose);
        let world = skel.compute_world(&pose);
        let hy_anim = world[head].pos[1];
        let lfy_anim = world[lfoot].pos[1];
        assert!((1.35..=1.85).contains(&hy_anim), "animated head y={hy_anim}");
        assert!((-0.05..=0.45).contains(&lfy_anim), "animated lfoot y={lfy_anim}");

        // Also test an idle clip with scale keys (u0 = 1)
        if let Ok(idle_bytes) = std::fs::read("P:/DZ/anims/anm/player/moves/unarmed/p_erc_idle.anm") {
            let mut idle = AnimClip::from_anm(&idle_bytes).unwrap();
            idle.bind(&skel);
            idle.sample_into(&skel, 0.25, true, &mut pose);
            let w_idle = skel.compute_world(&pose);
            assert!((1.35..=1.85).contains(&w_idle[head].pos[1]), "idle head y={}", w_idle[head].pos[1]);
        }

        // Verify clothing weights bind cleanly to skeleton via ODOL VertexBoneRef
        if let Ok(jacket_bytes) = std::fs::read("P:/DZ/characters/tops/BDU_Jacket_m.p3d") {
            let anims = crate::odol::read_animations(&jacket_bytes).unwrap();
            let lods = crate::odol::read(&jacket_bytes, |i, _| i == 0).unwrap();
            let sw = build_lod_skin_weights(&lods[0], &anims.bones, &skel);
            assert_eq!(sw.len(), lods[0].vertices.len());
            let weighted = sw.iter().filter(|w| w.weights[0] > 0.0).count();
            assert_eq!(weighted, sw.len());
            // Verify different vertices bind to distinct bones (not all fallback Pelvis)
            let distinct: std::collections::HashSet<u16> = sw.iter().map(|w| w.bones[0]).collect();
            assert!(distinct.len() >= 10, "expected >=10 distinct bones on jacket, got {}", distinct.len());
        }
    }

    #[test]
    fn verify_jump_fall_land_climb_leg_bone_lengths() {
        let Ok(xob_bytes) = std::fs::read("P:/DZ/characters/bodies/player_testing.xob") else { return };
        let skel = Skeleton::from_xob(&xob_bytes).unwrap();
        let leg_pairs = [
            ("Pelvis", "LeftUpLeg"),
            ("LeftUpLeg", "LeftLeg"),
            ("LeftLeg", "LeftFoot"),
            ("Pelvis", "RightUpLeg"),
            ("RightUpLeg", "RightLeg"),
            ("RightLeg", "RightFoot"),
        ];
        let bind_dists: Vec<f32> = leg_pairs
            .iter()
            .map(|(a, b)| {
                let pa = skel.bones[skel.bone_index(a).unwrap()].world_bind.pos;
                let pb = skel.bones[skel.bone_index(b).unwrap()].world_bind.pos;
                ((pa[0] - pb[0]).powi(2) + (pa[1] - pb[1]).powi(2) + (pa[2] - pb[2]).powi(2)).sqrt()
            })
            .collect();

        let files = [
            "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_jumpF_R_50_in.anm",
            "DZ/anims/anm/player/moves/unarmed/falling/p_fall.anm",
            "DZ/anims/anm/player/moves/unarmed/falling/p_land_light.anm",
            "DZ/anims/anm/player/moves/unarmed/falling/p_land_heavy.anm",
            "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_110.anm",
            "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_150.anm",
            "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_190.anm",
            "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_jump_110_over_in.anm",
            "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_jump_110_over_out.anm",
            "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_150_over_in.anm",
            "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_150_over_out.anm",
            "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_190_over_in.anm",
            "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_190_over_out.anm",
        ];
        for rel in files {
            let p = format!("P:/{rel}");
            let Ok(bytes) = std::fs::read(&p) else { continue };
            let mut clip = AnimClip::from_anm(&bytes).unwrap();
            clip.bind(&skel);
            let mut pose = skel.bind_pose();
            let dur = clip.duration();
            let mut max_err = 0.0f32;
            let mut worst = String::new();
            for step in 0..=8 {
                let t = dur * (step as f32 / 8.0);
                clip.sample_into(&skel, t, false, &mut pose);
                let w = skel.compute_world(&pose);
                for (idx, &(a, b)) in leg_pairs.iter().enumerate() {
                    let pa = w[skel.bone_index(a).unwrap()].pos;
                    let pb = w[skel.bone_index(b).unwrap()].pos;
                    let d = ((pa[0] - pb[0]).powi(2) + (pa[1] - pb[1]).powi(2) + (pa[2] - pb[2]).powi(2)).sqrt();
                    let err = (d - bind_dists[idx]).abs();
                    if err > max_err {
                        max_err = err;
                        worst = format!("{a}->{b} d={d:.3} (bind {:.3})", bind_dists[idx]);
                    }
                }
            }
            assert!(max_err < 0.02, "{rel} distorted leg bone lengths: {worst}");
        }
    }
}
