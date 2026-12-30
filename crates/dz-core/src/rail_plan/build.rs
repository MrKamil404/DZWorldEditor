//! Builds terrain-routed railway lines from a coarse [`RailPlan`], attaches stations, sidings,
//! signals, telegraph poles and crossing barriers.
use super::stations::{build_line_details, build_stations, GroundTrack};
use super::{RailEnd, RailPlan, RailSurvey, RailwaysGen};
use crate::gen::{self, RouteRequest};
use crate::model_info::ModelDb;
use crate::objects::Obj;
use crate::owned::LaidRoad;
use crate::road_net::{
    bed::RoadGrade,
    rail::Rail,
    route::{self, NewRoad, Path},
    RoadNet, RoadStyle,
};
use crate::world::{RoadGrading, TerrainModifier, World};
use crate::Job;
use anyhow::Result;
use dayz_road_tool::document::RoutingSettings;
use dayz_road_tool::roads::CatalogPart;
use std::collections::HashMap;

type Point = [f32; 2];

fn dist(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// One generated railway line ready to be laid into [`RoadNet`].
#[derive(Clone, Debug)]
pub struct NetRail {
    pub path: Path,
    pub grade: Option<RoadGrade>,
    pub family: String,
    pub rail: Rail,
}

impl NetRail {
    pub fn lay(&self, net: &mut RoadNet, g: &RailwaysGen) {
        let road = NewRoad {
            family: &self.family,
            bridge: g.bridge_style.clone(),
            tunnel: g.tunnel_style.clone(),
            grade: self.grade,
            motorway: None,
            rail: Some(self.rail.clone()),
        };
        net.lay_road(&HashMap::new(), self.path.clone(), &road);
    }
}

/// Output of building a railway network.
#[derive(Default)]
pub struct MadeRail {
    /// Generated track lines (main lines + city sidings) in laying order.
    pub net: Vec<NetRail>,
    /// Snapshot of `RoadNet` before and after laying.
    pub nets: (RoadNet, RoadNet),
    /// Game-part track routes when `g.game_parts` is enabled.
    pub game: Vec<LaidRoad>,
    /// Interned model paths used by both game-part routes and station/detail objects.
    pub models: Vec<String>,
    /// Station, platform, warehouse, ramp, signal, pole and crossing objects `(model_path, Obj)`.
    pub objects: Vec<(String, Obj)>,
    /// Flat terrain pads under stations.
    pub pad_modifiers: Vec<TerrainModifier>,
    /// Lines where no route could be found within grade/curve constraints.
    pub missing: Vec<(Point, String)>,
    /// Total track length in kilometres.
    pub track_km: f32,
    /// Number of stations placed.
    pub station_count: usize,
    /// Station keep-out zones `(center, radius)` for plant clearing.
    pub station_zones: Vec<(Point, f32)>,
}

/// Collinear planned lines merged into one smooth chain.
#[derive(Clone, Debug)]
struct Chain {
    lines: Vec<usize>,
    points: Vec<Point>,
    tunnels: Vec<[f32; 2]>,
    ends: [RailEnd; 2],
}

fn line_angle(line: &[Point], at_start: bool) -> f32 {
    let long: f32 = line.windows(2).map(|w| dist(w[0], w[1])).sum();
    let d = long.min(180.0);
    let a = gen::point_along(line, if at_start { 0.0 } else { long });
    let b = gen::point_along(line, if at_start { d } else { long - d });
    (b[1] - a[1]).atan2(b[0] - a[0])
}

/// Merges nearly-collinear lines meeting at a stop so tracks pass through stations smoothly.
fn chains(plan: &RailPlan) -> Vec<Chain> {
    let live: Vec<usize> = (0..plan.lines.len())
        .filter(|&k| !plan.lines[k].off && plan.lines[k].line.len() > 1)
        .collect();
    let mut next: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    for n in 0..plan.stops.len() {
        let mut arms: Vec<(usize, usize, f32)> = Vec::new();
        for &k in &live {
            for e in 0..2 {
                if plan.lines[k].ends[e] == RailEnd::Stop(n) {
                    arms.push((k, e, line_angle(&plan.lines[k].line, e == 0)));
                }
            }
        }
        let mut pairs = Vec::new();
        for (i, a) in arms.iter().enumerate() {
            for b in &arms[i + 1..] {
                if a.0 == b.0 {
                    continue;
                }
                let turn = (a.2 - b.2).abs() % std::f32::consts::TAU;
                let bend = (std::f32::consts::PI - turn).abs();
                if bend < 1.15 {
                    pairs.push((bend, (a.0, a.1), (b.0, b.1)));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, a, b) in pairs {
            if !next.contains_key(&a) && !next.contains_key(&b) {
                next.insert(a, b);
                next.insert(b, a);
            }
        }
    }
    let mut used = vec![false; plan.lines.len()];
    let mut out = Vec::new();
    for ring in [false, true] {
        for &k in &live {
            let Some(e) = [0, 1]
                .into_iter()
                .find(|e| ring || !next.contains_key(&(k, *e)))
                .filter(|_| !used[k])
            else {
                continue;
            };
            let mut c = Chain {
                lines: Vec::new(),
                points: Vec::new(),
                tunnels: Vec::new(),
                ends: [plan.lines[k].ends[e]; 2],
            };
            let mut at = Some((k, e));
            while let Some((k, e)) = at.filter(|a| !used[a.0]) {
                used[k] = true;
                let mut l = plan.lines[k].line.clone();
                let before: f32 = c.points.windows(2).map(|p| dist(p[0], p[1])).sum();
                let long = plan.lines[k].length();
                c.tunnels.extend(plan.lines[k].tunnels.iter().map(|t| {
                    if e == 1 {
                        [before + long - t[1], before + long - t[0]]
                    } else {
                        [before + t[0], before + t[1]]
                    }
                }));
                if e == 1 {
                    l.reverse();
                }
                if !c.points.is_empty() {
                    l.remove(0);
                }
                c.points.extend(l);
                c.lines.push(k);
                c.ends[1] = plan.lines[k].ends[1 - e];
                at = next.get(&(k, 1 - e)).copied();
            }
            out.push(c);
        }
    }
    out
}

fn routing_settings(g: &RailwaysGen) -> RoutingSettings {
    RoutingSettings {
        max_grade: g.max_grade.max(0.5) as f64,
        min_radius: g.min_radius.max(20.0) as f64,
        max_cut: g.earthworks.max(0.0) as f64,
        max_fill: g.earthworks.max(0.0) as f64,
        bridge_max: g.bridge.max(0.0) as f64,
        bridge_height: if g.bridge <= 0.0 { 0.0 } else { 28.0 },
        bridge_over_forbidden: true,
        tunnel_max: g.tunnel.max(0.0) as f64,
        ..RoutingSettings::default()
    }
}

fn rail_grade(g: &RailwaysGen) -> Option<RoadGrade> {
    let spec = crate::road_net::rail::RailSpec::of(&g.family);
    let width = (spec.ballast_bot_half * 2.0) as f32;
    (g.earthworks > 0.0).then(|| RoadGrade {
        width: (width + 1.0).max(8.0),
        falloff: 10.0,
        grading: RoadGrading {
            max_grade: g.max_grade.max(0.5),
            smooth: 48.0,
            max_bank: 25.0,
            ..Default::default()
        },
        off: false,
    })
}

fn ground_stretches_from_path(path: &Path) -> Vec<GroundTrack> {
    let mut out = Vec::new();
    let mut skip = vec![false; path.points.len().saturating_sub(1)];
    for span in path.bridges.iter().chain(path.tunnels.iter()) {
        for idx in span[0]..span[1].min(skip.len()) {
            skip[idx] = true;
        }
    }
    let mut run: Vec<Point> = Vec::new();
    for (i, w) in path.points.windows(2).enumerate() {
        if skip[i] {
            if run.len() >= 2 {
                out.push(GroundTrack { points: std::mem::take(&mut run) });
            } else {
                run.clear();
            }
            continue;
        }
        if run.is_empty() {
            run.push(w[0]);
        }
        run.push(w[1]);
    }
    if run.len() >= 2 {
        out.push(GroundTrack { points: run });
    }
    out
}

fn poly_length(pts: &[Point]) -> f32 {
    pts.windows(2).map(|w| dist(w[0], w[1])).sum()
}

fn seg_intersect(a: Point, b: Point, c: Point, d: Point) -> bool {
    let cross = |p: Point, q: Point, r: Point| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let d1 = cross(a, b, c);
    let d2 = cross(a, b, d);
    let d3 = cross(c, d, a);
    let d4 = cross(c, d, b);
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

/// True when a polyline crosses itself (e.g. a 360-degree loop from the router).
fn has_self_intersection(pts: &[Point]) -> bool {
    if pts.len() < 5 {
        return false;
    }
    let step = (pts.len() / 160).max(1);
    let coarse: Vec<Point> = pts.iter().step_by(step).copied().collect();
    for i in 0..coarse.len().saturating_sub(3) {
        for j in (i + 3)..coarse.len().saturating_sub(1) {
            if seg_intersect(coarse[i], coarse[i + 1], coarse[j], coarse[j + 1]) {
                return true;
            }
        }
    }
    false
}

/// Enforces straight 140 m tangents (`±70 m`) around settlement stops along `waypoints`.
fn straighten_at_stops(mut waypoints: Vec<Point>, plan: &RailPlan) -> Vec<Point> {
    if waypoints.len() < 2 {
        return waypoints;
    }
    let mut out: Vec<Point> = Vec::with_capacity(waypoints.len() + 8);
    let n = waypoints.len();
    for i in 0..n {
        let p = waypoints[i];
        let near_stop = i > 0 && i + 1 < n && plan.stops.iter().any(|s| s.size.is_some() && dist(s.pos, p) < 95.0);
        if near_stop {
            let prev = waypoints[i - 1];
            let next = waypoints[i + 1];
            let dx = next[0] - prev[0];
            let dz = next[1] - prev[1];
            let l = dx.hypot(dz).max(1e-3);
            let dir = [dx / l, dz / l];
            let a = [p[0] - dir[0] * 70.0, p[1] - dir[1] * 70.0];
            let b = [p[0] + dir[0] * 70.0, p[1] + dir[1] * 70.0];
            if dist(prev, p) > 110.0 {
                out.push(a);
            }
            out.push(p);
            if dist(p, next) > 110.0 {
                out.push(b);
            }
        } else {
            out.push(p);
        }
    }
    // Drop duplicate very-close points.
    out.dedup_by(|a, b| dist(*a, *b) < 8.0);
    if out.len() < 2 {
        waypoints.dedup_by(|a, b| dist(*a, *b) < 1.0);
        return waypoints;
    }
    out
}

/// Builds the full railway network (tracks, bridges, tunnels, stations, sidings and line details).
pub fn build(
    mut land: World,
    s: &RailSurvey,
    plan: &RailPlan,
    g: &RailwaysGen,
    db: &ModelDb,
    catalog: &[CatalogPart],
    ground_locked: bool,
    job: &Job,
) -> Result<MadeRail> {
    job.stage("Routing railways");
    let list = chains(plan);
    let mut made = MadeRail {
        nets: (s.net.clone(), s.net.clone()),
        ..Default::default()
    };
    let mut net = s.net.clone();
    let settings = routing_settings(g);
    let grade = rail_grade(g);
    let mut ground_tracks: Vec<GroundTrack> = Vec::new();
    let mut models: Vec<String> = Vec::new();
    let total = list.len().max(1);

    // Keep track corridors away from motorways.
    let forbidden: Vec<Vec<Point>> = s
        .motorways
        .iter()
        .filter(|m| m.len() >= 2)
        .filter_map(|m| {
            let half = 42.0;
            let mut poly = Vec::new();
            let mut right = Vec::new();
            for (i, &p) in m.iter().enumerate() {
                let a = if i > 0 { m[i - 1] } else { p };
                let b = if i + 1 < m.len() { m[i + 1] } else { p };
                let len = dist(a, b).max(1e-3);
                let n = [-(b[1] - a[1]) / len * half, (b[0] - a[0]) / len * half];
                poly.push([p[0] + n[0], p[1] + n[1]]);
                right.push([p[0] - n[0], p[1] - n[1]]);
            }
            right.reverse();
            poly.extend(right);
            (poly.len() >= 3).then_some(poly)
        })
        .collect();

    let road_lines: Vec<Vec<Point>> = s.roads.iter().map(|r| r.line.clone()).collect();
    let width = RoadStyle::builtin(&g.family).width;

    for (idx, chain) in list.iter().enumerate() {
        job.check()?;
        job.set_progress(idx as f32 / total as f32 * 0.7);
        let raw_wp: Vec<Point> = crate::gen::simplify_line(&chain.points, 85.0);
        let waypoints = straighten_at_stops(raw_wp, plan);
        if waypoints.len() < 2 {
            continue;
        }
        let wp_len = poly_length(&waypoints).max(1.0);
        let req = RouteRequest {
            family: g.family.clone(),
            points: waypoints.clone(),
            terrain_route: true,
            settings: settings.clone(),
            forbidden: forbidden.clone(),
            roads: road_lines.clone(),
            water: s.water.clone(),
            ..Default::default()
        };
        if g.game_parts && !catalog.is_empty() {
            match gen::build_route(&mut land, db, &req, catalog, job) {
                Ok(res) => {
                    let len_km: f32 = res.centerline.windows(2).map(|w| dist(w[0], w[1])).sum::<f32>() / 1000.0;
                    made.track_km += len_km;
                    if res.centerline.len() >= 2 {
                        ground_tracks.push(GroundTrack { points: res.centerline.clone() });
                    }
                    let mut map_models: HashMap<u32, u32> = HashMap::new();
                    for o in &res.objects {
                        let path = land.objects.model_path(o).to_string();
                        if !map_models.contains_key(&o.model) {
                            let ni = models.iter().position(|m| m == &path).unwrap_or_else(|| {
                                models.push(path);
                                models.len() - 1
                            }) as u32;
                            map_models.insert(o.model, ni);
                        }
                    }
                    let mut road = res;
                    for o in &mut road.objects {
                        o.model = map_models[&o.model];
                    }
                    let profile = if !ground_locked && g.earthworks > 0.0 {
                        road.profile.clone()
                    } else {
                        Vec::new()
                    };
                    made.game.push(LaidRoad {
                        name: format!("Railway {}", idx + 1),
                        family: g.family.clone(),
                        points: chain.points.clone(),
                        road,
                        settings: settings.clone(),
                        profile,
                        width,
                        motorway: None,
                    });
                }
                Err(e) => {
                    let mid = chain.points[chain.points.len() / 2];
                    made.missing.push((mid, format!("{e:#}")));
                }
            }
        } else {
            let found = route::find(&land, &req, &s.water, job);
            // Guard against loops (e.g. 360-degree spirals round a town) or excessive detours.
            let is_clean = |p: &Path| {
                poly_length(&p.points) <= wp_len * 1.55 && !has_self_intersection(&p.points)
            };
            let path = match found {
                Ok(p) if is_clean(&p) => Some(p),
                _ => {
                    let relaxed = RouteRequest {
                        terrain_route: false,
                        settings: RoutingSettings {
                            max_grade: (g.max_grade * 2.0).max(8.0) as f64,
                            min_radius: (g.min_radius * 0.5).max(30.0) as f64,
                            ..settings.clone()
                        },
                        ..req.clone()
                    };
                    match route::find(&land, &relaxed, &s.water, job) {
                        Ok(p) => Some(p),
                        Err(e) => {
                            let mid = chain.points[chain.points.len() / 2];
                            made.missing.push((mid, format!("{e:#}")));
                            None
                        }
                    }
                }
            };
            if let Some(mut path) = path {
                // Keep rail edges independent from road edges (level crossings are detected automatically).
                path.joins = false;
                let len_km: f32 = path.points.windows(2).map(|w| dist(w[0], w[1])).sum::<f32>() / 1000.0;
                made.track_km += len_km;
                ground_tracks.extend(ground_stretches_from_path(&path));
                let rail_line = NetRail {
                    path,
                    grade: if ground_locked { None } else { grade },
                    family: g.family.clone(),
                    rail: g.rail.clone(),
                };
                rail_line.lay(&mut net, g);
                made.net.push(rail_line);
            }
        }
    }

    job.stage("Placing stations and railway details");
    job.set_progress(0.8);
    let mut sb = build_stations(s, db, g, &plan.stations, &ground_tracks, ground_locked);
    made.station_count = sb.station_zones.len();
    made.station_zones = sb.station_zones.clone();

    // Lay optional city sidings with buffer stops.
    for siding in sb.sidings.drain(..) {
        if siding.len() < 2 {
            continue;
        }
        let len_km: f32 = siding.windows(2).map(|w| dist(w[0], w[1])).sum::<f32>() / 1000.0;
        made.track_km += len_km;
        if !g.game_parts {
            let mut path = Path::along(siding);
            path.joins = false;
            let siding_rail = NetRail {
                path,
                grade: if ground_locked { None } else { grade },
                family: g.family.clone(),
                rail: Rail {
                    buffer_stop: true,
                    ..g.rail.clone()
                },
            };
            siding_rail.lay(&mut net, g);
            made.net.push(siding_rail);
        }
    }

    build_line_details(s, db, g, &ground_tracks, &mut sb);

    // Automatically add buffer stops to any free dead-end edges away from the map border.
    let size_m = s.height.cols as f32 * s.height.cell;
    let is_border = |p: Point| p[0] < 30.0 || p[1] < 30.0 || p[0] > size_m - 30.0 || p[1] > size_m - 30.0;
    let mut degree: HashMap<u64, usize> = HashMap::new();
    for e in &net.edges {
        if crate::road_net::rail::is_rail(&e.family) {
            *degree.entry(e.a).or_insert(0) += 1;
            *degree.entry(e.b).or_insert(0) += 1;
        }
    }
    let node_pos: HashMap<u64, Point> = net.nodes.iter().map(|n| (n.id, n.pos)).collect();
    for e in &mut net.edges {
        if !crate::road_net::rail::is_rail(&e.family) {
            continue;
        }
        let dead_a = degree.get(&e.a).copied().unwrap_or(0) == 1 && node_pos.get(&e.a).is_some_and(|p| !is_border(*p));
        let dead_b = degree.get(&e.b).copied().unwrap_or(0) == 1 && node_pos.get(&e.b).is_some_and(|p| !is_border(*p));
        if dead_a || dead_b {
            let mut r = e.rail.clone().unwrap_or_else(|| Rail::for_family(&e.family));
            r.buffer_stop = true;
            e.rail = Some(r);
        }
    }

    made.objects = sb.objects;
    made.pad_modifiers = sb.pads;
    made.models = models;
    made.nets.1 = net;
    job.set_progress(1.0);
    Ok(made)
}
