//! Generated bridges: a road of the network on a deck that keeps its height while the ground
//! falls away, on piers, with railings, in several kinds and materials.
//!
//! The deck begins and ends on the ground and is drawn over everything between like a tight
//! rope: straight from bank to bank, never under the ground, with a hump on top when it is to
//! clear something (a flyover). Near its ends it stands on solid ground walls; where it is high
//! enough it runs on piers, which keep off the roads below. Roads joined end to end that are
//! both bridges are one bridge.

use super::structure::{hump, material, penetration, road_surface, roadway, runs, steps, surface, up, v_add, v_mul, v_sub, Builder, Ground, RoadLook, Row, Run, Skin, KERB, LIFT, V};
use super::{left, Layout, Piece, RoadNet, RoadStyle, P};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// How a bridge is made. Kinds and materials are names, so a project from a newer version with
/// kinds this one does not know still opens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bridge {
    /// One of `KINDS`.
    pub kind: String,
    /// A material of `structure::MATERIALS`; empty for the kind's own.
    pub material: String,
    /// One of `RAILS`; empty for the kind's own.
    pub rail: String,
    /// Metres between piers; 0 for none.
    pub span: f32,
    /// How much higher than a straight line from end to end its middle is, m.
    pub rise: f32,
    /// Metres of walkway added on each side.
    pub walk: f32,
    /// Where the deck is lower over the ground than this, it stands on solid walls, m.
    pub solid: f32,
    /// The deck of the bridge's own material instead of the road's surface.
    pub bare: bool,
    /// Of a kit with towers: where they stand, in hundredths of the bridge's length from each
    /// end.
    pub towers: f32,
}

impl Default for Bridge {
    fn default() -> Self {
        Bridge::new("beams")
    }
}

/// A kind of bridge: its name, what it is made of and the metres between its piers.
pub struct Kind {
    pub id: &'static str,
    pub name: &'static str,
    pub material: &'static str,
    pub rail: &'static str,
    pub span: f32,
    bare: bool,
    /// Thickness of the deck and of the beams under it, m.
    slab: f64,
    under: f64,
}

pub const KINDS: &[Kind] = &[
    Kind { id: "beams", name: "Beams", material: "concrete", rail: "wall", span: 18.0, bare: false, slab: 0.3, under: 0.8 },
    Kind { id: "arches", name: "Arches", material: "stone", rail: "wall", span: 12.0, bare: false, slab: 0.55, under: 0.0 },
    Kind { id: "girders", name: "Steel girders", material: "steel_bridge", rail: "bars", span: 24.0, bare: false, slab: 0.25, under: 1.0 },
    Kind { id: "truss", name: "Steel truss", material: "steel_bridge", rail: "bars", span: 32.0, bare: false, slab: 0.25, under: 0.45 },
    Kind { id: "timber", name: "Wooden", material: "timber", rail: "planks", span: 7.0, bare: true, slab: 0.12, under: 0.35 },
];

/// Railings: their id and name.
pub const RAILS: &[(&str, &str)] = &[("wall", "Wall"), ("bars", "Bars"), ("planks", "Planks"), ("none", "No railing")];

pub fn kind(id: &str) -> &'static Kind {
    KINDS.iter().find(|k| k.id == id).unwrap_or(&KINDS[0])
}

impl Bridge {
    /// A bridge of the kind `id` as it is usually built.
    pub fn new(id: &str) -> Bridge {
        let k = kind(id);
        Bridge { kind: k.id.into(), material: String::new(), rail: String::new(), span: k.span, rise: 0.0, walk: 0.0, solid: 1.0, bare: k.bare, towers: 22.0 }
    }
}

/// The bridges of a network, with the height of their decks.
pub fn bridges(net: &RoadNet, lay: &Layout, ground: &Ground) -> Vec<Run> {
    let mut list = runs(net, lay, |e| e.bridge.is_some());
    for r in &mut list {
        let Some(b) = settings(net, lay, r) else { continue };
        let width = r.parts.iter().map(|p| lay.edges[p.shape].half).fold(0.0, f64::max) + b.walk.max(0.0) as f64;
        // The highest ground across the deck, along it.
        let n = r.length.ceil().max(1.0) as usize;
        let points: Vec<P> = (0..=n)
            .map(|k| {
                let t = r.length * k as f64 / n as f64;
                let h = (-2..=2).map(|i| ground.height(r.beside(lay, t, width * i as f64 * 0.5))).fold(f64::MIN, f64::max);
                [t, h + LIFT]
            })
            .collect();
        let rope = over(&points);
        let (length, rise) = (r.length, b.rise.max(0.0) as f64);
        r.set_level(|t| line_at(&rope, t) + hump(t, length, rise));
    }
    list
}

/// The settings a bridge of several roads takes: those of its first.
fn settings<'a>(net: &'a RoadNet, lay: &Layout, r: &Run) -> Option<&'a Bridge> {
    net.edge(lay.edges[r.parts.first()?.shape].edge)?.bridge.as_ref()
}

/// The tight rope over the points (by their distance): the upper side of their hull.
fn over(points: &[P]) -> Vec<P> {
    let mut out: Vec<P> = Vec::new();
    for p in points {
        while let [.., a, b] = out[..] {
            if (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) < 0.0 {
                break;
            }
            out.pop();
        }
        out.push(*p);
    }
    out
}

fn line_at(line: &[P], x: f64) -> f64 {
    let k = line.partition_point(|p| p[0] < x).clamp(1, line.len().max(2) - 1);
    let (Some(a), Some(b)) = (line.get(k - 1), line.get(k)) else { return line.first().map_or(0.0, |p| p[1]) };
    a[1] + (b[1] - a[1]) * ((x - a[0]) / (b[0] - a[0]).max(1e-9)).clamp(0.0, 1.0)
}

/// Everything the parts of one bridge need.
struct Site<'a> {
    run: &'a Run,
    lay: &'a Layout,
    ground: &'a Ground,
    kind: &'static Kind,
    main: Skin,
    /// The concrete of slabs and piers of steel bridges.
    plain: Skin,
    half: f64,
    /// Where the solid ends stop and the piers begin.
    open: (f64, f64),
}

impl Site<'_> {
    fn point(&self, t: f64, d: f64) -> P {
        self.run.beside(self.lay, t, d)
    }
    fn deck(&self, t: f64, d: f64) -> V {
        up(self.point(t, d), self.run.floor(self.lay, self.ground, t, d))
    }
    /// The lowest ground across the deck at `t`.
    fn low(&self, t: f64) -> f64 {
        (-2..=2).map(|i| self.ground.height(self.point(t, self.half * i as f64 * 0.5))).fold(f64::MAX, f64::min)
    }
    /// The four corners of a block across the deck from `t0` to `t1`, between the distances
    /// `d0` and `d1` from its middle, with its bottom and top given by `t`.
    fn block(&self, (t0, t1): (f64, f64), (d0, d1): (f64, f64), low: impl Fn(f64) -> f64, high: impl Fn(f64) -> f64) -> [V; 8] {
        let c = [(t0, d0), (t1, d0), (t1, d1), (t0, d1)];
        let at = |(t, d): (f64, f64), y: f64| up(self.point(t, d), y);
        [at(c[0], low(t0)), at(c[1], low(t1)), at(c[2], low(t1)), at(c[3], low(t0)), at(c[0], high(t0)), at(c[1], high(t1)), at(c[2], high(t1)), at(c[3], high(t0))]
    }
}

