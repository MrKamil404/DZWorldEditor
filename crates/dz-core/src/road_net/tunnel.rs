//! Generated tunnels: a road of the network through a hill, in a lined tube with a portal at
//! each end.
//!
//! The terrain of the game has no caves: where its surface would run through the tube, cells of
//! the heightmap are taken out (`class Holes` of the world's config, see `crate::holes`). Only
//! whole cells can go, so the ground round the tube is put back as a model: the same surface,
//! cut along the tube's walls, with a texture painted from the surfaces and the satellite image
//! of the spot. The game's own tunnels (`dz\structures\roads\tunnels`) do it the same way, with
//! grass on the outside of their models.
//!
//! The cells follow from the network and the ground, so they are never saved: they are worked
//! out for the views and again at Build, beside the holes painted by hand.
//!
//! A tunnel may be made of a kit of one's own models (`kit`): its tubes and portals are laid
//! through the hill instead of the lining, and the outline of its tube, kept with the tunnel
//! (`Tunnel::shape`), says where the ground is taken out. The cuttings and the walls where the
//! kit has no portal are made as for the other kinds.

use super::junction::{self, Textures};
use super::structure::{hump, material, penetration, road_surface, roadway, runs, steps, up, v_add, v_len, v_mul, v_sub, Builder, Ground, RoadLook, Row, Run, Skin, KERB, LIFT, V};
use super::{add, cross, left, mul, sub, Layout, Piece, RoadNet, RoadStyle, P};
use crate::holes::Holes;
use crate::world::World;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// How a tunnel is made. Kinds and materials are names, so a project from a newer version with
/// kinds this one does not know still opens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tunnel {
    /// One of `KINDS`, or `kit:<file>` for a kit of one's own models (`kit::PREFIX`).
    pub kind: String,
    /// A material of `structure::MATERIALS` for the inside; empty for the kind's own.
    pub material: String,
    /// One of `PORTALS`.
    pub portal: String,
    /// The material of the portals; empty for the kind's own.
    pub portal_material: String,
    /// Height over the road, m.
    pub height: f32,
    /// Metres of walkway added on each side.
    pub walk: f32,
    /// How much lower than a straight line from end to end its middle is, m.
    pub dip: f32,
    /// Metres between lamps; 0 for none.
    pub lamps: f32,
    /// The road goes into the hill between walls and the tube begins where there is enough
    /// earth over it; otherwise the tube is as long as the road.
    pub cutting: bool,
    /// Adds underground darkness and audio triggers to the project's mission
    /// (`cfgundergroundtriggers.json`).
    #[serde(default = "default_true")]
    pub underground_trigger: bool,
    /// Of a tunnel made of a kit: the outline of its tube (`kit::Manifest::outline`), so the
    /// ground is taken out round it without reading the kit.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shape: Vec<[f32; 2]>,
}

fn default_true() -> bool {
    true
}

impl Default for Tunnel {
    fn default() -> Self {
        Tunnel::new("vault")
    }
}

pub struct Kind {
    pub id: &'static str,
    pub name: &'static str,
    pub material: &'static str,
    pub portal: &'static str,
}

pub const KINDS: &[Kind] = &[
    Kind { id: "vault", name: "Vaulted", material: "stone", portal: "stone" },
    Kind { id: "box", name: "Rectangular", material: "concrete_old", portal: "concrete" },
    Kind { id: "round", name: "Round", material: "concrete_panels", portal: "concrete" },
];

pub const PORTALS: &[(&str, &str)] = &[("wall", "Wall"), ("stepped", "Stepped wall"), ("frame", "Frame")];

pub fn kind(id: &str) -> &'static Kind {
    KINDS.iter().find(|k| k.id == id).unwrap_or(&KINDS[0])
}

impl Tunnel {
    /// A tunnel of the kind `id` as it is usually built.
    pub fn new(id: &str) -> Tunnel {
        Tunnel { kind: kind(id).id.into(), material: String::new(), portal: "wall".into(), portal_material: String::new(), height: 5.5, walk: 0.3, dip: 0.0, lamps: 0.0, cutting: true, underground_trigger: true, shape: Vec::new() }
    }

    /// Makes it of the kit kept in the project as `file`, which is `m`.
    pub fn take_kit(&mut self, file: &str, m: &super::kit::Manifest) {
        self.kind = format!("{}{file}", super::kit::PREFIX);
        self.shape = m.outline.clone();
    }

    /// The kit file it is made of, if it is made of one whose outline it knows.
    pub fn kit(&self) -> Option<&str> {
        super::kit::name_in(&self.kind).filter(|_| self.shape.len() >= 3)
    }
}

/// Thickness of the lining, m.
const LINING: f64 = 0.4;
/// How far the walls of a cutting stand over the ground beside them, m.
const COPING: f64 = 0.25;
/// Thickness of the portals, m.
const PORTAL: f64 = 0.6;

/// The tunnels of a network, with the height of their roads.
pub fn tunnels(net: &RoadNet, lay: &Layout, ground: &Ground) -> Vec<Run> {
    let mut list = runs(net, lay, |e| e.tunnel.is_some() && e.bridge.is_none());
    for r in &mut list {
        let Some(t) = settings(net, lay, r) else { continue };
        let end = |t: f64| ground.height(r.at(lay, t).0) + LIFT;
        let (a, z) = (end(0.0), end(r.length));
        let (length, dip) = (r.length, t.dip.max(0.0) as f64);
        r.buried = true;
        r.set_level(|t| a + (z - a) * t / length - hump(t, length, dip));
    }
    list
}

/// The settings a tunnel of several roads takes: those of its first.
fn settings<'a>(net: &'a RoadNet, lay: &Layout, r: &Run) -> Option<&'a Tunnel> {
    net.edge(lay.edges[r.parts.first()?.shape].edge)?.tunnel.as_ref()
}

/// The shape of a tunnel seen along it: the inside from its left foot over to its right one, as
/// metres to the left of the middle and up from the road. Convex.
fn profile(kind: &str, half: f64, height: f64) -> Vec<P> {
    let foot = -0.3;
    let mut out = vec![[half, foot]];
    match kind {
        "box" => out.extend([[half, height - 0.45], [half - 0.45, height], [0.45 - half, height], [-half, height - 0.45]]),
        "round" => {
            // A circle through both feet and the top, or standing on walls when it is tall.
            let wall = (height - half).max(0.8);
            let rise = height - wall;
            let r = (half * half + rise * rise) / (2.0 * rise);
            let a = (half / r).min(1.0).asin();
            out.extend((0..=18).map(|k| {
                let x = a - 2.0 * a * k as f64 / 18.0;
                [r * x.sin(), height - r + r * x.cos()]
            }));
        }
        _ => {
            let wall = height * 0.48;
            out.extend((0..=18).map(|k| {
                let x = std::f64::consts::PI * k as f64 / 18.0;
                [half * x.cos(), wall + (height - wall) * x.sin()]
            }));
        }
    }
    out.push([-half, foot]);
    out
}

/// The same line `by` metres further out.
fn grown(p: &[P], by: f64) -> Vec<P> {
    (0..p.len())
        .map(|k| {
            // The line runs anticlockwise over the top, so its outside is on its right.
            let way = |a: P, b: P| {
                let d = super::unit(sub(b, a));
                [d[1], -d[0]]
            };
            if k == 0 || k + 1 == p.len() {
                return [p[k][0] + by * p[k][0].signum(), p[k][1]];
            }
            let (n1, n2) = (way(p[k - 1], p[k]), way(p[k], p[k + 1]));
            let n = super::unit(add(n1, n2));
            add(p[k], mul(n, by / super::dot(n, n1).max(0.4)))
        })
        .collect()
}

/// Everything the parts of one tunnel need.
struct Site<'a> {
    run: &'a Run,
    lay: &'a Layout,
    ground: &'a Ground,
    half: f64,
    inner: Vec<P>,
    outer: Vec<P>,
    /// Where the tube begins and ends; outside it the road runs in a cutting.
    tube: (f64, f64),
    /// Indices of nearby non-tunnel road shapes in `lay.edges` whose approach may run over the
    /// hole cells around this tunnel.
    approaches: Vec<usize>,
}

