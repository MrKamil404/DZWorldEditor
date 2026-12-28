//! Deer stands at the edges of the forests and feeders for the game inside them.
//!
//! How they stand on Chernarus and Livonia (`outdoor_survey`, 345 stands and 192 feeders):
//! * A stand has the forest at its back and to its sides and looks over open land: within 60 m
//!   there are five times as many trees on its +Z side as on its -Z side, which is the most
//!   open one for nine in ten. The nearest trunk is 4 to 8 m away, and 20 to 40 trees stand
//!   within 30 m.
//! * They keep away from people: half are more than 185 m from a house and more than 95 m from
//!   a road, though a tenth stand right by a track.
//! * There is one for about every square kilometre of the map, rarely two within 400 m.
//! * A feeder (`misc_feedshack`) stands inside the forest, with 35 to 60 trees within 30 m and
//!   the nearest 4 to 8 m away, often 15 to 60 m from a track. There is one for every two stands.
use crate::footprint::Taken;
use crate::model_info::{ModelDb, ModelInfo};
use crate::objects::Obj;
use crate::shapes::PolygonIndex;
use crate::world::World;
use crate::Job;
use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

type P = [f32; 2];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StandGen {
    /// (model, weight)
    pub stands: Vec<(String, f32)>,
    pub feeders: Vec<(String, f32)>,
    /// How many for a square kilometre, where the forests have places for them.
    pub per_km2: f32,
    pub feeders_per_km2: f32,
    /// Metres between two stands, and two feeders.
    pub apart: f32,
    /// Metres from houses and from roads.
    pub from_houses: f32,
    pub from_roads: f32,
    /// How far it can be seen from a stand, in metres.
    pub view: f32,
    pub max_slope: f32,
    pub seed: u64,
}

impl Default for StandGen {
    fn default() -> Self {
        let misc = |n: &str| (format!(r"dz\structures\residential\misc\{n}.p3d"), 1.0);
        Self {
            stands: vec![misc("misc_deerstand1"), misc("misc_deerstand2")], feeders: vec![misc("misc_feedshack")],
            per_km2: 1.0, feeders_per_km2: 0.5, apart: 400.0, from_houses: 120.0, from_roads: 12.0, view: 70.0, max_slope: 18.0, seed: 1,
        }
    }
}

/// Trunks by cells of the ground.
struct Trunks {
    cells: HashMap<(i32, i32), Vec<P>>,
}

const CELL: f32 = 10.0;

impl Trunks {
    fn of(w: &World) -> Self {
        let trees: Vec<bool> = w.objects.models.iter().map(|m| crate::check::is_plant(&m.path) && m.path.rsplit('\\').next().is_some_and(|n| n.to_ascii_lowercase().starts_with("t_"))).collect();
        let mut cells: HashMap<(i32, i32), Vec<P>> = HashMap::new();
        for (_, o) in w.objects.iter().filter(|(_, o)| trees.get(o.model as usize) == Some(&true)) {
            cells.entry(((o.x / CELL).floor() as i32, (o.z / CELL).floor() as i32)).or_default().push([o.x, o.z]);
        }
        Self { cells }
    }

    /// Way to and distance of the trunks within `r` metres.
    fn near(&self, p: P, r: f32) -> impl Iterator<Item = (P, f32)> + '_ {
        let c = |v: f32| (v / CELL).floor() as i32;
        let (x0, x1, z0, z1) = (c(p[0] - r), c(p[0] + r), c(p[1] - r), c(p[1] + r));
        (x0..=x1).flat_map(move |x| (z0..=z1).map(move |z| (x, z))).filter_map(|k| self.cells.get(&k)).flatten().map(move |t| { let d = [t[0] - p[0], t[1] - p[1]]; (d, d[0].hypot(d[1])) }).filter(move |t| t.1 <= r)
    }
}

/// A place for one, with how good it is and the way it looks.
struct Spot {
    at: P,
    score: f32,
    look: f32,
}

/// The way from `at` that is the most open, in degrees, when the forest is at the back of it
/// and hardly a tree stands in front.
fn view(trunks: &Trunks, at: P, far: f32) -> Option<(f32, usize)> {
    const WAYS: usize = 24;
    let mut trees = [0u32; WAYS];
    for (d, _) in trunks.near(at, far).filter(|t| t.1 > 1.0) {
        let a = d[0].atan2(d[1]).to_degrees().rem_euclid(360.0);
        trees[(a / 360.0 * WAYS as f32) as usize % WAYS] += 1;
    }
    // Seventy-five degrees to look over.
    let round = |k: usize, half: usize| (0..=half * 2).map(|i| trees[(k + WAYS + i - half) % WAYS]).sum::<u32>();
    let k = (0..WAYS).min_by_key(|k| (round(*k, 2), round(*k, 4)))?;
    let (front, back) = (round(k, 2), round((k + WAYS / 2) % WAYS, 2));
    (front <= 2 && back >= 6).then(|| ((k as f32 + 0.5) * 360.0 / WAYS as f32, back as usize))
}

