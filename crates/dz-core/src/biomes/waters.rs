//! The streams, rivers, ponds and lakes of the Biomes generator: where they go, and which of
//! them are switched off.
//!
//! The panel, the picture over the map and the run all ask [`lay_out`], so what is shown is what
//! is made. All the water is found first, as if nothing was switched off, and only then the part
//! that is off is left out: switching one off never moves the others, and its place stays dry
//! instead of getting a pond or a wetland of its own.
//!
//! What is off is kept as places on the map ([`WaterOff`]) rather than numbers, since the order
//! of the waters changes with the settings and the terrain.
use super::map::BiomeMap;
use super::ponds::Pond;
use super::run::Input;
use super::BiomeGen;
use crate::gen::KeepOut;
use crate::rivers::{Course, Footprint};
use crate::shapes::point_in_polygon;
use crate::world::World;
use crate::Job;
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// A water switched off by hand: a place in the middle of it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WaterOff {
    pub at: [f32; 2],
    /// A stream or river; a pond or lake otherwise.
    #[serde(default)]
    pub river: bool,
}

/// How far a kept place may lie from the water it stands for, in metres: a little change of the
/// settings or the ground moves a water without making it another one.
const NEAR: f32 = 40.0;

/// A stream or river the generator finds.
#[derive(Clone, Debug, PartialEq)]
pub struct River {
    /// From where it begins down to the sea or the river it runs into.
    pub points: Vec<[f32; 2]>,
    /// Its widest water and its length, in metres.
    pub width: f32,
    pub length: f32,
    /// The river it runs into, by its place in the list.
    pub into: Option<usize>,
}

/// A pond or lake the generator finds a place for.
#[derive(Clone, Debug, PartialEq)]
pub struct Lake {
    pub points: Vec<[f32; 2]>,
    pub holes: Vec<Vec<[f32; 2]>>,
    pub hectares: f32,
}

/// All the water of the generator, that switched off too.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waters {
    pub rivers: Vec<River>,
    pub lakes: Vec<Lake>,
}

/// Whether a water is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    On,
    Off,
    /// A stream that would run into one that is off, so it is not made either.
    Dry,
}

/// One of the waters, by its place in its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    River(usize),
    Lake(usize),
}

/// Metres from `p` to the line, and whether the nearest place on it is its last point.
fn to_line(line: &[[f32; 2]], p: [f32; 2]) -> (f32, bool) {
    let mut best = (f32::MAX, false);
    for (k, w) in line.windows(2).enumerate() {
        let (ab, ap) = ([w[1][0] - w[0][0], w[1][1] - w[0][1]], [p[0] - w[0][0], p[1] - w[0][1]]);
        let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
        let d = (ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t);
        if d < best.0 {
            best = (d, t >= 1.0 && k + 2 == line.len());
        }
    }
    best
}

fn length(line: &[[f32; 2]]) -> f32 {
    line.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
}