/// The models of every bridge of the network. Kits of one's own models are read with
/// `textures`; without them, or when a kit cannot be read, such a bridge is made of beams.
pub fn pieces(net: &RoadNet, lay: &Layout, styles: &HashMap<String, RoadStyle>, textures: Option<&super::junction::Textures>, ground: &Ground, map_id: &str) -> Vec<Piece> {
    use rayon::prelude::*;
    bridges(net, lay, ground)
        .into_par_iter()
        .flat_map(|run| {
            let Some(b) = settings(net, lay, &run) else { return Vec::new() };
            let build = || {
                let mut out = Vec::new();
                let kit = super::kit::name_in(&b.kind).and_then(|name| Some((name, textures?.kit(name)?)));
                match kit {
                    Some((name, kit)) => out.extend(of_kit(net, lay, styles, textures, ground, map_id, &run, b, name, &kit)),
                    None => out.extend(model(net, lay, styles, textures, ground, map_id, &run, b)),
                }
                out.extend(super::rail::decks(net, lay, ground, &run, textures, map_id, "railway"));
                out
            };
            let Some(t) = textures else { return build() };
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            "bridge".hash(&mut h);
            map_id.hash(&mut h);
            run.hash_run(lay, &mut h);
            ground.hash_for_run(lay, &run, &mut h);
            if let Ok(json) = serde_json::to_vec(b) {
                json.hash(&mut h);
            }
            let half = run.parts.iter().map(|p| lay.edges[p.shape].half).fold(0.0, f64::max) + b.walk.max(0.0) as f64;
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
            for eb in nearby_roads(&run, lay, half) {
                eb.edge.edge.hash(&mut h);
                eb.edge.half.to_bits().hash(&mut h);
                for q in &eb.edge.curve.pts {
                    q[0].to_bits().hash(&mut h);
                    q[1].to_bits().hash(&mut h);
                }
            }
            t.cached_pieces(h.finish(), build)
        })
        .collect()
}

/// A bridge made of the parts of a kit. The road of its parts is stretched to the paved part of
/// the road, with the road's own surface laid over it (unless the bridge has a surface of its
/// own); what stands beside it keeps its size, moved out by the walkways.
#[allow(clippy::too_many_arguments)]
fn of_kit(net: &RoadNet, lay: &Layout, styles: &HashMap<String, RoadStyle>, textures: Option<&super::junction::Textures>, ground: &Ground, map_id: &str, run: &Run, b: &Bridge, name: &str, kit: &super::kit::Kit) -> Vec<Piece> {
    let walk = b.walk.max(0.0) as f64;
    let half = run.parts.iter().map(|p| lay.edges[p.shape].half).fold(0.0, f64::max) + walk;
    let fallback = RoadStyle::builtin("asf2");
    let style_of = |p: &super::structure::Part| net.edge(lay.edges[p.shape].edge).map(|e| (e, styles.get(&e.family).unwrap_or(&fallback)));
    let paved = |p: &super::structure::Part| {
        let band = style_of(p).and_then(|(e, st)| (!super::rail::is_rail(&e.family)).then(|| super::structure::opaque_band_style(&e.family, st)).flatten());
        lay.edges[p.shape].half * (1.0 - 2.0 * band.unwrap_or(0.1))
    };
    let road = run.parts.iter().map(paved).fold(0.0, f64::max);
    let map = run.parts.first().and_then(style_of).map_or_else(|| "road".to_string(), |(_, s)| s.map.clone());

    let mut out = Builder::new(map_id, run.length, "concrete");
    if !b.bare {
        let concrete = out.skin(material("concrete", ""));
        for (k, part) in run.parts.iter().enumerate() {
            let Some((edge, style)) = style_of(part) else { continue };
            let is_rail = super::rail::is_rail(&edge.family);
            let band = if is_rail { None } else { super::structure::opaque_band_style(&edge.family, style) };
            let rail_spec = is_rail.then(|| super::rail::RailSpec::for_edge(edge));
            let ballast = rail_spec.as_ref().map(|spec| super::rail::RailSkins::new(&mut out, spec, false).ballast);
            let wide = paved(part);
            let rows: Vec<Row> = run.stations(lay, k).into_iter().map(|t| Row { t, left: left(run.at(lay, t).1), road: wide, whole: wide + walk }).collect();
            let look = RoadLook {
                road: band.map(|u| (style, u)),
                road_inside: None,
                bare: ballast.unwrap_or(concrete),
                kerb: concrete,
                surface: if is_rail { "gravel_large_ext".to_string() } else if band.is_some() { road_surface(style, false) } else { "concrete_ext".to_string() },
                kerb_surface: "concrete_ext".into(),
                indoors: None,
            };
            roadway(&mut out, run, lay, ground, &rows, k, &look);
            if let Some(spec) = rail_spec.as_ref().filter(|_| super::rail::deck_kit(edge, textures).is_none()) {
                super::rail::lay_on_deck(&mut out, spec, run, lay, ground, k, None);
            }
        }
    }
    let nearby = nearby_roads(run, lay, half);
    let free = |t: f64| clear_of_roads(run, lay, half, t, &nearby);
    let sink = if b.bare { 0.0 } else { LIFT };
    // A kit with towers hangs from cables between them.
    let share = (b.towers as f64 / 100.0).clamp(0.02, 0.45);
    let towers = if kit.parts.contains_key("tower") { vec![run.length * share, run.length * (1.0 - share)] } else { Vec::new() };
    let laying = super::kit::Laying { run, lay, ground, half: road, beside: Some(walk), sink, map: map.clone(), folder: format!("{}\\{}", map_id.to_ascii_lowercase(), super::MODEL_FOLDER), free: &free, house: false, towers, track: None };
    let mut pieces = super::kit::bridge(kit, name, &laying);
    if !b.bare {
        // Keep `class` empty (not `"road"`): this overlay has no collision hulls of its own
        // (the kit spans carry collision and `class=road`), and DayZ conforms hull-less
        // `class=road` models down onto the terrain under the bridge.
        let mut surface = out.pieces("", &map);
        for p in &mut surface {
            for l in p.model.lods.iter_mut().filter(|l| l.resolution < 1000.0) {
                l.set_property("lodnoshadow", "1");
            }
        }
        pieces.extend(surface);
    }
    let mut cables = Builder::new(map_id, run.length, "iron");
    let steel = cables.skin(material(&b.material, "steel_bridge"));
    let concrete = cables.skin(material("concrete", ""));
    super::kit::cables(kit, &laying, &mut cables, steel, concrete);
    pieces.extend(cables.pieces("", &map));
    pieces
}

/// Precomputed AABB for another road edge so `clear_of_roads` skips distant edges in O(1).
struct EdgeBox<'a> {
    edge: &'a super::EdgeShape,
    lo: [f64; 2],
    hi: [f64; 2],
}

fn nearby_roads<'a>(run: &Run, lay: &'a Layout, half: f64) -> Vec<EdgeBox<'a>> {
    let own: Vec<usize> = run.parts.iter().map(|p| p.shape).collect();
    let (mut rlo, mut rhi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &run.parts {
        for q in &lay.edges[p.shape].curve.pts {
            rlo[0] = rlo[0].min(q[0]);
            rlo[1] = rlo[1].min(q[1]);
            rhi[0] = rhi[0].max(q[0]);
            rhi[1] = rhi[1].max(q[1]);
        }
    }
    let pad = half + 2.0;
    rlo[0] -= pad;
    rlo[1] -= pad;
    rhi[0] += pad;
    rhi[1] += pad;
    lay.edges
        .iter()
        .enumerate()
        .filter(|(i, _)| !own.contains(i))
        .filter_map(|(_, e)| {
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for q in &e.curve.pts {
                lo[0] = lo[0].min(q[0]);
                lo[1] = lo[1].min(q[1]);
                hi[0] = hi[0].max(q[0]);
                hi[1] = hi[1].max(q[1]);
            }
            let margin = e.half + 1.0;
            lo[0] -= margin;
            lo[1] -= margin;
            hi[0] += margin;
            hi[1] += margin;
            (hi[0] >= rlo[0] && lo[0] <= rhi[0] && hi[1] >= rlo[1] && lo[1] <= rhi[1]).then_some(EdgeBox { edge: e, lo, hi })
        })
        .collect()
}