impl<'a> Site<'a> {
    fn new(run: &'a Run, lay: &'a Layout, ground: &'a Ground, t: &Tunnel) -> Site<'a> {
        let half = run.parts.iter().map(|p| lay.edges[p.shape].half).fold(0.0, f64::max) + t.walk.max(0.0) as f64;
        let (inner, outer) = if t.kit().is_some() {
            // The kit's tube is the outside; the ground is cut along the middle of the lining.
            let outer: Vec<P> = t.shape.iter().map(|p| [p[0] as f64 * half, p[1] as f64]).collect();
            (grown(&outer, -LINING * 0.5), outer)
        } else {
            let inner = profile(&t.kind, half, (t.height as f64).clamp(2.2, 30.0));
            let outer = grown(&inner, LINING);
            (inner, outer)
        };
        let mut lo = [f64::MAX; 2];
        let mut hi = [f64::MIN; 2];
        for p in &run.parts {
            for q in &lay.edges[p.shape].curve.pts {
                for k in 0..2 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
        }
        let margin = half + LINING + ground.cell() * 3.0 + 16.0;
        let approaches = lay
            .edges
            .iter()
            .enumerate()
            .filter(|(i, e)| {
                e.to - e.from > 0.05
                    && !run.parts.iter().any(|p| p.shape == *i)
                    && e.curve.pts.iter().any(|q| q[0] >= lo[0] - margin && q[0] <= hi[0] + margin && q[1] >= lo[1] - margin && q[1] <= hi[1] + margin)
            })
            .map(|(i, _)| i)
            .collect();
        let mut s = Site { run, lay, ground, half, inner, outer, tube: (0.0, run.length), approaches };
        if t.cutting {
            let n = (run.length / 0.5).ceil() as usize;
            let at = |k: usize| run.length * k as f64 / n as f64;
            let deep = |k: &usize| s.low(at(*k)) > run.level(at(*k)) + s.top() + 0.2;
            if let (Some(a), Some(z)) = ((0..=n).find(deep), (0..=n).rev().find(deep)) {
                if at(z) - at(a) > 4.0 {
                    s.tube = (at(a), at(z));
                }
            }
        }
        s
    }
    /// Whether the road runs in a cutting at `t`.
    fn open(&self, t: f64) -> bool {
        t < self.tube.0 || t > self.tube.1
    }
    /// The top of the cutting's wall on one side (1 the left, -1 the right) at `t`: over the
    /// ground there, or level with the kerb where the ground is lower.
    fn wall(&self, t: f64, side: f64) -> f64 {
        let h = [0.0, LINING * 0.5, LINING + 0.15].map(|o| self.ground.height(self.run.beside(self.lay, t, side * (self.half + o))));
        let kerb = self.run.floor(self.lay, self.ground, t, side * self.half) + KERB;
        // Rises out of the kerb rather than jumping up from it.
        let over = h.into_iter().fold(f64::MIN, f64::max) - kerb;
        kerb + (over + COPING * ((over + 0.3) / 0.3).clamp(0.0, 1.0)).max(0.0)
    }
    fn point(&self, t: f64, q: P) -> V {
        up(self.run.beside(self.lay, t, q[0]), self.run.level(t) + q[1])
    }
    fn heading(&self, t: f64) -> V {
        let h = self.run.at(self.lay, t).1;
        [h[0], 0.0, h[1]]
    }
    fn top(&self) -> f64 {
        self.outer.iter().map(|p| p[1]).fold(f64::MIN, f64::max)
    }
    /// The lowest ground across the tunnel at `t`.
    fn low(&self, t: f64) -> f64 {
        let w = self.half + LINING + 0.5;
        (-2..=2).map(|i| self.ground.height(self.run.beside(self.lay, t, w * i as f64 * 0.5))).fold(f64::MAX, f64::min)
    }

    /// Where `p` is on the map seen from the tunnel: how far along it (below 0 before it begins,
    /// more than its length past its end) and how far to the left.
    fn locate(&self, p: P) -> P {
        let mut best = ([0.0, f64::MAX], f64::MAX);
        for part in &self.run.parts {
            let s = &self.lay.edges[part.shape];
            let (d, off) = super::structure::nearest(&s.curve, p);
            if off < best.1 {
                let d = d.clamp(s.from, s.to);
                let t = part.start + if part.forward { d - s.from } else { s.to - d };
                let (q, h) = self.run.at(self.lay, t);
                let v = sub(p, q);
                let past = super::dot(v, h);
                let t = if t < 1e-6 && past < 0.0 || t > self.run.length - 1e-6 && past > 0.0 { t + past } else { t };
                best = ([t, cross(h, v)], off);
            }
        }
        best.0
    }

    /// How far inside the tube the ground at `p` runs (below 0: outside), m: measured to the
    /// middle of its walls and to just under its road.
    fn inside(&self, p: P) -> f64 {
        self.within(p, LINING * 0.5)
    }
    /// The same measured to `wall` metres into its walls.
    fn within(&self, p: P, wall: f64) -> f64 {
        let [t, d] = self.locate(p);
        let along = (t - 0.02).min(self.run.length - 0.02 - t);
        if along < -8.0 || d.abs() > self.half + 12.0 {
            return along.min(self.half - d.abs());
        }
        let q = [d, self.ground.height(p) - self.run.level(t)];
        let over = along.min(q[1] - (self.floor(t, d) - 0.02));
        let (a, z) = self.tube;
        let mut m = over.min(t - a).min(z - t);
        for w in self.inner.windows(2) {
            let e = super::unit(sub(w[1], w[0]));
            m = m.min(wall + cross(e, sub(q, w[0])));
        }
        // A cutting is open to the sky, up to inside the portal.
        for (from, to) in [(-9.0, a + PORTAL * 0.5), (z - PORTAL * 0.5, self.run.length + 9.0)] {
            if from < 0.0 && a > 0.0 || from > 0.0 && z < self.run.length {
                m = m.max(over.min(t - from).min(to - t).min(self.half + wall - d.abs()));
            }
        }
        m
    }
    /// Height of the road over its level at `t`, `d` metres to the left.
    fn floor(&self, t: f64, d: f64) -> f64 {
        let t = t.clamp(0.0, self.run.length);
        self.run.floor(self.lay, self.ground, t, d.clamp(-self.half, self.half)) - self.run.level(t)
    }

    /// The cells of the heightmap the ground runs through the tube in.
    fn cells(&self) -> Vec<[u32; 2]> {
        use rayon::prelude::*;
        let cell = self.ground.cell();
        let mut near: std::collections::BTreeSet<[i64; 2]> = Default::default();
        let reach = self.half + LINING + cell;
        for t in steps(0.0, self.run.length, cell * 0.5) {
            let p = self.run.at(self.lay, t).0;
            let r = (reach / cell).ceil() as i64;
            let (i, j) = ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64);
            near.extend((i - r..=i + r).flat_map(|i| (j - r..=j + r).map(move |j| [i, j])));
        }
        let candidates: Vec<[i64; 2]> = near.into_iter().filter(|c| c[0] >= 0 && c[1] >= 0).collect();
        let n = (cell / 0.4).ceil() as usize;
        candidates
            .into_par_iter()
            .filter(|c| {
                let x0 = c[0] as f64 * cell;
                let z0 = c[1] as f64 * cell;
                let pad = LINING + 0.25;
                // Quick check on centre and four corners accepts most interior cells immediately.
                let quick = [
                    [x0 + cell * 0.5, z0 + cell * 0.5],
                    [x0, z0],
                    [x0 + cell, z0],
                    [x0, z0 + cell],
                    [x0 + cell, z0 + cell],
                ];
                if quick.iter().any(|&p| self.within(p, pad) > 0.0) {
                    return true;
                }
                let at = |k: usize| k as f64 / n as f64 * cell;
                // With the ground right behind the walls: grass growing there would come through.
                (0..=n).any(|a| (0..=n).any(|b| self.within([x0 + at(a), z0 + at(b)], pad) > 0.0))
            })
            .map(|c| [c[0] as u32, c[1] as u32])
            .collect()
    }
}

/// Comment tag placed on generated entries in `cfgundergroundtriggers.json` so they can be
/// updated cleanly without touching triggers placed by hand.
pub const TRIGGER_COMMENT: &str = "DZWE:tunnel";

/// Whether any generated tunnel in `net` asks for underground triggers in the mission.
pub fn has_underground_triggers(net: &RoadNet) -> bool {
    net.edges.iter().any(|e| e.bridge.is_none() && e.tunnel.as_ref().is_some_and(|t| t.underground_trigger))
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Generates `cfgundergroundtriggers.json` entries for every tunnel whose `underground_trigger`
/// option is enabled: an `OUTER` box outside each portal, a `TRANSITIONING` box with smooth
/// line-point fade breadcrumbs inside each entrance, and `INNER` dark boxes along the middle.
pub fn underground_triggers(net: &RoadNet, lay: &Layout, ground: &Ground) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for run in tunnels(net, lay, ground) {
        let Some(t) = settings(net, lay, &run).filter(|t| t.underground_trigger) else { continue };
        let site = Site::new(&run, lay, ground, t);
        let (from, to) = site.tube;
        let tube_len = to - from;
        if tube_len < 2.0 {
            continue;
        }
        let width = site.half * 2.0 + 1.0;
        let height = (t.height as f64).clamp(2.2, 30.0) + 1.5;
        let box_json = |t0: f64, t1: f64, pad_len: f64, acco: f64, line_fade: bool, crumbs: Vec<serde_json::Value>| -> serde_json::Value {
            let p0 = run.at(lay, t0).0;
            let p1 = run.at(lay, t1).0;
            let mid = [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5];
            let d = sub(p1, p0);
            let seg_len = super::len(d).max(1.0) + pad_len;
            let yaw = d[0].atan2(d[1]).to_degrees();
            let y0 = run.level(t0.clamp(0.0, run.length));
            let y1 = run.level(t1.clamp(0.0, run.length));
            let cy = (y0 + y1) * 0.5 + height * 0.5 - 0.5;
            let mut obj = serde_json::json!({
                "Comment": TRIGGER_COMMENT,
                "Position": [round3(mid[0]), round3(cy), round3(mid[1])],
                "Orientation": [round3(yaw), 0, 0],
                "Size": [round3(width), round3(height), round3(seg_len)],
                "EyeAccommodation": acco,
                "InterpolationSpeed": 1,
                "AmbientSoundSet": "Underground_SoundSet",
                "Breadcrumbs": crumbs
            });
            if line_fade {
                if let Some(map) = obj.as_object_mut() {
                    map.insert("UseLinePointFade".into(), serde_json::Value::Bool(true));
                }
            }
            obj
        };

        let fade = (tube_len * 0.35).clamp(4.0, 14.0).min(tube_len * 0.5);
        // At each portal: an OUTER box just outside and a TRANSITIONING box stepping from 1.0 -> 0.0.
        for (portal_t, dir) in [(from, 1.0f64), (to, -1.0f64)] {
            let outer_a = portal_t - dir * 6.5;
            let outer_b = portal_t - dir * 0.25;
            out.push(box_json(outer_a, outer_b, 0.0, 1.0, false, Vec::new()));

            let tr_a = portal_t;
            let tr_b = portal_t + dir * fade;
            let steps_acco = [(0.0, 1.0, false), (0.25, 0.7, false), (0.50, 0.4, true), (0.75, 0.15, true), (1.0, 0.0, true)];
            let crumbs: Vec<serde_json::Value> = steps_acco
                .iter()
                .map(|&(u, acco, light_lerp)| {
                    let s = (tr_a + (tr_b - tr_a) * u).clamp(0.0, run.length);
                    let p = run.at(lay, s).0;
                    let y = run.level(s) + 1.6;
                    serde_json::json!({
                        "Position": [round3(p[0]), round3(y), round3(p[1])],
                        "EyeAccommodation": acco,
                        "UseRaycast": 0,
                        "Radius": -1,
                        "LightLerp": u8::from(light_lerp)
                    })
                })
                .collect();
            out.push(box_json(tr_a, tr_b, 0.0, 0.0, true, crumbs));
        }

        // Middle dark INNER boxes along the tube between the two transition zones.
        let inner_a = from + fade;
        let inner_b = to - fade;
        if inner_b - inner_a > 0.5 {
            // Split along curves so rotated boxes stay aligned with a curving tunnel.
            let mut cuts = vec![inner_a];
            let mut last_t = inner_a;
            let mut last_dir = run.at(lay, inner_a).1;
            for t in steps(inner_a, inner_b, 2.0).into_iter().skip(1) {
                let d = run.at(lay, t).1;
                let cos_turn = super::dot(last_dir, d).clamp(-1.0, 1.0);
                if t - last_t >= 20.0 || cos_turn < 0.99 || (inner_b - t).abs() < 1e-6 {
                    cuts.push(t);
                    last_t = t;
                    last_dir = d;
                }
            }
            if cuts.last().is_none_or(|&v| (inner_b - v).abs() > 1e-3) {
                cuts.push(inner_b);
            }
            let segs = cuts.len().saturating_sub(1);
            for (i, w) in cuts.windows(2).enumerate() {
                // Overlap adjacent INNER segments slightly (never into TRANSITIONING, since INNER > TRANSITIONING).
                let pad = if segs > 1 && i > 0 && i + 1 < segs {
                    1.2
                } else if segs > 1 {
                    0.6
                } else {
                    0.0
                };
                out.push(box_json(w[0], w[1], pad, 0.0, false, Vec::new()));
            }
        }
    }
    out
}

/// Updates `cfgundergroundtriggers.json` of `mission` with the underground triggers generated for
/// all tunnels of `w` that have `underground_trigger` enabled, keeping manual triggers untouched.
/// Returns the number of generated triggers written.
pub fn sync_mission_triggers(w: &World, root: Option<&Path>, mission: &mut crate::mission::Mission) -> usize {
    let mut generated = if has_underground_triggers(&w.road_net) {
        let lay = super::layout(&w.road_net, &super::styles_for(root, w));
        let ground = Ground::around(&w.road_net, &lay, &w.height);
        underground_triggers(&w.road_net, &lay, &ground)
    } else {
        Vec::new()
    };
    generated.extend(crate::underground::trigger_jsons(w, TRIGGER_COMMENT));
    let count = generated.len();
    let key = mission.key("cfgundergroundtriggers.json").unwrap_or_else(|| "cfgundergroundtriggers.json".to_string());
    if mission.json(&key).is_none() {
        if generated.is_empty() {
            return 0;
        }
        mission.put(&key, crate::mission::FileData::Json(crate::mission::json::JsonDoc::new(serde_json::json!({ "Triggers": generated }))));
        return count;
    }
    let Some(doc) = mission.json_mut(&key) else { return 0 };
    let obj = match doc.value.as_object_mut() {
        Some(o) => o,
        None => {
            doc.value = serde_json::json!({ "Triggers": [] });
            doc.value.as_object_mut().unwrap()
        }
    };
    let entry = obj.entry("Triggers").or_insert_with(|| serde_json::Value::Array(Vec::new()));
    if !entry.is_array() {
        *entry = serde_json::Value::Array(Vec::new());
    }
    let arr = entry.as_array_mut().unwrap();
    let before = arr.clone();
    arr.retain(|v| v.get("Comment").and_then(|c| c.as_str()) != Some(TRIGGER_COMMENT));
    arr.extend(generated);
    if *arr != before {
        mission.touch(&key);
    }
    count
}

/// The terrain cells taken out for the tunnels of the network.
pub fn holes(net: &RoadNet, lay: &Layout, ground: &Ground) -> Holes {
    tunnels(net, lay, ground).iter().filter_map(|r| Some((r, settings(net, lay, r)?))).flat_map(|(r, t)| Site::new(r, lay, ground, t).cells()).collect()
}

/// Every terrain hole of a map as the game gets them: the ones painted by hand and the ones its
/// tunnels need, with the road types as the work drive `root` has them.
pub fn all_holes(w: &World, root: Option<&Path>) -> Holes {
    let mut out = w.holes.clone();
    if w.road_net.edges.iter().any(|e| e.tunnel.is_some()) {
        let lay = super::layout(&w.road_net, &super::styles_for(root, w));
        out.extend(holes(&w.road_net, &lay, &Ground::around(&w.road_net, &lay, &w.height)));
    }
    out
}

/// Scatters surface-matched clutter across the open ground patches (`around`) of every road tunnel.
/// DayZ does not generate automatic terrain clutter on 3D models covering terrain holes, so these
/// instances are placed in the WRP to restore seamless grass up to tunnel portals.
pub fn clutter_on_holes(w: &World, lay: &Layout, ground: &Ground, root: &Path) -> Vec<crate::clutter::PlacedClutter> {
    if !w.road_net.edges.iter().any(|e| e.tunnel.is_some()) || w.layers.is_empty() {
        return Vec::new();
    }
    let runs = tunnels(&w.road_net, lay, ground);
    if runs.is_empty() {
        return Vec::new();
    }
    let cat = crate::surfaces::SurfaceCatalog::load(root);
    let mut out = Vec::new();
    for run in &runs {
        let Some(t) = settings(&w.road_net, lay, run) else { continue };
        let site = Site::new(run, lay, ground, t);
        let cells = site.cells();
        if cells.is_empty() {
            continue;
        }
        let pieces = crate::clutter::scatter_on_holes_with_catalog(w, &cat, &cells, |p| {
            // Keep clear of the tunnel tube, portal headwall, and lining.
            if site.inside(p) >= -0.45 {
                return false;
            }
            // Keep clear of any road crossing the hole patch.
            if under_road(&site, p) > 0.001 {
                return false;
            }
            for &idx in &site.approaches {
                let e = &lay.edges[idx];
                let (along, off) = super::structure::nearest(&e.curve, p);
                if along >= e.from - 0.8 && along <= e.to + 0.8 && off < e.half + 0.45 {
                    return false;
                }
            }
            let [tl, d] = site.locate(p);
            let outside = tl.min(site.run.length - tl);
            if outside <= 0.4 && outside >= -60.0 && d.abs() < site.half + 0.45 {
                return false;
            }
            true
        });
        out.extend(pieces);
    }
    out
}

/// The models of every tunnel of the network.
pub fn pieces(net: &RoadNet, lay: &Layout, styles: &HashMap<String, RoadStyle>, textures: Option<&Textures>, ground: &Ground, map_id: &str) -> Vec<Piece> {
    use rayon::prelude::*;
    let mut out: Vec<Piece> = tunnels(net, lay, ground)
        .into_par_iter()
        .flat_map(|run| {
            let Some(t) = settings(net, lay, &run) else { return Vec::new() };
            let build = || {
                let mut local = Vec::new();
                let site = Site::new(&run, lay, ground, t);
                match t.kit().and_then(|n| Some((n, textures?.kit(n)?))) {
                    Some((name, kit)) => local.extend(of_kit(net, styles, textures, map_id, &site, t, name, &kit)),
                    None => local.extend(tube(net, styles, textures, map_id, &site, t)),
                }
                local.extend(super::rail::decks(net, lay, ground, &run, textures, map_id, "hide"));
                local.extend(approach(net, styles, map_id, &site));
                local.extend(around(textures, map_id, &site));
                local
            };
            let Some(tex) = textures else { return build() };
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            "tunnel".hash(&mut h);
            map_id.hash(&mut h);
            run.hash_run(lay, &mut h);
            ground.hash_for_run(lay, &run, &mut h);
            if let Ok(json) = serde_json::to_vec(t) {
                json.hash(&mut h);
            }
            for p in &run.parts {
                if let Some(e) = net.edge(lay.edges[p.shape].edge) {
                    e.family.hash(&mut h);
                    if let Some(r) = &e.rail {
                        if let Ok(json) = serde_json::to_vec(r) {
                            json.hash(&mut h);
                        }
                    }
                    if let Some(st) = styles.get(&e.family) {
                        st.texture.hash(&mut h);
                        st.material.hash(&mut h);
                        st.width.to_bits().hash(&mut h);
                        st.map.hash(&mut h);
                    }
                }
            }
            tex.cached_pieces(h.finish(), build)
        })
        .collect();
    for p in &mut out {
        p.underground = true;
    }
    out
}

/// A tunnel made of a kit: its tubes and portals, and the road, cuttings and walls outside the
/// tube made as for the other kinds.
#[allow(clippy::too_many_arguments)]
fn of_kit(net: &RoadNet, styles: &HashMap<String, RoadStyle>, textures: Option<&Textures>, map_id: &str, s: &Site, t: &Tunnel, name: &str, kit: &super::kit::Kit) -> Vec<Piece> {
    let run = s.run;
    let kind = kind(&t.kind);
    let mut out = Builder::new(map_id, run.length, penetration(material(&t.portal_material, kind.portal)));
    let face = out.skin(material(&t.portal_material, kind.portal));
    let (from, to) = s.tube;
    // The road's own surface runs through the tubes too, laid over theirs.
    let extra = road(&mut out, net, styles, textures, map_id, s, t, &[(0.0, run.length)]);
    if from > 0.0 {
        cutting(&mut out, s, face, 0.0, from);
    }
    if to < run.length {
        cutting(&mut out, s, face, to, run.length);
    }
    let concrete = out.skin(material("concrete", ""));
    ends(&mut out, s, concrete, false);
    if !kit.parts.contains_key("portal") {
        for (at, dir) in [(from, -1.0), (to, 1.0)] {
            portal(&mut out, s, t, face, at, dir);
        }
    }
    let free = |_: f64| true;
    let laying = super::kit::Laying { run, lay: s.lay, ground: s.ground, half: s.half, beside: None, sink: LIFT, map: "hide".into(), folder: format!("{}\\{}", map_id.to_ascii_lowercase(), super::MODEL_FOLDER), free: &free, house: true, towers: Vec::new(), track: None };
    let mut pcs = super::kit::tunnel(kit, name, &laying, from, to);
    pcs.extend(finished(out, &extra));
    pcs
}

/// The road through a tunnel where it runs from `a` to `b` for each of `along`, and the
/// pictures of its road made for inside.
#[allow(clippy::too_many_arguments)]
fn road(out: &mut Builder, net: &RoadNet, styles: &HashMap<String, RoadStyle>, textures: Option<&Textures>, map_id: &str, s: &Site, t: &Tunnel, along: &[(f64, f64)]) -> Vec<(String, std::sync::Arc<junction::Image>)> {
    let (run, lay, ground) = (s.run, s.lay, s.ground);
    let concrete = out.skin(material("concrete", ""));
    let fallback = RoadStyle::builtin("asf2");
    let width = s.half - t.walk.max(0.0) as f64;
    let folder = format!("{}\\{}", map_id.to_ascii_lowercase(), super::MODEL_FOLDER);
    let mut extra_textures: Vec<(String, std::sync::Arc<junction::Image>)> = Vec::new();
    for (k, part) in run.parts.iter().enumerate() {
        let Some(edge) = net.edge(lay.edges[part.shape].edge) else { continue };
        let style = styles.get(&edge.family).unwrap_or(&fallback);
        let is_rail = super::rail::is_rail(&edge.family);
        let half = lay.edges[part.shape].half;
        let band = if is_rail { None } else { super::structure::opaque_band_style(&edge.family, style) };
        let road_inside = band.and_then(|_| {
            let (tex, img, normal) = textures?.opaque_road(style, &folder)?;
            if !extra_textures.iter().any(|(n, _)| n == &tex) {
                extra_textures.push((tex.clone(), img));
            }
            Some(out.road_interior(&tex, &normal))
        });
        let rail_spec = is_rail.then(|| super::rail::RailSpec::for_edge(edge));
        let rail_ballast = rail_spec.as_ref().map(|spec| super::rail::RailSkins::new(out, spec, true).ballast);
        let stations = run.stations(lay, k);
        let look = RoadLook {
            road: band.map(|u| (style, u)),
            road_inside,
            bare: rail_ballast.unwrap_or(concrete),
            kerb: concrete,
            surface: if is_rail { "gravel_large_int".into() } else if band.is_some() { road_surface(style, true) } else { "concrete_int".into() },
            kerb_surface: "concrete_int".into(),
            indoors: Some(s.tube),
        };
        for &(a, b) in along {
            let rows: Vec<Row> = clip(&stations, a, b).into_iter().map(|t| Row { t, left: left(run.at(lay, t).1), road: half * (1.0 - 2.0 * band.unwrap_or(0.1)), whole: half + s.half - width }).collect();
            if rows.len() >= 2 {
                roadway(out, run, lay, ground, &rows, k, &look);
            }
        }
        if let Some(spec) = rail_spec.as_ref().filter(|_| super::rail::deck_kit(edge, textures).is_none()) {
            super::rail::lay_on_deck(out, spec, run, lay, ground, k, Some(s.tube));
        }
    }
    extra_textures
}

/// The stations of `ts` from `a` to `b`, with `a` and `b` themselves where they fall among them.
fn clip(ts: &[f64], a: f64, b: f64) -> Vec<f64> {
    let (Some(&first), Some(&last)) = (ts.first(), ts.last()) else { return Vec::new() };
    let (a, b) = (a.max(first), b.min(last));
    if b - a < 1e-3 {
        return Vec::new();
    }
    let mut out = vec![a];
    out.extend(ts.iter().copied().filter(|&t| t > a + 1e-6 && t < b - 1e-6));
    out.push(b);
    out
}

/// The edge of the road where it begins over the ground, at both ends, and what is solid under
/// it; `all` also under the tube, where a kit has its own.
fn ends(out: &mut Builder, s: &Site, concrete: Skin, all: bool) {
    let (run, lay, ground) = (s.run, s.lay, s.ground);
    for (t, dir) in [(0.0, -1.0), (run.length, 1.0)] {
        let h = v_mul(s.heading(t), dir);
        for c in steps(-s.half, s.half, s.half * 0.25).windows(2) {
            let p = |d: f64, o: f64| up(run.beside(lay, t, d), run.floor(lay, ground, t, d) + o);
            let q = [p(c[0], -0.4), p(c[1], -0.4), p(c[1], -0.002), p(c[0], -0.002)];
            out.face(t, concrete, &q, &[[c[0], 0.4], [c[1], 0.4], [c[1], 0.0], [c[0], 0.0]], h, false);
        }
    }
    for w in steps(0.0, run.length, 4.0).windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        if !all && !s.open(mid) {
            continue;
        }
        let o = s.half + LINING;
        let p = |t: f64, d: f64, y: f64| s.point(t, [d, y]);
        out.hull(mid, [p(w[0], -o, -0.7), p(w[1], -o, -0.7), p(w[1], o, -0.7), p(w[0], o, -0.7), p(w[0], -o, -0.04), p(w[1], -o, -0.04), p(w[1], o, -0.04), p(w[0], o, -0.04)]);
    }
}