/// The place half way along a line.
fn half_way(line: &[[f32; 2]]) -> [f32; 2] {
    let mut left = length(line) * 0.5;
    for w in line.windows(2) {
        let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if l >= left && l > 0.0 {
            let t = left / l;
            return [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
        }
        left -= l;
    }
    line.last().copied().unwrap_or_default()
}

fn ring_area(r: &[[f32; 2]]) -> f32 {
    (0..r.len()).map(|k| { let (a, b) = (r[k], r[(k + 1) % r.len()]); a[0] * b[1] - b[0] * a[1] }).sum::<f32>().abs() * 0.5
}

impl Lake {
    fn holds(&self, p: [f32; 2]) -> bool {
        point_in_polygon(&self.points, p[0], p[1]) && !self.holes.iter().any(|h| point_in_polygon(h, p[0], p[1]))
    }

    /// A place in its water, also when it is bent round a bay or an island.
    fn middle(&self) -> [f32; 2] {
        let n = self.points.len().max(1) as f32;
        let c = self.points.iter().fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        if self.holds(c) {
            return c;
        }
        // The middle of the widest stretch of water along the line east to west through it.
        let mut cuts: Vec<f32> = std::iter::once(&self.points).chain(&self.holes).flat_map(|r| {
            (0..r.len()).filter_map(|k| {
                let (a, b) = (r[k], r[(k + 1) % r.len()]);
                ((a[1] > c[1]) != (b[1] > c[1])).then(|| a[0] + (c[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
            })
        }).collect();
        cuts.sort_by(f32::total_cmp);
        cuts.chunks_exact(2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0]))).map_or(c, |s| [(s[0] + s[1]) * 0.5, c[1]])
    }

    /// Metres from the water, 0 in it.
    fn away(&self, p: [f32; 2]) -> f32 {
        if self.holds(p) || self.points.is_empty() {
            return 0.0;
        }
        std::iter::once(&self.points).chain(&self.holes).map(|r| {
            let mut ring = r.clone();
            ring.extend(r.first().copied());
            to_line(&ring, p).0
        }).fold(f32::MAX, f32::min)
    }
}

impl Waters {
    /// The water a kept place stands for, if it is still there.
    fn meant(&self, off: &WaterOff) -> Option<Pick> {
        let nearest = |d: &mut dyn Iterator<Item = f32>| d.enumerate().filter(|(_, d)| *d <= NEAR).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i);
        if off.river {
            nearest(&mut self.rivers.iter().map(|r| to_line(&r.points, off.at).0)).map(Pick::River)
        } else {
            nearest(&mut self.lakes.iter().map(|l| l.away(off.at))).map(Pick::Lake)
        }
    }

    /// Whether each river and each lake is made with these switched off.
    pub fn states(&self, off: &[WaterOff]) -> (Vec<State>, Vec<State>) {
        let (mut rivers, mut lakes) = (vec![State::On; self.rivers.len()], vec![State::On; self.lakes.len()]);
        for o in off {
            match self.meant(o) {
                Some(Pick::River(i)) => rivers[i] = State::Off,
                Some(Pick::Lake(i)) => lakes[i] = State::Off,
                None => {}
            }
        }
        // What runs into a river that is not there would end in the middle of the land.
        while let Some(i) = (0..rivers.len()).find(|i| rivers[*i] == State::On && self.rivers[*i].into.is_some_and(|k| rivers[k] != State::On)) {
            rivers[i] = State::Dry;
        }
        (rivers, lakes)
    }

    /// Switches a water off, or on again.
    pub fn switch(&self, off: &mut Vec<WaterOff>, pick: Pick) {
        let before = off.len();
        off.retain(|o| self.meant(o) != Some(pick));
        if off.len() < before {
            return;
        }
        off.extend(match pick {
            Pick::River(i) => self.rivers.get(i).map(|r| WaterOff { at: half_way(&r.points), river: true }),
            Pick::Lake(i) => self.lakes.get(i).map(|l| WaterOff { at: l.middle(), river: false }),
        });
    }

    /// The water at a place, or the nearest within `reach` metres of it.
    pub fn at(&self, p: [f32; 2], reach: f32) -> Option<Pick> {
        if let Some(i) = self.lakes.iter().position(|l| l.holds(p)) {
            return Some(Pick::Lake(i));
        }
        let rivers = self.rivers.iter().enumerate().map(|(i, r)| ((to_line(&r.points, p).0 - r.width * 0.5).max(0.0), Pick::River(i)));
        let lakes = self.lakes.iter().enumerate().map(|(i, l)| (l.away(p), Pick::Lake(i)));
        rivers.chain(lakes).filter(|(d, _)| *d <= reach).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, k)| k)
    }
}

/// The water to make, and all there is.
pub struct Laid {
    pub rivers: Vec<Course>,
    pub ponds: Vec<Pond>,
    /// Those switched off too: wetlands keep clear of their places.
    pub every_pond: Vec<Pond>,
    /// Every river, for the ponds and wetlands to keep clear of.
    pub every_river: Vec<Course>,
    pub seen: Waters,
}