/// Whether something as wide as the bridge standing under it at `t` keeps off every other road.
fn clear_of_roads(run: &Run, lay: &Layout, half: f64, t: f64, nearby: &[EdgeBox]) -> bool {
    if nearby.is_empty() {
        return true;
    }
    (-2..=2).all(|i| {
        let p = run.beside(lay, t, half * i as f64 * 0.5);
        nearby.iter().all(|eb| {
            p[0] < eb.lo[0] || p[0] > eb.hi[0] || p[1] < eb.lo[1] || p[1] > eb.hi[1]
                || super::structure::nearest(&eb.edge.curve, p).1 > eb.edge.half + 1.0
        })
    })
}

#[allow(clippy::too_many_arguments)]
fn model(net: &RoadNet, lay: &Layout, styles: &HashMap<String, RoadStyle>, textures: Option<&super::junction::Textures>, ground: &Ground, map_id: &str, run: &Run, b: &Bridge) -> Vec<Piece> {
    let kind = kind(&b.kind);
    let stuff = material(&b.material, kind.material);
    let mut out = Builder::new(map_id, run.length, penetration(stuff));
    let main = out.skin(stuff);
    let steel = matches!(kind.id, "girders" | "truss");
    let plain = if steel { out.skin(material("concrete", "")) } else { main };
    let planks = out.skin(material("planks", ""));
    let fallback = RoadStyle::builtin("asf2");
    let walk = b.walk.max(0.0) as f64;
    let half = run.parts.iter().map(|p| lay.edges[p.shape].half).fold(0.0, f64::max) + walk;
    let depth = kind.slab + kind.under;
    let mut site = Site { run, lay, ground, kind, main, plain, half, open: (0.0, 0.0) };

    // Where the deck is high enough to stand on piers, from both ends.
    let solid = b.solid.max(0.2) as f64;
    let high = |t: f64| run.level(t) - depth - site.low(t) > solid;
    let n = (run.length / 0.5).ceil().max(1.0) as usize;
    let at = |k: usize| run.length * k as f64 / n as f64;
    let open = match ((0..=n).find(|&k| high(at(k))), (0..=n).rev().find(|&k| high(at(k)))) {
        (Some(a), Some(z)) if at(z) - at(a) > 1.5 => (at(a).max(0.6), at(z).min(run.length - 0.6)),
        _ => (run.length, run.length),
    };
    site.open = open;
    let supports = supports(&site, b, open);

    let mut map = "road".to_string();
    for (k, part) in run.parts.iter().enumerate() {
        let Some(edge) = net.edge(lay.edges[part.shape].edge) else { continue };
        let style = styles.get(&edge.family).unwrap_or(&fallback);
        if k == 0 {
            map = style.map.clone();
        }
        let is_rail = super::rail::is_rail(&edge.family);
        let shape_half = lay.edges[part.shape].half;
        let band = if is_rail { None } else { super::structure::opaque_band_style(&edge.family, style) };
        let road = shape_half * (1.0 - 2.0 * band.unwrap_or(0.1));
        let rows: Vec<Row> = run
            .stations(lay, k)
            .into_iter()
            .map(|t| {
                Row { t, left: left(run.at(lay, t).1), road, whole: shape_half + walk }
            })
            .collect();
        let paved = band.filter(|_| !b.bare);
        let rail_spec = is_rail.then(|| super::rail::RailSpec::for_edge(edge));
        let rail_ballast = rail_spec.as_ref().map(|spec| super::rail::RailSkins::new(&mut out, spec, false).ballast);
        let surface = match () {
            _ if is_rail => if kind.id == "timber" { "wood_planks_ext".to_string() } else { "gravel_large_ext".to_string() },
            _ if paved.is_some() => road_surface(style, false),
            _ if kind.id == "timber" => "wood_planks_ext".to_string(),
            _ => surface(stuff, false),
        };
        let timber = kind.id == "timber";
        let look = RoadLook {
            road: paved.map(|u| (style, u)),
            road_inside: None,
            bare: if is_rail && !timber { rail_ballast.unwrap() } else if timber || kind.id != "arches" { planks } else { main },
            kerb: if timber || paved.is_none() && kind.id != "arches" { planks } else { plain },
            surface,
            kerb_surface: if timber { "wood_planks_ext" } else { "concrete_ext" }.into(),
            indoors: None,
        };
        roadway(&mut out, run, lay, ground, &rows, k, &look);
        if let Some(spec) = rail_spec.as_ref().filter(|_| super::rail::deck_kit(edge, textures).is_none()) {
            super::rail::lay_on_deck(&mut out, spec, run, lay, ground, k, None);
        }
        deck(&mut out, &site, &rows);
    }
    let rail = if b.rail.is_empty() { kind.rail } else { &b.rail };
    railing(&mut out, &site, rail, planks);
    ends(&mut out, &site);
    match kind.id {
        "arches" => arches(&mut out, &site, &supports),
        "truss" => {
            beams(&mut out, &site, &supports);
            truss(&mut out, &site, &supports);
        }
        _ => beams(&mut out, &site, &supports),
    }
    if kind.id != "arches" {
        piers(&mut out, &site, &supports);
    }
    out.pieces("road", &map)
}

/// Where the piers stand: evenly between the solid ends, off the roads below.
fn supports(s: &Site, b: &Bridge, (a, z): (f64, f64)) -> Vec<f64> {
    if b.span < 1.0 || z - a < 2.0 {
        return vec![a, z];
    }
    let n = ((z - a) / b.span as f64).round().max(1.0) as usize;
    let step = (z - a) / n as f64;
    // The whole pier clear of every road it could stand on.
    let nearby = nearby_roads(s.run, s.lay, s.half);
    let free = |t: f64| clear_of_roads(s.run, s.lay, s.half, t, &nearby);
    let mut out = vec![a];
    for k in 1..n {
        let t = a + step * k as f64;
        let moved = (0..=(step * 0.9) as i32).flat_map(|d| [t + d as f64 * 0.5, t - d as f64 * 0.5]).find(|&x| x > a + 1.0 && x < z - 1.0 && free(x));
        if let Some(x) = moved.filter(|x| x - out[out.len() - 1] > 1.5) {
            out.push(x);
        }
    }
    out.push(z);
    out
}