/// The models of a tunnel's builder, with the pictures of its road made for inside.
fn finished(out: Builder, extra_textures: &[(String, std::sync::Arc<junction::Image>)]) -> Vec<Piece> {
    // Vanilla tunnels (`Tunnel_Biathlon_Left`) and bunkers (`Underground_Corridor_*`) use
    // `class=house` so the engine's building rain occlusion and `CheckUnderRoof` shelter work.
    let mut pcs = out.pieces("house", "hide");
    for p in &mut pcs {
        for (tex, img) in extra_textures {
            if p.model.lods.iter().flat_map(|l| &l.faces).any(|f| &f.texture == tex) {
                p.textures.push((tex.clone(), img.clone()));
            }
        }
    }
    pcs
}

fn tube(net: &RoadNet, styles: &HashMap<String, RoadStyle>, textures: Option<&Textures>, map_id: &str, s: &Site, t: &Tunnel) -> Vec<Piece> {
    let run = s.run;
    let kind = kind(&t.kind);
    let stuff = material(&t.material, kind.material);
    let mut out = Builder::new(map_id, run.length, penetration(stuff));
    let lining = out.skin_interior(stuff);
    let face = out.skin(material(&t.portal_material, kind.portal));
    let concrete = out.skin(material("concrete", ""));
    let extra_textures = road(&mut out, net, styles, textures, map_id, s, t, &[(0.0, run.length)]);
    let (from, to) = s.tube;
    if from > 0.0 {
        cutting(&mut out, s, face, 0.0, from);
    }
    if to < run.length {
        cutting(&mut out, s, face, to, run.length);
    }
    let ts = steps(from, to, 2.0);
    let round = |line: &[P]| {
        let mut v = vec![0.0];
        for w in line.windows(2) {
            v.push(v[v.len() - 1] + super::len(sub(w[1], w[0])));
        }
        v
    };
    // Both the inner lining and the outer shell along the whole tube: the upward-facing outer
    // roof blocks directional sunlight and the engine's top-down rain occlusion pass even where
    // the terrain above has a hole or slopes steeply.
    let vi = round(&s.inner);
    for w in ts.windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        let seen = !s.open(w[0] - 2.0) && !s.open(w[1] + 2.0) && s.low(w[0]).min(s.low(w[1])) < run.level(mid) + s.top() + 0.5;
        let centre = s.point(mid, [0.0, 1.0]);
        for k in 1..s.inner.len() {
            let quad = |line: &[P], low: f64| [s.point(w[0], line[k - 1]), s.point(w[1], line[k - 1]), s.point(w[1], line[k]), s.point(w[0], line[k])].map(|p| [p[0], p[1].max(low), p[2]]);
            let uv = |v: &[f64]| [[w[0], -v[k - 1]], [w[1], -v[k - 1]], [w[1], -v[k]], [w[0], -v[k]]];
            let q = quad(&s.inner, f64::MIN);
            let c = v_mul(v_add(q[0], q[2]), 0.5);
            out.face(mid, lining, &q, &uv(&vi), v_sub(centre, c), false);
            let mut q = quad(&s.outer, f64::MIN);
            if seen {
                // Where exposed outside the hill, pull the outer feet down into the ground.
                let foot = s.low(w[0]).min(s.low(w[1])) - 0.8;
                if k == 1 {
                    q[0][1] = q[0][1].min(foot);
                    q[1][1] = q[1][1].min(foot);
                }
                if k + 1 == s.inner.len() {
                    q[2][1] = q[2][1].min(foot);
                    q[3][1] = q[3][1].min(foot);
                }
            }
            let c = v_mul(v_add(q[0], q[2]), 0.5);
            let uv = [[w[0], -q[0][1]], [w[1], -q[1][1]], [w[1], -q[1][1] - v_len(v_sub(q[2], q[1]))], [w[0], -q[0][1] - v_len(v_sub(q[3], q[0]))]];
            out.face(mid, face, &q, &uv, v_sub(c, centre), false);
        }
    }
    // What is solid: the floor, and the lining in a few blocks round.
    ends(&mut out, s, concrete, true);
    for w in steps(from, to, 4.0).windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        let n = s.inner.len() - 1;
        let step = if n > 8 { 2 } else { 1 };
        let mut k = 0;
        while k < n {
            // The walls end where the arch begins.
            let e = if k == 0 || k == n - 1 { k + 1 } else { (k + step).min(n - 1) };
            let [a, b, c, d] = [s.inner[k], s.inner[e], s.outer[e], s.outer[k]];
            out.hull(mid, [s.point(w[0], a), s.point(w[1], a), s.point(w[1], b), s.point(w[0], b), s.point(w[0], d), s.point(w[1], d), s.point(w[1], c), s.point(w[0], c)]);
            k = e;
        }
    }
    // Structural concrete/masonry ribs every ~8 m inside the tunnel to break up long flat walls.
    if to - from > 10.0 {
        let rib_w = 0.28;
        let rib_in = 0.12;
        let inner_rib: Vec<P> = {
            let n = s.inner.len();
            let mut r = Vec::with_capacity(n);
            for k in 0..n {
                let p = s.inner[k];
                let d_len = p[0].hypot(p[1] - 1.0).max(1e-6);
                let nx = -p[0] / d_len;
                let ny = -(p[1] - 1.0) / d_len;
                r.push([p[0] + nx * rib_in, p[1] + ny * rib_in]);
            }
            r
        };
        let rib_count = ((to - from) / 8.0).floor() as usize;
        for i in 1..rib_count {
            let at = from + (to - from) * i as f64 / rib_count as f64;
            let (t0, t1) = (at - rib_w * 0.5, at + rib_w * 0.5);
            let h = s.heading(at);
            let centre = s.point(at, [0.0, 1.0]);
            for k in 1..s.inner.len() {
                let (a0, a1) = (s.point(t0, inner_rib[k - 1]), s.point(t1, inner_rib[k - 1]));
                let (b0, b1) = (s.point(t0, inner_rib[k]), s.point(t1, inner_rib[k]));
                let (o0, o1) = (s.point(t0, s.inner[k - 1]), s.point(t1, s.inner[k - 1]));
                let (p0, p1) = (s.point(t0, s.inner[k]), s.point(t1, s.inner[k]));
                let c = v_mul(v_add(a0, b1), 0.5);
                out.face(at, lining, &[a0, a1, b1, b0], &[[t0, -vi[k - 1]], [t1, -vi[k - 1]], [t1, -vi[k]], [t0, -vi[k]]], v_sub(centre, c), true);
                out.face(at, lining, &[o0, a0, b0, p0], &[[0.0, -vi[k - 1]], [rib_in, -vi[k - 1]], [rib_in, -vi[k]], [0.0, -vi[k]]], v_mul(h, -1.0), true);
                out.face(at, lining, &[a1, o1, p1, b1], &[[0.0, -vi[k - 1]], [rib_in, -vi[k - 1]], [rib_in, -vi[k]], [0.0, -vi[k]]], h, true);
            }
        }
    }
    // Lamps down the middle of the ceiling in dark steel fixture housings.
    if t.lamps >= 1.0 {
        let lamp = out.glow();
        let housing = out.skin_interior(material("steel_green", ""));
        let y = s.inner.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
        let n = ((to - from) / t.lamps as f64).floor().max(1.0);
        for k in 0..n as usize {
            let at = from + (to - from) * (k as f64 + 0.5) / n;
            let end = |o: f64, h: f64| s.point((at + o).clamp(from, to), [0.0, y - h]);
            // Mounting stem brackets + steel reflector body + glowing diffuser tube.
            out.beam(at, housing, end(-0.52, 0.0), end(-0.52, 0.08), 0.14, 0.08, true);
            out.beam(at, housing, end(0.52, 0.0), end(0.52, 0.08), 0.14, 0.08, true);
            out.beam(at, housing, end(-0.80, 0.09), end(0.80, 0.09), 0.36, 0.08, true);
            out.beam(at, lamp, end(-0.72, 0.14), end(0.72, 0.14), 0.20, 0.05, true);
        }
    }
    for (at, dir) in [(from, -1.0), (to, 1.0)] {
        portal(&mut out, s, t, face, at, dir);
    }
    finished(out, &extra_textures)
}

