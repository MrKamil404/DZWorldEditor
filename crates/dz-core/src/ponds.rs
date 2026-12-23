//! Custom P3D geometry for ponds and lakes.
//!
//! What the game expects from a pond model (verified against vanilla `DZ\water\Ponds\pond_50x50.p3d`,
//! `DZ\water_bliss\ponds\enoch_50x50.p3d`, `DZ\water_sakhal\Ice_Lake\sakhal_50x50_Ice_Lake.p3d` and
//! `DZ\water_sakhal\Volcanic\sakhal_50x50_Water_Volcanic.p3d`):
//! * Visual LOD (`1.0`) with a vanilla `CalmWater` `.rvmat` (the engine automatically loads the
//!   matching `.emat` beside it from the game's PBOs) and `lodnoshadow = 1`.
//! * Roadway LOD (`LOD_ROADWAY`) with the matching surface texture (`water_ext.paa`,
//!   `hot_water_ext.paa`, or `sakhal_ice_lake_ca.paa`) so footsteps, splashes and drinking work.
//! * Geometry LOD (`LOD_GEOMETRY`) with `class = pond` and `autocenter = 0`. Liquid ponds keep an
//!   empty Geometry LOD (just `#Mass#`) so players can wade and swim; frozen Sakhal ice lakes get
//!   convex prism components with `ice.rvmat` so players can walk and drive across the ice.
//!
//! Generated models live in `P:\<map id>\generated_ponds\` with their own `config.cpp` and are
//! packed into `generated_ponds.pbo` by Build, just like `generated_snow` and
//! `generated_underground`.