/// The sides and underside of the deck.
fn deck(out: &mut Builder, s: &Site, rows: &[Row]) {
    let ts: Vec<f64> = rows.iter().map(|r| r.t).collect();
    let slab = s.kind.slab;
    let line = |d: f64, over: f64| -> Vec<V> { rows.iter().map(|r| v_add(s.deck(r.t, d * r.whole), [0.0, over, 0.0])).collect() };
    for side in [1.0, -1.0] {
        let outwards = |k: usize| { let l = rows[k].left; [side * l[0], 0.0, side * l[1]] };
        if s.kind.id != "arches" {
            out.band(s.plain, &ts, &line(side, KERB), &line(side, -slab), 0.0, slab + KERB, outwards, false);
        }
    }
    if s.kind.id != "arches" {
        out.band(s.plain, &ts, &line(1.0, -slab), &line(-1.0, -slab), 0.0, 2.0 * rows[0].whole, |_| [0.0, -1.0, 0.0], false);
    }
    // Solid, in lengths of two sections at most.
    let mut from = 0;
    for k in 1..rows.len() {
        if rows[k].t - rows[from].t < 3.5 && k + 1 < rows.len() {
            continue;
        }
        let (a, z) = (&rows[from], &rows[k]);
        from = k;
        let low = |r: &Row, d: f64| v_add(s.deck(r.t, d * r.whole), [0.0, -slab.max(0.3), 0.0]);
        let high = |r: &Row, d: f64| s.deck(r.t, d * r.whole);
        out.hull((a.t + z.t) * 0.5, [low(a, -1.0), low(z, -1.0), low(z, 1.0), low(a, 1.0), high(a, -1.0), high(z, -1.0), high(z, 1.0), high(a, 1.0)]);
    }
}

/// The railings on both sides, over the whole bridge.
fn railing(out: &mut Builder, s: &Site, rail: &str, planks: Skin) {
    let length = s.run.length;
    // The trusses are the railing between them.
    let ranges = if s.kind.id == "truss" { vec![(0.0, s.open.0), (s.open.1, length)] } else { vec![(0.0, length)] };
    for (side, (from, to)) in [1.0, -1.0].into_iter().flat_map(|s| ranges.iter().map(move |r| (s, *r))) {
        if to - from < 0.5 {
            continue;
        }
        let ts = steps(from, to, 2.0);
        let top = |t: f64, d: f64, over: f64| v_add(s.deck(t, side * (s.half - d)), [0.0, KERB + over, 0.0]);
        match rail {
            "wall" => {
                let (w, h) = (0.28, 0.95);
                for k in ts.windows(2) {
                    let c = [top(k[0], w, -0.05), top(k[1], w, -0.05), top(k[1], 0.0, -0.05), top(k[0], 0.0, -0.05), top(k[0], w, h), top(k[1], w, h), top(k[1], 0.0, h), top(k[0], 0.0, h)];
                    let mid = (k[0] + k[1]) * 0.5;
                    // Ends only where the wall ends.
                    let open = 1 | if k[0] > from { 1 << 5 } else { 0 } | if k[1] < to { 1 << 3 } else { 0 };
                    side_box(out, mid, s.main, &c, k[0], open);
                    out.hull(mid, c);
                }
                // A capping a little wider than the wall.
                for k in ts.windows(2) {
                    let c = |o: f64, t: f64, d: f64| top(t, d, h + o);
                    let c = [c(0.0, k[0], w + 0.05), c(0.0, k[1], w + 0.05), c(0.0, k[1], -0.05), c(0.0, k[0], -0.05), c(0.1, k[0], w + 0.05), c(0.1, k[1], w + 0.05), c(0.1, k[1], -0.05), c(0.1, k[0], -0.05)];
                    let open = if k[0] > from { 1 << 5 } else { 0 } | if k[1] < to { 1 << 3 } else { 0 };
                    side_box(out, (k[0] + k[1]) * 0.5, s.main, &c, k[0], open);
                }
                // Projecting pilaster posts every ~6 m (and at wall ends) to break up long flat parapets.
                for &pt in &steps(from, to, 6.0) {
                    let t0 = (pt - 0.22).max(from);
                    let t1 = (pt + 0.22).min(to);
                    if t1 - t0 < 0.12 {
                        continue;
                    }
                    let mid = (t0 + t1) * 0.5;
                    let p = |o: f64, t: f64, d: f64| top(t, d, o);
                    let c = [p(-0.05, t0, w + 0.06), p(-0.05, t1, w + 0.06), p(-0.05, t1, -0.06), p(-0.05, t0, -0.06), p(h + 0.14, t0, w + 0.06), p(h + 0.14, t1, w + 0.06), p(h + 0.14, t1, -0.06), p(h + 0.14, t0, -0.06)];
                    out.solid(mid, s.plain, &c, 1, true);
                }
            }
            "bars" | "planks" => {
                let wood = rail == "planks";
                let skin = if wood { planks } else { s.main };
                let (post, rails): (f64, &[(f64, f64, f64)]) = if wood { (0.14, &[(1.0, 0.05, 0.16), (0.6, 0.05, 0.16), (0.2, 0.05, 0.16)]) } else { (0.08, &[(1.05, 0.07, 0.07), (0.72, 0.04, 0.04), (0.4, 0.04, 0.04), (0.1, 0.04, 0.04)]) };
                for &t in &ts {
                    let t = t.clamp(from + post, to - post);
                    let (a, b) = (top(t, 0.12, -0.02), top(t, 0.12, 1.08));
                    out.beam(t, skin, a, b, post, post, true);
                }
                for k in ts.windows(2) {
                    let mid = (k[0] + k[1]) * 0.5;
                    for (n, (h, w, tall)) in rails.iter().enumerate() {
                        out.beam(mid, skin, top(k[0], 0.12, *h), top(k[1], 0.12, *h), *w, *tall, n > 0);
                    }
                    // Solid as one thin wall.
                    let c = [top(k[0], 0.18, 0.0), top(k[1], 0.18, 0.0), top(k[1], 0.06, 0.0), top(k[0], 0.06, 0.0), top(k[0], 0.18, 1.1), top(k[1], 0.18, 1.1), top(k[1], 0.06, 1.1), top(k[0], 0.06, 1.1)];
                    out.hull(mid, c);
                }
            }
            _ => {}
        }
    }
}

/// A box lying along the bridge whose texture runs on from box to box: `t` is the distance its
/// first two sides begin at.
fn side_box(out: &mut Builder, mid: f64, skin: Skin, c: &[V; 8], t: f64, open: u32) {
    let centre = v_mul(c.iter().fold([0.0; 3], |s, p| v_add(s, *p)), 0.125);
    let sides: [[usize; 4]; 6] = [[0, 1, 2, 3], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [3, 2, 6, 7], [0, 3, 7, 4]];
    for (k, f) in sides.iter().enumerate().filter(|(k, _)| open >> k & 1 == 0) {
        let p = f.map(|i| c[i]);
        let face = v_mul(p.iter().fold([0.0; 3], |s, q| v_add(s, *q)), 0.25);
        let (w, h) = (super::structure::v_len(v_sub(p[1], p[0])), super::structure::v_len(v_sub(p[3], p[0])));
        let t = if matches!(k, 3 | 5) { 0.0 } else { t };
        out.face(mid, skin, &p, &[[t, 0.0], [t + w, 0.0], [t + w, -h], [t, -h]], v_sub(face, centre), false);
    }
}