/// Bridges the gap where a normal `on surface` approach road is clipped by the tunnel's terrain
/// hole cells: builds a `class=house`, `underground=true` road patch model over the hole cells
/// (with overlap under the intact road and flush join at the tunnel entrance).
fn approach(net: &RoadNet, styles: &HashMap<String, RoadStyle>, map_id: &str, s: &Site) -> Vec<Piece> {
    if s.approaches.is_empty() {
        return Vec::new();
    }
    let holes: Holes = s.cells().into_iter().collect();
    if holes.is_empty() {
        return Vec::new();
    }
    let cell = s.ground.cell();
    let over_hole = |p: P| -> bool {
        for dx in [-0.08, 0.08] {
            for dz in [-0.08, 0.08] {
                let ix = ((p[0] + dx) / cell).floor() as i64;
                let iz = ((p[1] + dz) / cell).floor() as i64;
                if ix >= 0 && iz >= 0 && holes.contains(&[ix as u32, iz as u32]) {
                    return true;
                }
            }
        }
        false
    };
    let fallback = RoadStyle::builtin("asf2");
    let end_a = s.run.at(s.lay, 0.0).0;
    let end_b = s.run.at(s.lay, s.run.length).0;
    let mut out_pieces = Vec::new();

    for &idx in &s.approaches {
        let shape = &s.lay.edges[idx];
        let Some(edge) = net.edge(shape.edge).filter(|e| e.bridge.is_none() && e.tunnel.is_none() && !super::rail::is_rail(&e.family)) else { continue };
        let style = styles.get(&edge.family).unwrap_or(&fallback);
        let dense = steps(shape.from, shape.to, 1.0);
        if dense.len() < 2 {
            continue;
        }
        let hits: Vec<bool> = dense
            .iter()
            .map(|&st| {
                let (l, r) = shape.section(st);
                let n = ((shape.half * 2.0 / cell.min(2.0)).ceil() as usize).max(2);
                (0..=n).any(|k| {
                    let t = k as f64 / n as f64;
                    over_hole([l[0] + (r[0] - l[0]) * t, l[1] + (r[1] - l[1]) * t])
                })
            })
            .collect();
        if !hits.iter().any(|&h| h) {
            continue;
        }
        // Collect contiguous hole spans and pad each by 3 m into the intact road so the patch
        // tucks smoothly underneath without a diagonal seam at the hole boundary.
        let mut i = 0;
        while i < dense.len() {
            if !hits[i] {
                i += 1;
                continue;
            }
            let mut j = i;
            while j + 1 < dense.len() && hits[j + 1] {
                j += 1;
            }
            let a = (dense[i] - 3.0).max(shape.from);
            let z = (dense[j] + 3.0).min(shape.to);
            i = j + 1;
            if z - a < 0.2 {
                continue;
            }
            let span = steps(a, z, 1.0);
            let mut b = Builder::new(map_id, (z - a).max(1.0), "concrete");
            let skin = b.road(style);
            let rw_surf = road_surface(style, false);
            let (ul, ur) = shape.u_pair();
            const COLS: [f64; 5] = [-1.0, -0.5, 0.0, 0.5, 1.0];

            let near_tunnel = |st: f64| -> Option<f64> {
                let p = shape.curve.at(st).0;
                if super::len(sub(p, end_a)) < 1.2 {
                    Some(0.0)
                } else if super::len(sub(p, end_b)) < 1.2 {
                    Some(s.run.length)
                } else {
                    None
                }
            };
            let start_at_tunnel = near_tunnel(a);
            let end_at_tunnel = near_tunnel(z);

            let pt = |st: f64, c: f64| -> (V, [f64; 2]) {
                let (l, r) = shape.section(st);
                // c = -1 is right, +1 is left (matching `structure::roadway`).
                let t_left = (c + 1.0) * 0.5;
                let p = [r[0] + (l[0] - r[0]) * t_left, r[1] + (l[1] - r[1]) * t_left];
                let d_a = st - a;
                let d_z = z - st;
                // Tuck smoothly beneath the intact `on surface` road at ends not meeting the tunnel.
                let mut lift = 0.016;
                if start_at_tunnel.is_none() && d_a < 2.0 {
                    let f = (d_a / 2.0).clamp(0.0, 1.0);
                    lift = -0.008 + (0.016 + 0.008) * f;
                }
                if end_at_tunnel.is_none() && d_z < 2.0 {
                    let f = (d_z / 2.0).clamp(0.0, 1.0);
                    lift = lift.min(-0.008 + (0.016 + 0.008) * f);
                }
                let mut y = s.ground.height(p) + lift;
                if let Some(t_end) = start_at_tunnel.filter(|_| d_a < 1.2) {
                    let f = (d_a / 1.2).clamp(0.0, 1.0);
                    let [_, d_side] = s.locate(p);
                    let y_tun = s.run.floor(s.lay, s.ground, t_end, d_side.clamp(-s.half, s.half));
                    y = y_tun + (y - y_tun) * f;
                }
                if let Some(t_end) = end_at_tunnel.filter(|_| d_z < 1.2) {
                    let f = (d_z / 1.2).clamp(0.0, 1.0);
                    let [_, d_side] = s.locate(p);
                    let y_tun = s.run.floor(s.lay, s.ground, t_end, d_side.clamp(-s.half, s.half));
                    y = y_tun + (y - y_tun) * f;
                }
                let u = ur as f64 + (ul as f64 - ur as f64) * t_left;
                let v = shape.v_at(st);
                (up(p, y), [u, v])
            };

            for w in span.windows(2) {
                let mid = (w[0] + w[1]) * 0.5 - a;
                for c in COLS.windows(2) {
                    let (p0, uv0) = pt(w[0], c[0]);
                    let (p1, uv1) = pt(w[1], c[0]);
                    let (p2, uv2) = pt(w[1], c[1]);
                    let (p3, uv3) = pt(w[0], c[1]);
                    b.face(mid, skin, &[p0, p1, p2, p3], &[uv0, uv1, uv2, uv3], [0.0, 1.0, 0.0], false);
                }
                let (r0, _) = pt(w[0], -1.0);
                let (r1, _) = pt(w[1], -1.0);
                let (l1, _) = pt(w[1], 1.0);
                let (l0, _) = pt(w[0], 1.0);
                b.walk(mid, &rw_surf, [r0, r1, l1, l0]);
            }
            let mut pcs = b.pieces("house", "hide");
            for p in &mut pcs {
                for l in p.model.lods.iter_mut().filter(|l| l.resolution < 1000.0) {
                    l.set_property("lodnoshadow", "1");
                }
            }
            out_pieces.extend(pcs);
        }
    }
    out_pieces
}

