//! Sea ice generator (`GeneratorKind::SeaIce`) using Sakhal's vanilla `Ice_Sea` kit.
//!
//! All 12 models in `P:\DZ\water_sakhal\Ice_Sea\` include `GEO`, `MEM`, and **`ROADWAY`** LODs
//! with origins at sea level (`Y = 0`) and submerged keels (`Y_min ≈ -0.94..-1.86 m`).
//!
//! Critical DayZ engine rules:
//! * Every floe MUST carry [`FLAG_ABSOLUTE`] at `world.meta.sea_level + sea_level_offset`
//!   so it floats on the sea surface instead of sinking to the seabed.
//! * **Fast ice** tiles use a `49.4 m` grid (~0.6 m overlap on `50.2 m` panels) with
//!   `pitch = roll = 0°` to prevent seams in `ROADWAY`.
//! * **Pack ice** carves wind-aligned open water channels (*leads*) using domain-warped Perlin
//!   noise and places rotated `ice_sea_piece_1..8` floes via adaptive Poisson-disk spacing,
//!   checking water depth across the floe perimeter so ice never strands on dry beaches.
//! * Optional **navigable stepping-stone bridges** keep edge-to-edge gaps `<= max_jump_m` (~2.6 m)
//!   so players can cross between shores/islands without falling into freezing water.

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::noise::Perlin;
use crate::objects::{Obj, FLAG_ABSOLUTE};
use crate::shapes::PolygonIndex;
use crate::world::World;
use crate::Job;

// ---------------------------------------------------------------- Sakhal Ice_Sea catalogue

const ICE_BOX_50: &str = r"dz\water_sakhal\ice_sea\ice_sea_square_box_50m.p3d";
const ICE_SQ_50: &str = r"dz\water_sakhal\ice_sea\ice_sea_square_50m.p3d";
const ICE_TRI_1: &str = r"dz\water_sakhal\ice_sea\ice_sea_triangle_1.p3d";
const ICE_TRI_2: &str = r"dz\water_sakhal\ice_sea\ice_sea_triangle_2.p3d";

/// (model path, approximate radius in metres measured from ODOL bounding boxes).
const ICE_PIECES: [(&str, f32); 8] = [
    (r"dz\water_sakhal\ice_sea\ice_sea_piece_1.p3d", 11.4),
    (r"dz\water_sakhal\ice_sea\ice_sea_piece_2.p3d", 10.6),
    (r"dz\water_sakhal\ice_sea\ice_sea_piece_3.p3d", 10.6),
    (r"dz\water_sakhal\ice_sea\ice_sea_piece_4.p3d", 10.6),
    (r"dz\water_sakhal\ice_sea\ice_sea_piece_5.p3d", 7.8),
    (r"dz\water_sakhal\ice_sea\ice_sea_piece_6.p3d", 12.2),
    (r"dz\water_sakhal\ice_sea\ice_sea_piece_7.p3d", 9.0),
    (r"dz\water_sakhal\ice_sea\ice_sea_piece_8.p3d", 9.0),
];

const WRECK_PATROL_BOAT: &str = r"dz\structures_sakhal\wrecks\patrolboat_military.p3d";
const WRECK_SMALL_BOAT: &str = r"dz\structures_sakhal\wrecks\boat_small8_blue.p3d";

/// Grid spacing for 50 m fast-ice panels (~0.6–0.8 m overlap prevents ROADWAY cracks).
pub const FAST_ICE_STEP: f32 = 49.4;

// ---------------------------------------------------------------- settings

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeaIcePreset {
    PackField,
    IceBridge,
    DriftFloes,
    #[default]
    #[serde(other)]
    CoastalShelf,
}

impl SeaIcePreset {
    pub const ALL: [SeaIcePreset; 4] = [
        SeaIcePreset::CoastalShelf,
        SeaIcePreset::PackField,
        SeaIcePreset::IceBridge,
        SeaIcePreset::DriftFloes,
    ];
    pub fn name(self) -> &'static str {
        match self {
            SeaIcePreset::CoastalShelf => "Coastal ice shelf",
            SeaIcePreset::PackField => "Pack ice and leads",
            SeaIcePreset::IceBridge => "Island ice bridge",
            SeaIcePreset::DriftFloes => "Open sea drift",
        }
    }
}