/// The solid ends: walls down into the ground on both sides, and one across where the deck
/// goes on over the open.
fn ends(out: &mut Builder, s: &Site) {
    let length = s.run.length;
    let (a, z) = s.open;
    let whole = a >= length;
    let ranges = if whole { vec![(0.0, length, false, false)] } else { vec![(0.0, a, false, true), (z, length, true, false)] };
    let skin = s.plain;
    for (from, to, wall_from, wall_to) in ranges {
        if to - from < 0.05 {
            continue;
        }
        let ts = steps(from, to, 2.0);
        let bottom = |t: f64| s.low(t) - 0.8;
        for side in [1.0, -1.0] {
            let d = side * (s.half - 0.02);
            let top: Vec<V> = ts.iter().map(|&t| v_add(s.deck(t, d), [0.0, if s.kind.id == "arches" { KERB } else { -s.kind.slab + 0.01 }, 0.0])).collect();
            let foot: Vec<V> = ts.iter().map(|&t| up(s.point(t, d), bottom(t).min(s.deck(t, d)[1] - s.kind.slab))).collect();
            for k in 1..ts.len() {
                let (t0, t1) = (ts[k - 1], ts[k]);
                let h = s.run.at(s.lay, t1).1;
                let l = left(h);
                let uv = [[t0, -top[k - 1][1]], [t1, -top[k][1]], [t1, -foot[k][1]], [t0, -foot[k - 1][1]]];
                out.face((t0 + t1) * 0.5, skin, &[top[k - 1], top[k], foot[k], foot[k - 1]], &uv, [side * l[0], 0.0, side * l[1]], false);
            }
        }
        for (t, there, dir) in [(from, wall_from, -1.0), (to, wall_to, 1.0)] {
            if !there {
                continue;
            }
            let h = s.run.at(s.lay, t).1;
            let (l, r) = (s.half - 0.02, -(s.half - 0.02));
            let y = |d: f64| s.deck(t, d)[1] - s.kind.slab;
            let q = [up(s.point(t, l), y(l)), up(s.point(t, r), y(r)), up(s.point(t, r), bottom(t)), up(s.point(t, l), bottom(t))];
            out.face(t - dir * 0.01, skin, &q, &[[l, -y(l)], [r, -y(r)], [r, -bottom(t)], [l, -bottom(t)]], [dir * h[0], 0.0, dir * h[1]], false);
        }
        for k in ts.windows(2) {
            let c = s.block((k[0], k[1]), (-s.half, s.half), bottom, |t| s.run.level(t) - 0.05);
            out.hull((k[0] + k[1]) * 0.5, c);
        }
    }
}

/// The beams under the deck, along it.
fn beams(out: &mut Builder, s: &Site, supports: &[f64]) {
    let (a, z) = s.open;
    if z - a < 0.5 || s.kind.under < 0.05 {
        return;
    }
    let under = s.kind.under;
    let top = |t: f64, d: f64| v_add(s.deck(t, d), [0.0, -s.kind.slab, 0.0]);
    let ts = steps(a - 0.3, z + 0.3, 2.0);
    match s.kind.id {
        "girders" => {
            for d in [-0.72, 0.0, 0.72].map(|k| k * s.half) {
                for k in ts.windows(2) {
                    let mid = (k[0] + k[1]) * 0.5;
                    let at = |t: f64, y: f64| v_add(top(t, d), [0.0, y, 0.0]);
                    // An I: two flanges and the web between them.
                    out.beam(mid, s.main, at(k[0], -0.02), at(k[1], -0.02), 0.42, 0.04, false);
                    out.beam(mid, s.main, at(k[0], -under + 0.02), at(k[1], -under + 0.02), 0.42, 0.04, false);
                    out.beam(mid, s.main, at(k[0], -under * 0.5), at(k[1], -under * 0.5), 0.04, under - 0.06, false);
                }
                // Stiffeners of the web.
                for t in steps(a, z, 2.0) {
                    let p = |y: f64| v_add(top(t, d), [0.0, y, 0.0]);
                    out.beam(t, s.main, p(-0.04), p(-under + 0.04), 0.3, 0.03, true);
                }
            }
            for t in supports.windows(2).flat_map(|w| steps(w[0], w[1], 6.0)) {
                out.beam(t, s.main, v_add(top(t, -0.72 * s.half), [0.0, -under * 0.5, 0.0]), v_add(top(t, 0.72 * s.half), [0.0, -under * 0.5, 0.0]), 0.1, 0.25, true);
            }
        }
        "truss" => {
            // Heavy main cross-beams directly over every pier/abutment so piers always carry the
            // deck cleanly with zero gap, plus evenly spaced floor cross-beams between supports.
            for w in supports.windows(2) {
                for (i, t) in steps(w[0], w[1], 4.0).into_iter().enumerate() {
                    if i == 0 && w[0] > a + 0.05 {
                        continue;
                    }
                    let at_pier = supports.iter().any(|&sp| (sp - t).abs() < 0.05);
                    let w_beam = if at_pier { 0.38 } else { 0.22 };
                    let p = |d: f64| v_add(top(t, d), [0.0, -under * 0.5, 0.0]);
                    out.beam(t, s.main, p(-s.half), p(s.half), w_beam, under, false);
                }
            }
            for d in [-0.4, 0.0, 0.4].map(|k| k * s.half) {
                for k in ts.windows(2) {
                    let p = |t: f64| v_add(top(t, d), [0.0, -0.14, 0.0]);
                    out.beam((k[0] + k[1]) * 0.5, s.main, p(k[0]), p(k[1]), 0.16, 0.28, true);
                }
            }
        }
        _ => {
            let timber = s.kind.id == "timber";
            let (w, ds): (f64, &[f64]) = if timber { (0.3, &[-0.85, -0.45, 0.0, 0.45, 0.85]) } else { (0.55, &[-0.68, 0.0, 0.68]) };
            for d in ds.iter().map(|k| k * s.half) {
                for k in ts.windows(2) {
                    let p = |t: f64| v_add(top(t, d), [0.0, -under * 0.5, 0.0]);
                    out.beam((k[0] + k[1]) * 0.5, s.main, p(k[0]), p(k[1]), w, under, false);
                }
            }
        }
    }
}

/// What holds the deck up between its ends.
fn piers(out: &mut Builder, s: &Site, supports: &[f64]) {
    let Some(inner) = supports.get(1..supports.len().saturating_sub(1)) else { return };
    let depth = s.kind.slab + s.kind.under;
    for &t in inner {
        let top = s.run.level(t) - depth;
        let foot = s.low(t) - 1.2;
        if top - foot < 0.5 {
            continue;
        }
        if s.kind.id == "timber" {
            let p = |d: f64, y: f64| up(s.point(t, d), y);
            out.beam(t, s.main, p(-s.half, top - 0.15), p(s.half, top - 0.15), 0.3, 0.3, false);
            let legs = [-0.8, 0.0, 0.8].map(|k| k * s.half);
            for d in legs {
                // The outer legs lean out.
                let lean = d * 0.12;
                let c = out.beam(t, s.main, p(d, top - 0.2), p(d + lean, foot), 0.28, 0.28, false);
                out.hull(t, c);
            }
            if top - s.low(t) > 1.6 {
                let y = s.low(t) + 0.3;
                out.beam(t, s.main, p(legs[0], top - 0.4), p(legs[2], y), 0.08, 0.18, true);
                out.beam(t + 0.17, s.main, v_add(p(legs[2], top - 0.4), [0.0, 0.0, 0.0]), p(legs[0], y), 0.08, 0.18, true);
            }
            continue;
        }
        // A wall pier under a stepped bearing cap and wider base footing. The cap follows the
        // deck slope slightly into the beam/cross-beam underside so inclined bridges never show a gap.
        let cap = s.block((t - 0.62, t + 0.62), (-s.half * 0.94, s.half * 0.94), |_| top - 0.58, |x| s.run.level(x) - depth + 0.04);
        out.solid(t, s.plain, &cap, 0, false);
        out.hull(t, cap);
        // Stepped corbel collar transitioning from the pier shaft into the bearing cap.
        let collar = s.block((t - 0.50, t + 0.50), (-s.half * 0.78, s.half * 0.78), |_| top - 0.92, |_| top - 0.56);
        out.solid(t, s.plain, &collar, 0b11, true);
        // Individual steel bearing pads under girders/trusses.
        let pads: &[f64] = if s.kind.id == "truss" { &[-0.86, 0.86] } else { &[-0.70, 0.0, 0.70] };
        for &k_d in pads {
            let d = k_d * s.half;
            let pad = s.block((t - 0.30, t + 0.30), (d - 0.34, d + 0.34), |_| top - 0.02, |x| s.run.level(x) - depth + 0.08);
            out.solid(t, s.main, &pad, 1, true);
        }
        let wall = s.block((t - 0.40, t + 0.40), (-s.half * 0.62, s.half * 0.62), |_| foot, |_| top - 0.88);
        out.solid(t, s.plain, &wall, 0b11, false);
        out.hull(t, wall);
        // Stepped base plinth/footing anchoring the pier into terrain or riverbeds.
        let plinth_top = (s.low(t) + 0.55).min(top - 1.1);
        if plinth_top > foot + 0.3 {
            let plinth = s.block((t - 0.56, t + 0.56), (-s.half * 0.74, s.half * 0.74), |_| foot, |_| plinth_top);
            out.solid(t, s.plain, &plinth, 1, true);
        }
    }
}

