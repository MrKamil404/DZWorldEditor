//! Plots and places laid out by hand: prefabs of the library that say what they are.
//!
//! A prefab is read in the frame of its front border: `u` runs to the right of someone who looks
//! away from the road and `v` away from the road, both from the middle of that border. A point
//! of the frame is used like a point of a map whose north is the back of the plot.
//!
//! The fence of a prefab is not copied piece by piece. The pieces along its outer line tell what
//! fence each of the four sides has, with its gates and gaps, and that fence is laid anew along
//! the borders of the plot the prefab gets, whatever their shape. What stands by the fence keeps
//! its distance to it and to the nearer corner, and turns with it. Everything else keeps its
//! place by the main building.
//!
//! A prefab without a fence is copied as it is, and the generator adds nothing to it: neither a
//! fence nor things of its own.
use crate::model_info::shown_box;
use super::plots::{Builder, Placed, Plot, Room, Solids};
use super::streets::{along, length, nearest};
use super::yards::{Front, Openings};
use super::{TownFront, TownRole};
use crate::footprint::{Footprint, Point};
use crate::library::{FenceGen, OpeningKind, Prefab};
use crate::model_info::{ModelDb, ModelInfo};
use crate::objects::{Obj, ObjectStore, FLAG_ABSOLUTE};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::rc::Rc;

/// How near the fence a thing stands that moves with it.
const BY_FENCE: f32 = 1.6;
/// How far a piece may lie from the outer line of the fence and still be part of it.
const ON_LINE: f32 = 1.2;

/// What a prefab is by its buildings, when it does not say so: what the game's models among them
/// are for. A town hall between houses makes it an office, not a home.
pub fn guess(prefab: &Prefab) -> Option<TownRole> {
    static KNOWN: std::sync::OnceLock<std::collections::HashMap<String, TownRole>> = std::sync::OnceLock::new();
    let known = KNOWN.get_or_init(|| super::TownRegion::ALL.into_iter().flat_map(super::data::buildings).map(|b| (super::data::stem(&b.model), b.role)).collect());
    const ORDER: [TownRole; 14] = [
        TownRole::Church, TownRole::Office, TownRole::School, TownRole::FireStation, TownRole::Police, TownRole::Clinic, TownRole::PetrolStation,
        TownRole::Shop, TownRole::Pub, TownRole::Farm, TownRole::Kiosk, TownRole::Flats, TownRole::Home, TownRole::Garage,
    ];
    let there: Vec<TownRole> = prefab.items.iter().filter_map(|i| known.get(&super::data::stem(&i.model)).copied()).collect();
    ORDER.into_iter().find(|r| there.contains(r))
}

/// One of the four sides of a prefab: its front, right, back and left, in this order.
#[derive(Clone, Debug, Default)]
pub struct Side {
    /// The fence along it, or empty where it has none.
    pub fence: String,
    /// Its pieces are turned the other way round than the fence generator lays them.
    turned: bool,
    pub gates: Vec<Gate>,
    /// The line, with the plot on its left.
    line: Vec<Point>,
}

/// A gate or a way in through the fence of a prefab.
#[derive(Clone, Debug, PartialEq)]
pub struct Gate {
    /// Metres from the start of the side to its middle.
    pub at: f32,
    /// Empty for a gap.
    pub model: String,
    pub width: f32,
    /// How it is turned to the line, in degrees.
    turn: f32,
}

/// Where a thing by the fence stands.
#[derive(Clone, Copy, Debug)]
struct ByFence {
    side: usize,
    /// Metres from the start of the side, and from the line into the plot.
    along: f32,
    inside: f32,
    /// Its turn against the direction into the plot.
    turn: f32,
}

#[derive(Clone, Debug)]
struct Thing {
    /// Which item of the prefab it is.
    item: usize,
    at: Point,
    yaw: f32,
    foot: Footprint,
    tall: f32,
    plant: bool,
    by: Option<ByFence>,
    /// The thing it stands on or in, which it moves with.
    on: Option<usize>,
}

/// What the generator makes of a prefab.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    /// The side by the road: 0 north, 1 east, 2 south, 3 west.
    front: usize,
    /// Its sides if it has a fence.
    pub sides: Option<[Side; 4]>,
    /// The biggest building, by its place among the things.
    main: Option<usize>,
    things: Vec<Thing>,
    /// How far it reaches to the left, to the right and to the back of its front's middle.
    full: [f32; 3],
    /// The least of that its things need.
    least: [f32; 3],
    /// How far things stand out over the front border.
    before: f32,
}

fn stem(key: &str) -> &str {
    key.rsplit('\\').next().unwrap_or(key).trim_end_matches(".p3d")
}

fn is_gate(key: &str) -> bool {
    let s = stem(key);
    s.contains("gate") || s.contains("wicket")
}

fn is_fence(key: &str) -> bool {
    let s = stem(key);
    key.contains("\\walls\\") || s.starts_with("wall") || s.contains("fence") || is_gate(key)
}

fn dir(yaw: f32) -> Point {
    let (s, c) = yaw.to_radians().sin_cos();
    [s, c]
}

fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn angle(d: Point) -> f32 {
    d[0].atan2(d[1]).to_degrees()
}

/// A turn as -180 to 180 degrees.
fn turn(deg: f32) -> f32 {
    (deg + 180.0).rem_euclid(360.0) - 180.0
}

/// Into the plot from a side that runs along `d`.
fn inward(d: Point) -> Point {
    [-d[1], d[0]]
}

/// The ends of the longer axis of a footprint.
fn ends(f: &Footprint) -> [Point; 2] {
    if f.half[0] >= f.half[1] { [f.at(-f.half[0], 0.0), f.at(f.half[0], 0.0)] } else { [f.at(0.0, -f.half[1]), f.at(0.0, f.half[1])] }
}

