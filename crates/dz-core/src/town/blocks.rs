//! Which parts of a block terraced houses take.
//!
//! No two blocks of a grown town are alike: on one the houses close all four sides, on the next
//! they line half of it, only the side to the main street or just a corner, and the rest are
//! houses with gardens. On Chernarus (667 terraced houses, `settlement_survey blocks`) most rows
//! are short: 85 % have one to three houses, the longest has six, and one row in four of three
//! and more turns round a corner. So each block is drawn on its own, before anything is built.

use super::plots::Builder;
use super::TownRole;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::collections::HashMap;

/// Round a corner the row goes on for so many metres: half the road, the corner house and at
/// least one neighbour.
const ROUND: std::ops::Range<f32> = 38.0..52.0;
/// So far from a corner a row ends that does not go round it.
const SHORT: std::ops::Range<f32> = 22.0..36.0;
/// What is longer in metres is no block but the edge of the place.
const LONGEST: f32 = 900.0;

/// A stretch of a side of a street for terraced houses.
pub(super) struct Part {
    street: usize,
    side: f32,
    t: [f32; 2],
    /// Share of the stretch that is built up, and the most houses in one row.
    pub share: f32,
    pub most: usize,
}

/// A side of a street from one corner to the next.
#[derive(Clone, Copy)]
struct Front {
    street: usize,
    side: f32,
    t: [f32; 2],
}

/// Fronts that follow one another round a block, and whether each runs onwards along its street.
struct Block {
    fronts: Vec<(Front, bool)>,
    /// Whether the last one meets the first.
    closed: bool,
}

impl Block {
    fn long(&self) -> f32 {
        self.fronts.iter().map(|(f, _)| f.t[1] - f.t[0]).sum()
    }

    /// Where a front begins, in metres round the block.
    fn start(&self, front: usize) -> f32 {
        self.fronts[..front].iter().map(|(f, _)| f.t[1] - f.t[0]).sum()
    }

    /// An end of a row at `at` metres round the block; `out` is the way out of the row. Near a
    /// corner it either goes round it or stops well before it.
    fn settle(&self, at: f32, out: f32, rng: &mut StdRng) -> f32 {
        let long = self.long();
        if !self.closed && !(1.0..long - 1.0).contains(&at) {
            return at.clamp(0.0, long);
        }
        let corners = (0..self.fronts.len()).filter(|k| self.closed || *k > 0).flat_map(|k| [-1.0, 0.0, 1.0].map(|n| self.start(k) + n * long));
        match corners.min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs())) {
            Some(c) if (c - at).abs() < SHORT.start => if rng.gen_bool(0.6) { c + out * rng.gen_range(ROUND) } else { c - out * rng.gen_range(SHORT) },
            _ => at,
        }
    }

    /// The parts of its streets between two places round the block.
    fn cut(&self, from: f32, to: f32) -> Vec<Front> {
        let long = self.long();
        let to = to.min(from + long);
        let mut out = Vec::new();
        let mut at = 0.0;
        for (f, onwards) in &self.fronts {
            let len = f.t[1] - f.t[0];
            for turn in if self.closed { -1..=1 } else { 0..=0 } {
                let by = turn as f32 * long;
                let (a, b) = ((from + by - at).max(0.0), (to + by - at).min(len));
                if b - a > 1.0 {
                    out.push(Front { t: if *onwards { [f.t[0] + a, f.t[0] + b] } else { [f.t[1] - b, f.t[1] - a] }, ..*f });
                }
            }
            at += len;
        }
        out
    }
}

