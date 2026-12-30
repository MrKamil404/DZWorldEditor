//! Places size-dependent railway stations, platforms, freight yards, optional city sidings,
//! telegraph poles, signals, road crossing slabs and barriers along built railway tracks.
use super::{RailSurvey, RailwaysGen, StationPlan};
use crate::model_info::ModelDb;
use crate::objects::Obj;
use crate::road_net::rail::RailSpec;
use crate::town::TownSize;
use crate::world::{ModMode, ModShape, TerrainModifier};

/// Vanilla crossing slab used where railways intersect classic `w.routes` roads.
const CROSSING_BLOCK: &str = r"dz\structures\rail\misc\rail_crossing_block_10.p3d";

/// A built stretch of track on the ground (outside bridges and tunnels).
#[derive(Clone, Debug)]
pub struct GroundTrack {
    pub points: Vec<[f32; 2]>,
}

/// Placed station and line-side detail objects, optional pad flatteners, and optional city sidings.
#[derive(Default)]
pub struct StationBuild {
    /// `(model_path, Obj)` pairs ready to be interned into `w.objects`.
    pub objects: Vec<(String, Obj)>,
    /// Optional flat pads under station buildings and platforms.
    pub pads: Vec<TerrainModifier>,
    /// Parallel siding polylines (mainly at cities) to be laid into `RoadNet`.
    pub sidings: Vec<Vec<[f32; 2]>>,
    /// Centres and radii of placed stations so open-line poles/signals stay clear of them.
    pub station_zones: Vec<([f32; 2], f32)>,
}

/// Horizontal axis and dimensions measured from `ModelDb`.
#[derive(Clone, Copy, Debug)]
struct ModelMetrics {
    /// True when the model's long axis is local X (`lx >= lz`).
    along_x: bool,
    /// Extent along the long axis (parallel to the track), m.
    length: f32,
    /// Extent across the short axis (perpendicular to the track), m.
    depth: f32,
    /// Local offset along the model's depth axis to its bounding-box centre.
    center_x: f32,
    center_z: f32,
    /// Vertical contact rest offset (`info.contact_y`).
    rest: f32,
}

impl ModelMetrics {
    fn of(db: &ModelDb, path: &str, fallback_len: f32, fallback_depth: f32) -> Self {
        let info = db.get(path);
        if !info.known {
            return Self {
                along_x: true,
                length: fallback_len,
                depth: fallback_depth,
                center_x: 0.0,
                center_z: 0.0,
                rest: 0.0,
            };
        }
        let lx = (info.max[0] - info.min[0]).max(0.2);
        let lz = (info.max[2] - info.min[2]).max(0.2);
        let along_x = lx >= lz;
        Self {
            along_x,
            length: lx.max(lz),
            depth: lx.min(lz),
            center_x: (info.min[0] + info.max[0]) * 0.5,
            center_z: (info.min[2] + info.max[2]) * 0.5,
            rest: if info.contact_count > 0 { info.contact_y } else { 0.0 },
        }
    }

    /// Yaw (degrees) that aligns the model's long axis parallel to `dir` on `side`
    /// (`+1.0` = left of `dir`, `-1.0` = right of `dir`).
    fn yaw_along(self, dir: [f32; 2], side: f32) -> f32 {
        let base = (-dir[1]).atan2(dir[0]).to_degrees();
        let axis_turn = if self.along_x { 0.0 } else { 90.0 };
        base + axis_turn + if side > 0.0 { 0.0 } else { 180.0 }
    }