fn default_true() -> bool { true }
fn default_seed() -> u64 { 1 }
fn default_fast() -> f32 { 150.0 }
fn default_pack() -> f32 { 280.0 }
fn default_cov() -> f32 { 0.68 }
fn default_lead() -> f32 { 0.62 }
fn default_drift() -> f32 { 35.0 }
fn default_depth() -> f32 { 0.8 }
fn default_tilt() -> f32 { 1.5 }
fn default_smin() -> f32 { 0.8 }
fn default_smax() -> f32 { 1.2 }
fn default_jump() -> f32 { 2.6 }
fn default_wrecks() -> f32 { 0.5 }
fn default_harbor() -> f32 { 40.0 }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeaIceGen {
    pub preset: SeaIcePreset,
    #[serde(default = "default_seed")]
    pub seed: u64,
    #[serde(default = "default_fast")]
    pub fast_ice_width: f32,
    #[serde(default = "default_pack")]
    pub pack_ice_width: f32,
    #[serde(default = "default_cov")]
    pub coverage: f32,
    #[serde(default = "default_lead")]
    pub lead_intensity: f32,
    #[serde(default = "default_drift")]
    pub drift_angle: f32,
    #[serde(default = "default_depth")]
    pub min_water_depth: f32,
    pub sea_level_offset: f32,
    #[serde(default = "default_tilt")]
    pub tilt_deg: f32,
    #[serde(default = "default_smin")]
    pub scale_min: f32,
    #[serde(default = "default_smax")]
    pub scale_max: f32,
    #[serde(default = "default_true")]
    pub navigable_bridges: bool,
    #[serde(default = "default_jump")]
    pub max_jump_m: f32,
    #[serde(default = "default_wrecks")]
    pub poi_wrecks: f32,
    #[serde(default = "default_harbor")]
    pub harbor_clearance: f32,
}

impl Default for SeaIceGen {
    fn default() -> Self {
        Self::preset(SeaIcePreset::CoastalShelf)
    }
}

impl SeaIceGen {
    pub fn preset(preset: SeaIcePreset) -> Self {
        let (fast, pack, cov, lead, drift, bridges, jump, wrecks) = match preset {
            SeaIcePreset::CoastalShelf => (150.0, 280.0, 0.68, 0.62, 35.0, true, 2.6, 0.55),
            SeaIcePreset::PackField => (55.0, 380.0, 0.72, 0.88, 18.0, true, 2.8, 0.40),
            SeaIcePreset::IceBridge => (110.0, 240.0, 0.48, 0.70, 115.0, true, 2.3, 0.70),
            SeaIcePreset::DriftFloes => (0.0, 420.0, 0.32, 0.75, 62.0, false, 3.0, 0.85),
        };
        Self {
            preset,
            seed: 1,
            fast_ice_width: fast,
            pack_ice_width: pack,
            coverage: cov,
            lead_intensity: lead,
            drift_angle: drift,
            min_water_depth: 0.8,
            sea_level_offset: 0.0,
            tilt_deg: 1.5,
            scale_min: 0.8,
            scale_max: 1.2,
            navigable_bridges: bridges,
            max_jump_m: jump,
            poi_wrecks: wrecks,
            harbor_clearance: 40.0,
        }
    }

    pub fn preview_model(&self) -> Option<String> {
        Some(ICE_PIECES[0].0.to_string())
    }
}

// ---------------------------------------------------------------- spatial helpers

struct FloeGrid {
    cell: f32,
    cells: HashMap<(i32, i32), Vec<(f32, f32, f32)>>,
}