/// The walls that hold the hill back on both sides of the road from `from` to `to`.
fn cutting(out: &mut Builder, s: &Site, skin: Skin, from: f64, to: f64) {
    let ts = steps(from, to, 1.0);
    for side in [1.0, -1.0] {
        let tops: Vec<f64> = ts.iter().map(|&t| s.wall(t, side)).collect();
        let foot: Vec<f64> = ts.iter().map(|&t| s.run.floor(s.lay, s.ground, t, side * s.half)).collect();
        let at = |k: usize, o: f64, y: f64| up(s.run.beside(s.lay, ts[k], side * (s.half + o)), y);
        for k in 1..ts.len() {
            let mid = (ts[k - 1] + ts[k]) * 0.5;
            let l = left(s.run.at(s.lay, mid).1);
            let inwards = [-side * l[0], 0.0, -side * l[1]];
            let wall = |o: f64, y0: [f64; 2], y1: [f64; 2]| ([at(k - 1, o, y0[0]), at(k, o, y0[1]), at(k, o, y1[1]), at(k - 1, o, y1[0])], [[ts[k - 1], -y0[0]], [ts[k], -y0[1]], [ts[k], -y1[1]], [ts[k - 1], -y1[0]]]);
            let (t, f) = ([tops[k - 1], tops[k]], [foot[k - 1], foot[k]]);
            let lip = t.map(|y| y - 0.18);
            let (q, uv) = wall(0.0, f, t);
            out.face(mid, skin, &q, &uv, inwards, false);
            // The coping stands out a little over the road, where the wall is high enough.
            let o = [k - 1, k].map(|k| -0.06 * ((tops[k] - foot[k] - KERB - 0.25) / 0.5).clamp(0.0, 1.0));
            if o[0].min(o[1]) < 0.0 {
                let q = [at(k - 1, o[0], lip[0]), at(k, o[1], lip[1]), at(k, o[1], t[1]), at(k - 1, o[0], t[0])];
                out.face(mid, skin, &q, &[[ts[k - 1], -lip[0]], [ts[k], -lip[1]], [ts[k], -t[1]], [ts[k - 1], -t[0]]], inwards, true);
                out.face(mid, skin, &[q[0], q[1], at(k, 0.0, lip[1]), at(k - 1, 0.0, lip[0])], &[[ts[k - 1], 0.0], [ts[k], 0.0], [ts[k], 0.06], [ts[k - 1], 0.06]], [0.0, -1.0, 0.0], true);
            }
            out.face(mid, skin, &[at(k - 1, o[0], t[0]), at(k, o[1], t[1]), at(k, LINING, t[1]), at(k - 1, LINING, t[0])], &[[ts[k - 1], 0.0], [ts[k], 0.0], [ts[k], LINING], [ts[k - 1], LINING]], [0.0, 1.0, 0.0], false);
            let low = |k: usize| s.ground.height(s.run.beside(s.lay, ts[k], side * (s.half + LINING))).min(tops[k]) - 0.3;
            let (q, uv) = wall(LINING, [low(k - 1), low(k)], t);
            out.face(mid, skin, &q, &uv, v_mul(inwards, -1.0), false);
        }
        // Where the wall begins.
        for (k, dir) in [(0, -1.0), (ts.len() - 1, 1.0)] {
            if ts[k] < 0.01 || ts[k] > s.run.length - 0.01 {
                let y = foot[k] - 0.5;
                let h = v_mul(s.heading(ts[k]), dir);
                out.face(ts[k], skin, &[at(k, 0.0, y), at(k, LINING, y), at(k, LINING, tops[k]), at(k, 0.0, tops[k])], &[[0.0, -y], [LINING, -y], [LINING, -tops[k]], [0.0, -tops[k]]], h, false);
            }
        }
        for a in (0..ts.len() - 1).step_by(2) {
            let b = (a + 2).min(ts.len() - 1);
            if tops[a].max(tops[b]) > foot[a].max(foot[b]) + KERB + 0.1 {
                let y = foot[a].min(foot[b]) - 0.5;
                out.hull((ts[a] + ts[b]) * 0.5, [at(a, 0.0, y), at(b, 0.0, y), at(b, LINING, y), at(a, LINING, y), at(a, 0.0, tops[a]), at(b, 0.0, tops[b]), at(b, LINING, tops[b]), at(a, LINING, tops[a])]);
            }
        }
    }
}

