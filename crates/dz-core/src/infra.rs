//! Cableway and ski lift generator built exclusively from ready-made vanilla DayZ models
//! (`P:\DZ\structures\specific\skilift\*` and `P:\DZ\structures\specific\cableway\*`).
//!
//! Model axes and heights are matched to the real vanilla ODOL models on `P:\`.

use crate::model_info::ModelDb;
use crate::objects::{Obj, FLAG_ABSOLUTE};
use crate::world::World;
use serde::{Deserialize, Serialize};

fn place_on_ground(w: &mut World, model: &str, x: f32, z: f32, yaw: f32, pitch: f32, roll: f32, elev_offset: f32) -> Obj {
    let m = w.objects.intern(model);
    Obj {
        x,
        z,
        elevation: elev_offset,
        yaw: yaw.rem_euclid(360.0),
        pitch,
        roll,
        scale: 1.0,
        model: m,
        flags: 0,
    }
}

fn place_absolute(w: &mut World, model: &str, x: f32, y: f32, z: f32, yaw: f32, pitch: f32, roll: f32) -> Obj {
    let m = w.objects.intern(model);
    Obj {
        x,
        z,
        elevation: y,
        yaw: yaw.rem_euclid(360.0),
        pitch,
        roll,
        scale: 1.0,
        model: m,
        flags: FLAG_ABSOLUTE,
    }
}

/// Converts a forward slope angle (`slope_deg > 0` = climbing along polyline forward direction)
/// into `(pitch, roll)` for `objects::rotation(base_yaw + yaw_rot, pitch, roll, 1.0)`.
fn slope_tilt(slope_deg: f32, yaw_rot: f32) -> (f32, f32) {
    let r = yaw_rot.rem_euclid(360.0);
    if (r - 90.0).abs() < 15.0 {
        (0.0, -slope_deg)
    } else if (r - 270.0).abs() < 15.0 {
        (0.0, slope_deg)
    } else if (r - 180.0).abs() < 15.0 {
        (slope_deg, 0.0)
    } else {
        (-slope_deg, 0.0)
    }
}

/// Resamples a polyline into evenly spaced points `(x, z, heading_x, heading_z, arc_s)`.
fn sample_polyline(pts: &[[f32; 2]], step: f32) -> Vec<(f32, f32, f32, f32, f32)> {
    if pts.len() < 2 || step <= 0.1 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut arc = 0.0f32;
    let mut carry = 0.0f32;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let dx = b[0] - a[0];
        let dz = b[1] - a[1];
        let seg = dx.hypot(dz);
        if seg < 1e-3 {
            continue;
        }
        let (hx, hz) = (dx / seg, dz / seg);
        let mut d = carry;
        while d <= seg {
            out.push((a[0] + hx * d, a[1] + hz * d, hx, hz, arc + d));
            d += step;
        }
        carry = d - seg;
        arc += seg;
    }
    out
}