/// The direction pieces run in, -45 to 45 degrees: the mean of their angles up to right angles.
fn main_angle(pieces: impl Iterator<Item = (f32, f32)>) -> f32 {
    let (s, c) = pieces.fold((0.0f32, 0.0f32), |a, (deg, weight)| { let (s, c) = (deg * 4.0).to_radians().sin_cos(); (a.0 + s * weight, a.1 + c * weight) });
    s.atan2(c).to_degrees() / 4.0
}

/// The four sides of the outer line of `points` (counter-clockwise), seen from its front border.
fn four_sides(points: &[Point]) -> [Vec<Point>; 4] {
    let ring = crate::snap::hull(points);
    let n = ring.len();
    let mut out: [Vec<Point>; 4] = Default::default();
    if n < 3 {
        return out;
    }
    let side = |k: usize| {
        let (a, b) = (ring[k % n], ring[(k + 1) % n]);
        // To the right is the front, away from the road the right side, and so on round.
        ((b[1] - a[1]).atan2(b[0] - a[0]).to_degrees() / 90.0).round().rem_euclid(4.0) as usize
    };
    let start = (0..n).find(|k| side(*k) == 0 && side(*k + n - 1) != 0).unwrap_or(0);
    for k in start..start + n {
        let s = side(k);
        if out[s].is_empty() {
            out[s].push(ring[k % n]);
        }
        out[s].push(ring[(k + 1) % n]);
    }
    out
}

/// The same four sides as straight lines along most of the pieces of each. A piece that reaches
/// past a corner, or stands a little off, leaves them where they are. `None` where a side is not
/// straight.
fn straight_sides(sides: &[Vec<Point>; 4], pieces: &[Footprint]) -> Option<[Vec<Point>; 4]> {
    let mut lines = [([0.0f32; 2], [0.0f32; 2]); 4];
    for s in 0..4 {
        let (a, b) = (*sides[s].first()?, *sides[s].last()?);
        let chord = angle([b[0] - a[0], b[1] - a[1]]);
        // Pieces that run along it: how they are turned to it, and their middles.
        let mine: Vec<(f32, f32, Point)> = pieces.iter().filter_map(|f| {
            let [p, q] = ends(f);
            let slant = turn((angle([q[0] - p[0], q[1] - p[1]]) - chord) * 2.0) * 0.5;
            let d = |k: usize| nearest(&sides[k], f.centre).0;
            (slant.abs() < 25.0 && d(s) < 2.5 && (0..4).all(|k| d(k) >= d(s))).then_some((slant, f.half[0].max(f.half[1]), f.centre))
        }).collect();
        let total: f32 = mine.iter().map(|m| m.1).sum();
        if mine.is_empty() {
            lines[s] = (a, dir(chord));
            continue;
        }
        let way = dir(chord + mine.iter().map(|m| m.0 * m.1).sum::<f32>() / total);
        let into = inward(way);
        let mut off: Vec<(f32, f32)> = mine.iter().map(|m| (dot(m.2, into), m.1)).collect();
        off.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut run = 0.0;
        let middle = off.iter().find(|o| { run += o.1; run >= total * 0.5 }).map_or(0.0, |o| o.0);
        if off.iter().filter(|o| (o.0 - middle).abs() < 0.5).map(|o| o.1).sum::<f32>() < total * 0.8 {
            return None;
        }
        lines[s] = ([into[0] * middle, into[1] * middle], way);
    }
    let mut corners = [[0.0f32; 2]; 4];
    for s in 0..4 {
        let ((p, d), (q, e)) = (lines[s], lines[(s + 1) % 4]);
        let den = d[0] * e[1] - d[1] * e[0];
        if den.abs() < 0.3 {
            return None;
        }
        let t = ((q[0] - p[0]) * e[1] - (q[1] - p[1]) * e[0]) / den;
        corners[s] = [p[0] + d[0] * t, p[1] + d[1] * t];
        let was = sides[s].last()?;
        if (corners[s][0] - was[0]).hypot(corners[s][1] - was[1]) > 4.0 {
            return None;
        }
    }
    Some([0, 1, 2, 3].map(|s: usize| vec![corners[(s + 3) % 4], corners[s]]))
}