/// Steel trusses over both edges of the deck, span by span, and the posts they end in.
fn truss(out: &mut Builder, s: &Site, supports: &[f64]) {
    const TALL: f64 = 2.6;
    for w in supports.windows(2) {
        let n = (((w[1] - w[0]) / 3.2).round().max(2.0) as usize).next_multiple_of(2);
        if w[1] - w[0] < 3.0 {
            continue;
        }
        let at = |k: usize| w[0] + (w[1] - w[0]) * k as f64 / n as f64;
        for side in [1.0, -1.0] {
            let d = side * (s.half - 0.16);
            let low = |k: usize| v_add(s.deck(at(k), d), [0.0, KERB + 0.1, 0.0]);
            let high = |k: usize| v_add(s.deck(at(k), d), [0.0, KERB + TALL, 0.0]);
            let ts: Vec<f64> = (0..=n).map(at).collect();
            // One member up from the end, along the top and down again, mitred at its corners;
            // the one along the bottom is a little wider, so their sides are not in one plane.
            let frame: Vec<V> = (0..=n).map(|k| if k == 0 || k == n { low(k) } else { high(k) }).collect();
            out.chain(&ts, s.main, &frame, 0.26, 0.26);
            out.chain(&ts, s.main, &(0..=n).map(low).collect::<Vec<_>>(), 0.29, 0.29);
            for k in 0..n {
                let mid = (at(k) + at(k + 1)) * 0.5;
                // Sloping members between them, to and fro.
                if k > 0 && k + 1 < n {
                    let (a, z) = if k % 2 == 0 { (low(k), high(k + 1)) } else { (high(k), low(k + 1)) };
                    out.beam(mid, s.main, a, z, 0.18, 0.18, false);
                }
                if k > 0 {
                    out.beam(at(k), s.main, low(k), high(k), 0.14, 0.14, true);
                }
                let y = |p: V, o: f64| v_add(p, [0.0, o, 0.0]);
                let l = left(s.run.at(s.lay, mid).1);
                let o = |p: V, e: f64| v_add(p, [l[0] * e, 0.0, l[1] * e]);
                let (p, q) = (low(k), low(k + 1));
                // Solid as a wall to the height of a railing.
                out.hull(mid, [o(p, -0.13), o(q, -0.13), o(q, 0.13), o(p, 0.13), o(y(p, 1.2), -0.13), o(y(q, 1.2), -0.13), o(y(q, 1.2), 0.13), o(y(p, 1.2), 0.13)]);
            }
        }
    }
}