/// The wall the tunnel opens in. `dir` is the way out along it.
fn portal(out: &mut Builder, s: &Site, t: &Tunnel, skin: Skin, at: f64, dir: f64) {
    let wide = s.half + LINING;
    let top = s.top();
    // At the end of a cutting the wall is as high as the ground behind it, and leans with it.
    let dug = at > 0.01 && at < s.run.length - 0.01;
    let behind = |d: f64| s.ground.height(s.run.beside(s.lay, at - dir * PORTAL, d)) - s.run.level(at);
    let (l, r) = (behind(wide), behind(-wide));
    let line = |d: f64| r + (l - r) * (d + wide) / (2.0 * wide);
    let over = (-4..=4).map(|i| wide * i as f64 * 0.25).map(|d| behind(d) - line(d)).fold(0.0, f64::max) + 0.35;
    let (l, r) = ((l + over).max(top + 0.5), (r + over).max(top + 0.5));
    let line = |d: f64| r + (l - r) * (d + wide) / (2.0 * wide);
    let foot = (s.low(at).min(s.low(at - dir * PORTAL)) - s.run.level(at) - 1.0).min(-0.8);
    // The outline over the opening, from its left foot to its right one.
    let outline: Vec<P> = match t.portal.as_str() {
        kind if dug => {
            // Between the walls of a cutting there is nothing but wall round the opening.
            let steps: &[(f64, f64)] = match kind {
                "frame" => &[(0.0, 0.0)],
                "stepped" => &[(1.8, 0.0), (0.2, 0.0), (0.2, 0.6), (-wide * 0.45, 0.6), (-wide * 0.45, 1.2)],
                _ => &[(1.8, 0.0)],
            };
            let side = |k: f64| steps.iter().map(move |(o, y)| [k * (wide + o), line(k * (wide + o)) + y]);
            let mut o = vec![[wide + steps[0].0, foot]];
            o.extend(side(1.0));
            o.extend(side(-1.0).collect::<Vec<_>>().into_iter().rev());
            o.push([-wide - steps[0].0, foot]);
            o
        }
        "frame" => {
            let mut o = grown(&s.inner, LINING + 0.25);
            let n = o.len();
            o[0][1] = foot;
            o[n - 1][1] = foot;
            o
        }
        "stepped" => {
            let (w, h) = (wide + 2.6, top + 0.7);
            let side = [[w, foot], [w, h * 0.42], [w - 1.3, h * 0.42], [w - 1.3, h * 0.74], [w - 2.6, h * 0.74], [w - 2.6, h]];
            side.into_iter().chain(side.into_iter().rev().map(|p| [-p[0], p[1]])).collect()
        }
        _ => {
            let (w, h) = (wide + 1.8, top + 0.8);
            vec![[w, foot], [w, h], [-w, h], [-w, foot]]
        }
    };
    let h = s.heading(at);
    let outwards = v_mul(h, dir);
    let place = |q: P, depth: f64| v_sub(s.point(at, q), v_mul(outwards, depth));
    // The wall with its opening: the outline, and back along the inside.
    let mut poly = outline.clone();
    let n = s.inner.len();
    poly.push([s.inner[n - 1][0], foot]);
    poly.extend(s.inner[1..n - 1].iter().rev());
    poly.push([s.inner[0][0], foot]);
    let area: f64 = (0..poly.len()).map(|k| cross(poly[k], poly[(k + 1) % poly.len()])).sum();
    if area < 0.0 {
        poly.reverse();
    }
    for tri in super::triangulate(&poly) {
        let q = tri.map(|i| poly[i as usize]);
        let uv = q.map(|p| [p[0], -p[1]]);
        out.face(at, skin, &q.map(|p| place(p, 0.0)), &uv, outwards, false);
        out.face(at, skin, &q.map(|p| place(p, PORTAL)), &uv, v_mul(outwards, -1.0), false);
    }
    // Its top and sides, with a coping standing out a little over a wall.
    for w in outline.windows(2) {
        let q = [place(w[0], 0.0), place(w[1], 0.0), place(w[1], PORTAL), place(w[0], PORTAL)];
        let long = super::len(sub(w[1], w[0]));
        let n = [w[1][1] - w[0][1], w[0][0] - w[1][0]];
        let l = left(s.run.at(s.lay, at).1);
        out.face(at, skin, &q, &[[0.0, 0.0], [long, 0.0], [long, PORTAL], [0.0, PORTAL]], [l[0] * n[0], n[1], l[1] * n[0]], false);
        if (dug || t.portal != "frame") && (w[0][0] - w[1][0]).abs() > 0.5 {
            let out_by = 0.1 * (w[0][0] - w[1][0]).signum();
            let (a, b) = ([w[0][0] + out_by, w[0][1]], [w[1][0] - out_by, w[1][1]]);
            let c = |p: P, depth: f64, o: f64| place([p[0], p[1] + o], depth);
            let (f, r) = (-0.12, PORTAL + 0.1);
            let c = [c(a, f, -0.02), c(b, f, -0.02), c(b, r, -0.02), c(a, r, -0.02), c(a, f, 0.2), c(b, f, 0.2), c(b, r, 0.2), c(a, r, 0.2)];
            out.solid(at, skin, &c, 0, false);
        }
    }
    // A ring round the opening, standing out of the wall.
    let (inner, ring) = (&s.inner, grown(&s.inner, 0.45));
    let mut v = 0.0;
    for k in 1..inner.len() {
        let long = super::len(sub(ring[k], ring[k - 1]));
        let low = |p: P| [p[0], if p[1] < 0.0 { foot } else { p[1] }];
        let (a, b, c, d) = (low(inner[k - 1]), low(inner[k]), low(ring[k]), low(ring[k - 1]));
        let uv = [[v, 0.0], [v + long, 0.0], [v + long, 0.45], [v, 0.45]];
        out.face(at, skin, &[place(a, -0.1), place(b, -0.1), place(c, -0.1), place(d, -0.1)], &uv, outwards, true);
        let centre = s.point(at, [0.0, 1.0]);
        let m = v_mul(v_add(place(c, 0.0), place(d, 0.0)), 0.5);
        out.face(at, skin, &[place(d, -0.1), place(c, -0.1), place(c, 0.02), place(d, 0.02)], &[[v, 0.0], [v + long, 0.0], [v + long, 0.12], [v, 0.12]], v_sub(m, centre), true);
        out.face(at, skin, &[place(a, -0.1), place(b, -0.1), place(b, 0.02), place(a, 0.02)], &[[v, 0.0], [v + long, 0.0], [v + long, 0.12], [v, 0.12]], v_sub(centre, m), true);
        v += long;
    }
    // Projecting keystone at the crown of the portal ring + flanking buttress pilasters on wall portals.
    let crown_y = s.inner.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    let key_box = {
        let c = |d: f64, depth: f64, y: f64| place([d, y], depth);
        [
            c(-0.34, -0.18, crown_y - 0.04),
            c(0.34, -0.18, crown_y - 0.04),
            c(0.34, 0.02, crown_y - 0.04),
            c(-0.34, 0.02, crown_y - 0.04),
            c(-0.42, -0.18, crown_y + 0.56),
            c(0.42, -0.18, crown_y + 0.56),
            c(0.42, 0.02, crown_y + 0.56),
            c(-0.42, 0.02, crown_y + 0.56),
        ]
    };
    out.solid(at, skin, &key_box, 0, true);
    if t.portal != "frame" {
        let p_high = outline.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
        let pil_h = if t.portal == "stepped" { p_high * 0.74 } else { p_high };
        for side in [-1.0, 1.0] {
            let d0 = side * (s.half + LINING + 0.35);
            let d1 = side * (s.half + LINING + 0.95);
            let (lo_d, hi_d) = (d0.min(d1), d0.max(d1));
            let c = |d: f64, depth: f64, y: f64| place([d, y], depth);
            let pil = [
                c(lo_d, -0.22, foot),
                c(hi_d, -0.22, foot),
                c(hi_d, 0.04, foot),
                c(lo_d, 0.04, foot),
                c(lo_d, -0.22, pil_h),
                c(hi_d, -0.22, pil_h),
                c(hi_d, 0.04, pil_h),
                c(lo_d, 0.04, pil_h),
            ];
            out.solid(at, skin, &pil, 1, true);
        }
    }
    // Solid beside the opening and over it.
    let w = outline.iter().map(|p| p[0]).fold(0.0, f64::max);
    let high = outline.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    let side_high = if t.portal == "stepped" { high * 0.74 } else { high };
    let block = |d0: f64, d1: f64, y0: f64, y1: f64| {
        let c = |d: f64, depth: f64, y: f64| place([d, y], depth);
        [c(d0, 0.0, y0), c(d1, 0.0, y0), c(d1, PORTAL, y0), c(d0, PORTAL, y0), c(d0, 0.0, y1), c(d1, 0.0, y1), c(d1, PORTAL, y1), c(d0, PORTAL, y1)]
    };
    out.hull(at, block(s.half, w, foot, side_high));
    out.hull(at, block(-w, -s.half, foot, side_high));
    let clear = s.inner.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    out.hull(at, block(-s.half, s.half, clear, high.max(clear + 0.1)));
}