    /// Places the model so its horizontal bounding-box centre lies at `(x, z)`.
    fn obj_centered(self, x: f32, z: f32, yaw_deg: f32, extra_elev: f32) -> Obj {
        let (sin_y, cos_y) = yaw_deg.to_radians().sin_cos();
        // Rotate local BB centre by yaw (DayZ clockwise-from-north convention matching renderer).
        let ox = self.center_x * cos_y + self.center_z * sin_y;
        let oz = -self.center_x * sin_y + self.center_z * cos_y;
        Obj {
            x: x - ox,
            z: z - oz,
            elevation: -self.rest + extra_elev,
            yaw: yaw_deg.rem_euclid(360.0),
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            model: 0,
            flags: 0,
        }
    }
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn length(line: &[[f32; 2]]) -> f32 {
    line.windows(2).map(|s| dist(s[0], s[1])).sum()
}

fn sample_along(line: &[[f32; 2]], s: f32) -> ([f32; 2], [f32; 2]) {
    let total = length(line);
    let target = s.clamp(0.0, total);
    let mut acc = 0.0;
    for w in line.windows(2) {
        let len = dist(w[0], w[1]);
        if len < 1e-4 {
            continue;
        }
        let dir = [(w[1][0] - w[0][0]) / len, (w[1][1] - w[0][1]) / len];
        if acc + len >= target {
            let t = target - acc;
            return ([w[0][0] + dir[0] * t, w[0][1] + dir[1] * t], dir);
        }
        acc += len;
    }
    let last = line.last().copied().unwrap_or([0.0, 0.0]);
    let prev = line.get(line.len().saturating_sub(2)).copied().unwrap_or([last[0] + 1.0, last[1]]);
    let len = dist(prev, last).max(1e-4);
    (last, [(last[0] - prev[0]) / len, (last[1] - prev[1]) / len])
}

/// Estimates how straight the track is around arc-length `s` over `half_len` on each side.
fn straightness(line: &[[f32; 2]], s: f32, half_len: f32) -> f32 {
    let (a, _) = sample_along(line, s - half_len);
    let (b, _) = sample_along(line, s + half_len);
    let chord = dist(a, b);
    (chord / (half_len * 2.0).max(1.0)).clamp(0.0, 1.0)
}

/// True when `p` is at least `min_clear` metres away from every built track segment.
fn clear_of_all_tracks(tracks: &[GroundTrack], p: [f32; 2], min_clear: f32) -> bool {
    tracks.iter().all(|tr| {
        tr.points
            .windows(2)
            .all(|w| crate::footprint::to_segment(p, w[0], w[1]).0 >= min_clear)
    })
}

/// True when `p` is at least `min_clear` metres away from existing track polylines outside the
/// owner track `owner_idx` (used for objects that intentionally sit tightly alongside `owner_idx`).
fn clear_of_other_tracks(tracks: &[GroundTrack], owner_idx: usize, p: [f32; 2], min_clear: f32) -> bool {
    tracks.iter().enumerate().all(|(i, tr)| {
        i == owner_idx
            || tr
                .points
                .windows(2)
                .all(|w| crate::footprint::to_segment(p, w[0], w[1]).0 >= min_clear)
    })
}

/// Builds a ground-seated `Obj` at `(x, z)` using `ModelDb` contact height when known.
fn place_obj(db: &ModelDb, path: &str, x: f32, z: f32, yaw: f32) -> (String, Obj) {
    let m = ModelMetrics::of(db, path, 4.0, 4.0);
    (path.to_string(), m.obj_centered(x, z, yaw, 0.0))
}

/// Finds the best station spot along any ground track near `sp`.
fn find_station_spot(
    tracks: &[GroundTrack],
    sp: &StationPlan,
    s: &RailSurvey,
    plat_len: f32,
) -> Option<(usize, f32, [f32; 2], [f32; 2], f32)> {
    let search_r = sp.radius.max(220.0) + 140.0;
    let half = (plat_len * 0.5).max(16.0);
    let mut best: Option<(f32, usize, f32, [f32; 2], [f32; 2], f32)> = None;
    for (ti, tr) in tracks.iter().enumerate() {
        let len = length(&tr.points);
        if len < plat_len + 16.0 {
            continue;
        }
        let step = 10.0f32;
        let mut at = half + 6.0;
        while at <= len - half - 6.0 {
            let (p, dir) = sample_along(&tr.points, at);
            let d = dist(p, sp.pos);
            if d <= search_r {
                let st = straightness(&tr.points, at, half);
                if st >= 0.92 {
                    let slope = s.height.slope(p[0], p[1]);
                    let dry = s.height.sample(p[0], p[1]) >= s.sea + 0.5 && !s.water.contains(p[0], p[1]);
                    if dry {
                        let left_n = [-dir[1], dir[0]];
                        let check_side = |side: f32| {
                            let sx = p[0] + left_n[0] * side * 14.0;
                            let sz = p[1] + left_n[1] * side * 14.0;
                            let sdry = s.height.sample(sx, sz) >= s.sea + 0.5 && !s.water.contains(sx, sz);
                            let sslope = s.height.slope(sx, sz);
                            let to_center = dist([sx, sz], sp.center);
                            let road_pen = if s.roads.iter().any(|r| {
                                crate::gen::nearest_along(&r.line, [sx, sz])
                                    .is_some_and(|(rd, ..)| rd < r.half + 10.0)
                            }) {
                                40.0
                            } else {
                                0.0
                            };
                            let bldg_pen = s
                                .buildings
                                .iter()
                                .filter(|(bp, br)| dist(*bp, [sx, sz]) < br + 12.0)
                                .count() as f32
                                * 18.0;
                            let other_track_pen = if clear_of_other_tracks(tracks, ti, [sx, sz], 12.0) {
                                0.0
                            } else {
                                120.0
                            };
                            (if sdry { 0.0 } else { 100.0 })
                                + sslope * 2.0
                                + to_center * 0.04
                                + road_pen
                                + bldg_pen
                                + other_track_pen
                        };
                        let (lscore, rscore) = (check_side(1.0), check_side(-1.0));
                        let (side, side_pen) = if lscore <= rscore { (1.0, lscore) } else { (-1.0, rscore) };
                        let score = d * 0.35 + (1.0 - st) * 500.0 + slope * 4.0 + side_pen;
                        if best.is_none_or(|b| score < b.0) {
                            best = Some((score, ti, at, p, dir, side));
                        }
                    }
                }
            }
            at += step;
        }
    }
    best.map(|(_, ti, at, p, dir, side)| (ti, at, p, dir, side))
}

/// Builds a seamless straight platform from `platform_start` + `N × platform_segment` +
/// `platform_start` (flipped 180°), oriented parallel to the track. Returns `(plat_offset, plat_depth, total_len)`.
fn place_platform(
    out: &mut StationBuild,
    db: &ModelDb,
    g: &RailwaysGen,
    tracks: &[GroundTrack],
    owner_ti: usize,
    mid: [f32; 2],
    dir: [f32; 2],
    side: f32,
    length_m: f32,
    track_half: f32,
) -> (f32, f32, f32) {
    let m = &g.stations.models;
    let seg_m = ModelMetrics::of(db, &m.platform_segment, 10.0, 2.8);
    let start_m = ModelMetrics::of(db, &m.platform_start, 5.0, 2.8);
    // Slight 5 cm overlap prevents hairlines between consecutive slabs.
    let step = (seg_m.length - 0.05).max(1.5);
    let start_step = (start_m.length - 0.05).max(1.0);
    let plat_depth = seg_m.depth.max(start_m.depth).max(2.0);
    let plat_offset = g.stations.platform_offset_m.max(track_half + plat_depth * 0.5 + 0.3);

    let n_mid = ((length_m - start_step * 2.0) / step).round().max(1.0) as i32;
    let total = n_mid as f32 * step + start_step * 2.0;
    let n = [-dir[1] * side, dir[0] * side];

    let seg_yaw = seg_m.yaw_along(dir, side);
    let start_yaw = start_m.yaw_along(dir, side);

    let emit = |out: &mut StationBuild, path: &str, mm: ModelMetrics, along: f32, yaw: f32| {
        if path.is_empty() {
            return;
        }
        let x = mid[0] + dir[0] * along + n[0] * plat_offset;
        let z = mid[1] + dir[1] * along + n[1] * plat_offset;
        if clear_of_other_tracks(tracks, owner_ti, [x, z], track_half + plat_depth * 0.5 + 0.4) {
            out.objects.push((path.to_string(), mm.obj_centered(x, z, yaw, 0.0)));
        }
    };

    let start_off = n_mid as f32 * step * 0.5 + start_step * 0.5;
    emit(out, &m.platform_start, start_m, -start_off, start_yaw);
    emit(out, &m.platform_start, start_m, start_off, start_yaw + 180.0);
    for k in 0..n_mid {
        let along = (k as f32 - (n_mid - 1) as f32 * 0.5) * step;
        emit(out, &m.platform_segment, seg_m, along, seg_yaw);
    }
    (plat_offset, plat_depth, total)
}

/// Creates a soft rectangular terrain pad modifier under the station.
fn station_pad(s: &RailSurvey, center: [f32; 2], dir: [f32; 2], side: f32, half_along: f32, out_depth: f32) -> TerrainModifier {
    let n = [-dir[1] * side, dir[0] * side];
    let pad_center = [center[0] + n[0] * (out_depth * 0.5), center[1] + n[1] * (out_depth * 0.5)];
    let target = s.height.sample(center[0], center[1]);
    let yaw = (-dir[1]).atan2(dir[0]).to_degrees();
    TerrainModifier {
        id: crate::library::new_id(),
        name: "Station pad".into(),
        enabled: true,
        x: pad_center[0],
        z: pad_center[1],
        yaw,
        shape: ModShape::Rect { half_x: half_along, half_z: out_depth * 0.5 + 6.0 },
        mode: ModMode::Flatten,
        target: Some(target),
        amount: 0.0,
        falloff: 14.0,
        attached: None,
        follow: false,
    }
}

/// Builds stations for all connected settlements and returns placed objects, pads and sidings.
pub fn build_stations(
    s: &RailSurvey,
    db: &ModelDb,
    g: &RailwaysGen,
    plans: &[StationPlan],
    tracks: &[GroundTrack],
    ground_locked: bool,
) -> StationBuild {
    let mut out = StationBuild::default();
    if !g.stations.enabled {
        return out;
    }
    let m = &g.stations.models;
    let track_half = RailSpec::of(&g.family).ballast_bot_half as f32;

    for sp in plans {
        if !g.wants_station(sp.size) {
            continue;
        }
        let plat_len = match sp.size {
            TownSize::Hamlet => 25.0,
            TownSize::Village => g.stations.village_platform_m.max(20.0),
            TownSize::SmallTown => g.stations.town_platform_m.max(30.0),
            TownSize::City => g.stations.city_platform_m.max(40.0),
        };
        let Some((ti, _at, mid, dir, side)) = find_station_spot(tracks, sp, s, plat_len) else {
            continue;
        };
        let n = [-dir[1] * side, dir[0] * side];

        let (plat_offset, plat_depth, total_plat_len) =
            place_platform(&mut out, db, g, tracks, ti, mid, dir, side, plat_len, track_half);

        // Main station building positioned flush behind the platform.
        let main_model = match sp.size {
            TownSize::Hamlet => None,
            TownSize::Village | TownSize::SmallTown => Some(m.station_small.as_str()),
            TownSize::City => Some(m.station_big.as_str()),
        };
        let mut station_depth = 8.0f32;
        if let Some(model) = main_model.filter(|p| !p.is_empty()) {
            let sm = ModelMetrics::of(db, model, 18.0, 9.0);
            station_depth = sm.depth;
            let flush_off = plat_offset + plat_depth * 0.5 + sm.depth * 0.5 + 0.4;
            let st_off = flush_off.max(g.stations.station_offset_m);
            let sx = mid[0] + n[0] * st_off;
            let sz = mid[1] + n[1] * st_off;
            if clear_of_all_tracks(tracks, [sx, sz], track_half + sm.depth * 0.5 + 0.8) {
                let syaw = sm.yaw_along(dir, side);
                out.objects.push((model.to_string(), sm.obj_centered(sx, sz, syaw, 0.0)));
            }
        }

        // Freight warehouses and concrete loading ramp aligned parallel to the track.
        if g.stations.warehouses && matches!(sp.size, TownSize::SmallTown | TownSize::City) {
            let wh_m = ModelMetrics::of(db, &m.warehouse, 14.0, 8.0);
            let wh_off = (plat_offset + plat_depth * 0.5 + wh_m.depth * 0.5 + 0.8).max(g.stations.station_offset_m - 1.0);
            let wh_yaw = wh_m.yaw_along(dir, side);
            let freight_off = total_plat_len * 0.5 + wh_m.length * 0.5 + 6.0;
            if !m.warehouse.is_empty() {
                let wx = mid[0] + dir[0] * freight_off + n[0] * wh_off;
                let wz = mid[1] + dir[1] * freight_off + n[1] * wh_off;
                if s.height.sample(wx, wz) >= s.sea + 0.5
                    && clear_of_all_tracks(tracks, [wx, wz], track_half + wh_m.depth * 0.5 + 1.2)
                {
                    out.objects.push((m.warehouse.clone(), wh_m.obj_centered(wx, wz, wh_yaw, 0.0)));
                }
                if sp.size == TownSize::City {
                    let w2x = mid[0] + dir[0] * (freight_off + wh_m.length + 5.0) + n[0] * wh_off;
                    let w2z = mid[1] + dir[1] * (freight_off + wh_m.length + 5.0) + n[1] * wh_off;
                    if s.height.sample(w2x, w2z) >= s.sea + 0.5
                        && clear_of_all_tracks(tracks, [w2x, w2z], track_half + wh_m.depth * 0.5 + 1.2)
                    {
                        out.objects.push((m.warehouse.clone(), wh_m.obj_centered(w2x, w2z, wh_yaw, 0.0)));
                    }
                }
            }
            if !m.ramp.is_empty() {
                let rm = ModelMetrics::of(db, &m.ramp, 18.0, 5.0);
                let ramp_off = track_half + rm.depth * 0.5 + 1.0;
                let ramp_along = -(total_plat_len * 0.5 + rm.length * 0.5 + 4.0);
                let rx = mid[0] + dir[0] * ramp_along + n[0] * ramp_off;
                let rz = mid[1] + dir[1] * ramp_along + n[1] * ramp_off;
                if s.height.sample(rx, rz) >= s.sea + 0.5
                    && clear_of_all_tracks(tracks, [rx, rz], track_half + rm.depth * 0.5 + 0.5)
                {
                    let ryaw = rm.yaw_along(dir, side);
                    out.objects.push((m.ramp.clone(), rm.obj_centered(rx, rz, ryaw, 0.0)));
                }
            }
        }

        // Station approach signals (clear of ballast and sleepers).
        if g.stations.signals && !m.signal.is_empty() {
            let ends: &[f32] = match sp.size {
                TownSize::Hamlet => &[],
                TownSize::Village => &[1.0],
                TownSize::SmallTown | TownSize::City => &[-1.0, 1.0],
            };
            for &sign in ends {
                let along = sign * (total_plat_len * 0.5 + 18.0);
                let sig_side = -side * sign;
                let sn = [-dir[1] * sig_side, dir[0] * sig_side];
                let sx = mid[0] + dir[0] * along + sn[0] * 5.2;
                let sz = mid[1] + dir[1] * along + sn[1] * 5.2;
                if s.height.sample(sx, sz) >= s.sea + 0.3 && clear_of_all_tracks(tracks, [sx, sz], 4.5) {
                    let syaw = (-dir[1]).atan2(dir[0]).to_degrees() + if sign > 0.0 { 90.0 } else { -90.0 };
                    out.objects.push(place_obj(db, &m.signal, sx, sz, syaw));
                }
            }
        }

        // Parallel freight/passing siding at cities.
        if g.stations.sidings && sp.size == TownSize::City {
            let opp = -side;
            let sn = [-dir[1] * opp, dir[0] * opp];
            let siding_off = (track_half * 2.0 + 1.0).max(6.2);
            let half_siding = (total_plat_len * 0.55).clamp(45.0, 75.0);
            let a = [
                mid[0] - dir[0] * half_siding + sn[0] * siding_off,
                mid[1] - dir[1] * half_siding + sn[1] * siding_off,
            ];
            let b = [
                mid[0] + dir[0] * half_siding + sn[0] * siding_off,
                mid[1] + dir[1] * half_siding + sn[1] * siding_off,
            ];
            let dry_ok = (0..=4).all(|k| {
                let t = k as f32 / 4.0;
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                s.height.sample(p[0], p[1]) >= s.sea + 0.5
                    && !s.water.contains(p[0], p[1])
                    && clear_of_other_tracks(tracks, ti, p, track_half + 3.0)
            });
            if dry_ok {
                out.sidings.push(vec![a, b]);
                if g.game_parts && !m.buffer_stop.is_empty() {
                    let yaw_a = dir[1].atan2(dir[0]).to_degrees();
                    out.objects.push(place_obj(db, &m.buffer_stop, a[0], a[1], yaw_a + 180.0));
                    out.objects.push(place_obj(db, &m.buffer_stop, b[0], b[1], yaw_a));
                }
            }
        }

        // Gentle terrain pad under the station complex.
        if g.stations.flatten_pad && !ground_locked && sp.size != TownSize::Hamlet {
            let pad_half = total_plat_len * 0.5
                + if g.stations.warehouses && sp.size == TownSize::City {
                    52.0
                } else if g.stations.warehouses && sp.size == TownSize::SmallTown {
                    28.0
                } else {
                    10.0
                };
            let pad_depth = plat_offset + plat_depth + station_depth + 4.0;
            out.pads.push(station_pad(s, mid, dir, side, pad_half, pad_depth));
        }

        let zone_r = total_plat_len * 0.5 + 30.0;
        out.station_zones.push((mid, zone_r));
    }
    out
}

/// Places telegraph poles, open-line signals, classic-road crossing slabs and crossing barriers.
pub fn build_line_details(
    s: &RailSurvey,
    db: &ModelDb,
    g: &RailwaysGen,
    tracks: &[GroundTrack],
    out: &mut StationBuild,
) {
    let m = &g.stations.models;
    let in_station = |p: [f32; 2]| out.station_zones.iter().any(|(c, r)| dist(*c, p) < *r);
    let near_road = |p: [f32; 2], extra: f32| {
        s.roads
            .iter()
            .any(|r| crate::gen::nearest_along(&r.line, p).is_some_and(|(d, ..)| d < r.half + extra))
    };

    // Telegraph poles along open track.
    if g.stations.poles && g.stations.pole_spacing_m > 0.0 && !m.pole.is_empty() {
        let step = g.stations.pole_spacing_m.max(20.0);
        for tr in tracks {
            let len = length(&tr.points);
            let mut at = step * 0.5;
            while at < len - step * 0.25 {
                let (p, dir) = sample_along(&tr.points, at);
                let n = [-dir[1], dir[0]];
                let px = p[0] + n[0] * 6.5;
                let pz = p[1] + n[1] * 6.5;
                if !in_station([px, pz])
                    && !near_road([px, pz], 3.5)
                    && clear_of_all_tracks(tracks, [px, pz], 5.5)
                    && s.height.sample(px, pz) >= s.sea + 0.3
                    && !s.water.contains(px, pz)
                {
                    let yaw = (-dir[1]).atan2(dir[0]).to_degrees();
                    out.objects.push(place_obj(db, &m.pole, px, pz, yaw));
                }
                at += step;
            }
        }
    }

    // Open-line railway signals (clear of ballast).
    if g.stations.signals && g.stations.signal_spacing_m > 0.0 && !m.signal.is_empty() {
        let step = g.stations.signal_spacing_m.max(150.0);
        for tr in tracks {
            let len = length(&tr.points);
            let mut at = step * 0.5;
            while at < len - step * 0.25 {
                let (p, dir) = sample_along(&tr.points, at);
                let n = [dir[1], -dir[0]];
                let sx = p[0] + n[0] * 5.2;
                let sz = p[1] + n[1] * 5.2;
                if !in_station([sx, sz])
                    && !near_road([sx, sz], 4.5)
                    && clear_of_all_tracks(tracks, [sx, sz], 4.5)
                    && s.height.sample(sx, sz) >= s.sea + 0.3
                {
                    let yaw = (-dir[1]).atan2(dir[0]).to_degrees() + 90.0;
                    out.objects.push(place_obj(db, &m.signal, sx, sz, yaw));
                }
                at += step;
            }
        }
    }

    // Level crossing slabs (for classic `w.routes` roads) and crossing barriers (for all roads).
    if g.stations.crossings {
        let road_lines: Vec<Vec<[f32; 2]>> = s.roads.iter().map(|r| r.line.clone()).collect();
        let slab_m = ModelMetrics::of(db, CROSSING_BLOCK, 10.0, 4.0);
        let mut seen: Vec<[f32; 2]> = Vec::new();
        for tr in tracks {
            for s_along in crate::gen::line_crossings(&tr.points, &road_lines) {
                let hit = crate::gen::point_along(&tr.points, s_along);
                if seen.iter().any(|p| dist(*p, hit) < 16.0) {
                    continue;
                }
                seen.push(hit);
                let Some(road) = s
                    .roads
                    .iter()
                    .find(|r| crate::gen::nearest_along(&r.line, hit).is_some_and(|(d, ..)| d < 8.0))
                else {
                    continue;
                };
                // Place real crossing slab where track crosses a classic `w.routes` road.
                if road.classic {
                    let (_, tdir) = sample_along(&tr.points, s_along);
                    let syaw = slab_m.yaw_along(tdir, 1.0);
                    out.objects
                        .push((CROSSING_BLOCK.to_string(), slab_m.obj_centered(hit[0], hit[1], syaw, 0.05)));
                }
                if !m.crossing_barrier.is_empty() {
                    let Some((_, along, ..)) = crate::gen::nearest_along(&road.line, hit) else {
                        continue;
                    };
                    let (_, rdir) = sample_along(&road.line, along);
                    let rn = [-rdir[1], rdir[0]];
                    let back = 7.5f32;
                    let side = road.half + 1.8;
                    for &end in &[-1.0f32, 1.0] {
                        let bx = hit[0] + rdir[0] * end * back + rn[0] * end * side;
                        let bz = hit[1] + rdir[1] * end * back + rn[1] * end * side;
                        if clear_of_all_tracks(tracks, [bx, bz], 5.0) && s.height.sample(bx, bz) >= s.sea + 0.2 {
                            let yaw = (-rdir[1]).atan2(rdir[0]).to_degrees()
                                + if end > 0.0 { 180.0 } else { 0.0 };
                            out.objects.push(place_obj(db, &m.crossing_barrier, bx, bz, yaw));
                        }
                    }
                }
            }
        }
    }
}