use crate::objects::{Obj, FLAG_ABSOLUTE};
use crate::shapes::MapShape;
use crate::world::World;
use anyhow::Result;
use forest_core::mlod::{Lod, Model, LOD_GEOMETRY, LOD_ROADWAY};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Subfolder under `P:\<map id>\` where generated pond models and their `config.cpp` are written.
pub const FOLDER: &str = "generated_ponds";

/// UV repeat size in metres, matching vanilla `50x50` pond tiles.
const UV_TILE_M: f32 = 50.0;

/// Maximum triangle edge length in metres after subdivision.
const MAX_EDGE_M: f32 = 16.0;

/// Grid size in metres when splitting large water bodies into tiles so neither the game nor the
/// editor hides a lake or reservoir when its centre leaves the view. Two UV repeats wide.
pub const TILE_M: f32 = 100.0;

/// Water bodies wider than this in either direction are split into [`TILE_M`] tiles.
const TILE_THRESHOLD_M: f32 = 150.0;

/// Safety cap on triangle count for a single pond mesh.
const MAX_TRIANGLES: usize = 16_000;

/// Visual appearance of a pond or water surface in the editor viewport, matching the game's
/// `.emat` / `.rvmat` materials (and optional surface texture such as ice or moss).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterLook {
    /// Water body tint (RGB, 0..1) used by the water shader.
    pub body: [f32; 3],
    /// Clarity / extinction in metres (lower = murkier, higher = clearer).
    pub clear: f32,
    /// Wave / ripple strength (`0.0` for frozen ice).
    pub wave: f32,
    /// Blend strength of `overlay_texture` over the water shader (`0.0`..`1.0`).
    pub tex_blend: f32,
    /// Optional relative path on `P:\` to a vanilla `_ca.paa` overlay texture (ice or moss).
    pub overlay_texture: Option<&'static str>,
}

impl Default for WaterLook {
    fn default() -> Self {
        Self {
            body: [0.0392, 0.0549, 0.0667],
            clear: 3.0,
            wave: 0.18,
            tex_blend: 0.0,
            overlay_texture: None,
        }
    }
}

/// A pond or lake a generator made, kept with the generator so that [`sync_folder`] can make its
/// model file again when it is missing (the file is named after its outline and style).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct KeptPond {
    pub points: Vec<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Vec<[f32; 2]>>,
    #[serde(default)]
    pub style: PondStyle,
}

/// Water appearance chosen from the vanilla DayZ maps.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum PondStyle {
    #[default]
    ChernarusLake,
    ChernarusPond,
    LivoniaPond,
    LivoniaClear,
    SakhalIce,
    SakhalVolcanic,
    Takistan,
}

impl PondStyle {
    /// The colour of its water on a satellite image painted in the style `sat`.
    pub fn satellite_colour(self, sat: crate::satgen::SatGenStyle) -> [f32; 3] {
        match self {
            Self::SakhalIce => [176.0, 186.0, 190.0],
            Self::SakhalVolcanic => [52.0, 66.0, 64.0],
            Self::LivoniaClear | Self::ChernarusLake => [34.0, 46.0, 44.0],
            _ => sat.water_colour().map_or([40.0, 50.0, 38.0], |c| c.map(f32::from)),
        }
    }

    pub const ALL: [PondStyle; 7] = [
        Self::ChernarusLake,
        Self::ChernarusPond,
        Self::LivoniaPond,
        Self::LivoniaClear,
        Self::SakhalIce,
        Self::SakhalVolcanic,
        Self::Takistan,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::ChernarusLake => "Chernarus (lake)",
            Self::ChernarusPond => "Chernarus (mossy pond)",
            Self::LivoniaPond => "Livonia (pond)",
            Self::LivoniaClear => "Livonia (clear)",
            Self::SakhalIce => "Sakhal (ice lake)",
            Self::SakhalVolcanic => "Sakhal (volcanic)",
            Self::Takistan => "Takistan (muddy)",
        }
    }

    pub fn material(self) -> &'static str {
        match self {
            Self::ChernarusLake => r"dz\water\ponds\data\water_lake.rvmat",
            Self::ChernarusPond => r"dz\water\ponds\data\pond_moss_1.rvmat",
            Self::LivoniaPond => r"dz\water_bliss\ponds\data\enoch_pond.rvmat",
            Self::LivoniaClear => r"dz\water_bliss\ponds\data\enoch_50x50_clear.rvmat",
            Self::SakhalIce => r"dz\water_sakhal\ice_lake\data\sakhal_50x50_ice_lake.rvmat",
            Self::SakhalVolcanic => r"dz\water_sakhal\volcanic\data\sakhal_50x50_volcanic.rvmat",
            Self::Takistan => r"dz\structures_takistan\industrial\irrigation\proxies\data\irrigationtunnel_water_stream.rvmat",
        }
    }

    pub fn texture(self) -> &'static str {
        match self {
            Self::ChernarusLake | Self::ChernarusPond => r"dz\data\data\normalmap1_dxt5.paa",
            Self::LivoniaPond | Self::LivoniaClear | Self::SakhalIce | Self::SakhalVolcanic | Self::Takistan => "",
        }
    }

    pub fn roadway(self) -> &'static str {
        match self {
            Self::SakhalIce => r"dz\surfaces_sakhal\data\terrain\sakhal_ice_lake_ca.paa",
            Self::SakhalVolcanic => r"dz\surfaces_sakhal\data\objects\hot_water_ext.paa",
            Self::ChernarusLake
            | Self::ChernarusPond
            | Self::LivoniaPond
            | Self::LivoniaClear
            | Self::Takistan => r"dz\surfaces\data\roadway\water_ext.paa",
        }
    }

    pub fn is_ice(self) -> bool {
        matches!(self, Self::SakhalIce)
    }

    /// Approximate viewport appearance matching this style's vanilla `.emat` and textures.
    pub fn look(self) -> WaterLook {
        match self {
            Self::ChernarusLake => WaterLook {
                body: [0.025, 0.065, 0.11],
                clear: 4.0,
                wave: 0.18,
                tex_blend: 0.0,
                overlay_texture: None,
            },
            Self::ChernarusPond => WaterLook {
                body: [0.04, 0.095, 0.03],
                clear: 1.8,
                wave: 0.13,
                tex_blend: 0.65,
                overlay_texture: Some(r"dz\water\ponds\data\pond_moss_ca.paa"),
            },
            Self::LivoniaPond => WaterLook {
                body: [0.039, 0.062, 0.052],
                clear: 2.8,
                wave: 0.22,
                tex_blend: 0.0,
                overlay_texture: None,
            },
            Self::LivoniaClear => WaterLook {
                body: [0.0, 0.095, 0.19],
                clear: 5.5,
                wave: 0.12,
                tex_blend: 0.0,
                overlay_texture: None,
            },
            Self::SakhalIce => WaterLook {
                body: [0.36, 0.42, 0.48],
                clear: 0.35,
                wave: 0.0,
                tex_blend: 0.85,
                overlay_texture: Some(r"dz\water_sakhal\ice_lake\data\sakhal_ice_lake_ca.paa"),
            },
            Self::SakhalVolcanic => WaterLook {
                body: [0.24, 0.28, 0.25],
                clear: 1.5,
                wave: 0.20,
                tex_blend: 0.0,
                overlay_texture: None,
            },
            Self::Takistan => WaterLook {
                body: [0.32, 0.22, 0.12],
                clear: 0.85,
                wave: 0.15,
                tex_blend: 0.0,
                overlay_texture: None,
            },
        }
    }

    pub fn required_addon(self) -> &'static str {
        match self {
            Self::ChernarusLake | Self::ChernarusPond => "DZ_Water",
            Self::LivoniaPond | Self::LivoniaClear => "DZ_Water_Bliss",
            Self::SakhalIce | Self::SakhalVolcanic => "DZ_Water_Sakhal",
            Self::Takistan => "DZ_Structures_Nasdara_Industrial",
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::ChernarusLake => "chernarus_lake",
            Self::ChernarusPond => "chernarus_pond",
            Self::LivoniaPond => "livonia_pond",
            Self::LivoniaClear => "livonia_clear",
            Self::SakhalIce => "sakhal_ice",
            Self::SakhalVolcanic => "sakhal_volcanic",
            Self::Takistan => "takistan",
        }
    }
}

/// Whether a model path points into a map's `generated_ponds` folder.
pub fn is_generated_pond(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.contains(&format!("\\{FOLDER}\\")) || p.contains(&format!("/{FOLDER}/"))
}

/// Resolves a viewport [`WaterLook`] from a material (`.rvmat`) or model path name.
pub fn water_look_for_name(name: &str) -> Option<WaterLook> {
    let s = name.to_ascii_lowercase();
    if s.contains("ice_lake") {
        Some(PondStyle::SakhalIce.look())
    } else if s.contains("volcanic") {
        Some(PondStyle::SakhalVolcanic.look())
    } else if s.contains("irrigationtunnel_water") || s.contains("takistan") {
        Some(PondStyle::Takistan.look())
    } else if s.contains("enoch_50x50_clear") || s.contains("enoch_clear") {
        Some(PondStyle::LivoniaClear.look())
    } else if s.contains("pond_moss") || s.contains("_moss") {
        Some(PondStyle::ChernarusPond.look())
    } else if s.contains("enoch_pond") || s.contains("enoch_50x50") {
        Some(PondStyle::LivoniaPond.look())
    } else if s.contains("water_lake") || s.contains("lake_50x50") {
        Some(PondStyle::ChernarusLake.look())
    } else {
        None
    }
}

/// Resolves the viewport [`WaterLook`] for a water `.p3d` on disk (checking its MLOD visual
/// material first, then falling back to the model path).
pub fn water_look_for_model(file: &Path, model_path: &str) -> WaterLook {
    if let Ok(bytes) = std::fs::read(file) {
        if Model::is_mlod(&bytes) {
            if let Ok(model) = Model::read(&bytes) {
                if let Some(mat) = model
                    .lods
                    .iter()
                    .find(|l| l.is_visual())
                    .and_then(|l| l.faces.first())
                    .map(|f| f.material.as_str())
                {
                    if let Some(look) = water_look_for_name(mat) {
                        return look;
                    }
                }
            }
        }
    }
    water_look_for_name(model_path).unwrap_or_default()
}

/// Signed area of a 2D polygon ring (positive for counter-clockwise in x-east, z-north).
fn signed_area(pts: &[[f32; 2]]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        sum += a[0] as f64 * b[1] as f64 - b[0] as f64 * a[1] as f64;
    }
    sum * 0.5
}

fn cross2(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f64 {
    (b[0] - a[0]) as f64 * (c[1] - a[1]) as f64 - (b[1] - a[1]) as f64 * (c[0] - a[0]) as f64
}

/// Removes near-duplicate and collinear vertices and ensures counter-clockwise winding.
fn clean_ring(raw: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut pts: Vec<[f32; 2]> = Vec::with_capacity(raw.len());
    for &p in raw {
        if pts.last().is_none_or(|q| (p[0] - q[0]).hypot(p[1] - q[1]) > 0.05) {
            pts.push(p);
        }
    }
    while pts.len() >= 2 && (pts[0][0] - pts[pts.len() - 1][0]).hypot(pts[0][1] - pts[pts.len() - 1][1]) <= 0.05 {
        pts.pop();
    }
    if pts.len() < 3 {
        return Vec::new();
    }
    if signed_area(&pts) < 0.0 {
        pts.reverse();
    }
    // Strip collinear vertices so ear-clipping never stalls on zero-area ears.
    let mut out = Vec::with_capacity(pts.len());
    let n = pts.len();
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let cur = pts[i];
        let next = pts[(i + 1) % n];
        let len = (cur[0] - prev[0]).hypot(cur[1] - prev[1]).max(1e-4)
            * (next[0] - cur[0]).hypot(next[1] - cur[1]).max(1e-4);
        if cross2(prev, cur, next).abs() > 1e-4 * len as f64 {
            out.push(cur);
        }
    }
    if out.len() >= 3 && signed_area(&out) > 1e-3 { out } else { pts }
}

/// Removes near-duplicate and collinear vertices and ensures clockwise winding for holes.
fn clean_hole_ring(raw: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut pts = clean_ring(raw);
    if pts.len() < 3 {
        return Vec::new();
    }
    pts.reverse();
    pts
}

fn same_pt(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5
}

/// Bridges CW `holes` into a CCW `outer` ring (Eberly's algorithm) so the result can be passed
/// straight to [`triangulate`].
fn bridge_holes(outer: &[[f32; 2]], holes: &[Vec<[f32; 2]>]) -> Vec<[f32; 2]> {
    let mut merged = outer.to_vec();
    let mut sorted: Vec<(f32, usize)> = holes
        .iter()
        .enumerate()
        .filter(|(_, h)| h.len() >= 3)
        .map(|(idx, h)| (h.iter().map(|p| p[0]).fold(f32::MIN, f32::max), idx))
        .collect();
    sorted.sort_by(|a, b| b.0.total_cmp(&a.0));

    for (_, hi) in sorted {
        let hole = &holes[hi];
        let Some((m_idx, &m)) = hole.iter().enumerate().max_by(|a, b| a.1[0].total_cmp(&b.1[0])) else {
            continue;
        };
        // Cast a +X ray from M to find the closest edge crossing on `merged`.
        let mut best_x = f32::MAX;
        let mut best_edge = None;
        let mut best_hit = [0.0f32; 2];
        let n = merged.len();
        for i in 0..n {
            let a = merged[i];
            let b = merged[(i + 1) % n];
            if a[0] < m[0] - 1e-5 && b[0] < m[0] - 1e-5 {
                continue;
            }
            let (lo_z, hi_z) = (a[1].min(b[1]), a[1].max(b[1]));
            if m[1] < lo_z - 1e-6 || m[1] > hi_z + 1e-6 {
                continue;
            }
            let dz = b[1] - a[1];
            if dz.abs() < 1e-7 {
                // Horizontal edge at the same Z: pick whichever endpoint is closest to the right.
                for (ei, p) in [(i, a), ((i + 1) % n, b)] {
                    if p[0] >= m[0] - 1e-5 && p[0] < best_x {
                        best_x = p[0];
                        best_edge = Some((ei, ei));
                        best_hit = p;
                    }
                }
                continue;
            }
            let t = ((m[1] - a[1]) / dz).clamp(0.0, 1.0);
            let ix = a[0] + (b[0] - a[0]) * t;
            if ix >= m[0] - 1e-5 && ix < best_x {
                best_x = ix;
                best_hit = [ix, m[1]];
                let right = if a[0] >= b[0] { i } else { (i + 1) % n };
                best_edge = Some((right, right));
            }
        }
        let Some((mut bridge, _)) = best_edge else { continue };
        let p = merged[bridge];
        // Any reflex vertex strictly inside triangle (M, I, P) blocks the bridge: pick the one
        // with the smallest angle to the +X axis.
        if !same_pt(best_hit, p) {
            let mut best_ang = f32::MAX;
            let mut best_dist = f32::MAX;
            for i in 0..n {
                let v = merged[i];
                if same_pt(v, m) || same_pt(v, p) {
                    continue;
                }
                let prev = merged[(i + n - 1) % n];
                let next = merged[(i + 1) % n];
                // Strictly reflex or collinear corner on the outer ring.
                if cross2(prev, v, next) > 1e-6 {
                    continue;
                }
                let in_tri = if p[1] >= m[1] {
                    point_in_tri(v, m, best_hit, p)
                } else {
                    point_in_tri(v, m, p, best_hit)
                };
                if in_tri {
                    let dx = (v[0] - m[0]).max(0.0);
                    let dy = (v[1] - m[1]).abs();
                    let ang = dy.atan2(dx.max(1e-6));
                    let d2 = dx * dx + dy * dy;
                    if ang < best_ang - 1e-6 || ((ang - best_ang).abs() <= 1e-6 && d2 < best_dist) {
                        best_ang = ang;
                        best_dist = d2;
                        bridge = i;
                    }
                }
            }
        }
        let mut next_ring = Vec::with_capacity(n + hole.len() + 2);
        next_ring.extend_from_slice(&merged[..=bridge]);
        for k in 0..=hole.len() {
            next_ring.push(hole[(m_idx + k) % hole.len()]);
        }
        next_ring.push(merged[bridge]);
        next_ring.extend_from_slice(&merged[bridge + 1..]);
        merged = next_ring;
    }
    merged
}

fn segs_intersect(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> bool {
    let o1 = cross2(a, b, c);
    let o2 = cross2(a, b, d);
    let o3 = cross2(c, d, a);
    let o4 = cross2(c, d, b);
    (o1 * o2 < 0.0) && (o3 * o4 < 0.0)
}

fn is_self_intersecting(ring: &[[f32; 2]]) -> bool {
    let n = ring.len();
    if n < 4 {
        return false;
    }
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        for j in (i + 2)..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if segs_intersect(a, b, ring[j], ring[(j + 1) % n]) {
                return true;
            }
        }
    }
    false
}

/// Expands a CCW ring outward by `margin` metres so the water sheet tucks cleanly into the shore.
/// Falls back to the original ring if expanding would self-intersect.
fn offset_ring(ring: &[[f32; 2]], margin: f32) -> Vec<[f32; 2]> {
    let n = ring.len();
    if n < 3 || margin <= 0.0 {
        return ring.to_vec();
    }
    for factor in [1.0f32, 0.5, 0.25] {
        let m = margin * factor;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let prev = ring[(i + n - 1) % n];
            let cur = ring[i];
            let next = ring[(i + 1) % n];
            let e1 = [cur[0] - prev[0], cur[1] - prev[1]];
            let e2 = [next[0] - cur[0], next[1] - cur[1]];
            let l1 = e1[0].hypot(e1[1]).max(1e-5);
            let l2 = e2[0].hypot(e2[1]).max(1e-5);
            // Outward right-hand normal for a CCW polygon.
            let n1 = [e1[1] / l1, -e1[0] / l1];
            let n2 = [e2[1] / l2, -e2[0] / l2];
            let bx = n1[0] + n2[0];
            let bz = n1[1] + n2[1];
            let bl = bx.hypot(bz);
            let shift = if bl > 1e-4 {
                let dir = [bx / bl, bz / bl];
                let dot = (dir[0] * n1[0] + dir[1] * n1[1]).max(0.5);
                let scale = (m / dot).min(m * 2.0);
                [dir[0] * scale, dir[1] * scale]
            } else {
                [n1[0] * m, n1[1] * m]
            };
            out.push([cur[0] + shift[0], cur[1] + shift[1]]);
        }
        if signed_area(&out).abs() > signed_area(ring).abs() * 0.5 && signed_area(&out) * signed_area(ring) > 0.0 && !is_self_intersecting(&out) {
            return out;
        }
    }
    ring.to_vec()
}

fn point_in_tri(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let c1 = cross2(a, b, p);
    let c2 = cross2(b, c, p);
    let c3 = cross2(c, a, p);
    c1 >= -1e-7 && c2 >= -1e-7 && c3 >= -1e-7
}

/// Ear-clipping triangulation of a simple CCW polygon. Returns CCW triangle indices into `ring`.
pub fn triangulate(ring: &[[f32; 2]]) -> Vec<[u32; 3]> {
    let n = ring.len();
    if n < 3 {
        return Vec::new();
    }
    let mut idx: Vec<u32> = (0..n as u32).collect();
    let mut tris = Vec::with_capacity(n.saturating_sub(2));
    let mut guard = n * n + 16;
    while idx.len() > 3 && guard > 0 {
        guard -= 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let a = idx[(i + m - 1) % m];
            let b = idx[i];
            let c = idx[(i + 1) % m];
            let (pa, pb, pc) = (ring[a as usize], ring[b as usize], ring[c as usize]);
            if cross2(pa, pb, pc) <= 1e-7 {
                continue;
            }
            let any_inside = idx.iter().any(|&k| {
                let pk = ring[k as usize];
                k != a && k != b && k != c
                    && !same_pt(pk, pa) && !same_pt(pk, pb) && !same_pt(pk, pc)
                    && point_in_tri(pk, pa, pb, pc)
            });
            if !any_inside {
                tris.push([a, b, c]);
                idx.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            // Degenerate or slightly self-touching input: clip the best-scoring convex corner.
            let best = (0..m).max_by(|&i, &j| {
                let area = |k: usize| {
                    let a = ring[idx[(k + m - 1) % m] as usize];
                    let b = ring[idx[k] as usize];
                    let c = ring[idx[(k + 1) % m] as usize];
                    cross2(a, b, c)
                };
                area(i).total_cmp(&area(j))
            });
            if let Some(i) = best {
                let a = idx[(i + m - 1) % m];
                let b = idx[i];
                let c = idx[(i + 1) % m];
                if cross2(ring[a as usize], ring[b as usize], ring[c as usize]) > 0.0 {
                    tris.push([a, b, c]);
                }
                idx.remove(i);
            } else {
                break;
            }
        }
    }
    if idx.len() == 3 {
        let (a, b, c) = (idx[0], idx[1], idx[2]);
        if cross2(ring[a as usize], ring[b as usize], ring[c as usize]) > 0.0 {
            tris.push([a, b, c]);
        }
    }
    tris
}

/// Splits triangles whose longest edge exceeds `max_edge`, sharing midpoint vertices across
/// adjacent triangles so no T-junctions appear.
fn subdivide_mesh(pts: &mut Vec<[f32; 2]>, tris: &mut Vec<[u32; 3]>, max_edge: f32) {
    let limit2 = max_edge * max_edge;
    let mut midpoints: HashMap<(u32, u32), u32> = HashMap::new();
    let dist2 = |pts: &[[f32; 2]], a: u32, b: u32| -> f32 {
        let (pa, pb) = (pts[a as usize], pts[b as usize]);
        (pa[0] - pb[0]).powi(2) + (pa[1] - pb[1]).powi(2)
    };
    let get_mid = |pts: &mut Vec<[f32; 2]>, midpoints: &mut HashMap<(u32, u32), u32>, a: u32, b: u32| -> u32 {
        let key = if a < b { (a, b) } else { (b, a) };
        *midpoints.entry(key).or_insert_with(|| {
            let (pa, pb) = (pts[a as usize], pts[b as usize]);
            pts.push([(pa[0] + pb[0]) * 0.5, (pa[1] + pb[1]) * 0.5]);
            pts.len() as u32 - 1
        })
    };

    for _ in 0..8 {
        if tris.len() >= MAX_TRIANGLES {
            break;
        }
        let mut next = Vec::with_capacity(tris.len());
        let mut split_any = false;
        for &[a, b, c] in tris.iter() {
            let d_ab = dist2(pts, a, b);
            let d_bc = dist2(pts, b, c);
            let d_ca = dist2(pts, c, a);
            let longest = d_ab.max(d_bc).max(d_ca);
            if longest <= limit2 || next.len() >= MAX_TRIANGLES {
                next.push([a, b, c]);
                continue;
            }
            split_any = true;
            // Split all edges exceeding the limit so adjacent triangles stay conforming.
            let ab = (d_ab > limit2).then(|| get_mid(pts, &mut midpoints, a, b));
            let bc = (d_bc > limit2).then(|| get_mid(pts, &mut midpoints, b, c));
            let ca = (d_ca > limit2).then(|| get_mid(pts, &mut midpoints, c, a));
            match (ab, bc, ca) {
                (Some(m0), Some(m1), Some(m2)) => {
                    next.push([a, m0, m2]);
                    next.push([m0, b, m1]);
                    next.push([m2, m1, c]);
                    next.push([m0, m1, m2]);
                }
                (Some(m0), Some(m1), None) => {
                    next.push([m0, b, m1]);
                    if dist2(pts, a, m1) <= dist2(pts, m0, c) {
                        next.push([a, m0, m1]);
                        next.push([a, m1, c]);
                    } else {
                        next.push([a, m0, c]);
                        next.push([m0, m1, c]);
                    }
                }
                (None, Some(m1), Some(m2)) => {
                    next.push([m2, m1, c]);
                    if dist2(pts, a, m1) <= dist2(pts, b, m2) {
                        next.push([a, b, m1]);
                        next.push([a, m1, m2]);
                    } else {
                        next.push([a, b, m2]);
                        next.push([b, m1, m2]);
                    }
                }
                (Some(m0), None, Some(m2)) => {
                    next.push([a, m0, m2]);
                    if dist2(pts, m0, c) <= dist2(pts, b, m2) {
                        next.push([m0, b, c]);
                        next.push([m0, c, m2]);
                    } else {
                        next.push([m0, b, m2]);
                        next.push([b, c, m2]);
                    }
                }
                (Some(m0), None, None) => {
                    next.push([a, m0, c]);
                    next.push([m0, b, c]);
                }
                (None, Some(m1), None) => {
                    next.push([a, b, m1]);
                    next.push([a, m1, c]);
                }
                (None, None, Some(m2)) => {
                    next.push([a, b, m2]);
                    next.push([m2, b, c]);
                }
                (None, None, None) => next.push([a, b, c]),
            }
        }
        *tris = next;
        if !split_any {
            break;
        }
    }
}

/// Adds a solid convex triangular prism per triangle to a Geometry LOD (used for frozen ice lakes).
pub(crate) fn add_ice_collision(geo: &mut Lod, pts: &[[f32; 2]], cx: f32, cz: f32, tris: &[[u32; 3]]) {
    const ICE_THICKNESS: f32 = 0.25;
    const ICE_MAT: &str = r"dz\data\data\penetration\ice.rvmat";
    for &[i0, i1, i2] in tris {
        let base = geo.points.len() as u32;
        let corners = [pts[i0 as usize], pts[i1 as usize], pts[i2 as usize]];
        let top: [[f32; 3]; 3] = corners.map(|p| [p[0] - cx, 0.0, p[1] - cz]);
        let bot: [[f32; 3]; 3] = corners.map(|p| [p[0] - cx, -ICE_THICKNESS, p[1] - cz]);
        let uv = [[0.0, 0.0]; 6];
        let mut prism_pts = Vec::with_capacity(6);
        prism_pts.extend_from_slice(&top);
        prism_pts.extend_from_slice(&bot);
        // Top (CCW from above), bottom (reversed), and three side quads split into triangles.
        let faces: [[u32; 3]; 8] = [
            [0, 1, 2],
            [3, 5, 4],
            [0, 3, 4], [0, 4, 1],
            [1, 4, 5], [1, 5, 2],
            [2, 5, 3], [2, 3, 0],
        ];
        // Each prism gets its own unshared vertices so `add_components` makes one convex component per triangle.
        let _ = base;
        geo.add_triangles(&prism_pts, &uv, &faces, 0, "", ICE_MAT);
    }
    if !geo.faces.is_empty() {
        geo.add_components();
        geo.add_mass(1000.0);
    } else {
        geo.add_empty_tag("#Mass#");
    }
}

/// Clips a convex polygon against an axis-aligned half-space (`axis`: 0 = x, 1 = z).
/// Endpoints are ordered canonically before interpolating so adjacent tiles share exact vertices.
fn clip_poly_axis(poly: &[[f32; 2]], axis: usize, bound: f32, keep_ge: bool) -> Vec<[f32; 2]> {
    if poly.is_empty() {
        return Vec::new();
    }
    let inside = |p: [f32; 2]| if keep_ge { p[axis] >= bound } else { p[axis] <= bound };
    let intersect = |a: [f32; 2], b: [f32; 2]| -> [f32; 2] {
        let (p0, p1) = if a[0] < b[0] || (a[0] == b[0] && a[1] <= b[1]) { (a, b) } else { (b, a) };
        let other = 1 - axis;
        let denom = p1[axis] - p0[axis];
        let t = if denom.abs() > 1e-12 { ((bound - p0[axis]) / denom).clamp(0.0, 1.0) } else { 0.5 };
        let mut out = [0.0f32; 2];
        out[axis] = bound;
        out[other] = p0[other] + (p1[other] - p0[other]) * t;
        out
    };
    let mut out = Vec::with_capacity(poly.len() + 1);
    let mut prev = poly[poly.len() - 1];
    let mut prev_in = inside(prev);
    for &cur in poly {
        let cur_in = inside(cur);
        match (prev_in, cur_in) {
            (true, true) => out.push(cur),
            (true, false) => out.push(intersect(prev, cur)),
            (false, true) => {
                out.push(intersect(prev, cur));
                out.push(cur);
            }
            (false, false) => {}
        }
        prev = cur;
        prev_in = cur_in;
    }
    out
}

fn norm_bits(v: f32) -> u32 {
    if v == 0.0 { 0.0f32.to_bits() } else { v.to_bits() }
}

fn tile_coord_tag(v: i32) -> String {
    if v < 0 { format!("n{}", v.unsigned_abs()) } else { v.to_string() }
}

/// Builds the MLOD model for one water piece from its world-space `coarse_pts`/`coarse_tris`
/// (before subdivision, also used for solid ice collision). UVs use world coordinates so tiled
/// lakes join seamlessly across tile boundaries.
fn finalize_model(
    coarse_pts: &[[f32; 2]],
    coarse_tris: &[[u32; 3]],
    style: PondStyle,
    world_uv: bool,
) -> Option<(Model, [f32; 2])> {
    if coarse_tris.is_empty() {
        return None;
    }
    let mut pts = coarse_pts.to_vec();
    let mut tris = coarse_tris.to_vec();
    subdivide_mesh(&mut pts, &mut tris, MAX_EDGE_M);

    let eb = pts.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
        [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
    });
    let (cx, cz) = ((eb[0] + eb[2]) * 0.5, (eb[1] + eb[3]) * 0.5);
    let pts3: Vec<[f32; 3]> = pts.iter().map(|p| [p[0] - cx, 0.0, p[1] - cz]).collect();
    let uv: Vec<[f32; 2]> = if world_uv {
        pts.iter().map(|p| [p[0] / UV_TILE_M, -p[1] / UV_TILE_M]).collect()
    } else {
        pts3.iter().map(|p| [p[0] / UV_TILE_M, -p[2] / UV_TILE_M]).collect()
    };

    let mut visual = Lod::new(1.0);
    visual.add_triangles(&pts3, &uv, &tris, 0, style.texture(), style.material());
    visual.add_uv_set();
    visual.set_property("lodnoshadow", "1");

    let mut roadway = Lod::new(LOD_ROADWAY);
    roadway.add_triangles(&pts3, &uv, &tris, 0, style.roadway(), "");

    let mut geo = Lod::new(LOD_GEOMETRY);
    geo.set_property("class", "pond");
    geo.set_property("autocenter", "0");
    if style.is_ice() {
        add_ice_collision(&mut geo, coarse_pts, cx, cz, coarse_tris);
    } else {
        geo.add_empty_tag("#Mass#");
    }

    Some((Model { lods: vec![visual, roadway, geo] }, [cx, cz]))
}

/// Builds a custom MLOD pond model fitted to `points` and returns `(model, [cx, cz])`.
pub fn build_model(points: &[[f32; 2]], style: PondStyle) -> Option<(Model, [f32; 2])> {
    let ring = clean_ring(points);
    if ring.len() < 3 {
        return None;
    }
    let b = ring.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
        [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
    });
    let min_extent = (b[2] - b[0]).min(b[3] - b[1]).max(0.5);
    // Tuck the water slightly into the shore so no terrain gap shows, scaling down for small ponds.
    let margin = (min_extent * 0.2).clamp(0.4, 2.0);
    let expanded = offset_ring(&ring, margin);
    let coarse_tris = triangulate(&expanded);
    finalize_model(&expanded, &coarse_tris, style, false)
}

/// Builds one MLOD model for a compact pond, or [`TILE_M`] × [`TILE_M`] tile models for a large
/// lake or reservoir so neither DayZ nor the editor culls the whole water body when its centre is
/// off-camera. Returns `(filename, model, [cx, cz])`.
pub fn build_models(points: &[[f32; 2]], style: PondStyle) -> Vec<(String, Model, [f32; 2])> {
    build_models_with_holes(points, &[], style)
}

/// Same as [`build_models`], cutting out any island `holes` (each a ring inside `points`).
pub fn build_models_with_holes(points: &[[f32; 2]], holes: &[Vec<[f32; 2]>], style: PondStyle) -> Vec<(String, Model, [f32; 2])> {
    let ring = clean_ring(points);
    if ring.len() < 3 {
        return Vec::new();
    }
    let b = ring.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
        [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
    });
    let min_extent = (b[2] - b[0]).min(b[3] - b[1]).max(0.5);
    let margin = (min_extent * 0.2).clamp(0.4, 2.0);
    let expanded = offset_ring(&ring, margin);
    let clean_holes: Vec<Vec<[f32; 2]>> = holes
        .iter()
        .map(|h| clean_hole_ring(h))
        .filter(|h| h.len() >= 3)
        .map(|h| {
            // For a CW hole, offsetting right tucks the water slightly under the island shore;
            // skip shrinking tiny islands so they do not invert.
            let area = signed_area(&h).abs();
            let hb = h.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
                [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
            });
            let hm = ((hb[2] - hb[0]).min(hb[3] - hb[1]) * 0.15).clamp(0.0, margin);
            let shifted = if area > 16.0 && hm > 0.1 { offset_ring(&h, hm) } else { h.clone() };
            if signed_area(&shifted) < -1.0 && shifted.iter().all(|p| crate::shapes::point_in_polygon(&expanded, p[0], p[1])) {
                shifted
            } else {
                h
            }
        })
        .collect();
    let eb = expanded.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
        [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
    });
    let merged = if clean_holes.is_empty() { expanded } else { bridge_holes(&expanded, &clean_holes) };
    let coarse_tris = triangulate(&merged);
    if coarse_tris.is_empty() {
        return Vec::new();
    }

    let hash = pond_hash_with_holes(points, holes, style);
    if eb[2] - eb[0] <= TILE_THRESHOLD_M && eb[3] - eb[1] <= TILE_THRESHOLD_M {
        let Some((model, center)) = finalize_model(&merged, &coarse_tris, style, false) else {
            return Vec::new();
        };
        return vec![(format!("pond_{hash}.p3d"), model, center)];
    }

    let mut tiles: std::collections::BTreeMap<(i32, i32), (Vec<[f32; 2]>, Vec<[u32; 3]>, HashMap<(u32, u32), u32>)> =
        std::collections::BTreeMap::new();
    let mut poly_buf = Vec::new();

    for &[i0, i1, i2] in &coarse_tris {
        let (a, b, c) = (merged[i0 as usize], merged[i1 as usize], merged[i2 as usize]);
        let tx0 = (a[0].min(b[0]).min(c[0]) / TILE_M).floor() as i32;
        let tx1 = ((a[0].max(b[0]).max(c[0]) / TILE_M).ceil() as i32 - 1).max(tx0);
        let tz0 = (a[1].min(b[1]).min(c[1]) / TILE_M).floor() as i32;
        let tz1 = ((a[1].max(b[1]).max(c[1]) / TILE_M).ceil() as i32 - 1).max(tz0);
        for tz in tz0..=tz1 {
            let (z_lo, z_hi) = (tz as f32 * TILE_M, (tz + 1) as f32 * TILE_M);
            for tx in tx0..=tx1 {
                let (x_lo, x_hi) = (tx as f32 * TILE_M, (tx + 1) as f32 * TILE_M);
                let mut clipped = vec![a, b, c];
                clipped = clip_poly_axis(&clipped, 0, x_lo, true);
                clipped = clip_poly_axis(&clipped, 0, x_hi, false);
                clipped = clip_poly_axis(&clipped, 1, z_lo, true);
                clipped = clip_poly_axis(&clipped, 1, z_hi, false);
                if clipped.len() < 3 {
                    continue;
                }
                let entry = tiles.entry((tx, tz)).or_default();
                poly_buf.clear();
                for p in clipped {
                    let key = (norm_bits(p[0]), norm_bits(p[1]));
                    let idx = *entry.2.entry(key).or_insert_with(|| {
                        let id = entry.0.len() as u32;
                        entry.0.push(p);
                        id
                    });
                    if poly_buf.last().copied() != Some(idx) {
                        poly_buf.push(idx);
                    }
                }
                while poly_buf.len() >= 2 && poly_buf[0] == poly_buf[poly_buf.len() - 1] {
                    poly_buf.pop();
                }
                if poly_buf.len() < 3 {
                    continue;
                }
                let a_idx = poly_buf[0];
                for k in 1..poly_buf.len() - 1 {
                    let (b_idx, c_idx) = (poly_buf[k], poly_buf[k + 1]);
                    if a_idx != b_idx && b_idx != c_idx && c_idx != a_idx
                        && cross2(entry.0[a_idx as usize], entry.0[b_idx as usize], entry.0[c_idx as usize]) > 1e-6
                    {
                        entry.1.push([a_idx, b_idx, c_idx]);
                    }
                }
            }
        }
    }

    let mut out = Vec::with_capacity(tiles.len());
    for ((tx, tz), (pts, tris, _)) in tiles {
        if let Some((model, center)) = finalize_model(&pts, &tris, style, true) {
            let fname = format!("pond_{hash}_{}_{}.p3d", tile_coord_tag(tx), tile_coord_tag(tz));
            out.push((fname, model, center));
        }
    }
    out
}

fn pond_hash_with_holes(points: &[[f32; 2]], holes: &[Vec<[f32; 2]>], style: PondStyle) -> String {
    let mut h = sha1_smol::Sha1::new();
    h.update(b"dzwe_pond_v1:");
    h.update(style.tag().as_bytes());
    for p in points {
        let x = (p[0] * 100.0).round() as i64;
        let z = (p[1] * 100.0).round() as i64;
        h.update(&x.to_le_bytes());
        h.update(&z.to_le_bytes());
    }
    for hole in holes {
        h.update(b";h:");
        for p in hole {
            let x = (p[0] * 100.0).round() as i64;
            let z = (p[1] * 100.0).round() as i64;
            h.update(&x.to_le_bytes());
            h.update(&z.to_le_bytes());
        }
    }
    h.digest().to_string()[..12].to_string()
}

fn pond_hash(points: &[[f32; 2]], style: PondStyle) -> String {
    pond_hash_with_holes(points, &[], style)
}

/// Stable content hash for a pond polygon and style, used as its `.p3d` filename.
pub fn pond_filename(points: &[[f32; 2]], style: PondStyle) -> String {
    format!("pond_{}.p3d", pond_hash(points, style))
}

/// Relative model path stored in the world (`<map_id>\generated_ponds\<filename>`).
fn model_path_for(map_id: &str, filename: &str) -> String {
    format!("{}\\{FOLDER}\\{filename}", map_id.to_ascii_lowercase())
}

/// Relative model path stored in the world (`<map_id>\generated_ponds\pond_<hash>.p3d`).
pub fn model_path(map_id: &str, points: &[[f32; 2]], style: PondStyle) -> String {
    model_path_for(map_id, &pond_filename(points, style))
}

pub(crate) fn config_cpp(map_id: &str) -> String {
    // Models only reference vanilla `.rvmat` paths; no config classes are inherited, so `DZ_Data`
    // and `DZ_Water` are sufficient and avoid breaking when optional DLC patch names differ.
    format!(
        "class CfgPatches {{\n    class {map_id}_{FOLDER} {{\n        units[] = {{}};\n        weapons[] = {{}};\n        requiredVersion = 0.1;\n        requiredAddons[] = {{\"DZ_Data\", \"DZ_Water\"}};\n    }};\n}};\n"
    )
}

/// Generates custom `.p3d` models for `polygons` at the matching `levels`, writing files under
/// `root/<map_id>/generated_ponds/` when `root` is provided.
pub fn generate(
    map_id: &str,
    root: Option<&Path>,
    polygons: &[MapShape],
    levels: &[f32],
    style: PondStyle,
) -> Result<Vec<(String, Obj)>> {
    let dir = root.map(|r| r.join(map_id).join(FOLDER));
    let mut wrote_any = false;
    let mut out = Vec::new();
    for (shape, &level) in polygons.iter().zip(levels.iter()) {
        if shape.points.len() < 3 {
            continue;
        }
        let models = build_models_with_holes(&shape.points, &shape.holes, style);
        if models.is_empty() {
            continue;
        }
        for (fname, model, [cx, cz]) in models {
            let rel = model_path_for(map_id, &fname);
            if let Some(ref d) = dir {
                std::fs::create_dir_all(d)?;
                let file = d.join(&fname);
                if !file.is_file() {
                    crate::fsutil::atomic_write(&file, &model.write())?;
                }
                wrote_any = true;
            }
            out.push((
                rel,
                Obj {
                    x: cx,
                    z: cz,
                    elevation: level,
                    yaw: 0.0,
                    pitch: 0.0,
                    roll: 0.0,
                    scale: 1.0,
                    model: 0,
                    flags: FLAG_ABSOLUTE,
                },
            ));
        }
    }
    if wrote_any {
        if let Some(d) = dir {
            crate::fsutil::atomic_write(&d.join("config.cpp"), config_cpp(map_id).as_bytes())?;
        }
    }
    Ok(out)
}

/// Ensures `P:\<map_id>\generated_ponds\` matches the ponds currently in `w`: recreates any
/// missing `.p3d` files from pond generators, removes those it no longer uses (but not those another
/// project of the same map uses, see [`crate::fsutil::prune_shared`]), and updates `config.cpp`.
pub fn sync_folder(w: &World, root: &Path) -> Result<()> {
    let dir = root.join(&w.meta.map_id).join(FOLDER);
    let used: HashSet<String> = w
        .objects
        .iter()
        .map(|(_, o)| w.objects.model_path(o))
        .filter(|p| is_generated_pond(p))
        .filter_map(|p| p.rsplit(['\\', '/']).next().map(|n| n.to_ascii_lowercase()))
        .collect();

    if used.is_empty() && !dir.is_dir() {
        return Ok(());
    }
    if !used.is_empty() {
        std::fs::create_dir_all(&dir)?;
    }

    let restore_one = |points: &[[f32; 2]], holes: &[Vec<[f32; 2]>], style: PondStyle| -> Result<()> {
        if points.len() < 3 {
            return Ok(());
        }
        let hash = pond_hash_with_holes(points, holes, style);
        let single = format!("pond_{hash}.p3d");
        let tile_prefix = format!("pond_{hash}_");
        let single_missing = used.contains(&single) && !dir.join(&single).is_file();
        if single_missing && holes.is_empty() {
            if let Some((model, _)) = build_model(points, style) {
                crate::fsutil::atomic_write(&dir.join(&single), &model.write())?;
            }
        }
        let tile_missing = (single_missing && !holes.is_empty()) || used.iter().any(|n| n.starts_with(&tile_prefix) && !dir.join(n).is_file());
        if tile_missing {
            for (fname, model, _) in build_models_with_holes(points, holes, style) {
                let file = dir.join(&fname);
                if used.contains(&fname.to_ascii_lowercase()) && !file.is_file() {
                    crate::fsutil::atomic_write(&file, &model.write())?;
                }
            }
        }
        Ok(())
    };

    // Recreate any missing `.p3d` files referenced by active pond generators (e.g. after moving a project).
    for g in &w.generators {
        let crate::library::GeneratorKind::Pond(p) = &g.kind else { continue };
        if g.objects.is_empty() {
            continue;
        }
        for layer in &w.shape_layers {
            for s in layer.shapes.iter().filter(|s| s.kind == crate::shapes::ShapeKind::Polygon && s.points.len() >= 3) {
                restore_one(&s.points, &s.holes, p.style)?;
            }
        }
    }

    // Dams, lakes and biomes keep the ponds they made, so their models are made again too.
    for g in &w.generators {
        for p in &g.ponds {
            restore_one(&p.points, &p.holes, p.style)?;
        }
    }

    // Rivers with water of their own keep their courses, so their models are made again too.
    for g in &w.generators {
        crate::rivers::restore(&dir, &g.courses, &used)?;
    }

    // Models this project no longer uses, unless another project of the map does.
    if !crate::fsutil::prune_shared(&dir, &w.meta.project_id, &used, |n| n.ends_with(".p3d"))? {
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(());
    }
    crate::fsutil::atomic_write(&dir.join("config.cpp"), config_cpp(&w.meta.map_id).as_bytes())?;
    Ok(())
}

/// Whether water, `lake` at `level`, covers the place `(x, z)`: inside it, with the
/// ground under the water.
pub fn drowns(h: &crate::terrain::Heightmap, lake: &[[f32; 2]], level: f32, x: f32, z: f32) -> bool {
    drowns_with_holes(h, lake, &[], level, x, z)
}

/// Same as [`drowns`], leaving any island `holes` inside the lake dry.
pub fn drowns_with_holes(h: &crate::terrain::Heightmap, lake: &[[f32; 2]], holes: &[Vec<[f32; 2]>], level: f32, x: f32, z: f32) -> bool {
    crate::shapes::point_in_polygon(lake, x, z)
        && !holes.iter().any(|hole| hole.len() >= 3 && crate::shapes::point_in_polygon(hole, x, z))
        && h.sample(x, z) < level - 0.1
}

/// The objects the `waters` (each a shore and the height of its water) cover, which it takes off the map like the Remove generator:
/// trees, bushes, rocks and buildings placed by hand or left by an earlier run, not those of
/// generators or roads, nor locked ones, nor water.
pub fn drowned(w: &crate::world::World, waters: &[(&[[f32; 2]], f32)]) -> Vec<u32> {
    let empty: &[Vec<[f32; 2]>] = &[];
    let with_holes: Vec<(&[[f32; 2]], &[Vec<[f32; 2]>], f32)> = waters.iter().map(|&(lake, level)| (lake, empty, level)).collect();
    drowned_with_holes(w, &with_holes)
}

/// The objects the `waters` (each a shore, any island holes, and the height of its water) cover,
/// which it takes off the map like the Remove generator: trees, bushes, rocks and buildings placed
/// by hand or generated by Biomes/Forest, not those of roads or other generators (such as dams,
/// ponds, lakes or settlements), nor locked ones, nor water.
pub fn drowned_with_holes(w: &crate::world::World, waters: &[(&[[f32; 2]], &[Vec<[f32; 2]>], f32)]) -> Vec<u32> {
    let mut owned: std::collections::HashSet<u32> = w
        .generators
        .iter()
        .filter(|g| !matches!(g.kind, crate::library::GeneratorKind::Biomes(_) | crate::library::GeneratorKind::Forest(_)))
        .flat_map(|g| g.objects.iter().copied())
        .collect();
    owned.extend(w.routes.iter().flat_map(|r| r.objects.iter().copied()));
    w.objects
        .iter()
        .filter(|(i, o)| !owned.contains(i) && o.flags & crate::objects::FLAG_LOCKED == 0 && waters.iter().any(|(lake, holes, level)| drowns_with_holes(&w.base, lake, holes, *level, o.x, o.z)))
        .filter(|(_, o)| !crate::objects::is_water_model(w.objects.model_path(o)))
        .map(|(i, _)| i)
        .collect()
}

/// The satellite image under the water of `lakes` and their shores, `width` × `height` pixels: the
/// ground painted again from the mask of `w` (which must hold the bed and shore painted round it)
/// over the water and the shore round it, fading into the image round it, and the water painted
/// on it as Biomes paints its lakes.
#[allow(clippy::too_many_arguments)]
pub fn satellite(w: &crate::world::World, lakes: &[&[[f32; 2]]], style: PondStyle, shore: &crate::pond_shore::PondShore, sat: &crate::satgen::SatGenSettings, looks: &crate::satgen::Looks, width: usize, height: usize, job: &crate::Job) -> std::collections::HashMap<crate::satmod::Key, crate::satmod::Tile> {
    let styled: Vec<(&[[f32; 2]], PondStyle)> = lakes.iter().map(|l| (*l, style)).collect();
    satellite_styled(w, &styled, shore, sat, looks, width, height, job)
}

/// Same as [`satellite`], giving each lake its own [`PondStyle`] so nearby lakes of different
/// styles share a tile without overwriting each other.
#[allow(clippy::too_many_arguments)]
pub fn satellite_styled(w: &crate::world::World, lakes: &[(&[[f32; 2]], PondStyle)], shore: &crate::pond_shore::PondShore, sat: &crate::satgen::SatGenSettings, looks: &crate::satgen::Looks, width: usize, height: usize, job: &crate::Job) -> std::collections::HashMap<crate::satmod::Key, crate::satmod::Tile> {
    let empty: &[Vec<[f32; 2]>] = &[];
    let with_holes: Vec<(&[[f32; 2]], &[Vec<[f32; 2]>], PondStyle)> = lakes.iter().map(|&(l, st)| (l, empty, st)).collect();
    satellite_with_holes(w, &with_holes, shore, sat, looks, width, height, job)
}

/// Same as [`satellite_styled`], keeping any island `holes` painted as land/shore rather than water.
#[allow(clippy::too_many_arguments)]
pub fn satellite_with_holes(w: &crate::world::World, lakes: &[(&[[f32; 2]], &[Vec<[f32; 2]>], PondStyle)], shore: &crate::pond_shore::PondShore, sat: &crate::satgen::SatGenSettings, looks: &crate::satgen::Looks, width: usize, height: usize, job: &crate::Job) -> std::collections::HashMap<crate::satmod::Key, crate::satmod::Tile> {
    let lakes: Vec<(&[[f32; 2]], &[Vec<[f32; 2]>], PondStyle)> = lakes.iter().copied().filter(|(l, _, _)| l.len() >= 3).collect();
    if lakes.is_empty() || width == 0 {
        return Default::default();
    }
    let size = w.meta.size_m();
    let mpp = size / width as f32;
    let to_px = |p: &[f32; 2]| [p[0] / size * width as f32, (1.0 - p[1] / size) * height as f32];
    let rings: Vec<Vec<[f32; 2]>> = lakes.iter().map(|(l, _, _)| l.iter().map(to_px).collect()).collect();
    // The shore and a few metres more, over which the new ground fades into the old.
    let reach = shore.width_m.max(0.0) + shore.ragged_m.max(0.0) + 4.0;
    let mut edges: Vec<(Vec<[f32; 2]>, f32)> = rings.iter().map(|r| (r.iter().chain(std::iter::once(&r[0])).copied().collect(), 2.0 * reach / mpp)).collect();
    for (_, holes, _) in &lakes {
        for hole in holes.iter().filter(|h| h.len() >= 3) {
            let hr: Vec<[f32; 2]> = hole.iter().map(to_px).collect();
            edges.push((hr.iter().chain(std::iter::once(&hr[0])).copied().collect(), 2.0 * reach / mpp));
        }
    }
    let pixels = crate::satmod::shape_pixels(&rings, &edges, 4.0 / mpp, 1.0, width, height);
    let cover = crate::satgen::cover_tiles(&pixels);
    let mut tiles = crate::satgen::from_mask(w, looks, sat, width, height, Some(&cover), job);
    for (lake, holes, style) in lakes {
        crate::satgen::paint_water_with_holes(&mut tiles, lake, holes, style.satellite_colour(sat.style), style == PondStyle::SakhalIce, width, height, size);
    }
    tiles
}

/// The water other generators than Biomes keep (the reservoirs of dams, the lakes of hollows),
/// for Biomes, which makes the ground and plants round water: no trees there, and its bed and
/// shore painted.
pub fn held_waters(w: &crate::world::World) -> Vec<KeptPond> {
    w.generators.iter().filter(|g| !matches!(g.kind, crate::library::GeneratorKind::Biomes(_))).flat_map(|g| g.ponds.iter().cloned()).collect()
}

fn simplify_ring(raw: &[(i64, i64)], cell: f32) -> Option<Vec<[f32; 2]>> {
    let half = cell * 0.5;
    let points: Vec<[f32; 2]> = raw.iter().map(|&(i, j)| [i as f32 * cell - half, j as f32 * cell - half]).collect();
    // A closed ring is simplified as two lines: to the point farthest from its first and back.
    let far = (0..points.len()).max_by(|&a, &b| {
        let d = |k: usize| (points[k][0] - points[0][0]).hypot(points[k][1] - points[0][1]);
        d(a).total_cmp(&d(b))
    })?;
    let mut ring = crate::analysis::simplify(&points[..=far], cell * 0.5);
    let back: Vec<[f32; 2]> = points[far..].iter().chain(std::iter::once(&points[0])).copied().collect();
    ring.pop();
    ring.extend(crate::analysis::simplify(&back, cell * 0.5));
    ring.pop();
    (ring.len() >= 3).then_some(ring)
}

/// The outer edge of the `true` cells of a grid (each cell a square round its point), as an
/// anticlockwise ring in metres, with points that do not change its shape left out.
pub fn outline(cells: &[bool], cols: usize, rows: usize, cell: f32) -> Option<Vec<[f32; 2]>> {
    outline_with_holes(cells, cols, rows, cell).map(|(outer, _)| outer)
}

/// Same as [`outline`], also returning any island holes inside the outer ring (each clockwise).
pub fn outline_with_holes(cells: &[bool], cols: usize, rows: usize, cell: f32) -> Option<(Vec<[f32; 2]>, Vec<Vec<[f32; 2]>>)> {
    let on = |i: i64, j: i64| i >= 0 && j >= 0 && (i as usize) < cols && (j as usize) < rows && cells[j as usize * cols + i as usize];
    // Edges between a wet and a dry cell, between corners (corner (i, j) is the lower left one
    // of cell (i, j)), each going round the wet cell anticlockwise.
    let mut next: HashMap<(i64, i64), Vec<(i64, i64)>> = HashMap::new();
    for j in 0..rows as i64 {
        for i in 0..cols as i64 {
            if !on(i, j) {
                continue;
            }
            for (dry, from, to) in [((0, -1), (i, j), (i + 1, j)), ((1, 0), (i + 1, j), (i + 1, j + 1)), ((0, 1), (i + 1, j + 1), (i, j + 1)), ((-1, 0), (i, j + 1), (i, j))] {
                if !on(i + dry.0, j + dry.1) {
                    next.entry(from).or_default().push(to);
                }
            }
        }
    }
    let mut rings: Vec<Vec<(i64, i64)>> = Vec::new();
    while let Some(&first) = next.keys().min() {
        let mut ring = vec![first];
        let mut at = first;
        loop {
            let Some(outs) = next.get_mut(&at) else { break };
            let to = outs.pop().unwrap();
            if outs.is_empty() {
                next.remove(&at);
            }
            if to == first {
                break;
            }
            ring.push(to);
            at = to;
        }
        rings.push(ring);
    }
    let area = |r: &[(i64, i64)]| r.iter().zip(r.iter().cycle().skip(1)).map(|(a, b)| (a.0 * b.1 - b.0 * a.1) as f64).sum::<f64>() * 0.5;
    let outer_raw = rings.iter().filter(|r| area(r) > 0.0).max_by(|a, b| area(a).total_cmp(&area(b)))?;
    let outer = simplify_ring(outer_raw, cell)?;
    let mut holes = Vec::new();
    for raw in rings.iter().filter(|r| area(r) < -0.5) {
        let Some(mut hole) = simplify_ring(raw, cell) else { continue };
        if signed_area(&hole) > 0.0 {
            hole.reverse();
        }
        // Only keep CW rings that actually sit inside the outer shore.
        let p = hole[0];
        if crate::shapes::point_in_polygon(&outer, p[0], p[1]) {
            holes.push(hole);
        }
    }
    Some((outer, holes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concave_l_shape_triangulates_with_exact_area() {
        let l_shape = vec![
            [0.0, 0.0],
            [20.0, 0.0],
            [20.0, 10.0],
            [10.0, 10.0],
            [10.0, 20.0],
            [0.0, 20.0],
        ];
        let tris = triangulate(&l_shape);
        assert_eq!(tris.len(), 4);
        let area: f64 = tris.iter().map(|&[a, b, c]| {
            cross2(l_shape[a as usize], l_shape[b as usize], l_shape[c as usize]) * 0.5
        }).sum();
        assert!((area - 300.0).abs() < 1e-3, "expected 300, got {area}");
    }

    #[test]
    fn small_pond_builds_compact_mlod_with_pond_properties() {
        // A tiny 4 x 4 m pond: must NOT be 50 x 50 m.
        let pts = vec![[100.0, 100.0], [104.0, 100.0], [104.0, 104.0], [100.0, 104.0]];
        let (model, center) = build_model(&pts, PondStyle::LivoniaClear).expect("model");
        assert!((center[0] - 102.0).abs() < 0.01 && (center[1] - 102.0).abs() < 0.01);

        let bytes = model.write();
        let back = Model::read(&bytes).expect("valid MLOD round-trip");
        let vis = back.lod(1.0).expect("visual LOD");
        let (lo, hi) = vis.bounds().expect("bounds");
        assert!(hi[0] - lo[0] < 8.0 && hi[2] - lo[2] < 8.0, "small pond stayed small: {lo:?}..{hi:?}");
        assert_eq!(vis.property("lodnoshadow").as_deref(), Some("1"));
        assert_eq!(vis.faces[0].material, PondStyle::LivoniaClear.material());

        let road = back.lod(LOD_ROADWAY).expect("roadway LOD");
        assert_eq!(road.faces[0].texture, PondStyle::LivoniaClear.roadway());

        let geo = back.lod(LOD_GEOMETRY).expect("geometry LOD");
        assert_eq!(geo.property("class").as_deref(), Some("pond"));
        assert!(geo.faces.is_empty(), "liquid pond has no solid collision");
    }

    #[test]
    fn sakhal_ice_pond_includes_solid_collision_components() {
        let pts = vec![[0.0, 0.0], [30.0, 0.0], [30.0, 20.0], [0.0, 20.0]];
        let (model, _) = build_model(&pts, PondStyle::SakhalIce).expect("ice model");
        let geo = model.lod(LOD_GEOMETRY).expect("geometry LOD");
        assert_eq!(geo.property("class").as_deref(), Some("pond"));
        assert!(!geo.faces.is_empty(), "frozen lake has walkable collision geometry");
        assert!(geo.selections().any(|(n, _)| n.eq_ignore_ascii_case("Component01")));
    }

    #[test]
    fn large_lake_subdivides_long_edges() {
        let pts = vec![[0.0, 0.0], [120.0, 0.0], [120.0, 100.0], [0.0, 100.0]];
        let (model, _) = build_model(&pts, PondStyle::ChernarusLake).expect("lake model");
        let vis = model.lod(1.0).expect("visual LOD");
        assert!(vis.faces.len() > 20, "large lake should be subdivided, got {} faces", vis.faces.len());
    }

    #[test]
    fn large_lake_splits_into_seamless_tiles() {
        let pts = vec![[10.0, 10.0], [310.0, 10.0], [310.0, 260.0], [10.0, 260.0]];
        let models = build_models(&pts, PondStyle::ChernarusLake);
        assert!(models.len() >= 9, "300x250 m lake should split into tiles, got {}", models.len());
        let mut total_area = 0.0f64;
        for (fname, model, center) in &models {
            assert!(fname.starts_with("pond_") && fname.ends_with(".p3d"), "{fname}");
            let vis = model.lod(1.0).expect("visual LOD");
            let (lo, hi) = vis.bounds().expect("bounds");
            assert!(hi[0] - lo[0] <= TILE_M + 0.05 && hi[2] - lo[2] <= TILE_M + 0.05, "tile too large: {lo:?}..{hi:?}");
            // Every tile stays well inside the viewport cell cull margin.
            assert!(center[0] >= 0.0 && center[1] >= 0.0);
            for f in &vis.faces {
                let p = |k: usize| vis.points[f.vertices[k].point as usize].0;
                let (a, b, c) = (p(0), p(1), p(2));
                total_area += (((b[0] - a[0]) as f64) * ((c[2] - a[2]) as f64) - ((b[2] - a[2]) as f64) * ((c[0] - a[0]) as f64)).abs() * 0.5;
            }
        }
        // 300x250 expanded by 2 m on each side = 304 x 254 = 77216 m^2.
        assert!((total_area - 304.0 * 254.0).abs() < 5.0, "tiles should cover exact area without gaps or overlap, got {total_area}");
    }

    #[test]
    fn outline_and_mesh_support_island_holes() {
        let mut cells = vec![true; 11 * 11];
        for j in 4..=6 {
            for i in 4..=6 {
                cells[j * 11 + i] = false;
            }
        }
        let (outer, holes) = outline_with_holes(&cells, 11, 11, 4.0).expect("outline with hole");
        assert_eq!(holes.len(), 1, "expected one island hole");
        let models = build_models_with_holes(&outer, &holes, PondStyle::ChernarusLake);
        assert_eq!(models.len(), 1);
        let vis = models[0].1.lod(1.0).expect("visual LOD");
        let mut area = 0.0f64;
        for f in &vis.faces {
            let p = |k: usize| vis.points[f.vertices[k].point as usize].0;
            let (a, b, c) = (p(0), p(1), p(2));
            area += (((b[0] - a[0]) as f64) * ((c[2] - a[2]) as f64) - ((b[2] - a[2]) as f64) * ((c[0] - a[0]) as f64)).abs() * 0.5;
        }
        // Outer 44x44 expanded by 2 m (~48x48 = 2304), minus island 12x12 shrunk by ~1.8 m (~8.4x8.4 = 70.6).
        assert!(area > 2050.0 && area < 2300.0, "hole should cut out the island area, got {area}");
    }

    #[test]
    fn water_look_matches_generated_mlod_style() {
        let dir = tempfile::tempdir().unwrap();
        let pts = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        for style in PondStyle::ALL {
            let (model, _) = build_model(&pts, style).unwrap();
            let p = dir.path().join(format!("{}.p3d", style.tag()));
            std::fs::write(&p, model.write()).unwrap();
            assert_eq!(water_look_for_model(&p, "map\\generated_ponds\\x.p3d"), style.look());
        }
    }
}