/// The ground of the cells taken out, all but what runs through the tube: one model for each
/// group of cells that touch.
fn around(textures: Option<&Textures>, map_id: &str, s: &Site) -> Vec<Piece> {
    let cells: Holes = s.cells().into_iter().collect();
    let cell = s.ground.cell();
    let mut out = Vec::new();
    for group in crate::holes::groups(&cells) {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for c in &group {
            for k in 0..2 {
                lo[k] = lo[k].min(c[k] as f64 * cell);
                hi[k] = hi[k].max((c[k] + 1) as f64 * cell);
            }
        }
        let size = [hi[0] - lo[0], hi[1] - lo[1]];
        let mut b = Builder::new(map_id, 1.0, "dirt");
        let (texture, image) = s.ground.picture(textures, map_id, lo, size);
        let material = format!("{}\\{}\\s_ground.rvmat", map_id.to_ascii_lowercase(), super::MODEL_FOLDER);
        let skin = b.add_skin(&texture, &material, 1.0, Some(super::structure::ground_material()));
        for c in &group {
            let (x, z) = (c[0] as f64 * cell, c[1] as f64 * cell);
            // The two triangles of the cell, as the game has them.
            for tri in [[[x, z], [x + cell, z], [x, z + cell]], [[x + cell, z + cell], [x, z + cell], [x + cell, z]]] {
                let lift = |p: P| up(p, s.ground.height(p) - under_road(s, p));
                let mut solid = Vec::new();
                cut(s, tri, true, &mut solid, &mut |poly: &[P]| {
                    let uv = |p: P| [(p[0] - lo[0]) / size[0], (hi[1] - p[1]) / size[1]];
                    // A few millimetres over one another, so no crack opens where big pieces meet
                    // small ones.
                    let mid = mul(poly.iter().fold([0.0; 2], |s, p| add(s, *p)), 1.0 / poly.len() as f64);
                    let poly: Vec<P> = poly.iter().map(|p| add(*p, mul(super::unit(sub(*p, mid)), 0.006))).collect();
                    for k in 1..poly.len() - 1 {
                        let t = [poly[0], poly[k], poly[k + 1]];
                        b.face(0.5, skin, &t.map(lift), &t.map(uv), [0.0, 1.0, 0.0], false);
                        let q = [t[0], t[1], t[2], t[2]].map(lift);
                        b.walk(0.5, "dirt_ext", q);
                    }
                });
                for t in solid {
                    b.wedge(0.5, t.map(|p| v_sub(lift(p), [0.0, 0.3, 0.0])), t.map(lift));
                }
            }
        }
        for mut p in b.pieces("", "hide") {
            if let Some(i) = &image {
                p.textures.push((texture.clone(), i.clone()));
            }
            out.push(p);
        }
    }
    out
}

/// The ground put back lies a little lower where a road comes to the tunnel over it, so the
/// fixed-height approach road laid across the hole cells sits cleanly above it without z-fighting.
fn under_road(s: &Site, p: P) -> f64 {
    let [t, d] = s.locate(p);
    let out = t.min(s.run.length - t);
    // What is left of it on the first steps of the tunnel's own road goes down under that.
    if out > 0.0 && out < 0.4 && d.abs() < s.half + LINING * 0.5 && s.ground.height(p) - s.run.level(t) - s.floor(t, d) < 0.3 {
        return 0.002 + out;
    }
    let mut drop = 0.0f64;
    // Any approach road crossing these hole cells (including curved or angled approaches).
    for &idx in &s.approaches {
        let e = &s.lay.edges[idx];
        let (along, off) = super::structure::nearest(&e.curve, p);
        if along >= e.from - 0.5 && along <= e.to + 0.5 && off < e.half * 1.05 {
            let fade = ((e.half * 1.02 - off) / (e.half * 0.18).max(0.25)).clamp(0.0, 1.0);
            drop = drop.max(0.035 * fade);
        }
    }
    if out <= 0.1 && out >= -60.0 {
        let road = s.run.parts.iter().map(|p| s.lay.edges[p.shape].half).fold(f64::MAX, f64::min);
        let straight = 0.035 * ((road * 0.95 - d.abs()) / 0.5).clamp(0.0, 1.0);
        drop = drop.max(straight);
    }
    drop
}

/// Hands the parts of triangle `tri` that are outside the tube to `keep`, in triangles as big
/// as they can be and, along the walls, small pieces cut on the line. The bigger ones, up to
/// inside the walls, go to `solid` too when it is `open` to them: the game minds many parts.
fn cut(s: &Site, tri: [P; 3], mut open: bool, solid: &mut Vec<[P; 3]>, keep: &mut dyn FnMut(&[P])) {
    let centre = mul(add(add(tri[0], tri[1]), tri[2]), 1.0 / 3.0);
    let reach = tri.iter().map(|p| super::len(sub(*p, centre))).fold(0.0, f64::max);
    // How fast the ground can come to the wall, with how steep it is here.
    let h = tri.map(|p| s.ground.height(p));
    let run = super::len(sub(tri[1], tri[0])).min(super::len(sub(tri[2], tri[1]))).min(super::len(sub(tri[0], tri[2])));
    let steep = (h[0].max(h[1]).max(h[2]) - h[0].min(h[1]).min(h[2])) / run.max(1e-9);
    let f = s.inside(centre);
    if f.abs() > reach * (1.3 + steep) {
        if f < 0.0 {
            keep(&tri);
            if open {
                solid.push(tri);
            }
        }
        return;
    }
    if open && reach < 2.0 {
        open = false;
        if f < 0.0 && tri.iter().all(|p| s.inside(*p) < LINING * 0.4) {
            solid.push(tri);
        }
    }
    if reach > 0.22 {
        let m = [[0, 1], [1, 2], [2, 0]].map(|[a, b]| mul(add(tri[a], tri[b]), 0.5));
        for t in [[tri[0], m[0], m[2]], [m[0], tri[1], m[1]], [m[2], m[1], tri[2]], [m[0], m[1], m[2]]] {
            cut(s, t, open, solid, keep);
        }
        return;
    }
    let v = tri.map(|p| s.inside(p));
    let mut poly = Vec::with_capacity(4);
    for k in 0..3 {
        let (a, b) = (k, (k + 1) % 3);
        if v[a] <= 0.0 {
            poly.push(tri[a]);
        }
        if (v[a] <= 0.0) != (v[b] <= 0.0) {
            poly.push(add(tri[a], mul(sub(tri[b], tri[a]), v[a] / (v[a] - v[b]))));
        }
    }
    if poly.len() >= 3 {
        keep(&poly);
    }
}

/// The surface of the ground in a picture: each surface's own texture, tinted by the satellite
/// image as the game tints it close up.
pub(super) fn paint(textures: &Textures, look: &super::structure::Look, lo: P, size: P) -> junction::Image {
    let (mpp, cap) = if textures.is_full() { (0.012, 2048) } else { (0.04, 512) };
    let side = |m: f64| ((m / mpp) as u32).next_power_of_two().clamp(128, cap);
    let (w, h) = (side(size[0]), side(size[1]));
    let px_per_tile = (look.tile / size[0].max(1e-3) * w as f64).max(look.tile / size[1].max(1e-3) * h as f64);
    let layers: Vec<_> = look.layers.iter().enumerate().map(|(k, t)| if look.ids.contains(&(k as u8)) { textures.surface(t, px_per_tile) } else { None }).collect();
    junction::paint(w, h, |x, y| {
        let p = [lo[0] + (x as f64 + 0.5) / w as f64 * size[0], lo[1] + (1.0 - (y as f64 + 0.5) / h as f64) * size[1]];
        let (mut c, mut whole) = ([0.0f64; 3], 0.0);
        for (id, sat, share) in look.at(p) {
            let own = layers.get(id as usize).and_then(|l| l.as_ref());
            let colour = match (own, sat) {
                (Some((t, mean)), sat) => {
                    // Surfaces run east and south over the ground.
                    let raw = t.texel(p[0] / look.tile, -p[1] / look.tile);
                    let tinted = |k: usize| sat.map_or(raw[k], |s| s[k] * (raw[k] / mean[k].max(0.05)).clamp(0.4, 1.6));
                    [0, 1, 2].map(|k| raw[k] * 0.55 + tinted(k) * 0.45)
                }
                (None, Some(sat)) => sat,
                (None, None) => continue,
            };
            for k in 0..3 {
                c[k] += colour[k] * share;
            }
            whole += share;
        }
        let c = c.map(|v| (v / whole.max(1e-6) * 255.0).clamp(0.0, 255.0) as u8);
        [c[0], c[1], c[2], 255]
    })
}

#[cfg(test)]
mod tests {
    use super::super::{layout, pieces as all, styles};
    use super::*;
    use crate::terrain::Heightmap;

    /// A road through a ridge 20 m high.
    fn ridge(t: Tunnel) -> (RoadNet, Heightmap) {
        let mut h = Heightmap::new(64, 64, 4.0, 50.0);
        for j in 0..64 {
            for i in 0..64 {
                let d = (i as f32 * 4.0 - 128.0).abs();
                h.set(i, j, 50.0 + ((60.0 - d) * 0.8).clamp(0.0, 20.0));
            }
        }
        let mut n = RoadNet::default();
        let a = n.add_node([66.0, 100.0]);
        let e = n.add_node([190.0, 101.0]);
        let id = n.connect(a, e, "asf2").unwrap();
        n.edges.iter_mut().find(|e| e.id == id).unwrap().tunnel = Some(t);
        (n, h)
    }

    #[test]
    fn profiles_are_convex_and_as_high_as_asked() {
        for k in KINDS {
            for (half, height) in [(4.5, 5.5), (3.0, 8.0), (7.0, 4.5)] {
                let p = profile(k.id, half, height);
                assert!((p.iter().map(|q| q[1]).fold(f64::MIN, f64::max) - height).abs() < 1e-9, "{}", k.id);
                for w in p.windows(3) {
                    assert!(cross(sub(w[1], w[0]), sub(w[2], w[1])) > -1e-9, "{} {w:?}", k.id);
                }
                let o = grown(&p, 0.4);
                assert!(o.iter().all(|q| q[1].is_finite()) && o.iter().map(|q| q[1]).fold(f64::MIN, f64::max) > height + 0.35);
            }
        }
    }