fn polyline_length(pts: &[[f32; 2]]) -> f32 {
    pts.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CablewayStyle {
    #[default]
    SkiLift,
    Cableway,
}

impl CablewayStyle {
    pub const ALL: [CablewayStyle; 2] = [CablewayStyle::SkiLift, CablewayStyle::Cableway];
    pub fn name(self) -> &'static str {
        match self {
            CablewayStyle::SkiLift => "Ski lift",
            CablewayStyle::Cableway => "Industrial cableway",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CablewayGen {
    pub style: CablewayStyle,
    /// Distance between intermediate support towers, m.
    pub tower_spacing: f32,
    /// Span rope models between consecutive towers, pitched to match the slope.
    pub place_ropes: bool,
    /// Hang carts along the rope (cableway style).
    pub place_carts: bool,
    /// Distance between hanging carts, m.
    pub cart_spacing: f32,
    pub seed: u32,
}

impl Default for CablewayGen {
    fn default() -> Self {
        Self {
            style: CablewayStyle::SkiLift,
            tower_spacing: 40.0,
            place_ropes: true,
            place_carts: true,
            cart_spacing: 28.0,
            seed: 1,
        }
    }
}

pub fn generate_cableway(w: &mut World, _db: &ModelDb, lines: &[Vec<[f32; 2]>], g: &CablewayGen) -> Vec<Obj> {
    let mut out = Vec::new();
    // Exact ODOL axes & heights from P:\DZ\structures\specific\skilift & cableway:
    // - Skilift_Tower_Start: width 3.09 m (X), line along Z (rot 0°)
    // - Skilift_Tower_Middle: crossarm 2.24 m along Z, line along X -> rot = 90°
    // - Skilift_Tower_End: wheel 8.15 m along X, line along Z (rot 0°)
    // - Skilift_Rope_Middle: 20.0 m along X (rot 90°), rope already at local y = 4.06 m (origin at ground)
    // - Cableway_Base: 18.14 m along Z (rot 0°), Cableway_Tower: rot 0°
    // - Cableway_Rope: 54.0 m along +X (starts at x=0, rot 270°), rope already at local y = 9.25 m (origin at ground)
    let spacing = match g.style {
        CablewayStyle::SkiLift => (g.tower_spacing.clamp(20.0, 80.0) / 20.0).round().max(1.0) * 20.0,
        CablewayStyle::Cableway => g.tower_spacing.clamp(20.0, 90.0),
    };
    for (li, line) in lines.iter().enumerate() {
        if line.len() < 2 {
            continue;
        }
        let mut towers = sample_polyline(line, spacing);
        if let Some(&last) = line.last() {
            let prev = line[line.len() - 2];
            let dx = last[0] - prev[0];
            let dz = last[1] - prev[1];
            let len = dx.hypot(dz).max(1e-4);
            let add_end = towers.last().is_none_or(|t| (t.0 - last[0]).hypot(t.1 - last[1]) > spacing * 0.35);
            if add_end {
                towers.push((last[0], last[1], dx / len, dz / len, polyline_length(line)));
            }
        }
        if towers.len() < 2 {
            continue;
        }
        let (start_m, mid_flat, mid_slope, mid_rot, end_m, rope_m, rope_step, rope_rot, cart_y_off) = match g.style {
            CablewayStyle::SkiLift => (
                "dz\\structures\\specific\\skilift\\skilift_tower_start.p3d",
                "dz\\structures\\specific\\skilift\\skilift_tower_middle.p3d",
                "dz\\structures\\specific\\skilift\\skilift_tower_middle_slope.p3d",
                90.0f32,
                "dz\\structures\\specific\\skilift\\skilift_tower_end.p3d",
                "dz\\structures\\specific\\skilift\\skilift_rope_middle.p3d",
                20.0f32,
                90.0f32,
                3.5f32,
            ),
            CablewayStyle::Cableway => (
                "dz\\structures\\specific\\cableway\\cableway_base.p3d",
                "dz\\structures\\specific\\cableway\\cableway_tower.p3d",
                "dz\\structures\\specific\\cableway\\cableway_tower_slope.p3d",
                0.0f32,
                "dz\\structures\\specific\\cableway\\cableway_base.p3d",
                "dz\\structures\\specific\\cableway\\cableway_rope.p3d",
                54.0f32,
                270.0f32,
                8.2f32,
            ),
        };
        let n = towers.len();
        for (i, &(x, z, hx, hz, _)) in towers.iter().enumerate() {
            let yaw = hx.atan2(hz).to_degrees();
            let (model, rot) = if i == 0 {
                (start_m, 0.0)
            } else if i + 1 == n {
                (end_m, if g.style == CablewayStyle::Cableway { 180.0 } else { 0.0 })
            } else {
                let y_prev = w.height.sample(towers[i - 1].0, towers[i - 1].1);
                let y_next = w.height.sample(towers[i + 1].0, towers[i + 1].1);
                let dist = (towers[i + 1].0 - towers[i - 1].0).hypot(towers[i + 1].1 - towers[i - 1].1).max(1.0);
                let m = if (y_next - y_prev).abs() / dist > 0.10 { mid_slope } else { mid_flat };
                (m, mid_rot)
            };
            out.push(place_on_ground(w, model, x, z, yaw + rot, 0.0, 0.0, 0.0));
        }

        if g.place_ropes || (g.place_carts && g.style == CablewayStyle::Cableway) {
            let carts = [
                "dz\\structures\\specific\\cableway\\cableway_cart.p3d",
                "dz\\structures\\specific\\cableway\\cableway_cart2.p3d",
                "dz\\structures\\specific\\cableway\\cableway_cart3.p3d",
            ];
            for (seg_i, pair) in towers.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let dx = b.0 - a.0;
                let dz = b.1 - a.1;
                let dist = dx.hypot(dz).max(1.0);
                let ya = w.height.sample(a.0, a.1);
                let yb = w.height.sample(b.0, b.1);
                let slope_deg = ((yb - ya) / dist).atan().to_degrees().clamp(-35.0, 35.0);
                let yaw = dx.atan2(dz).to_degrees();
                if g.place_ropes {
                    let (pitch, roll) = slope_tilt(slope_deg, rope_rot);
                    let count = (dist / rope_step).ceil().max(1.0) as usize;
                    for k in 0..count {
                        let t = if g.style == CablewayStyle::Cableway {
                            k as f32 / count as f32
                        } else {
                            (k as f32 + 0.5) / count as f32
                        };
                        out.push(place_absolute(w, rope_m, a.0 + dx * t, ya + (yb - ya) * t, a.1 + dz * t, yaw + rope_rot, pitch, roll));
                    }
                }
                if g.place_carts && g.style == CablewayStyle::Cableway && g.cart_spacing >= 8.0 {
                    let count = (dist / g.cart_spacing).floor() as usize;
                    for k in 0..count {
                        let t = (k as f32 + 0.5) / (count.max(1) as f32);
                        let cm = carts[(seg_i + k + li) % carts.len()];
                        out.push(place_absolute(w, cm, a.0 + dx * t, ya + (yb - ya) * t + cart_y_off, a.1 + dz * t, yaw, 0.0, 0.0));
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    #[test]
    fn cableway_generator_places_towers_ropes_and_carts() {
        let mut w = World::new(WorldMeta::new("InfraTest", 64, 4.0), 15.0);
        let db = ModelDb::new("");
        let lines = vec![vec![[20.0, 40.0], [180.0, 40.0]]];
        let g = CablewayGen { style: CablewayStyle::Cableway, ..Default::default() };
        let objs = generate_cableway(&mut w, &db, &lines, &g);
        assert!(objs.iter().any(|o| w.objects.model_path(o).contains("cableway_base")));
        assert!(objs.iter().any(|o| w.objects.model_path(o).contains("cableway_rope")));
        assert!(objs.iter().any(|o| w.objects.model_path(o).contains("cableway_cart")));
    }
}