/// Lays out the water of the generator over the biomes of `map`.
pub fn lay_out(w: &World, g: &BiomeGen, map: &BiomeMap, input: &Input, bounds: [f32; 4], job: &Job) -> Result<Laid> {
    let ground = !input.ground_locked;
    let keep_out = pond_keep_out(g, input);
    // Ponds in the hollows of the ground come first: the streams run into them and out again.
    let hollows = if g.water && ground && g.ponds.from_hollows > 0.0 {
        job.stage("Finding the hollows");
        super::ponds::in_hollows(w, g, map, &keep_out, &input.existing, bounds)
    } else {
        Vec::new()
    };
    job.check()?;
    let amount = |p: [f32; 2]| map.at(p[0], p[1]).map_or(0.0, |b| g.biomes[b].biome.streams.unwrap_or(1.0).max(0.0));
    let style = |p: [f32; 2]| map.at(p[0], p[1]).map_or(g.river.style, |b| super::river_style(g, b));
    // Streams and rivers come next along the natural valleys; ponds and trees stay clear of them.
    let found = (g.streams && ground).then(|| {
        job.stage("Finding where water runs");
        let inside = |p: [f32; 2]| input.area.as_ref().is_none_or(|a| a.contains(p[0], p[1]));
        crate::rivers::find_where(&w.base, w.meta.sea_level, &g.river.find, |p| inside(p) && amount(p) > 0.0)
    });
    let courses = |lines: &[Vec<[f32; 2]>], lakes: &mut dyn Iterator<Item = &Pond>| {
        let made = crate::rivers::courses_of(&w.base, lines, &g.river, found.as_ref(), |p| amount(p).max(0.05), style);
        let mut held = input.dams.clone();
        let lakes: Vec<_> = lakes.map(|p| p.shape.points.clone()).collect();
        if !lakes.is_empty() {
            held.push(crate::dams::Barrier::lakes(lakes));
        }
        crate::rivers::through_dams(&w.base, made, &held)
    };
    let every_river = found.as_ref().map(|f| courses(&f.lines, &mut hollows.iter())).unwrap_or_default();
    job.check()?;
    // Ponds and lakes keep clear of roads, buildings and the full corridor of any river.
    let in_hollows = hollows.len();
    let mut every_pond = hollows;
    if g.water && ground {
        job.stage("Finding places for ponds");
        let guard = Footprint::new(&every_river, w.meta.size_m(), g.ponds.bank.max(0.0) + g.ponds.gap_m.max(6.0));
        let flat = super::ponds::place(w, g, map, &keep_out, &guard, &input.existing, bounds, &every_pond);
        every_pond.extend(flat);
    }
    job.check()?;
    let seen = Waters {
        rivers: found.as_ref().map(|f| seen_rivers(g, f, &amount)).unwrap_or_default(),
        lakes: every_pond.iter().map(|p| {
            let holes: f32 = p.shape.holes.iter().map(|h| ring_area(h)).sum();
            Lake { points: p.shape.points.clone(), holes: p.shape.holes.clone(), hectares: (ring_area(&p.shape.points) - holes).max(0.0) / 10_000.0 }
        }).collect(),
    };
    let (rivers_on, lakes_on) = seen.states(&g.waters_off);
    let on = |s: &State| *s == State::On;
    let copy = |p: &Pond| Pond { shape: p.shape.clone(), style: p.style, biome: p.biome };
    let ponds = every_pond.iter().zip(&lakes_on).filter(|(_, s)| on(s)).map(|(p, _)| copy(p)).collect();
    // A river goes on through a lake that is off, and those left meet each other's water.
    let rivers = match &found {
        Some(f) if !rivers_on.iter().chain(&lakes_on[..in_hollows]).all(on) => {
            let lines: Vec<_> = f.lines.iter().zip(&rivers_on).filter(|(_, s)| on(s)).map(|(l, _)| l.clone()).collect();
            courses(&lines, &mut every_pond[..in_hollows].iter().zip(&lakes_on).filter(|(_, s)| on(s)).map(|(p, _)| p))
        }
        _ => every_river.clone(),
    };
    Ok(Laid { rivers, ponds, every_pond, every_river, seen })
}

/// The water a generator made before.
#[derive(Clone, Debug, Default)]
pub struct Kept {
    pub rivers: Vec<Course>,
    pub ponds: Vec<crate::ponds::KeptPond>,
}

impl Kept {
    /// The water of `inst`, if it has any.
    pub fn of(inst: &crate::library::GeneratorInstance) -> Option<Self> {
        (!inst.courses.is_empty() || !inst.ponds.is_empty()).then(|| Self { rivers: inst.courses.clone(), ponds: inst.ponds.clone() })
    }

    /// The same water, laid out.
    pub(super) fn laid(&self, g: &BiomeGen, map: &BiomeMap) -> Laid {
        let rivers = if g.streams { self.rivers.clone() } else { Vec::new() };
        let ponds = || -> Vec<Pond> {
            self.ponds.iter().filter(|p| g.water && p.points.len() > 2).map(|p| {
                let n = p.points.len() as f32;
                let c = p.points.iter().fold([0.0; 2], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n]);
                let shape = crate::shapes::MapShape { holes: p.holes.clone(), heights: Vec::new(), spline: None, kind: crate::shapes::ShapeKind::Polygon, points: p.points.clone(), attributes: Vec::new() };
                Pond { shape, style: p.style, biome: map.at(c[0], c[1]).unwrap_or(0) }
            }).collect()
        };
        Laid { every_river: rivers.clone(), rivers, ponds: ponds(), every_pond: ponds(), seen: Waters::default() }
    }
}