    #[test]
    fn the_ground_is_taken_out_where_it_runs_through_the_tube_and_put_back_round_it() {
        for k in KINDS {
            let (n, h) = ridge(Tunnel::new(k.id));
            let st = styles(None, &n);
            let lay = layout(&n, &st);
            let g = Ground::around(&n, &lay, &h);
            let cells = holes(&n, &lay, &g);
            assert!(!cells.is_empty() && cells.len() < 60, "{}", cells.len());
            // At both ends and not in the middle, where the tunnel is deep.
            assert!(cells.iter().all(|c| c[0] < 24 || c[0] > 40), "{cells:?}");
            let run = &tunnels(&n, &lay, &g)[0];
            let t = n.edges[0].tunnel.clone().unwrap();
            let site = Site::new(run, &lay, &g, &t);
            let models = around(None, "m", &site);
            assert_eq!(models.len(), 2);
            // Every bit of the cells is either in the tube or covered by the ground put back.
            let mut tris = Vec::new();
            for p in &models {
                let l = &p.model.lods[0];
                for f in &l.faces {
                    let q: Vec<P> = f.vertices[..f.count as usize].iter().map(|v| l.points[v.point as usize].0).map(|q| [(q[0] + p.origin[0]) as f64, (q[2] + p.origin[1]) as f64]).collect();
                    // Slivers on the line cover nothing.
                    if cross(sub(q[1], q[0]), sub(q[2], q[0])).abs() > 1e-3 {
                        tris.push([q[0], q[1], q[2]]);
                    }
                }
            }
            let covered = |p: P| {
                tris.iter().any(|t| {
                    let s = [0, 1, 2].map(|k| cross(sub(t[(k + 1) % 3], t[k]), sub(p, t[k])));
                    s.iter().all(|v| *v > -1e-3) || s.iter().all(|v| *v < 1e-3)
                })
            };
            for c in &cells {
                for a in 0..7 {
                    for b in 0..7 {
                        let p = [(c[0] as f64 + (a as f64 + 0.37) / 7.0) * 4.0, (c[1] as f64 + (b as f64 + 0.41) / 7.0) * 4.0];
                        let f = site.inside(p);
                        if f.abs() > 0.12 {
                            assert_eq!(covered(p), f < 0.0, "{} {p:?} {f}", k.id);
                        }
                    }
                }
            }
            let list = all(&n, &st, None, &g, "m");
            assert!(list.iter().filter(|p| p.height.is_some()).all(|p| p.underground));
        }
    }

    #[test]
    fn a_kit_lays_its_tubes_and_portals_through_the_hill() {
        let kit = std::sync::Arc::new(super::super::kit::tests::test_tunnel_kit());
        let mut t = Tunnel::new("box");
        t.take_kit("Test_tunnel-00000000.dzkit", &kit.manifest);
        assert_eq!(t.kit(), Some("Test_tunnel-00000000.dzkit"));
        let (n, h) = ridge(t.clone());
        let st = styles(None, &n);
        let lay = layout(&n, &st);
        let g = Ground::around(&n, &lay, &h);
        let textures = Textures::new(Path::new(""));
        textures.put_kit("Test_tunnel-00000000.dzkit", kit.clone());
        let list = all(&n, &st, Some(&textures), &g, "m");
        let run = &tunnels(&n, &lay, &g)[0];
        let site = Site::new(run, &lay, &g, &t);
        let (from, to) = site.tube;
        assert!(from > 1.0 && to < run.length - 1.0, "{from} {to}");
        // The kit's parts, named after it, are buildings down in the ground.
        let of_kit = |p: &&Piece| p.model.property("class").as_deref() == Some("house") && p.model.lod(forest_core::mlod::LOD_MEMORY).is_some_and(|m| m.selection_centres().iter().any(|(n, _)| *n == "LB"));
        let kit_parts: Vec<&Piece> = list.iter().filter(of_kit).collect();
        assert!(kit_parts.len() >= 2 + ((to - from - 4.0) / 8.0).round() as usize - 1, "{}", kit_parts.len());
        assert!(kit_parts.iter().all(|p| p.model.lods.iter().filter(|l| l.property("map").is_some()).all(|l| l.property("map").as_deref() == Some("hide"))));
        assert!(kit_parts.iter().all(|p| p.underground && p.model.property("class").as_deref() == Some("house")));
        // The road of the kit is where the road of the tunnel is.
        for p in &kit_parts {
            let m = p.model.lod(forest_core::mlod::LOD_MEMORY).unwrap();
            for (_, c) in m.selection_centres() {
                let at = [c[0] as f64 + p.origin[0] as f64, c[2] as f64 + p.origin[1] as f64];
                let [d, _] = site.locate(at);
                assert!((c[1] as f64 + p.height.unwrap() as f64 - run.level(d)).abs() < 0.3, "{c:?}");
            }
        }
        // The ground is taken out round the kit's tube, and put back over it.
        let cells = holes(&n, &lay, &g);
        assert!(!cells.is_empty() && cells.len() < 60, "{}", cells.len());
        assert!(site.top() > 5.4 && site.top() < 5.6, "{}", site.top());
        assert!(list.iter().any(|p| p.part == super::super::packing::Part::Tunnels && p.model.property("class").is_none()));
        // Without the kit the tunnel is of its own kind.
        let plain = all(&n, &st, None, &g, "m");
        assert!(!plain.is_empty() && !plain.iter().any(|p| of_kit(&p)));
        // Older versions read it as a vaulted tunnel; the outline is kept.
        let json = serde_json::to_string(&n).unwrap();
        assert!(json.contains("\"shape\""));
        let read: RoadNet = serde_json::from_str(&json).unwrap();
        assert_eq!(read, n);
        assert_eq!(kind(&read.edges[0].tunnel.as_ref().unwrap().kind).id, "vault");
        assert!(!serde_json::to_string(&ridge(Tunnel::new("box")).0).unwrap().contains("shape"));
        assert_eq!(super::super::kit::used(&n).into_iter().collect::<Vec<_>>(), ["Test_tunnel-00000000.dzkit"]);
    }

    #[test]
    fn tunnels_are_kept_by_the_project_and_unknown_kinds_still_open() {
        let (n, _) = ridge(Tunnel { dip: 2.0, underground_trigger: false, ..Tunnel::new("box") });
        let json = serde_json::to_string(&n).unwrap();
        assert_eq!(serde_json::from_str::<RoadNet>(&json).unwrap(), n);
        let newer = json.replace("\"box\"", "\"of the future\"");
        let read: RoadNet = serde_json::from_str(&newer).unwrap();
        assert_eq!(kind(&read.edges[0].tunnel.as_ref().unwrap().kind).id, "vault");
        // Older project without `underground_trigger` defaults to enabled.
        let older = json.replace(",\"underground_trigger\":false", "");
        let read_old: RoadNet = serde_json::from_str(&older).unwrap();
        assert!(read_old.edges[0].tunnel.as_ref().unwrap().underground_trigger);
    }

    #[test]
    fn tunnel_models_are_houses_with_upward_roadway_and_approach_over_holes() {
        let (mut n, h) = ridge(Tunnel::new("vault"));
        // Add an approach road leading straight into the tunnel's start node (which sits near hole cells).
        let start_node = n.edges[0].a;
        let approach = n.add_node([16.0, 100.0]);
        n.connect(approach, start_node, "asf2").unwrap();
        let st = styles(None, &n);
        let lay = layout(&n, &st);
        let g = Ground::around(&n, &lay, &h);
        let list = all(&n, &st, None, &g, "m");

        // Tunnel tube pieces use `class=house` (like vanilla tunnels/bunkers) and face roadway up.
        let tube_pieces: Vec<_> = list.iter().filter(|p| p.part == super::super::packing::Part::Tunnels && p.model.property("class").as_deref() == Some("house")).collect();
        assert!(!tube_pieces.is_empty());
        for p in &tube_pieces {
            let rw = p.model.lod(forest_core::mlod::LOD_ROADWAY).unwrap();
            assert!(!rw.faces.is_empty());
            for f in &rw.faces {
                // MLOD convention: upward-facing roadway stores normal pointing into -Y (same as vanilla asf2_12.p3d).
                let norm = rw.normals[f.vertices[0].normal as usize];
                assert!(norm[1] < -0.5, "roadway face normal must point up in MLOD: {norm:?}");
            }
        }

        // The approach road stretch over tunnel holes is patched by a `class=house`, `underground=true`
        // model belonging to the tunnel (`Part::Tunnels`, `lodnoshadow=1`) with upward-facing roadway.
        let approach_patches: Vec<_> = list
            .iter()
            .filter(|p| {
                p.part == super::super::packing::Part::Tunnels
                    && p.underground
                    && p.height.is_some()
                    && p.model.property("class").as_deref() == Some("house")
                    && p.model.lods.first().and_then(|l| l.property("lodnoshadow")).as_deref() == Some("1")
            })
            .collect();
        assert!(!approach_patches.is_empty(), "approach road over tunnel holes must be patched by a tunnel house model");
        for p in &approach_patches {
            let vis = p.model.lod(1.0).unwrap();
            assert!(vis.points.iter().all(|(_, f)| *f == 0));
            let rw = p.model.lod(forest_core::mlod::LOD_ROADWAY).unwrap();
            assert!(!rw.faces.is_empty());
            for f in &rw.faces {
                let norm = rw.normals[f.vertices[0].normal as usize];
                assert!(norm[1] < -0.5, "approach roadway face normal must point up in MLOD: {norm:?}");
            }
        }
        // Every tunnel piece (tube, approach patch, ground around) carries the underground flag.
        assert!(list.iter().filter(|p| p.part == super::super::packing::Part::Tunnels).all(|p| p.underground));
    }

    #[test]
    fn underground_triggers_sync_with_mission_and_keep_manual_entries() {
        let (n, h) = ridge(Tunnel::new("vault"));
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("TMap", 64, 4.0), 50.0);
        w.height = h;
        w.road_net = n;
        let mut m = crate::mission::templates::new_mission(&w.meta);
        // Add a manual trigger that must never be touched by tunnel sync.
        if let Some(d) = m.json_mut("cfgundergroundtriggers.json") {
            d.value["Triggers"].as_array_mut().unwrap().push(serde_json::json!({
                "Comment": "My manual bunker",
                "Position": [10.0, 20.0, 30.0],
                "Orientation": [0, 0, 0],
                "Size": [10, 5, 10],
                "EyeAccommodation": 0,
                "Breadcrumbs": []
            }));
        }
        let added = sync_mission_triggers(&w, None, &mut m);
        assert!(added >= 4, "expected outer + transitioning (+ inner) triggers, got {added}");
        let arr = m.json("cfgundergroundtriggers.json").unwrap().value["Triggers"].as_array().unwrap();
        assert_eq!(arr.len(), 1 + added);
        assert_eq!(arr[0]["Comment"], "My manual bunker");
        assert!(arr[1..].iter().all(|t| t["Comment"] == TRIGGER_COMMENT));

        // Disabling `underground_trigger` removes only the generated entries and keeps the manual one.
        w.road_net.edges[0].tunnel.as_mut().unwrap().underground_trigger = false;
        let after = sync_mission_triggers(&w, None, &mut m);
        assert_eq!(after, 0);
        let arr = m.json("cfgundergroundtriggers.json").unwrap().value["Triggers"].as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["Comment"], "My manual bunker");
    }
}
