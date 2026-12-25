//! Allotment gardens near the edge of a town.
//!
//! Measured on a large map built by a player, where they lie behind the blocks of terraced
//! houses: 8 to 11 of them in one place, one greenhouse 7 m from the next, each with a fence of
//! its own, a stack of firewood with its chopping block, a table, crates, and now and then a
//! shed, a toilet or a hutch. A path between two rows leads in from the street.
use super::estates::Ground;
use super::plots::{Builder, Solids};
use super::services::Lot;
use super::yards::{Spot, Yard, FRUIT, SHEDS};
use crate::footprint::{Footprint, Point};
use crate::library::FenceGen;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::PI;

/// The width of the path between the two rows.
const PATH: f32 = 3.6;
/// How far the ground of the gardens may rise.
const RISE: f32 = 6.0;

/// One garden: its ground, with the path on its -y side.
pub(super) struct Garden {
    pub foot: Footprint,
    /// The model of its fence; all gardens along one path have the same.
    fence: Option<String>,
}

impl Builder<'_> {
    pub fn place_allotments(&mut self, rng: &mut StdRng) {
        let fences: Vec<(String, f32)> = self.g.plots.fences.iter().filter(|f| f.weight > 0.0 && !f.model.trim().is_empty()).map(|f| (f.model.clone(), f.weight)).collect();
        for _ in 0..self.g.services.allotments {
            let fence = fences.choose_weighted(rng, |f| f.1).ok().map(|f| f.0.clone()).filter(|_| self.g.plots.fenced > 0.0);
            // As wide and as deep as whole pieces of the fence.
            let piece = fence.as_ref().and_then(|f| self.model(f)).map_or(0.5, |m| { let (x, z) = m.info.footprint(); x.max(z) * 2.0 }).clamp(0.5, 9.0);
            let (wide, deep) = (rng.gen_range(7.6..9.4f32), rng.gen_range(11.0..14.5f32));
            let [wide, deep] = [wide, deep].map(|v| (v / piece).round().max(1.0) * piece);
            let count = rng.gen_range(3..=5usize);
            for n in (2..=count).rev() {
                let size = [deep * 2.0 + PATH, wide * n as f32 + 1.0];
                // Off the main street, where land is cheap.
                let spots = self.grounds(size[0], size[1], 0.8, RISE, |i| Some(if self.net.streets[i].level == 0 { 0.5 } else { 0.0 }), rng);
                let Some(&(_, street, side, t, foot)) = spots.first() else { continue };
                let g = Ground { foot, mirror: 1.0 };
                for k in 0..n {
                    let y = [1.0 + wide * k as f32, 1.0 + wide * (k + 1) as f32];
                    for s in [-1.0f32, 1.0] {
                        let c = g.at(deep + PATH * 0.5 + s * (PATH + deep) * 0.5, (y[0] + y[1]) * 0.5);
                        // Its own y leads away from the path.
                        let [a, b] = foot.axes;
                        self.gardens.push(Garden { foot: Footprint { centre: c, axes: [[b[0] * -s, b[1] * -s], [a[0] * s, a[1] * s]], half: [wide * 0.5, deep * 0.5] }, fence: fence.clone() });
                    }
                }
                let track = g.part([deep, deep + PATH], [-0.3, size[1]]);
                self.tracks.push((street, track.corners().to_vec()));
                self.kept.push(foot);
                self.free.push(foot);
                // The pavement opens for it, and no pole stands in the way.
                self.lots.push(Lot { street, side, t: [t - PATH * 0.5, t + PATH * 0.5], entry: [t - PATH * 0.5, t + PATH * 0.5], foot: g.part([deep, deep + PATH], [0.0, 1.0]), before: None });
                break;
            }
        }
    }

    /// What grows and stands in them.
    pub fn fill_allotments(&mut self, rng: &mut StdRng) {
        let gardens = std::mem::take(&mut self.gardens);
        for Garden { foot, .. } in &gardens {
            let yard = Yard::fenced(foot);
            let away = yard.away();
            if rng.gen_bool(0.8) {
                let name = if rng.gen_bool(0.8) { "misc_greenhouse" } else { "misc_polytunnel" };
                self.by_fence(name, &yard, Spot::Any, 0.4, 0.3, rng);
            }
            let mut work: Option<Point> = None;
            if rng.gen_bool(0.55) {
                work = self.by_fence(SHEDS.choose(rng).unwrap(), &yard, Spot::Corner, 0.2, 0.3, rng);
            }
            for (name, share) in [("misc_woodreserve", 0.4), ("misc_hutch", 0.25), ("misc_toilet_dry", 0.3), ("misc_boxwooden", 0.4), ("misc_well", 0.06)] {
                if rng.gen_bool(share) {
                    let spot = work.filter(|_| name != "misc_toilet_dry").map_or(Spot::Any, |p| Spot::Near(p, 4.0));
                    self.by_fence(name, &yard, spot, 0.15, 0.15, rng);
                }
            }
            if rng.gen_bool(0.45) {
                let p = yard.at(rng.gen_range(-1.5..1.5), rng.gen_range(2.5..foot.half[1] * 1.2));
                let name = if rng.gen_bool(0.7) { "misc_woodtable_outdoor" } else { "misc_table" };
                self.set(name, &yard, p, away + PI, rng.gen_range(-8.0..8.0), 0.4, rng);
            }
            if rng.gen_bool(0.3) {
                self.set("misc_woodblock", &yard, yard.at(rng.gen_range(-2.5..2.5), rng.gen_range(2.0..foot.half[1] * 1.6)), away, rng.gen_range(0.0..360.0), 0.3, rng);
            }
            if rng.gen_bool(0.12) {
                self.set("misc_boogieman", &yard, yard.at(rng.gen_range(-2.0..2.0), foot.half[1] * 1.3), away + PI, rng.gen_range(-20.0..20.0), 0.6, rng);
            }
            let kind = *FRUIT.choose(rng).unwrap();
            for _ in 0..rng.gen_range(0..=3) {
                let p = yard.at(rng.gen_range(yard.x[0]..yard.x[1]), rng.gen_range(1.5..yard.y[1]));
                self.plant(kind, p, 1.5, Some(&yard.outline), rng);
            }
        }
        self.gardens = gardens;
    }

    /// A fence round each of them, open to the path; neighbours share the one between them.
    pub fn fence_allotments(&mut self, laid: &mut Vec<Vec<Point>>, pieces: &mut Solids, rng: &mut StdRng) {
        let gardens = std::mem::take(&mut self.gardens);
        for Garden { foot, fence } in &gardens {
            let Some(fence) = fence else { continue };
            let [x, y] = foot.half;
            let line = vec![foot.at(-x, -y), foot.at(-x, y), foot.at(x, y), foot.at(x, -y)];
            let g = FenceGen { model: fence.clone(), join_corners: true, follow_slope: true, fill_with_shorter: true, one_fence_on_shared_borders: true, laid_before: laid.clone(), seed: rng.gen(), ..Default::default() };
            self.lay_fence(&line, &g, &[], None, pieces);
            laid.push(line);
        }
        self.gardens = gardens;
    }
}