impl Layout {
    /// Reads a prefab. `None` when it holds nothing.
    pub fn read(p: &Prefab, db: &ModelDb) -> Option<Self> {
        if p.items.is_empty() {
            return None;
        }
        struct Item {
            key: String,
            foot: Footprint,
            tall: f32,
            plant: bool,
            wall: bool,
        }
        let items: Vec<Item> = p.items.iter().map(|i| {
            let key = ObjectStore::normalize_path(&i.model);
            let mut info = shown_box(db, &key);
            let fence = is_fence(&key);
            if fence && info.known {
                // Without the swing of its leaf.
                if let Some((min, max)) = db.visual_box(&key) {
                    info = ModelInfo { min, max, ..info };
                }
            }
            let o = Obj { x: i.x, z: i.z, elevation: 0.0, yaw: i.yaw, pitch: 0.0, roll: 0.0, scale: i.scale, model: 0, flags: 0 };
            let plant = crate::check::is_plant(&key);
            let foot = if plant || !info.known { Footprint::new([i.x, i.z], i.yaw, [0.4, 0.4]) } else { Footprint::of(&o, &info) };
            let wall = fence && info.known && foot.half[0].min(foot.half[1]) < 0.6 && foot.half[0].max(foot.half[1]) > 0.4;
            Item { key, foot, tall: if info.known { info.max[1] * i.scale } else { 1.0 }, plant, wall }
        }).collect();
        let area = |f: &Footprint| f.half[0] * f.half[1];
        let main = (0..items.len()).filter(|k| { let i = &items[*k]; !i.plant && !i.wall && i.tall > 2.2 && i.foot.half[0].min(i.foot.half[1]) > 1.2 }).max_by(|a, b| area(&items[*a].foot).total_cmp(&area(&items[*b].foot)));
        let long = |f: &Footprint| f.half[0].max(f.half[1]) * 2.0;
        let along_piece = |f: &Footprint| { let [a, b] = ends(f); angle([b[0] - a[0], b[1] - a[1]]) };
        let walls: Vec<usize> = (0..items.len()).filter(|k| items[*k].wall).collect();
        let fenced = walls.iter().map(|k| long(&items[*k].foot)).sum::<f32>() > 8.0;
        // The way its sides run on the map it was made on, and the side by the road.
        let base = if fenced { main_angle(walls.iter().map(|k| (along_piece(&items[*k].foot), long(&items[*k].foot)))) } else { main.map_or(0.0, |k| main_angle(std::iter::once((p.items[k].yaw, 1.0)))) };
        let front = p.front.side().or_else(|| {
            let ring = crate::snap::hull(&walls.iter().flat_map(|k| ends(&items[*k].foot)).collect::<Vec<_>>());
            if !fenced || ring.len() < 3 {
                return None;
            }
            // Where its gates are, or else the side that is the most open.
            let (mut gates, mut open) = ([0.0f32; 4], [0.0f32; 4]);
            let side = |d: Point| ((angle(d) + 90.0 - base) / 90.0).round().rem_euclid(4.0) as usize;
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                let d = [b[0] - a[0], b[1] - a[1]];
                open[side(d)] += d[0].hypot(d[1]);
                for w in walls.iter().map(|k| &items[*k]).filter(|w| crate::footprint::to_segment(w.foot.centre, a, b).0 < ON_LINE) {
                    if is_gate(&w.key) { gates[side(d)] += long(&w.foot) } else { open[side(d)] -= long(&w.foot) }
                }
            }
            let most = |v: [f32; 4], least: f32| (0..4).max_by(|a, b| v[*a].total_cmp(&v[*b])).filter(|k| v[*k] > least);
            most(gates, 0.5).or_else(|| most(open, 1.0))
        }).or_else(|| main.map(|k| {
            let info = shown_box(db, &items[k].key);
            let f = super::plots::fronts(db, &p.items[k].model, &items[k].key, &info);
            let side = (0..4).max_by(|a, b| f[*a].total_cmp(&f[*b])).unwrap_or(2);
            ((p.items[k].yaw + side as f32 * 90.0 - base) / 90.0).round().rem_euclid(4.0) as usize
        })).unwrap_or(2);
        let mut back = base + front as f32 * 90.0 + 180.0;
        let framed = |back: f32, p: Point| { let b = dir(back); [p[0] * b[1] - p[1] * b[0], dot(p, b)] };
        let in_frame = |back: f32, f: &Footprint| { let mut g = Footprint::new(framed(back, f.centre), angle(f.axes[1]) - back, f.half); g.half = f.half; g };
        let line = |back: f32| {
            let pieces: Vec<Footprint> = walls.iter().map(|k| in_frame(back, &items[*k].foot)).collect();
            let sides = four_sides(&pieces.iter().flat_map(ends).collect::<Vec<_>>());
            straight_sides(&sides, &pieces).unwrap_or(sides)
        };
        if fenced {
            // The front border runs along the road, also where the other sides do not follow it.
            if let [a, .., b] = line(back)[0][..] {
                let slant = (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
                if slant.abs() < 35.0 {
                    back -= slant;
                }
            }
        }
        let mut lines = if fenced { line(back) } else { Default::default() };
        let feet: Vec<Footprint> = items.iter().map(|i| in_frame(back, &i.foot)).collect();
        let yaw = |k: usize| p.items[k].yaw - back;
        // The pieces along the outer line, and what fence each side has.
        let mut on_line = vec![false; items.len()];
        let mut sides: [Side; 4] = Default::default();
        for (s, side) in sides.iter_mut().enumerate().filter(|(s, _)| lines[*s].len() > 1) {
            let line = &lines[s];
            let total = length(line);
            let mine: Vec<(usize, f32, f32)> = walls.iter().filter_map(|&k| {
                let (d, t, _) = nearest(line, feet[k].centre);
                let way = along(line, t).1;
                let own = (0..4).filter(|o| lines[*o].len() > 1).all(|o| o == s || nearest(&lines[o], feet[k].centre).0 >= d);
                let slant = turn((along_piece(&feet[k]) - angle(way)) * 2.0).abs() * 0.5;
                (own && d < ON_LINE && slant < 30.0).then(|| (k, t, turn(yaw(k) - angle(way))))
            }).collect();
            if mine.iter().filter(|m| !is_gate(&items[m.0].key)).map(|m| long(&feet[m.0])).sum::<f32>() < total * 0.3 {
                continue;
            }
            let mut lengths: Vec<(&str, f32)> = Vec::new();
            for m in mine.iter().filter(|m| !is_gate(&items[m.0].key)) {
                let key = items[m.0].key.as_str();
                match lengths.iter_mut().find(|l| l.0 == key) { Some(l) => l.1 += long(&feet[m.0]), None => lengths.push((key, long(&feet[m.0]))) }
            }
            side.fence = lengths.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|l| l.0.to_string()).unwrap_or_default();
            // The generator lays a piece that is long from west to east at 90 degrees to the line.
            let plain = if along_x(db, &side.fence) { 90.0 } else { 0.0 };
            let other = mine.iter().filter(|m| items[m.0].key == side.fence).map(|m| if turn(m.2 - plain).abs() > 90.0 { 1i32 } else { -1 }).sum::<i32>();
            side.turned = other > 0;
            let mut reach: Vec<(f32, f32)> = mine.iter().map(|m| (m.1 - long(&feet[m.0]) * 0.5, m.1 + long(&feet[m.0]) * 0.5)).collect();
            for m in &mine {
                on_line[m.0] = true;
                if is_gate(&items[m.0].key) {
                    side.gates.push(Gate { at: m.1, model: items[m.0].key.clone(), width: long(&feet[m.0]), turn: turn(m.2 - plain) });
                }
            }
            // A wall of a house closes the line as well as a fence does.
            let big: Vec<&Footprint> = (0..items.len()).filter(|k| !items[*k].wall && !items[*k].plant && items[*k].tall > 1.8 && feet[*k].half[0].min(feet[*k].half[1]) > 0.7).map(|k| &feet[k]).collect();
            let n = (total / 0.25).ceil() as usize;
            reach.extend((0..=n).map(|i| total * i as f32 / n as f32).filter(|t| { let q = Footprint::new(along(line, *t).0, 0.0, [0.1, 0.1]); big.iter().any(|b| b.gap(&q) < 0.6) }).map(|t| (t - 0.15, t + 0.15)));
            reach.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut from = 0.0f32;
            for (a, b) in reach.into_iter().chain([(total, total)]) {
                if a - from > 0.8 {
                    side.gates.push(Gate { at: (a + from) * 0.5, model: String::new(), width: a - from, turn: 0.0 });
                }
                from = from.max(b);
            }
        }
        let fenced = sides.iter().any(|s| !s.fence.is_empty());
        // Count from the middle of the front border.
        let bounds = |points: &mut dyn Iterator<Item = Point>| points.fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        let all = if fenced { bounds(&mut lines.iter().flatten().copied()) } else { bounds(&mut feet.iter().flat_map(|f| f.corners())) };
        let near = if fenced && lines[0].len() > 1 { let l = &lines[0]; (l[0][1] + l[l.len() - 1][1]) * 0.5 } else { all[1] };
        let zero = [(all[0] + all[2]) * 0.5, near];
        let moved = |p: Point| [p[0] - zero[0], p[1] - zero[1]];
        for l in lines.iter_mut().flatten() {
            *l = moved(*l);
        }
        let mut things: Vec<Thing> = (0..items.len()).filter(|k| !fenced || !on_line[*k]).map(|k| {
            let mut foot = feet[k];
            foot.centre = moved(foot.centre);
            Thing { item: k, at: moved(framed(back, [p.items[k].x, p.items[k].z])), yaw: yaw(k), foot, tall: items[k].tall, plant: items[k].plant, by: None, on: None }
        }).collect();
        let main = main.and_then(|m| things.iter().position(|t| t.item == m));
        for (side, line) in sides.iter_mut().zip(lines) {
            side.line = line;
        }
        let half = (all[2] - all[0]) * 0.5;
        let mut out = Layout { front, sides: None, main, things: Vec::new(), full: [half, half, all[3] - near], least: [half, half, all[3] - near], before: 0.0 };
        if fenced {
            for k in (0..things.len()).filter(|k| Some(*k) != main) {
                let f = things[k].foot;
                let gap = |l: &[Point]| l.windows(2).map(|s| f.distance_to(s[0], s[1])).fold(f32::MAX, f32::min);
                let Some((d, s)) = (0..4).filter(|s| !sides[*s].fence.is_empty()).map(|s| (gap(&sides[s].line), s)).min_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
                // What leans on the house stays with the house.
                if d > BY_FENCE || main.is_some_and(|m| things[m].foot.gap(&f) < d.min(0.6)) {
                    continue;
                }
                let line = &sides[s].line;
                let (_, t, on) = nearest(line, f.centre);
                let into = inward(along(line, t).1);
                things[k].by = Some(ByFence { side: s, along: t, inside: dot([f.centre[0] - on[0], f.centre[1] - on[1]], into), turn: things[k].yaw - angle(into) });
            }
            let host = |k: usize| (0..things.len()).filter(|h| *h != k && things[*h].by.is_some() && !things[*h].plant && area(&things[*h].foot) > area(&things[k].foot) * 1.5 && { let l = things[*h].foot.grown(0.1).local(things[k].foot.centre); let g = things[*h].foot.grown(0.1); l[0].abs() < g.half[0] && l[1].abs() < g.half[1] })
                .max_by(|a, b| area(&things[*a].foot).total_cmp(&area(&things[*b].foot)));
            let hosts: Vec<Option<usize>> = (0..things.len()).map(|k| if Some(k) == main { None } else { host(k) }).collect();
            for (t, h) in things.iter_mut().zip(hosts) {
                if h.is_some() {
                    (t.on, t.by) = (h, None);
                }
            }
            // How narrow it may get: things by the fence come nearer to those round the house.
            let mut kept = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            let mut deep = [0.0f32; 4];
            for t in things.iter().filter(|t| t.on.is_none()) {
                match t.by {
                    Some(b) if b.side != 0 => { let r = t.foot.half[0].max(t.foot.half[1]); deep[b.side] = deep[b.side].max(b.inside + r); }
                    _ => {
                        for c in t.foot.corners() {
                            kept = [kept[0].min(c[0]), kept[1].min(c[1]), kept[2].max(c[0]), kept[3].max(c[1])];
                        }
                    }
                }
            }
            if kept[0] < f32::MAX {
                out.least = [(-kept[0] + deep[3] + 0.4).max(2.0), (kept[2] + deep[1] + 0.4).max(2.0), (kept[3] + deep[2] + 0.4).max(4.0)];
                for (l, f) in out.least.iter_mut().zip(out.full) {
                    *l = l.min(f);
                }
                out.before = (-kept[1]).clamp(0.0, 6.0);
            }
            out.sides = Some(sides);
        }
        out.things = things;
        Some(out)
    }

    /// The side it turns to the road.
    pub fn front(&self) -> TownFront {
        TownFront::ALL[self.front + 1]
    }
    /// Metres along the road and away from it.
    pub fn size(&self) -> [f32; 2] {
        [self.full[0] + self.full[1], self.full[2]]
    }
    pub fn gates(&self) -> usize {
        self.sides.iter().flatten().map(|s| s.gates.len()).sum()
    }
    /// How far it reaches left, right and back: `share` 1 for as it was made, 0 for its least.
    fn reach(&self, share: f32) -> [f32; 3] {
        [0, 1, 2].map(|k| self.least[k] + (self.full[k] - self.least[k]) * share)
    }
}