/// The roads and buildings the ponds and wetlands keep clear of.
pub fn pond_keep_out(g: &BiomeGen, input: &Input) -> KeepOut {
    KeepOut { road_margin: g.road_gap.max(g.ponds.gap_m), building_margin: g.building_gap.max(g.ponds.gap_m), ..input.keep_out.clone() }
}

fn seen_rivers(g: &BiomeGen, found: &crate::rivers::Found, amount: &dyn Fn([f32; 2]) -> f32) -> Vec<River> {
    let reach = (found.cell() * 4.0).max(60.0);
    found.lines.iter().enumerate().map(|(i, l)| {
        let end = l.last().copied().unwrap_or_default();
        // Two that reach the sea side by side meet at their ends: neither runs into the other.
        let into = found.lines.iter().enumerate().filter(|(k, _)| *k != i).filter_map(|(k, o)| { let (d, last) = to_line(o, end); (d <= reach && !last).then_some((d, k)) }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, k)| k);
        let width = l.iter().map(|p| found.share(&g.river.find, *p) * amount(*p).max(0.05)).fold(0.0, f32::max) * g.river.width;
        River { width, length: length(l), points: l.clone(), into }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f32, z: f32, side: f32) -> Lake {
        Lake { points: vec![[x, z], [x + side, z], [x + side, z + side], [x, z + side]], holes: Vec::new(), hectares: side * side / 1e4 }
    }

    fn river(points: Vec<[f32; 2]>, into: Option<usize>) -> River {
        River { length: length(&points), points, width: 6.0, into }
    }

    fn some() -> Waters {
        Waters {
            rivers: vec![
                river(vec![[0.0, 500.0], [1000.0, 500.0]], None),
                river(vec![[500.0, 1000.0], [500.0, 505.0]], Some(0)),
                river(vec![[200.0, 1000.0], [495.0, 800.0]], Some(1)),
                river(vec![[0.0, 100.0], [1000.0, 100.0]], None),
            ],
            lakes: vec![square(100.0, 200.0, 50.0), square(600.0, 200.0, 80.0)],
        }
    }

    #[test]
    fn a_river_switched_off_takes_those_that_run_into_it_and_comes_back_whole() {
        let (w, mut off) = (some(), Vec::new());
        w.switch(&mut off, Pick::River(0));
        assert_eq!(w.states(&off).0, [State::Off, State::Dry, State::Dry, State::On]);
        // The one below stays off by itself when the main river comes back.
        w.switch(&mut off, Pick::River(1));
        w.switch(&mut off, Pick::River(0));
        assert_eq!(w.states(&off).0, [State::On, State::Off, State::Dry, State::On]);
        w.switch(&mut off, Pick::River(1));
        assert!(off.is_empty());
    }

    #[test]
    fn a_lake_is_known_by_its_place_and_not_by_its_number() {
        let (mut w, mut off) = (some(), Vec::new());
        w.switch(&mut off, Pick::Lake(1));
        assert_eq!(w.states(&off).1, [State::On, State::Off]);
        w.lakes.insert(0, square(900.0, 900.0, 20.0));
        assert_eq!(w.states(&off).1, [State::On, State::On, State::Off]);
        // Gone from there, nothing else is switched off in its place.
        w.lakes.pop();
        assert_eq!(w.states(&off).1, [State::On, State::On]);
    }

    #[test]
    fn a_click_finds_the_water_under_it_or_near_it() {
        let w = some();
        assert_eq!(w.at([610.0, 210.0], 5.0), Some(Pick::Lake(1)));
        assert_eq!(w.at([800.0, 506.0], 5.0), Some(Pick::River(0)));
        assert_eq!(w.at([800.0, 300.0], 5.0), None);
        // The middle of a lake bent round a bay lies in its water.
        let bay = Lake { points: vec![[0.0, 0.0], [90.0, 0.0], [90.0, 90.0], [70.0, 90.0], [70.0, 20.0], [20.0, 20.0], [20.0, 90.0], [0.0, 90.0]], holes: Vec::new(), hectares: 0.0 };
        assert!(bay.holds(bay.middle()));
    }
}