impl Builder<'_> {
    /// The blocks between the streets. The edge of the place is cut into pieces like blocks.
    fn blocks(&self, rng: &mut StdRng) -> Vec<Block> {
        let mut fronts: Vec<Front> = Vec::new();
        for street in 0..self.net.streets.len() {
            for side in [1.0f32, -1.0] {
                let mut cuts: Vec<f32> = self.corners.iter().flat_map(|c| c.arms()).filter(|a| a.0 == street && a.1 == side).map(|a| a.2).collect();
                cuts.push(self.lengths[street]);
                cuts.sort_by(f32::total_cmp);
                let mut from = 0.0;
                for to in cuts {
                    if to - from > 8.0 {
                        fronts.push(Front { street, side, t: [from, to] });
                    }
                    from = to;
                }
            }
        }
        // Which end of a front goes on at which end of another. The sharpest corner comes first:
        // where many streets meet, nothing lies between its two.
        let end = |(street, side, t, way): (usize, f32, f32, f32)| {
            let e = usize::from(way < 0.0);
            fronts.iter().position(|f| f.street == street && f.side == side && (f.t[e] - t).abs() < 9.0).map(|f| (f, e))
        };
        let mut corners: Vec<_> = self.corners.iter().collect();
        corners.sort_by(|a, b| b.sharp().total_cmp(&a.sharp()));
        let mut next: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
        for c in corners {
            let [a, b] = c.arms().map(end);
            if let (Some(a), Some(b)) = (a, b) {
                if a.0 != b.0 && !next.contains_key(&a) && !next.contains_key(&b) {
                    next.insert(a, b);
                    next.insert(b, a);
                }
            }
        }
        let mut seen = vec![false; fronts.len()];
        let mut out = Vec::new();
        // Those with a loose end first, so that nothing starts in the middle of a line.
        let loose = (0..fronts.len()).flat_map(|f| [(f, 0), (f, 1)]).filter(|e| !next.contains_key(e));
        for (first, enter) in loose.chain((0..fronts.len()).map(|f| (f, 0))) {
            if seen[first] {
                continue;
            }
            let mut block = Block { fronts: Vec::new(), closed: false };
            let (mut f, mut e) = (first, enter);
            loop {
                seen[f] = true;
                block.fronts.push((fronts[f], e == 0));
                match next.get(&(f, 1 - e)) {
                    Some((n, _)) if seen[*n] => { block.closed = *n == first && block.fronts.len() > 2; break }
                    Some(n) => (f, e) = *n,
                    None => break,
                }
            }
            if block.closed && block.long() < LONGEST {
                out.push(block);
                continue;
            }
            let mut piece = Block { fronts: Vec::new(), closed: false };
            let mut most = rng.gen_range(120.0..360.0);
            for f in block.fronts {
                piece.fronts.push(f);
                if piece.long() > most {
                    out.push(std::mem::replace(&mut piece, Block { fronts: Vec::new(), closed: false }));
                    most = rng.gen_range(120.0..360.0);
                }
            }
            if !piece.fronts.is_empty() {
                out.push(piece);
            }
        }
        out
    }

    /// Draws for every block which parts of it get terraced houses.
    pub fn plan_blocks(&mut self, rng: &mut StdRng) {
        if self.g.zones.iter().all(|z| z.terraces <= 0.0) {
            return;
        }
        for block in self.blocks(rng) {
            let mids: Vec<_> = block.fronts.iter().map(|(f, _)| self.at(f.street, f.side, (f.t[0] + f.t[1]) * 0.5, 14.0).0).collect();
            let n = mids.len() as f32;
            let zone = self.zone_at([mids.iter().map(|p| p[0]).sum::<f32>() / n, mids.iter().map(|p| p[1]).sum::<f32>() / n]);
            let (terraces, whole) = (self.g.zones[zone].terraces, self.g.zones[zone].closed.clamp(0.0, 1.0));
            if rng.gen::<f32>() >= terraces {
                continue;
            }
            // How much each front asks for them: those on the main street the most.
            let asks: Vec<f32> = block.fronts.iter().zip(&mids).map(|((f, _), p)| {
                let able = self.lists.contains_key(&(TownRole::Terrace, self.zone_at(*p), self.road_kind(f.street)));
                let long = f.t[1] - f.t[0];
                if !able || long < 35.0 { 0.0 } else { long * match self.net.streets[f.street].level { 0 => 2.5, 1 => 1.3, _ => 1.0 } }
            }).collect();
            let all: Vec<usize> = (0..asks.len()).collect();
            let front = |rng: &mut StdRng| all.choose_weighted(rng, |k| asks[*k]).ok().copied();
            let Some(first) = front(rng) else { continue };
            let long = block.long();
            let len = |k: usize| block.fronts[k].0.t[1] - block.fronts[k].0.t[0];
            // One side from corner to corner, or a part of it.
            let strip = |k: usize, rng: &mut StdRng| {
                let (a, b) = (block.start(k), block.start(k) + len(k));
                let end = |c: f32, out: f32, rng: &mut StdRng| if rng.gen_bool(0.55) { c + out * rng.gen_range(ROUND) } else { c - out * rng.gen_range(SHORT) };
                let [from, to] = [end(a, -1.0, rng), end(b, 1.0, rng)];
                if to - from < 45.0 { [a - ROUND.start, b + ROUND.start] } else { [from, to] }
            };
            let (ranges, most) = if rng.gen::<f32>() < whole {
                (vec![[0.0, long]], rng.gen_range(5..=10))
            } else {
                match rng.gen_range(0..100) {
                    // About half of it, from one of the fronts on.
                    0..=34 => {
                        let half = (long * rng.gen_range(0.35..0.65)).max(60.0);
                        let from = block.start(first) + len(first) * rng.gen_range(-0.2..0.4);
                        let from = if rng.gen_bool(0.5) { from } else { from + len(first) * 0.8 - half };
                        (vec![[block.settle(from, -1.0, rng), block.settle(from + half, 1.0, rng)]], rng.gen_range(3..=8))
                    }
                    35..=69 => (vec![strip(first, rng)], rng.gen_range(3..=8)),
                    // Two sides, each with its own row.
                    70..=81 => {
                        let mut two = vec![strip(first, rng)];
                        two.extend(front(rng).filter(|k| *k != first).map(|k| strip(k, rng)));
                        (two, rng.gen_range(2..=6))
                    }
                    // A few houses round a corner.
                    _ => {
                        let c = block.start(first) + if rng.gen_bool(0.5) { 0.0 } else { len(first) };
                        (vec![[c - rng.gen_range(30.0..65.0), c + rng.gen_range(30.0..65.0)]], 4)
                    }
                }
            };
            let share = rng.gen_range(0.75f32..=1.0).max(whole);
            for [from, to] in ranges {
                let parts = block.cut(from, to).into_iter().map(|f| Part { street: f.street, side: f.side, t: f.t, share, most });
                self.parts.extend(parts);
            }
        }
    }

    /// Whether anything was drawn for terraced houses on a side of a street.
    pub fn has_part(&self, street: usize, side: f32) -> bool {
        self.parts.iter().any(|p| p.street == street && p.side == side)
    }

    /// What was drawn for terraced houses at a place on a street.
    pub fn part_at(&self, street: usize, side: f32, t: f32) -> Option<&Part> {
        let part = self.parts.iter().find(|p| p.street == street && p.side == side && (p.t[0]..=p.t[1]).contains(&t))?;
        let zone = self.zone_at(self.at(street, side, t, self.net.streets[street].half + 8.0).0);
        (self.g.zones[zone].terraces > 0.0 && self.lists.contains_key(&(TownRole::Terrace, zone, self.road_kind(street)))).then_some(part)
    }
}