fn along_x(db: &ModelDb, key: &str) -> bool {
    let i = db.get(key);
    i.known && i.max[0] - i.min[0] > i.max[2] - i.min[2]
}

/// A prefab that stands in the place.
#[derive(Clone)]
pub(super) struct Set {
    building: usize,
    layout: Rc<Layout>,
    /// The middle of its front border, and its directions to the right and to the back.
    at: Point,
    right: Point,
    back: Point,
    yaw: f32,
    /// The ground it stands on.
    pub ground: Footprint,
    /// Along the street: its ways in.
    pub ways: Vec<f32>,
}

impl Set {
    fn point(&self, p: Point) -> Point {
        [self.at[0] + self.right[0] * p[0] + self.back[0] * p[1], self.at[1] + self.right[1] * p[0] + self.back[1] * p[1]]
    }
    pub fn fenced(&self) -> bool {
        self.layout.sides.is_some()
    }
}

/// Whether a town hall is part of a prefab.
fn holds_hall(b: &super::TownBuilding) -> bool {
    b.prefab.as_ref().is_some_and(|p| p.items.iter().any(|i| super::data::is_town_hall(&i.model)))
}

impl Builder<'_> {
    fn layout(&mut self, b: usize) -> Option<Rc<Layout>> {
        if let Some(l) = self.layouts.get(&b) {
            return l.clone();
        }
        let l = self.g.buildings[b].prefab.as_ref().and_then(|p| Layout::read(p, self.db)).map(Rc::new);
        self.layouts.insert(b, l.clone());
        l
    }

    /// A prefab for a place of a kind, as often as its weight says among the models of that
    /// kind. `spot`: the part of the place and the kind of road it is for.
    pub fn roll_prefab(&mut self, role: TownRole, group: Option<u32>, spot: Option<(usize, usize)>, rng: &mut StdRng) -> Option<usize> {
        let fits = |b: &super::TownBuilding| (group.is_some() || !self.has_hall || !holds_hall(b)) && b.group == group && (group.is_some() || b.role == role) && b.weight > 0.0 && spot.is_none_or(|(z, r)| b.zones[z] && b.roads[r]);
        let sets: Vec<usize> = (0..self.g.buildings.len()).filter(|k| { let b = &self.g.buildings[*k]; b.prefab.is_some() && fits(b) }).collect();
        if sets.is_empty() {
            return None;
        }
        let own: f32 = sets.iter().map(|k| self.g.buildings[*k].weight).sum();
        let others: f32 = self.g.buildings.iter().filter(|b| b.prefab.is_none() && !b.model.trim().is_empty() && fits(b)).map(|b| b.weight).sum();
        if rng.gen::<f32>() * (own + others) > own {
            return None;
        }
        sets.choose_weighted(rng, |k| self.g.buildings[*k].weight).ok().copied()
    }

    /// Metres from the edge of the road or its pavement to the front border.
    fn prefab_verge(&self, l: &Layout, street: usize, t: f32) -> f32 {
        let verge = if l.sides.is_none() || self.walk(street, t).is_some() { 0.3 } else { self.g.plots.verge.max(0.3) };
        verge.max(l.before + 0.2)
    }

    fn prefab_ground(&self, street: usize, side: f32, t: f32, off: f32, [left, right, deep]: [f32; 3]) -> Footprint {
        let (centre, out) = self.at(street, side, t, self.edge(street, t) + off + deep * 0.5);
        Footprint::new(centre, angle(out), [(left + right) * 0.5, deep * 0.5])
    }

    /// Finds the best place for a prefab. `out` is how far from the middle it likes to be.
    pub fn place_prefab(&mut self, b: usize, out: f32, rng: &mut StdRng) -> bool {
        let Some(l) = self.layout(b) else { return false };
        let (role, zones, roads) = { let b = &self.g.buildings[b]; (b.role, b.zones, b.roads) };
        let there: Vec<Point> = self.placed.iter().filter(|p| p.role == role).map(|p| p.foot.centre).collect();
        for share in if l.least == l.full { vec![1.0f32] } else { vec![1.0, 0.0] } {
            let reach = l.reach(share);
            let verge = if l.sides.is_some() { self.g.plots.verge.max(0.3) } else { 0.3 }.max(l.before + 0.2);
            let (wide, deep) = (reach[0] + reach[1], reach[2] + verge - 0.3);
            let rise = (self.g.ground.max_slope.clamp(1.0, 60.0).to_radians().tan() * wide.hypot(deep)).min(5.0);
            let mut spots = self.grounds(wide, deep, out, rise, |i| { let k = self.road_kind(i); roads[k].then_some(k as f32 * 0.2) }, rng);
            spots.retain(|s| zones[self.zone_at(s.4.centre)]);
            // Not two of a kind next to each other.
            let crowd = |f: &Footprint| there.iter().map(|q| (q[0] - f.centre[0]).hypot(q[1] - f.centre[1])).fold(f32::MAX, f32::min) / (self.area.radius * 0.7);
            let cost = |s: &(f32, usize, f32, f32, Footprint)| s.0 + (1.0 - crowd(&s.4)).max(0.0) * 0.6 + self.on_corner(s.1, s.2, s.3) * 0.3;
            spots.sort_by_cached_key(|s| (cost(s) * 1e5) as i64);
            if let Some(&(_, street, side, t, _)) = spots.first() {
                let off = self.prefab_verge(&l, street, t);
                self.put_prefab(b, l, street, side, t, off, reach);
                return true;
            }
        }
        false
    }

    /// Tries to stand a prefab of a home on a front with its near end `t` metres along the
    /// street. Gives how far along its far end is.
    #[allow(clippy::too_many_arguments)]
    pub fn stand_prefab(&mut self, b: usize, street: usize, side: f32, t: f32, setback: f32, room: f32) -> Option<f32> {
        let l = self.layout(b)?;
        for share in if l.least == l.full { vec![1.0f32] } else { vec![1.0, 0.5, 0.0] } {
            let reach = l.reach(share);
            let wide = reach[0] + reach[1];
            let mid = t + wide * 0.5;
            if mid + wide * 0.5 > self.lengths[street] {
                continue;
            }
            for step in [0.0f32, 1.0, 2.5] {
                // A house without a fence stands as far from the road as its neighbours.
                let off = if l.sides.is_some() { self.prefab_verge(&l, street, mid) } else { setback } + step;
                let ground = self.prefab_ground(street, side, mid, off, reach);
                if self.fits(&ground, &Room { others: room.min(1.5), road: 0.2, behind: 0.0 }) {
                    self.put_prefab(b, l, street, side, mid, off, reach);
                    return Some(mid + wide * 0.5);
                }
            }
        }
        None
    }

    /// Puts a prefab down with all that does not stand by its fence.
    #[allow(clippy::too_many_arguments)]
    fn put_prefab(&mut self, b: usize, l: Rc<Layout>, street: usize, side: f32, t: f32, off: f32, reach: [f32; 3]) {
        let ground = self.prefab_ground(street, side, t, off, reach);
        let [right, back] = ground.axes;
        let set = Set { building: b, layout: l.clone(), at: ground.at(reach[0] - ground.half[0], -ground.half[1]), right, back, yaw: angle(back), ground, ways: Vec::new() };
        let placed = self.placed.len();
        let mut foot = Footprint::new(ground.centre, set.yaw, [0.5, 0.5]);
        let (mut stood, mut held) = (Vec::new(), None);
        for (k, thing) in l.things.iter().enumerate().filter(|(_, t)| t.by.is_none() && t.on.is_none()) {
            let (index, f) = self.put_thing(&set, k, set.point(thing.at), thing.yaw + set.yaw);
            if Some(k) == l.main {
                foot = f;
            }
            if Some(k) == l.main || held.is_none() {
                held = Some(index);
            }
            if thing.tall > 2.2 && !thing.plant && f.half[0].min(f.half[1]) > 1.2 {
                stood.push((index, f));
            }
        }
        if self.g.ground.flatten {
            if let (None, Some(index)) = (&l.sides, held) {
                // Made on level ground, with paving perhaps.
                if self.unevenness(&ground) > 0.1 {
                    self.out.plates.push((index, ground));
                }
            } else {
                for (index, f) in stood {
                    if self.unevenness(&f) > 0.25 {
                        self.out.pads.push((index, f.half));
                    }
                }
            }
        }
        let near = self.edge(street, t) + off;
        let role = self.g.buildings[b].role;
        if holds_hall(&self.g.buildings[b]) {
            self.hall_stands();
        }
        self.placed.push(Placed { role, street, side, t, half: ground.half[0], front: near, back: near + reach[2], foot });
        self.grounds.push((placed, ground));
        if role == TownRole::Flats {
            self.greens.push(ground);
        }
        // Without a fence it is open to the road before its building.
        let door = nearest(&self.net.streets[street].points, foot.centre).1;
        self.sets.insert(placed, Set { ways: if l.sides.is_none() { vec![door] } else { Vec::new() }, ..set });
    }

    /// Puts one thing of a prefab on the map.
    fn put_thing(&mut self, set: &Set, thing: usize, at: Point, yaw: f32) -> (usize, Footprint) {
        let t = &set.layout.things[thing];
        let item = &self.g.buildings[set.building].prefab.as_ref().expect("a building with a layout has a prefab").items[t.item];
        let key = ObjectStore::normalize_path(&item.model);
        // Counted from the ground here; what lies on level ground at a fixed height does too.
        let info = self.db.get(&key);
        let rest = if info.contact_count > 0 { info.contact_y } else { 0.0 };
        let o = Obj { x: at[0], z: at[1], elevation: item.elevation + rest, yaw: yaw.rem_euclid(360.0), pitch: item.pitch, roll: item.roll, scale: item.scale, model: self.w.objects.intern(&key), flags: item.flags & !FLAG_ABSOLUTE };
        // Its footprint turned with it.
        let off = [t.foot.centre[0] - t.at[0], t.foot.centre[1] - t.at[1]];
        let (s, c) = (yaw - t.yaw).to_radians().sin_cos();
        let f = Footprint::new([at[0] + off[0] * c + off[1] * s, at[1] - off[0] * s + off[1] * c], yaw - t.yaw + angle(t.foot.axes[1]), t.foot.half);
        (self.put(o, f), f)
    }

    /// The outline of the plot of a fenced prefab: its own ground, and up to a few metres more
    /// towards its neighbours at `limits`.
    pub fn prefab_plot(&self, placed: usize, limits: [f32; 2], depth: f32) -> Option<Plot> {
        let (p, set) = (&self.placed[placed], self.sets.get(&placed)?);
        if !set.fenced() {
            return None;
        }
        const MORE: f32 = 5.0;
        let (a, b) = (p.t - p.half, p.t + p.half);
        let more = [(a - limits[0]).clamp(0.0, MORE), (limits[1] - b).clamp(0.0, MORE), (depth - p.back).clamp(0.0, MORE)];
        let line = &self.net.streets[p.street].points;
        let bend = dot(along(line, a).1, along(line, b).1) < 0.99863;
        // On the inside of a bend the borders come together: not across the house.
        let l = &set.layout;
        let own: Vec<Point> = l.things.iter().enumerate().filter(|(_, t)| t.by.is_none() && t.on.is_none()).flat_map(|(k, t)| if Some(k) == l.main { t.foot.grown(0.5).corners().to_vec() } else { vec![t.foot.centre] })
            .filter(|c| c[1] > 0.0 && c[1] < l.full[2]).map(|c| set.point(c)).collect();
        for take in [[1.0f32, 1.0, 1.0], [1.0, 1.0, 0.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]] {
            let (a, b, d1) = (a - more[0] * take[0], b + more[1] * take[1], p.back + more[2] * take[2]);
            let steps = ((b - a) / if bend { 2.5 } else { 9.0 }).ceil().max(1.0) as usize;
            let row = |d: f32| (0..=steps).map(|k| self.at(p.street, p.side, a + (b - a) * k as f32 / steps as f32, d).0).collect::<Vec<_>>();
            let mut outline = row(p.front);
            let near = outline.len();
            outline.extend(row(d1).into_iter().rev());
            if own.iter().all(|c| crate::shapes::point_in_polygon(&outline, c[0], c[1])) && self.plot_free(&outline, placed) {
                return Some(Plot { placed, house: p.clone(), t: [a, b], d: [p.front, d1], outline, near });
            }
        }
        // The ground it was given.
        let [lf, rf, rb, lb] = set.ground.corners();
        let outline = if dot(set.right, along(line, p.t).1) > 0.0 { vec![lf, rf, rb, lb] } else { vec![rf, lf, lb, rb] };
        Some(Plot { placed, house: p.clone(), t: [a, b], d: [p.front, p.back], outline, near: 2 })
    }

    /// The four borders of its plot, each with the plot on its left.
    fn prefab_sides(&self, plot: &Plot, set: &Set) -> [Vec<Point>; 4] {
        let (mut near, mut far) = (crate::gen::simplify_line(&plot.outline[..plot.near], 0.25), crate::gen::simplify_line(&plot.outline[plot.near..], 0.25));
        let first = [near[near.len() - 1][0] - near[0][0], near[near.len() - 1][1] - near[0][1]];
        if dot(first, set.right) < 0.0 {
            near.reverse();
            far.reverse();
        }
        let right = vec![near[near.len() - 1], far[0]];
        let left = vec![far[far.len() - 1], near[0]];
        [near, right, far, left]
    }

    /// Puts what stands by the fence of a prefab along the borders its plot really has.
    pub fn fill_prefab(&mut self, plot: &Plot) {
        let Some(set) = self.sets.get(&plot.placed).cloned() else { return };
        let l = set.layout.clone();
        let Some(sides) = &l.sides else { return };
        let lines = self.prefab_sides(plot, &set);
        let mut order: Vec<usize> = (0..l.things.len()).filter(|k| l.things[*k].by.is_some()).collect();
        order.sort_by(|a, b| l.things[*b].foot.reach().total_cmp(&l.things[*a].foot.reach()));
        // Where things stand: which, its ground, and its place and turn.
        let mut stood: Vec<(usize, Footprint)> = l.things.iter().enumerate().filter(|(_, t)| t.by.is_none() && t.on.is_none()).map(|(k, t)| (k, Footprint::new(set.point(t.foot.centre), angle(t.foot.axes[1]) + set.yaw, t.foot.half))).collect();
        let mut hosts: std::collections::HashMap<usize, (Point, f32)> = Default::default();
        for k in order {
            let t = &l.things[k];
            let by = t.by.unwrap();
            let (line, was) = (&lines[by.side], length(&sides[by.side].line));
            let now = length(line);
            let wish = match by.side {
                // The front border keeps to the house, with the gates and the path to the door.
                0 => nearest(line, set.point([t.foot.centre[0], 0.0])).1,
                _ if by.along < was * 0.5 => by.along,
                _ => now - (was - by.along),
            };
            // As it stood, or a little to the side where the plot is narrower than it was.
            let spot = [0.0f32, 0.5, -0.5, 1.0, -1.0, 1.5, -1.5, 2.2, -2.2, 3.0, -3.0, 4.0, -4.0].into_iter().find_map(|step| {
                let s = wish + step;
                if s < 0.0 || s > now {
                    return None;
                }
                let (on, way) = along(line, s);
                let into = inward(way);
                let yaw = by.turn + angle(into);
                let f = Footprint::new([on[0] + into[0] * by.inside, on[1] + into[1] * by.inside], yaw - t.yaw + angle(t.foot.axes[1]), t.foot.half);
                let free = stood.iter().filter(|(_, o)| { let r = o.reach() + f.reach(); (o.centre[0] - f.centre[0]).hypot(o.centre[1] - f.centre[1]) < r }).all(|(o, g)| f.gap(g) >= t.foot.gap(&l.things[*o].foot).min(0.0) - 0.05);
                (free && self.off_roads(&f, 0.0)).then_some((yaw, f))
            });
            let Some((yaw, f)) = spot else { continue };
            // From the middle of its ground back to its origin.
            let off = [t.at[0] - t.foot.centre[0], t.at[1] - t.foot.centre[1]];
            let (s, c) = (yaw - t.yaw).to_radians().sin_cos();
            let at = [f.centre[0] + off[0] * c + off[1] * s, f.centre[1] - off[0] * s + off[1] * c];
            let (index, _) = self.put_thing(&set, k, at, yaw);
            if self.g.ground.flatten && t.tall > 2.2 && !t.plant && f.half[0].min(f.half[1]) > 1.2 && self.unevenness(&f) > 0.25 {
                self.out.pads.push((index, f.half));
            }
            hosts.insert(k, (at, yaw));
            stood.push((k, f));
        }
        // What stands on them goes along.
        for (k, t) in l.things.iter().enumerate() {
            let Some((h, &(at, yaw))) = t.on.and_then(|h| Some((h, hosts.get(&h)?))) else { continue };
            let host = &l.things[h];
            let off = [t.at[0] - host.at[0], t.at[1] - host.at[1]];
            let more = yaw - host.yaw;
            let (s, c) = more.to_radians().sin_cos();
            self.put_thing(&set, k, [at[0] + off[0] * c + off[1] * s, at[1] - off[0] * s + off[1] * c], t.yaw + more);
        }
    }

    /// Lays the fence of a prefab along the borders of its plot, with its gates and gaps.
    pub fn fence_prefab(&mut self, plot: &Plot, laid: &mut Vec<Vec<Point>>, pieces: &mut Solids, rng: &mut StdRng) {
        let Some(set) = self.sets.get(&plot.placed).cloned() else { return };
        let l = set.layout.clone();
        let Some(sides) = &l.sides else { return };
        let lines = self.prefab_sides(plot, &set);
        let same = |a: usize, b: usize| !sides[a].fence.is_empty() && sides[a].fence == sides[b].fence && sides[a].turned == sides[b].turned;
        // Sides with one fence are laid as one line, so it goes round their corners.
        let first = (0..4).find(|k| !same((k + 3) % 4, *k));
        let mut runs: Vec<Vec<usize>> = Vec::new();
        for k in 0..4 {
            let k = (first.unwrap_or(0) + k) % 4;
            if sides[k].fence.is_empty() || lines[k].len() < 2 {
                continue;
            }
            match runs.last_mut() {
                Some(r) if same(r[r.len() - 1], k) && (r[r.len() - 1] + 1) % 4 == k => r.push(k),
                _ => runs.push(vec![k]),
            }
        }
        let mut ways = Vec::new();
        for run in runs {
            let (fence, turned) = (sides[run[0]].fence.clone(), sides[run[0]].turned);
            let mut line: Vec<Point> = Vec::new();
            for &k in &run {
                for p in &lines[k] {
                    if line.last().is_none_or(|q| (q[0] - p[0]).hypot(q[1] - p[1]) > 0.05) {
                        line.push(*p);
                    }
                }
            }
            if line.len() < 2 {
                continue;
            }
            let total = length(&line);
            if turned {
                line.reverse();
            }
            let inside = self.in_walls(&line);
            let taken: Vec<(f32, f32)> = crate::gen::shared_ranges(&line, laid, 1.5).into_iter().chain(inside.iter().copied()).collect();
            let mut open = Openings::new(self.db, &fence, &line, &taken, false);
            let mut from = 0.0;
            for &k in &run {
                let now = length(&lines[k]);
                let was = length(&sides[k].line);
                let stretch = if turned { Front { t: [now, 0.0], from: total - from - now, to: total - from } } else { Front { t: [0.0, now], from, to: from + now } };
                from += now;
                let mut gates: Vec<&Gate> = sides[k].gates.iter().collect();
                gates.sort_by(|a, b| b.model.is_empty().cmp(&a.model.is_empty()).reverse().then(b.width.total_cmp(&a.width)));
                for g in gates {
                    let at = match k {
                        0 => nearest(&lines[0], set.point([along(&sides[0].line, g.at).0[0], 0.0])).1,
                        _ if g.at < was * 0.5 => g.at,
                        _ => now - (was - g.at),
                    };
                    let one = std::slice::from_ref(&stretch);
                    if !open.open(one, at, 3.0, &g.model, g.width) && (g.model.is_empty() || !open.open(one, at, f32::MAX, &g.model, g.width)) {
                        open.force(&stretch, at, &g.model, g.width);
                    }
                    if let Some(o) = open.list.last_mut().filter(|o| o.kind == OpeningKind::Object) {
                        o.flip = turn(g.turn - if turned { 180.0 } else { 0.0 }).abs() > 90.0;
                    }
                    if k == 0 {
                        if let Some(o) = open.list.last() {
                            ways.push(nearest(&self.net.streets[self.placed[plot.placed].street].points, along(&line, o.at).0).1);
                        }
                    }
                }
            }
            let mut openings = open.list;
            openings.extend(super::yards::gaps(&inside));
            let gates: Vec<&str> = run.iter().flat_map(|k| &sides[*k].gates).map(|g| g.model.as_str()).collect();
            let g = FenceGen { model: fence, join_corners: true, follow_slope: true, fill_with_shorter: true, one_fence_on_shared_borders: true, laid_before: laid.clone(), openings, seed: rng.gen(), ..Default::default() };
            self.lay_fence(&line, &g, &gates, Some(&plot.outline), pieces);
            laid.push(line);
        }
        if let Some(s) = self.sets.get_mut(&plot.placed) {
            s.ways.extend(ways);
        }
    }
}