/// Arches from pier to pier: the walls over them, and their undersides.
fn arches(out: &mut Builder, s: &Site, supports: &[f64]) {
    let (a, z) = s.open;
    if z - a < 1.0 {
        return;
    }
    const PIER: f64 = 0.7;
    let crown = s.kind.slab;
    for (i, w) in supports.windows(2).enumerate() {
        // Piers take half their thickness from each arch; the solid ends take none.
        let from = w[0] + if i > 0 { PIER } else { 0.0 };
        let to = w[1] - if i + 2 < supports.len() { PIER } else { 0.0 };
        if to - from < 1.0 {
            continue;
        }
        let n = ((to - from) / 0.6).ceil().clamp(12.0, 40.0) as usize;
        let mid = (from + to) * 0.5;
        let free = [from, mid, to].map(|t| s.run.level(t) - crown - s.low(t)).into_iter().fold(0.0, f64::max);
        let rise = ((to - from) * 0.42).min((free * 0.8).max(0.6));
        // Evenly round the arch, so its steep feet are as smooth as its crown.
        let ts: Vec<f64> = (0..=n).map(|k| mid - (to - from) * 0.5 * (std::f64::consts::PI * k as f64 / n as f64).cos()).collect();
        let under = |t: f64| {
            let x = ((t - mid) / ((to - from) * 0.5)).clamp(-1.0, 1.0);
            s.run.level(t) - crown - rise * (1.0 - (1.0 - x * x).max(0.0).sqrt())
        };
        let round = |k: usize| {
            // The underside looks down and to the middle of the arch.
            let x = (ts[k - 1] + ts[k]) * 0.5 - mid;
            let h = s.run.at(s.lay, ts[k]).1;
            [-x.signum() * h[0] * 0.5, -1.0, -x.signum() * h[1] * 0.5]
        };
        let d = s.half - 0.02;
        let line = |d: f64, y: &dyn Fn(f64) -> f64| -> Vec<V> { ts.iter().map(|&t| up(s.point(t, d), y(t))).collect() };
        // The underside, its texture running round it.
        let (l, r) = (line(d, &under), line(-d, &under));
        let mut along = vec![0.0];
        for k in 1..ts.len() {
            along.push(along[k - 1] + (ts[k] - ts[k - 1]).hypot(under(ts[k]) - under(ts[k - 1])));
        }
        for k in 1..ts.len() {
            let uv = [[0.0, along[k - 1]], [0.0, along[k]], [2.0 * d, along[k]], [2.0 * d, along[k - 1]]];
            out.face((ts[k - 1] + ts[k]) * 0.5, s.main, &[l[k - 1], l[k], r[k], r[k - 1]], &uv, round(k), false);
        }
        for side in [1.0, -1.0] {
            let top: Vec<V> = ts.iter().map(|&t| v_add(s.deck(t, side * d), [0.0, KERB, 0.0])).collect();
            let low = if side > 0.0 { &l } else { &r };
            for k in 1..ts.len() {
                let o = left(s.run.at(s.lay, ts[k]).1);
                let o = [side * o[0], 0.0, side * o[1]];
                let t = (ts[k - 1] + ts[k]) * 0.5;
                out.face(t, s.main, &[top[k - 1], top[k], low[k], low[k - 1]], &[[ts[k - 1], -top[k - 1][1]], [ts[k], -top[k][1]], [ts[k], -low[k][1]], [ts[k - 1], -low[k - 1][1]]], o, false);
                // The ring of the arch stands out of the wall.
                let ring = |p: V, q: f64| v_add(v_add(p, v_mul(o, 0.05)), [0.0, q, 0.0]);
                let (p, q) = (low[k - 1], low[k]);
                let high = |j: usize, p: V| ring(p, 0.42f64.min(top[j][1] - p[1]));
                // Outwards from the middle of the arch, as the stones of a ring lie.
                let face = [ring(p, 0.0), ring(q, 0.0), high(k, q), high(k - 1, p)];
                out.face(t, s.plain, &face, &[[along[k - 1], 0.0], [along[k], 0.0], [along[k], 0.42], [along[k - 1], 0.42]], o, true);
            }
        }
        // Solid over the arch, in a few blocks.
        for k in (0..n).step_by(3) {
            let (t0, t1) = (ts[k], ts[(k + 3).min(n)]);
            let c = s.block((t0, t1), (-d, d), under, |t| s.run.level(t) - 0.05);
            out.hull((t0 + t1) * 0.5, c);
        }
    }
    // The piers between the arches.
    for &t in supports.get(1..supports.len().saturating_sub(1)).unwrap_or(&[]) {
        let d = s.half - 0.02;
        let foot = s.low(t) - 1.2;
        let c = s.block((t - PIER, t + PIER), (-d, d), |_| foot, |x| s.run.level(x) - 0.02);
        out.hull(t, c);
        let mut c = c;
        let corners = [(t - PIER, -d), (t + PIER, -d), (t + PIER, d), (t - PIER, d)];
        // Its sides go on as the walls over the arches; across the deck it ends under the road.
        for (over, open) in [(KERB, 0b101011), (-s.kind.slab, 0b010111)] {
            for (k, (x, e)) in corners.into_iter().enumerate() {
                c[4 + k][1] = s.deck(x, e)[1] + over;
            }
            out.solid(t, s.main, &c, open, false);
        }
        // Its foot, a little wider.
        let w = s.block((t - PIER - 0.15, t + PIER + 0.15), (-d - 0.15, d + 0.15), |_| foot, |_| s.low(t) + 0.5);
        out.solid(t, s.plain, &w, 1, true);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{layout, pieces as all, styles};
    use super::*;
    use crate::terrain::Heightmap;

    /// A road over a valley 10 m deep.
    fn valley(b: Bridge) -> (RoadNet, Heightmap) {
        let mut h = Heightmap::new(64, 64, 4.0, 50.0);
        for j in 0..64 {
            for i in 0..64 {
                let x = i as f32 * 4.0;
                let depth = (1.0 - ((x - 128.0) / 30.0).powi(2)).max(0.0) * 10.0;
                h.set(i, j, 50.0 - depth);
            }
        }
        let mut n = RoadNet::default();
        let a = n.add_node([60.0, 100.0]);
        let c = n.add_node([128.0, 100.0]);
        let e = n.add_node([196.0, 100.0]);
        n.connect(a, c, "asf2");
        n.connect(c, e, "asf2");
        n.edges.iter_mut().for_each(|e| e.bridge = Some(b.clone()));
        (n, h)
    }

    #[test]
    fn decks_go_straight_over_valleys() {
        let (n, h) = valley(Bridge::new("beams"));
        let lay = layout(&n, &styles(None, &n));
        let g = Ground::around(&n, &lay, &h);
        let list = bridges(&n, &lay, &g);
        // Two roads joined end to end are one bridge.
        assert_eq!(list.len(), 1);
        assert!((list[0].length - 136.0).abs() < 0.1);
        for k in 0..=13 {
            assert!((list[0].level(k as f64 * 10.0) - 50.0 - LIFT).abs() < 1e-3);
        }
        let (n, _) = valley(Bridge { rise: 5.0, ..Bridge::new("beams") });
        let r = &bridges(&n, &lay, &g)[0];
        assert!((r.level(68.0) - 55.0).abs() < 0.1 && (r.level(0.0) - 50.0).abs() < 0.1);
    }

    #[test]
    fn every_kind_makes_solid_models_that_keep_their_height() {
        for k in KINDS {
            let (n, h) = valley(Bridge::new(k.id));
            let st = styles(None, &n);
            let lay = layout(&n, &st);
            let g = Ground::around(&n, &lay, &h);
            // Beside them only the strips that keep grass away lie on the ground, at the two ends.
            let (list, strips): (Vec<_>, Vec<_>) = all(&n, &st, None, &g, "m").into_iter().partition(|p| p.height.is_some());
            assert!(list.len() >= 5 && list.len() < 8 && strips.len() >= 2, "{} {} {}", k.id, list.len(), strips.len());
            for p in &list {
                let m = forest_core::mlod::Model::read(&p.model.write()).unwrap();
                assert_eq!(m.property("class").as_deref(), Some("road"));
                let geometry = m.lod(forest_core::mlod::LOD_GEOMETRY).unwrap();
                assert!(!geometry.selection("Component01").is_empty());
                let roadway = m.lod(forest_core::mlod::LOD_ROADWAY).unwrap();
                assert!(!roadway.faces.is_empty());
                for f in &roadway.faces {
                    let norm = roadway.normals[f.vertices[0].normal as usize];
                    assert!(norm[1] < -0.5, "bridge roadway normal must point up in MLOD: {norm:?}");
                }
                assert!(m.lods.iter().all(|l| l.points.iter().all(|(p, f)| *f == 0 && p.iter().all(|v| v.is_finite()))));
            }
        }
    }

    #[test]
    fn bridges_are_kept_by_the_project_and_unknown_kinds_still_open() {
        let (n, _) = valley(Bridge { rise: 2.5, ..Bridge::new("arches") });
        let json = serde_json::to_string(&n).unwrap();
        assert_eq!(serde_json::from_str::<RoadNet>(&json).unwrap(), n);
        let newer = json.replace("\"arches\"", "\"of the future\"").replace("\"rise\"", "\"curl\"");
        let read: RoadNet = serde_json::from_str(&newer).unwrap();
        assert_eq!(kind(&read.edges[0].bridge.as_ref().unwrap().kind).id, "beams");
        // Roads on the ground write nothing of it, as older versions know them.
        let mut plain = n.clone();
        plain.edges.iter_mut().for_each(|e| e.bridge = None);
        assert!(!serde_json::to_string(&plain).unwrap().contains("bridge"));
    }

    #[test]
    fn a_kit_lays_its_spans_ends_and_piers_along_the_bridge() {
        let kit = super::super::kit::tests::test_kit();
        let mut files = crate::pictures::Pictures::new();
        let name = kit.keep(&mut files);
        let (n, h) = valley(Bridge { kind: format!("kit:{name}"), ..Bridge::new("beams") });
        let st = styles(None, &n);
        let lay = layout(&n, &st);
        let g = Ground::around(&n, &lay, &h);
        let d = tempfile::tempdir().unwrap();
        let textures = super::super::junction::Textures::new(d.path());
        textures.set_pictures(&files);
        let list: Vec<Piece> = all(&n, &st, Some(&textures), &g, "m").into_iter().filter(|p| p.height.is_some()).collect();
        // The road's own surface is laid over the kit's road, a little higher than it.
        let (surface, list): (Vec<Piece>, Vec<Piece>) = list.into_iter().partition(|p| p.materials.is_empty());
        assert!(!surface.is_empty());
        for p in &surface {
            let m = forest_core::mlod::Model::read(&p.model.write()).unwrap();
            let x = p.origin[0] as f64;
            if (90.0..170.0).contains(&x) {
                let road = m.lod(forest_core::mlod::LOD_ROADWAY).unwrap();
                let low = road.points.iter().map(|q| q.0[1] as f64 + p.height.unwrap() as f64).fold(f64::MAX, f64::min);
                assert!((low - 50.0 - LIFT).abs() < 0.01, "{x} {low}");
            }
        }
        let roads = list.iter().filter(|p| p.model.property("class").as_deref() == Some("road")).count();
        // 136 m: two ends of 3 m and 13 spans of 10 m; piers only where the valley is deep enough.
        assert_eq!(roads, 15);
        let piers = list.len() - roads;
        assert!((3..=8).contains(&piers), "{piers}");
        for p in &list {
            let m = forest_core::mlod::Model::read(&p.model.write()).unwrap();
            assert!(m.lods.iter().all(|l| l.points.iter().all(|(q, _)| q.iter().all(|v| v.is_finite()))));
            assert!(!m.lod(forest_core::mlod::LOD_GEOMETRY).unwrap().selection("Component01").is_empty());
            for (path, text) in &p.materials {
                assert!(path.starts_with("m\\generated_roads\\k"), "{path}");
                assert!(!text.contains("\"kit\\"), "{text}");
            }
            assert!(p.model.lods.iter().flat_map(|l| &l.faces).all(|f| !f.material.starts_with("kit\\")));
            let world_y = |q: [f32; 3]| q[1] as f64 + p.height.unwrap() as f64;
            if m.property("class").is_some() {
                // The road of the middle spans is just under the bridge's road.
                let road = m.lod(forest_core::mlod::LOD_ROADWAY).unwrap();
                let x = p.origin[0] as f64;
                if (90.0..170.0).contains(&x) {
                    let low = road.points.iter().map(|q| world_y(q.0)).fold(f64::MAX, f64::min);
                    assert!((low - 50.0).abs() < 0.01, "{x} {low}");
                    let ends = m.lod(forest_core::mlod::LOD_MEMORY).unwrap().selection_centres();
                    assert!(ends.iter().all(|(_, q)| (world_y(*q) - 50.0).abs() < 0.01), "{x} {ends:?}");
                }
                assert_eq!(m.lod(forest_core::mlod::LOD_MEMORY).unwrap().selection_centres().len(), 4);
            } else {
                // Piers reach into the ground.
                let low = m.lod(1.0).unwrap().points.iter().map(|q| world_y(q.0)).fold(f64::MAX, f64::min);
                let ground = g.height([p.origin[0] as f64, p.origin[1] as f64]);
                assert!((low - (ground - 0.5)).abs() < 0.6, "{low} {ground}");
            }
        }
        // Without the kit, it is a bridge of beams.
        let plain = all(&n, &st, None, &g, "m");
        assert!(plain.iter().filter(|p| p.height.is_some()).all(|p| p.model.lods.iter().flat_map(|l| &l.faces).all(|f| !f.material.contains("\\k"))));
        assert_eq!(kind(&n.edges[0].bridge.as_ref().unwrap().kind).id, "beams");
        // The project keeps the kit, in a folder older versions leave alone.
        assert!(crate::pictures::used(&n).contains(&name));
        let project = d.path().join("project");
        crate::pictures::save(&files, &crate::pictures::used(&n), &project).unwrap();
        assert!(project.join("kits").join(&name).is_file());
        assert!(!project.join(crate::pictures::DIR).exists());
        assert_eq!(crate::pictures::load(&project), files);
    }

    #[test]
    fn a_kit_with_towers_hangs_from_cables() {
        let kit = super::super::kit::tests::test_suspension_kit();
        let mut files = crate::pictures::Pictures::new();
        let name = kit.keep(&mut files);
        // 136 m from x 60 to 196: towers at 22 hundredths from each end, at x 89.9 and 166.1.
        let (n, h) = valley(Bridge { kind: format!("kit:{name}"), ..Bridge::new("beams") });
        assert_eq!(n.edges[0].bridge.as_ref().unwrap().towers, 22.0);
        let st = styles(None, &n);
        let lay = layout(&n, &st);
        let g = Ground::around(&n, &lay, &h);
        let d = tempfile::tempdir().unwrap();
        let textures = super::super::junction::Textures::new(d.path());
        textures.set_pictures(&files);
        let list: Vec<Piece> = all(&n, &st, Some(&textures), &g, "m").into_iter().filter(|p| p.height.is_some()).collect();
        let world = |p: &Piece| {
            let m = forest_core::mlod::Model::read(&p.model.write()).unwrap();
            let pts: Vec<[f64; 3]> = m.visual().unwrap().points.iter().map(|q| [q.0[0] as f64 + p.origin[0] as f64, q.0[1] as f64 + p.height.unwrap() as f64, q.0[2] as f64 + p.origin[1] as f64]).collect();
            pts
        };
        let of_kit = |p: &Piece| p.materials.iter().any(|m| m.0.starts_with("m\\generated_roads\\k"));
        let cables = |p: &Piece| p.materials.iter().any(|m| m.0.contains("s_steel_bridge"));
        // Two towers, from under the ground in the valley to 26 m over the road.
        let towers: Vec<&Piece> = list.iter().filter(|p| of_kit(p) && p.model.property("class").is_none() && world(p).iter().any(|q| q[1] > 70.0)).collect();
        assert_eq!(towers.len(), 2);
        for (p, x) in towers.iter().zip([89.9, 166.1]) {
            assert!((p.origin[0] as f64 - x).abs() < 0.5, "{:?}", p.origin);
            let (low, high) = world(p).iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q[1]), hi.max(q[1])));
            assert!((high - 76.0).abs() < 0.1 && low < g.height([x, 100.0]), "{low} {high}");
        }
        // No piers between them.
        let piers: Vec<f32> = list.iter().filter(|p| of_kit(p) && p.model.property("class").is_none() && !towers.iter().any(|t| std::ptr::eq(*t, *p))).map(|p| p.origin[0]).collect();
        assert!(piers.iter().all(|&x| !(87.0..169.0).contains(&x)), "{piers:?}");
        // The cables (over their hangers): down to 1.5 m over the road in the middle, up to the
        // tops of the towers.
        let cable: Vec<[f64; 3]> = list.iter().filter(|p| cables(p)).flat_map(world).collect();
        assert!(!cable.is_empty());
        let middle = cable.iter().filter(|q| (q[0] - 128.0).abs() < 1.0 && q[1] > 50.5).map(|q| q[1]).fold(f64::MAX, f64::min);
        assert!((middle - (50.0 + super::super::kit::CABLE_CLEAR)).abs() < 1.0, "{middle}");
        assert!(cable.iter().all(|q| q[1] < 77.0));
        // Anchored past both ends.
        assert!(cable.iter().any(|q| q[0] < 57.0) && cable.iter().any(|q| q[0] > 199.0));
        // Without towers in the kit, no cables.
        let plain = super::super::kit::tests::test_kit();
        let mut files = crate::pictures::Pictures::new();
        let name = plain.keep(&mut files);
        let (n, _) = valley(Bridge { kind: format!("kit:{name}"), ..Bridge::new("beams") });
        textures.set_pictures(&files);
        assert!(!all(&n, &st, Some(&textures), &g, "m").iter().any(cables));
    }

    #[test]
    fn the_rope_lies_over_every_point() {
        let pts: Vec<P> = [5.0, 5.0, 2.0, 1.0, 6.0, 0.0, 4.0].iter().enumerate().map(|(i, h)| [i as f64, *h]).collect();
        let rope = over(&pts);
        assert!(pts.iter().all(|p| line_at(&rope, p[0]) >= p[1] - 1e-9));
        assert_eq!(rope, vec![[0.0, 5.0], [4.0, 6.0], [6.0, 4.0]]);
    }
}