/// Places the stands and feeders. `w` has the objects of the map without those this generator
/// made before; `area` limits where, with its square metres.
pub fn stand_objects(w: &mut World, db: &ModelDb, g: &StandGen, area: Option<(&PolygonIndex, f32)>, roads: &[Vec<P>], water: &crate::gen::InlandWater, job: &Job) -> Result<Vec<Obj>> {
    job.stage("Looking for the edges of the forests");
    let trunks = Trunks::of(w);
    let size = w.meta.size_m();
    let mut known: HashMap<u32, bool> = HashMap::new();
    let mut houses: HashMap<(i32, i32), Vec<P>> = HashMap::new();
    let room = g.from_houses.max(1.0);
    for (_, o) in w.objects.iter() {
        if *known.entry(o.model).or_insert_with(|| { let p = w.objects.model_path(o); crate::world::object_group(p) == Some(1) && crate::check::is_house(p, &db.get(p)) }) {
            houses.entry(((o.x / room).floor() as i32, (o.z / room).floor() as i32)).or_default().push([o.x, o.z]);
        }
    }
    let mut taken = Taken::of(w, db, true, |_| false);
    job.check()?;
    let near_house = |p: P| {
        let (x, z) = ((p[0] / room).floor() as i32, (p[1] / room).floor() as i32);
        (x - 1..=x + 1).any(|i| (z - 1..=z + 1).any(|j| houses.get(&(i, j)).is_some_and(|l| l.iter().any(|h| (h[0] - p[0]).hypot(h[1] - p[1]) < g.from_houses))))
    };
    let grid = crate::landscape::SegmentGrid::new(roads, 32.0);
    // Only wet ground a stand could look over or stand in is asked for, which is little.
    let good = |p: P| {
        let h = w.height.sample(p[0], p[1]);
        p.iter().all(|v| *v > 20.0 && *v < size - 20.0) && h > w.meta.sea_level + 1.5 && w.height.slope(p[0], p[1]) <= g.max_slope
            && area.is_none_or(|a| a.0.contains(p[0], p[1])) && !near_house(p) && !grid.within(p[0], p[1], g.from_roads.max(4.0), false) && !water.contains(p[0], p[1])
    };
    let mut cells: Vec<(i32, i32)> = trunks.cells.keys().copied().collect();
    cells.sort_unstable();
    let seed = |c: &(i32, i32), n: u64| StdRng::seed_from_u64(g.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ ((c.0 as u64) << 32 | c.1 as u32 as u64) ^ n << 60);
    // A place in the cell with no trunk right beside it.
    let clear = |rng: &mut StdRng, c: &(i32, i32), least: f32| (0..6).map(|_| [(c.0 as f32 + rng.gen::<f32>()) * CELL, (c.1 as f32 + rng.gen::<f32>()) * CELL]).find(|p| trunks.near(*p, least).next().is_none());
    let mut stands: Vec<Spot> = cells.par_iter().filter_map(|c| {
        let mut rng = seed(c, 1);
        let at = clear(&mut rng, c, 3.0)?;
        let trees = trunks.near(at, 30.0).count();
        if trees < 10 || trunks.near(at, 9.0).next().is_none() {
            return None;
        }
        let (look, back) = view(&trunks, at, g.view.clamp(20.0, 150.0))?;
        if !good(at) {
            return None;
        }
        // The land goes on for as far as it looks, and it is ground that does not rise in front of it.
        let (s, k) = look.to_radians().sin_cos();
        let eye = w.height.sample(at[0], at[1]) + 5.0;
        let far = [at[0] + s * g.view, at[1] + k * g.view];
        if far.iter().any(|v| *v < 0.0 || *v > size) || [15.0f32, 30.0, 50.0].iter().any(|d| w.height.sample(at[0] + s * d, at[1] + k * d) > eye) || water.contains(at[0] + s * 25.0, at[1] + k * 25.0) {
            return None;
        }
        Some(Spot { at, look, score: (back.min(30) as f32) / 30.0 + (trees.min(35) as f32) / 35.0 + rng.gen::<f32>() * 1.5 })
    }).collect();
    job.check()?;
    job.set_progress(0.6);
    let mut feeders: Vec<Spot> = cells.par_iter().filter_map(|c| {
        let mut rng = seed(c, 2);
        let at = clear(&mut rng, c, 4.0)?;
        let trees = trunks.near(at, 30.0).count();
        if trees < 25 || !good(at) {
            return None;
        }
        let by_road = grid.within(at[0], at[1], 60.0, false);
        Some(Spot { at, look: rng.gen_range(0.0..360.0), score: if by_road { 0.7 } else { 0.0 } + rng.gen::<f32>() })
    }).collect();
    job.check()?;
    let km2 = area.map_or(size * size, |a| a.1) / 1e6;
    let mut out = Vec::new();
    let mut rng = StdRng::seed_from_u64(g.seed ^ 0xdee2);
    for (spots, models, per_km2) in [(&mut stands, &g.stands, g.per_km2), (&mut feeders, &g.feeders, g.feeders_per_km2)] {
        let models: Vec<(u32, ModelInfo, f32)> = models.iter().filter(|m| m.1 > 0.0 && !m.0.trim().is_empty()).map(|m| (w.objects.intern(&m.0), db.get(&crate::objects::ObjectStore::normalize_path(&m.0)), m.1)).collect();
        let want = (per_km2.max(0.0) * km2).round() as usize;
        if models.is_empty() || want == 0 {
            continue;
        }
        spots.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.at[0].total_cmp(&b.at[0])).then(a.at[1].total_cmp(&b.at[1])));
        let mut chosen: Vec<P> = Vec::new();
        for s in spots.iter() {
            if chosen.len() >= want {
                break;
            }
            if chosen.iter().any(|c| (c[0] - s.at[0]).hypot(c[1] - s.at[1]) < g.apart) {
                continue;
            }
            let sum: f32 = models.iter().map(|m| m.2).sum();
            let mut r = rng.gen::<f32>() * sum;
            let (model, info, _) = models.iter().find(|m| { r -= m.2; r <= 0.0 }).unwrap_or(&models[0]);
            // The open side is the -Z of the model.
            let o = Obj { x: s.at[0], z: s.at[1], elevation: 0.0, yaw: (s.look + 180.0).rem_euclid(360.0), pitch: 0.0, roll: 0.0, scale: 1.0, model: *model, flags: 0 };
            let info = if info.known { *info } else { ModelInfo { min: [-2.0, 0.0, -2.0], max: [2.0, 6.0, 2.0], ..Default::default() } };
            if taken.stand(&o, &info, w.height.sample(o.x, o.z), 0.4) {
                chosen.push(s.at);
                out.push(o);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    const TREE: &str = r"dz\plants\tree\t_piceaabies_2s.p3d";

    /// A forest in the west of the map, open land in the east.
    fn half_wooded() -> World {
        let mut w = World::new(WorldMeta::new("wood", 256, 8.0), 60.0);
        let tree = w.objects.intern(TREE);
        let mut rng = StdRng::seed_from_u64(5);
        for i in 0..150 {
            for j in 0..300 {
                let at = |k: i32, rng: &mut StdRng| (k as f32 + rng.gen::<f32>()) * 6.8;
                let (x, z) = (at(i, &mut rng), at(j, &mut rng));
                w.objects.insert(Obj { x, z, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: tree, flags: 0 });
            }
        }
        w
    }

    #[test]
    fn stands_look_out_of_the_forest_and_keep_apart() {
        let mut w = half_wooded();
        let g = StandGen { per_km2: 3.0, ..Default::default() };
        let road = vec![vec![[0.0, 1000.0], [2040.0, 1000.0]]];
        // As wide and high as a house, which it is not.
        let db = ModelDb::new("nowhere");
        db.know(TREE, ModelInfo { min: [-3.0, 0.0, -3.0], max: [3.0, 18.0, 3.0], known: true, ..Default::default() });
        let run = |w: &World, g: &StandGen| { let mut c = w.lite_land(); c.objects = w.objects.clone(); let o = stand_objects(&mut c, &db, g, None, &road, &crate::gen::InlandWater::of(w, &ModelDb::new("nowhere")), &Job::default()).unwrap(); (c, o) };
        let (c, made) = run(&w, &g);
        let (stands, feeders): (Vec<&Obj>, Vec<&Obj>) = made.iter().partition(|o| c.objects.model_path(o).contains("deerstand"));
        assert!((3..=6).contains(&stands.len()), "{}", stands.len());
        assert!(!feeders.is_empty());
        for s in &stands {
            assert!((900.0..1060.0).contains(&s.x), "at the edge: {}", s.x);
            // Its -Z looks east.
            let look = (s.yaw + 180.0).rem_euclid(360.0);
            assert!((look - 90.0).abs() < 40.0, "{look}");
        }
        assert!(feeders.iter().all(|f| f.x < 1015.0));
        for (k, a) in stands.iter().enumerate() {
            assert!(stands[..k].iter().all(|b| (a.x - b.x).hypot(a.z - b.z) >= g.apart) && (a.z - 1000.0).abs() >= g.from_roads);
        }
        assert_eq!(made, run(&w, &g).1, "the same settings give the same stands");
        // With no forest there is nothing to stand at.
        let all: Vec<u32> = w.objects.iter().map(|o| o.0).collect();
        w.objects.remove_many(&all);
        assert!(run(&w, &g).1.is_empty());
    }
}