impl FloeGrid {
    fn new(cell: f32) -> Self {
        Self { cell, cells: HashMap::new() }
    }
    fn key(&self, x: f32, z: f32) -> (i32, i32) {
        ((x / self.cell).floor() as i32, (z / self.cell).floor() as i32)
    }
    fn hits(&self, x: f32, z: f32, r: f32, factor: f32) -> bool {
        let (kx, kz) = self.key(x, z);
        for dz in -1..=1 {
            for dx in -1..=1 {
                if let Some(list) = self.cells.get(&(kx + dx, kz + dz)) {
                    for &(fx, fz, fr) in list {
                        if (x - fx).hypot(z - fz) < (r + fr) * factor {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
    fn insert(&mut self, x: f32, z: f32, r: f32) {
        self.cells.entry(self.key(x, z)).or_default().push((x, z, r));
    }
}

/// Computes Euclidean distance (in metres) from water cells to the nearest dry land cell.
fn sea_distance_from_land(w: &World, sea: f32, step: f32) -> (usize, usize, Vec<f32>) {
    let size = w.meta.size_m();
    let cols = ((size / step).ceil() as usize).max(2);
    let rows = cols;
    let mut dist = vec![f32::MAX / 4.0; cols * rows];
    for j in 0..rows {
        for i in 0..cols {
            let x = (i as f32 + 0.5) * step;
            let z = (j as f32 + 0.5) * step;
            if w.height.sample(x, z) >= sea {
                dist[j * cols + i] = 0.0;
            }
        }
    }
    let diag = step * std::f32::consts::SQRT_2;
    for j in 0..rows {
        for i in 0..cols {
            let k = j * cols + i;
            let mut d = dist[k];
            if i > 0 { d = d.min(dist[k - 1] + step); }
            if j > 0 { d = d.min(dist[k - cols] + step); }
            if i > 0 && j > 0 { d = d.min(dist[k - cols - 1] + diag); }
            if i + 1 < cols && j > 0 { d = d.min(dist[k - cols + 1] + diag); }
            dist[k] = d;
        }
    }
    for j in (0..rows).rev() {
        for i in (0..cols).rev() {
            let k = j * cols + i;
            let mut d = dist[k];
            if i + 1 < cols { d = d.min(dist[k + 1] + step); }
            if j + 1 < rows { d = d.min(dist[k + cols] + step); }
            if i + 1 < cols && j + 1 < rows { d = d.min(dist[k + cols + 1] + diag); }
            if i > 0 && j + 1 < rows { d = d.min(dist[k + cols - 1] + diag); }
            dist[k] = d;
        }
    }
    (cols, rows, dist)
}

// ---------------------------------------------------------------- main build

pub fn build(w: &mut World, g: &SeaIceGen, area: Option<&PolygonIndex>, bounds: Option<[f32; 4]>, job: &Job) -> Result<Vec<Obj>> {
    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(8297) ^ 17);
    let n_lead = Perlin::new(g.seed.wrapping_add(41));
    let n_warp = Perlin::new(g.seed.wrapping_add(97));

    let sea = w.meta.sea_level;
    let ice_y = sea + g.sea_level_offset;
    let size = w.meta.size_m();
    let max_reach = (g.fast_ice_width + g.pack_ice_width).max(120.0);

    job.stage("Analyzing shoreline and harbor clearance");
    let d_step = (size / 256.0).clamp(8.0, 24.0);
    let (d_cols, d_rows, d_grid) = sea_distance_from_land(w, sea, d_step);
    let dist_shore = |x: f32, z: f32| -> f32 {
        let i = ((x / d_step) as usize).min(d_cols - 1);
        let j = ((z / d_step) as usize).min(d_rows - 1);
        d_grid[j * d_cols + i]
    };

    // Collect existing piers, ships, boats and bridges for harbor exclusion.
    let mut harbors: Vec<(f32, f32)> = Vec::new();
    if g.harbor_clearance > 1.0 {
        w.objects.iter().for_each(|(_, o)| {
            let p = w.objects.model_path(o).to_ascii_lowercase();
            if p.contains("pier") || p.contains("harbour") || p.contains("harbor") || p.contains("ship_") || p.contains("boat_") || p.contains("submarine") || p.contains("bridge") {
                harbors.push((o.x, o.z));
            }
        });
    }
    let in_harbor = |x: f32, z: f32, extra: f32| -> bool {
        let r = g.harbor_clearance + extra;
        let r2 = r * r;
        harbors.iter().any(|&(hx, hz)| {
            let dx = x - hx;
            let dz = z - hz;
            dx * dx + dz * dz < r2
        })
    };
    let in_area = |x: f32, z: f32| area.is_none_or(|a| a.contains(x, z));

    let [bx0, bz0, bx1, bz1] = bounds.unwrap_or([0.0, 0.0, size, size]);
    let (x0, z0, x1, z1) = (bx0.max(0.0), bz0.max(0.0), bx1.min(size), bz1.min(size));

    let mut out = Vec::new();
    let mut occupied: HashSet<(i32, i32)> = HashSet::new();
    let mut floe_grid = FloeGrid::new(36.0);

    // 1. Zone 1: Fast Ice on exact 49.4 m grid.
    if g.fast_ice_width > 5.0 {
        job.stage("Laying fast-ice coastal shelf");
        let gx0 = (x0 / FAST_ICE_STEP).floor() as i32;
        let gx1 = (x1 / FAST_ICE_STEP).ceil() as i32;
        let gz0 = (z0 / FAST_ICE_STEP).floor() as i32;
        let gz1 = (z1 / FAST_ICE_STEP).ceil() as i32;
        for iz in gz0..=gz1 {
            for ix in gx0..=gx1 {
                let cx = ix as f32 * FAST_ICE_STEP;
                let cz = iz as f32 * FAST_ICE_STEP;
                if cx < 0.0 || cz < 0.0 || cx > size || cz > size || !in_area(cx, cz) || in_harbor(cx, cz, 8.0) {
                    continue;
                }
                let depth = sea - w.height.sample(cx, cz);
                let ds = dist_shore(cx, cz);
                let warp = 0.72 + (n_warp.fbm(cx / 180.0, cz / 180.0, 2, 0.5, 2.0) * 0.5 + 0.5) * 0.55;
                if depth > -0.25 && ds > 0.0 && ds <= g.fast_ice_width * warp {
                    occupied.insert((ix, iz));
                }
            }
        }
        let m_box = w.objects.intern(ICE_BOX_50);
        let m_sq = w.objects.intern(ICE_SQ_50);
        let m_t1 = w.objects.intern(ICE_TRI_1);
        let m_t2 = w.objects.intern(ICE_TRI_2);
        for &(ix, iz) in &occupied {
            let n = occupied.contains(&(ix, iz + 1));
            let s = occupied.contains(&(ix, iz - 1));
            let e = occupied.contains(&(ix + 1, iz));
            let ww = occupied.contains(&(ix - 1, iz));
            let cnt = u8::from(n) + u8::from(s) + u8::from(e) + u8::from(ww);
            let (model, yaw) = match cnt {
                4 => (m_box, 0.0),
                3 => (m_sq, 0.0),
                2 if n && e => (m_t1, 225.0),
                2 if e && s => (m_t1, 315.0),
                2 if s && ww => (m_t1, 45.0),
                2 if ww && n => (m_t1, 135.0),
                2 => (m_sq, 0.0),
                _ => (m_t2, if s { 0.0 } else if n { 180.0 } else if ww { 90.0 } else { 270.0 }),
            };
            let cx = ix as f32 * FAST_ICE_STEP;
            let cz = iz as f32 * FAST_ICE_STEP;
            out.push(Obj {
                x: cx,
                z: cz,
                elevation: ice_y,
                yaw,
                pitch: 0.0,
                roll: 0.0,
                scale: 1.0,
                model,
                flags: FLAG_ABSOLUTE,
            });
            floe_grid.insert(cx, cz, 26.0);
        }
    }

    job.check()?;

    // 2. Zone 2: Optional navigable stepping-stone bridge across a short strait inside the area.
    if g.navigable_bridges {
        job.stage("Building navigable ice bridge");
        let mut shore_pts: Vec<[f32; 2]> = Vec::new();
        let scan = ((x1 - x0).max(z1 - z0) / 28.0).clamp(16.0, 48.0);
        let mut z = z0 + scan;
        while z < z1 - scan && shore_pts.len() < 400 {
            let mut x = x0 + scan;
            while x < x1 - scan && shore_pts.len() < 400 {
                let h = w.height.sample(x, z);
                if h >= sea && h < sea + 5.0 && dist_shore(x + scan, z) > 10.0 && in_area(x, z) && !in_harbor(x, z, 0.0) {
                    shore_pts.push([x, z]);
                }
                x += scan;
            }
            z += scan;
        }
        let mut best_pair: Option<([f32; 2], [f32; 2], f32)> = None;
        for i in 0..shore_pts.len() {
            for j in (i + 1)..shore_pts.len() {
                let (a, b) = (shore_pts[i], shore_pts[j]);
                let d = (a[0] - b[0]).hypot(a[1] - b[1]);
                if !(80.0..=450.0).contains(&d) {
                    continue;
                }
                // Midpoint must be open water so this actually bridges a strait.
                let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                if sea - w.height.sample(mid[0], mid[1]) < g.min_water_depth {
                    continue;
                }
                if best_pair.is_none_or(|bp| d < bp.2) {
                    best_pair = Some((a, b, d));
                }
            }
        }
        if let Some((a, b, total)) = best_pair {
            let dir = [(b[0] - a[0]) / total, (b[1] - a[1]) / total];
            let mut cur = 12.0;
            while cur < total - 12.0 {
                let t = cur / total;
                let sway = (t * TAU * 0.9).sin() * 14.0;
                let bx = a[0] + dir[0] * cur - dir[1] * sway;
                let bz = a[1] + dir[1] * cur + dir[0] * sway;
                let (path, r) = ICE_PIECES[rng.gen_range(0..6)];
                if sea - w.height.sample(bx, bz) >= 0.4 && !in_harbor(bx, bz, 0.0) && !floe_grid.hits(bx, bz, r, 0.72) {
                    let mid = w.objects.intern(path);
                    out.push(Obj {
                        x: bx,
                        z: bz,
                        elevation: ice_y,
                        yaw: rng.gen_range(0.0..360.0),
                        pitch: 0.0,
                        roll: 0.0,
                        scale: 1.0,
                        model: mid,
                        flags: FLAG_ABSOLUTE,
                    });
                    floe_grid.insert(bx, bz, r);
                }
                cur += r * 1.9 + (g.max_jump_m - 0.6).clamp(0.9, 2.5);
            }
        }
    }

    job.check()?;
    job.stage("Scattering pack ice and drift floes");

    // 3. Zone 3 & 4: Pack ice with wind-aligned leads + sparse drift floes.
    let (sd, cd) = g.drift_angle.to_radians().sin_cos();
    let span_area = (x1 - x0).max(1.0) * (z1 - z0).max(1.0);
    let attempts = ((span_area / 320.0) * (0.4 + g.coverage)).clamp(400.0, 22_000.0) as usize;
    let smin = g.scale_min.clamp(0.5, 1.5);
    let smax = g.scale_max.clamp(smin, 1.8);
    let mut wreck_candidates: Vec<(f32, f32)> = Vec::new();

    for i in 0..attempts {
        if i % 512 == 0 {
            job.check()?;
            job.set_progress(i as f32 / attempts as f32);
        }
        let x = rng.gen_range(x0..=x1);
        let z = rng.gen_range(z0..=z1);
        if !in_area(x, z) || in_harbor(x, z, 0.0) {
            continue;
        }
        let depth = sea - w.height.sample(x, z);
        if depth < g.min_water_depth {
            continue;
        }
        let ix = (x / FAST_ICE_STEP).round() as i32;
        let iz = (z / FAST_ICE_STEP).round() as i32;
        if occupied.contains(&(ix, iz)) {
            continue;
        }
        let ds = dist_shore(x, z);
        let is_drift = ds > max_reach;
        if is_drift && rng.gen::<f32>() > 0.14 * g.coverage {
            continue;
        }

        // Domain-warped elongated noise for open leads.
        let wx = x + n_warp.fbm(x / 160.0, z / 160.0, 2, 0.5, 2.0) * 55.0;
        let wz = z + n_warp.fbm(x / 160.0 + 9.0, z / 160.0 - 7.0, 2, 0.5, 2.0) * 55.0;
        let along = wx * cd + wz * sd;
        let across = -wx * sd + wz * cd;
        let lead_val = n_lead.fbm(along / 260.0, across / 75.0, 3, 0.5, 2.0) * 0.5 + 0.5;
        let thresh = (1.0 - g.coverage) * 0.55 + g.lead_intensity * 0.28;
        if !is_drift && lead_val < thresh {
            continue;
        }

        let (path, base_r) = if is_drift {
            ICE_PIECES[rng.gen_range(4..ICE_PIECES.len())]
        } else {
            ICE_PIECES[rng.gen_range(0..ICE_PIECES.len())]
        };
        let scale = rng.gen_range(smin..=smax) * if is_drift { 0.85 } else { 1.0 };
        let r = base_r * scale;

        // 5-point depth check so floes never rest on dry shoreline.
        if sea - w.height.sample(x + r, z) < g.min_water_depth * 0.5
            || sea - w.height.sample(x - r, z) < g.min_water_depth * 0.5
            || sea - w.height.sample(x, z + r) < g.min_water_depth * 0.5
            || sea - w.height.sample(x, z - r) < g.min_water_depth * 0.5
        {
            continue;
        }
        if floe_grid.hits(x, z, r, 0.88) {
            continue;
        }

        let mid = w.objects.intern(path);
        let tilt = g.tilt_deg.clamp(0.0, 6.0);
        out.push(Obj {
            x,
            z,
            elevation: ice_y + rng.gen_range(-0.08..0.08),
            yaw: rng.gen_range(0.0..360.0),
            pitch: rng.gen_range(-tilt..tilt),
            roll: rng.gen_range(-tilt..tilt),
            scale,
            model: mid,
            flags: FLAG_ABSOLUTE,
        });
        floe_grid.insert(x, z, r);
        if !is_drift && r > 10.5 {
            wreck_candidates.push((x, z));
        }
    }

    // 4. Optional stranded boat wrecks on larger floes.
    let n_wrecks = (g.poi_wrecks.clamp(0.0, 1.0) * 4.0).round() as usize;
    let mut placed_wrecks: Vec<(f32, f32)> = Vec::new();
    for i in 0..n_wrecks {
        if wreck_candidates.is_empty() {
            break;
        }
        let (wx, wz) = wreck_candidates[rng.gen_range(0..wreck_candidates.len())];
        if placed_wrecks.iter().any(|&(px, pz)| (px - wx).hypot(pz - wz) < 95.0) {
            continue;
        }
        let wm = w.objects.intern(if i == 0 { WRECK_PATROL_BOAT } else { WRECK_SMALL_BOAT });
        out.push(Obj {
            x: wx,
            z: wz,
            elevation: ice_y + 0.85,
            yaw: rng.gen_range(0.0..360.0),
            pitch: rng.gen_range(-2.0..2.0),
            roll: rng.gen_range(-4.0..4.0),
            scale: 1.0,
            model: wm,
            flags: FLAG_ABSOLUTE,
        });
        placed_wrecks.push((wx, wz));
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    fn coastal_world() -> World {
        let mut w = World::new(WorldMeta::new("ice_test", 128, 8.0), 50.0);
        w.meta.sea_level = 50.0;
        // Southern strip is land (elev 56), northern bulk is sea (elev 35..49).
        for j in 0..w.height.rows {
            for i in 0..w.height.cols {
                let z = j as f32 * w.height.cell;
                let h = if z < 200.0 { 56.0 } else { 49.0 - (z - 200.0) * 0.02 };
                w.height.data[j * w.height.cols + i] = h;
                w.base.data[j * w.height.cols + i] = h;
            }
        }
        w
    }

    #[test]
    fn all_floes_use_flag_absolute_and_stay_over_water() {
        let mut w = coastal_world();
        let g = SeaIceGen::preset(SeaIcePreset::CoastalShelf);
        let objs = build(&mut w, &g, None, None, &Job::default()).unwrap();
        assert!(!objs.is_empty());
        for o in &objs {
            assert_ne!(o.flags & FLAG_ABSOLUTE, 0, "ice must use FLAG_ABSOLUTE");
            let depth = w.meta.sea_level - w.height.sample(o.x, o.z);
            assert!(depth > -0.3, "ice stranded on dry land at {},{} depth={depth}", o.x, o.z);
        }
    }

    #[test]
    fn harbor_clearance_keeps_ice_away_from_piers() {
        let mut w = coastal_world();
        let pier = w.objects.intern(r"dz\structures_sakhal\industrial\harbour\pier_concrete5_20m.p3d");
        w.objects.insert(Obj { x: 500.0, z: 260.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: pier, flags: 0 });
        let g = SeaIceGen { harbor_clearance: 55.0, ..SeaIceGen::preset(SeaIcePreset::CoastalShelf) };
        let objs = build(&mut w, &g, None, None, &Job::default()).unwrap();
        assert!(!objs.is_empty());
        for o in &objs {
            let d = (o.x - 500.0).hypot(o.z - 260.0);
            assert!(d >= 54.0, "ice placed too close to pier: {d} m");
        }
    }
}
