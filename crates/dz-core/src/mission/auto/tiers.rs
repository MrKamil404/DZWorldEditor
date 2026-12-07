//! Tiers painted into the value flags of `areaflags.map`, from where players start.
//!
//! What the game does, read from the mission of Chernarus:
//!
//! * `cfglimitsdefinition.xml` lists the value flags (`Tier1` to `Tier4` and `Unique` on
//!   Chernarus and Sakhal, `Tier1` to `Tier3` on Livonia); bit n of a value cell of
//!   `areaflags.map` is the n-th of them. Loot of `types.xml` with `<value name="Tier3"/>`
//!   spawns only in buildings on cells with that flag, so the tiers decide where the better
//!   loot is.
//! * On Chernarus the tiers are bands by distance from the coast where players start: Tier1
//!   up to about 1.8 km from the sea (20 % of the land), Tier2 from 1.5 to 5 km (37 %), Tier3
//!   the rest inland (41 %). The edges between them are smooth curves, not the line of the
//!   coast. Tier4 is not a band: it covers the big military bases far inland (the north-west
//!   airfield, Tisy), 2 % of the land. A cell has one tier; `Unique` marks a few places on
//!   top of it.
use super::infected::Built;
use super::Layout;
use crate::mission::{file_edit, FlagLayer, Mission, MissionEdit};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// Where the tiers count from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Start {
    /// The coast if the map has sea, else the player spawns, else the edge of the map.
    #[default]
    Auto,
    Coast,
    Edge,
    Spawns,
}

impl Start {
    pub const ALL: [Start; 4] = [Start::Auto, Start::Coast, Start::Edge, Start::Spawns];
    pub fn label(self) -> &'static str {
        match self {
            Start::Auto => "Auto",
            Start::Coast => "Coast",
            Start::Edge => "Map edge",
            Start::Spawns => "Player spawns",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Start::Auto => "The coast if the map has sea, else the player spawns of the mission, else the edge of the map.",
            Start::Coast => "Tier1 along the sea, the higher tiers further inland, as on Chernarus.",
            Start::Edge => "Tier1 along the edge of the map, the higher tiers towards the middle.",
            Start::Spawns => "Tier1 round the fresh player spawns, the higher tiers further away from them.",
        }
    }
}

/// How the tiers are laid out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TierSettings {
    pub on: bool,
    pub start: Start,
    /// Share of the land of each band, in percent, from the start outwards.
    pub shares: Vec<f32>,
    /// The highest tier goes round the big military bases far from the start, not in a band.
    pub bases: bool,
    /// Metres round the buildings of such a base.
    pub base_radius: f32,
    /// Metres over which the edges between the bands are smoothed.
    pub smooth: f32,
    /// The tier flags of the mission: bit and name, lowest tier first.
    #[serde(skip)]
    pub names: Vec<(u32, String)>,
    /// The fresh player spawns of the mission.
    #[serde(skip)]
    pub spawns: Vec<[f32; 2]>,
}

impl Default for TierSettings {
    fn default() -> Self {
        let mut t = TierSettings { on: false, start: Start::Auto, shares: Vec::new(), bases: true, base_radius: 300.0, smooth: 1000.0, names: Vec::new(), spawns: Vec::new() };
        t.reset_shares(4);
        t
    }
}

impl TierSettings {
    /// Bands there are for `tiers` tiers: the highest goes to the bases with four or more.
    pub fn bands(&self, tiers: usize) -> usize {
        if self.bases && tiers >= 4 { tiers - 1 } else { tiers }
    }
    /// The shares of Chernarus for so many tiers.
    pub fn reset_shares(&mut self, tiers: usize) {
        self.shares = match self.bands(tiers) {
            0 => Vec::new(),
            1 => vec![100.0],
            2 => vec![35.0, 65.0],
            3 => vec![20.0, 38.0, 42.0],
            4 => vec![15.0, 25.0, 30.0, 30.0],
            n => vec![100.0 / n as f32; n],
        };
    }
    /// Reads the tier flags and the fresh spawns of the mission; the shares start again when
    /// the number of tiers changes.
    pub fn sync(&mut self, m: &Mission) {
        let mut names: Vec<(u32, String)> = m
            .limits("valueflags")
            .into_iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let rank: u32 = n.to_ascii_lowercase().strip_prefix("tier")?.parse().ok()?;
                Some((rank, i as u32, n))
            })
            .map(|(rank, bit, n)| (rank * 100 + bit, (bit, n)))
            .collect::<std::collections::BTreeMap<_, _>>()
            .into_values()
            .collect();
        names.dedup();
        let bands = self.bands(names.len());
        if names.len() != self.names.len() || self.shares.len() != bands {
            self.names = names;
            self.reset_shares(self.names.len());
        } else {
            self.names = names;
        }
        self.spawns = fresh_spawns(m);
    }
}

/// The positions of the fresh player spawns of the mission.
pub fn fresh_spawns(m: &Mission) -> Vec<[f32; 2]> {
    let Some(d) = m.key("cfgplayerspawnpoints.xml").and_then(|f| m.xml(&f)) else { return Vec::new() };
    let Some(fresh) = d.root.child("fresh") else { return Vec::new() };
    fresh.children_named("generator_posbubbles").flat_map(|b| b.children_named("group")).flat_map(|g| g.children_named("pos")).filter_map(|p| Some([p.attr_f32("x")?, p.attr_f32("z")?])).collect()
}

/// The tiers worked out for a map, on the grid of its layout.
#[derive(Clone, Debug, PartialEq)]
pub struct TierMap {
    pub cols: usize,
    pub rows: usize,
    pub cell: f32,
    /// Smoothed metres from the start.
    pub from_start: Vec<f32>,
    /// The farthest `from_start` of each band but the last.
    pub limits: Vec<f32>,
    /// Metres to the buildings of the big bases, when the highest tier goes there.
    pub to_base: Option<Vec<f32>>,
    pub base_radius: f32,
    /// The value flag bit of each tier, lowest first; the bands come first, then the bases.
    pub bits: Vec<u32>,
    /// Where they counted from.
    pub start: Start,
    /// The map, for a new `areaflags.map`.
    pub meta: crate::world::WorldMeta,
}

impl TierMap {
    /// The tier (index into `bits`) at a point of the map.
    pub fn at(&self, x: f32, z: f32) -> usize {
        if let Some(b) = &self.to_base {
            if self.sample(b, x, z) <= self.base_radius {
                return self.bits.len() - 1;
            }
        }
        let d = self.sample(&self.from_start, x, z);
        self.limits.iter().position(|l| d <= *l).unwrap_or(self.limits.len())
    }

    /// Bilinear sample of a field, so that the edges are smooth curves.
    fn sample(&self, f: &[f32], x: f32, z: f32) -> f32 {
        let fx = (x / self.cell - 0.5).clamp(0.0, (self.cols - 1) as f32);
        let fz = (z / self.cell - 0.5).clamp(0.0, (self.rows - 1) as f32);
        let (i, j) = (fx as usize, fz as usize);
        let (i1, j1) = ((i + 1).min(self.cols - 1), (j + 1).min(self.rows - 1));
        let (tx, tz) = (fx - i as f32, fz - j as f32);
        let v = |i: usize, j: usize| f[j * self.cols + i].min(1e7);
        let a = v(i, j) * (1.0 - tx) + v(i1, j) * tx;
        let b = v(i, j1) * (1.0 - tx) + v(i1, j1) * tx;
        a * (1.0 - tz) + b * tz
    }

    /// Share of the land of each tier, in percent.
    pub fn shares(&self, l: &Layout) -> Vec<f32> {
        let mut n = vec![0usize; self.bits.len()];
        let land: Vec<usize> = (0..l.cols * l.rows).filter(|&c| l.land[c] > 0).collect();
        for &c in &land {
            let p = l.centre(c);
            n[self.at(p[0], p[1])] += 1;
        }
        n.iter().map(|k| *k as f32 * 100.0 / land.len().max(1) as f32).collect()
    }
}

/// The tiers the settings ask for; `spawns` are the fresh spawns to count from (those just
/// made, or the mission's).
pub fn plan(l: &Layout, meta: &crate::world::WorldMeta, t: &TierSettings, spawns: &[[f32; 2]]) -> Option<TierMap> {
    if !t.on || t.names.is_empty() || l.cols == 0 {
        return None;
    }
    let (cols, rows, cell) = (l.cols, l.rows, l.cell);
    let n = cols * rows;
    let size = cols as f32 * cell;
    let has_sea = l.sea_dist.iter().any(|d| *d == 0.0);
    let start = match t.start {
        Start::Auto if has_sea => Start::Coast,
        Start::Auto | Start::Coast if !spawns.is_empty() && !has_sea => Start::Spawns,
        Start::Auto | Start::Coast if !has_sea => Start::Edge,
        Start::Spawns if spawns.is_empty() => Start::Edge,
        s => s,
    };
    let raw: Vec<f32> = match start {
        Start::Spawns => {
            let mut seeds = vec![false; n];
            for p in spawns {
                if let Some(c) = l.cell_of(*p) {
                    seeds[c] = true;
                }
            }
            crate::analysis::distance_field(&seeds, cols, rows, cell)
        }
        Start::Edge => (0..n).map(|c| {
            let p = l.centre(c);
            p[0].min(p[1]).min(size - p[0]).min(size - p[1])
        }).collect(),
        _ => l.sea_dist.clone(),
    };
    let from_start = blur(&raw, cols, rows, (t.smooth / cell / 2.0).round() as usize);
    let tiers = t.names.len();
    let bands = t.bands(tiers);
    // Shares made for another number of bands start again.
    let shares = if t.shares.len() == bands {
        t.shares.clone()
    } else {
        let mut d = t.clone();
        d.reset_shares(tiers);
        d.shares
    };
    // Where the bands end, from the shares of the land.
    let mut land: Vec<f32> = (0..n).filter(|&c| l.land[c] > 0).map(|c| from_start[c]).collect();
    land.sort_by(|a, b| a.total_cmp(b));
    let total: f32 = shares.iter().take(bands).map(|s| s.max(0.0)).sum::<f32>().max(1e-3);
    let mut limits = Vec::new();
    let mut acc = 0.0;
    for s in shares.iter().take(bands.saturating_sub(1)) {
        acc += s.max(0.0) / total;
        let k = ((land.len() as f32 * acc) as usize).min(land.len().saturating_sub(1));
        limits.push(land.get(k).copied().unwrap_or(0.0));
    }
    let mut bits: Vec<u32> = t.names.iter().take(bands).map(|(b, _)| *b).collect();
    let to_base = if bands < tiers {
        // Big bases in the last band: at least 10 military buildings within 300 m.
        let far = limits.last().copied().unwrap_or(0.0);
        let military: Vec<[f32; 2]> = l.buildings.iter().filter(|(_, b)| *b == Built::Military).map(|(p, _)| *p).collect();
        let mut seeds = vec![false; n];
        let mut any = false;
        for p in &military {
            let Some(c) = l.cell_of(*p) else { continue };
            let near = military.iter().filter(|q| (q[0] - p[0]).hypot(q[1] - p[1]) <= 300.0).count();
            if near >= 10 && from_start[c] > far {
                seeds[c] = true;
                any = true;
            }
        }
        bits.push(t.names[tiers - 1].0);
        Some(if any { crate::analysis::distance_field(&seeds, cols, rows, cell) } else { vec![f32::MAX; n] })
    } else {
        None
    };
    Some(TierMap { cols, rows, cell, from_start, limits, to_base, base_radius: t.base_radius, bits, start, meta: meta.clone() })
}

/// A box blur of `r` cells each way, done twice so that it is close to a smooth bell.
fn blur(f: &[f32], cols: usize, rows: usize, r: usize) -> Vec<f32> {
    if r == 0 {
        return f.to_vec();
    }
    let clamp: Vec<f32> = f.iter().map(|v| v.min(1e6)).collect();
    let pass = |src: &[f32], horizontal: bool| -> Vec<f32> {
        let (len, lines) = if horizontal { (cols, rows) } else { (rows, cols) };
        let at = |line: usize, k: usize| if horizontal { line * cols + k } else { k * cols + line };
        let mut out = vec![0.0f32; src.len()];
        let done: Vec<Vec<f32>> = (0..lines).into_par_iter().map(|line| {
            let mut v = vec![0.0f32; len];
            let mut sum = 0.0f64;
            let mut count = 0usize;
            for k in 0..=r.min(len - 1) {
                sum += src[at(line, k)] as f64;
                count += 1;
            }
            for (k, slot) in v.iter_mut().enumerate() {
                *slot = (sum / count as f64) as f32;
                if k + r + 1 < len {
                    sum += src[at(line, k + r + 1)] as f64;
                    count += 1;
                }
                if k >= r {
                    sum -= src[at(line, k - r)] as f64;
                    count -= 1;
                }
            }
            v
        }).collect();
        for (line, v) in done.into_iter().enumerate() {
            for (k, x) in v.into_iter().enumerate() {
                out[at(line, k)] = x;
            }
        }
        out
    };
    let mut g = clamp;
    for _ in 0..2 {
        g = pass(&g, true);
        g = pass(&g, false);
    }
    g
}

/// Paints the tiers into the value flags of `areaflags.map`: each cell gets the flag of its
/// tier and loses those of the other tiers; other flags (`Unique`) stay.
pub fn apply(m: &mut Mission, map: &TierMap, edits: &mut Vec<MissionEdit>) {
    let meta = &map.meta;
    let need = map.bits.iter().max().copied().unwrap_or(0) + 1;
    let all: u32 = map.bits.iter().fold(0, |a, b| a | (1 << b));
    edits.push(file_edit(m, "areaflags.map", |m| {
        if m.areaflags().is_none() {
            let (u, v) = (m.limits("usageflags").len(), m.limits("valueflags").len());
            m.put("areaflags.map", crate::mission::FileData::AreaFlags(crate::mission::templates::blank_areaflags(meta, u, v)));
        }
        let a = m.areaflags_mut().unwrap();
        if a.bits(FlagLayer::Value) < need {
            *a = a.with_bits(FlagLayer::Value, crate::mission::areaflags::bits_for(need as usize));
        }
        let (cw, ch) = a.cell_size();
        let (w, h) = (a.width, a.height);
        // Worked out in parallel by row, then written.
        let rows: Vec<Vec<u32>> = (0..h).into_par_iter().map(|y| (0..w).map(|x| 1u32 << map.bits[map.at((x as f32 + 0.5) * cw, (y as f32 + 0.5) * ch)]).collect()).collect();
        for (y, row) in rows.into_iter().enumerate() {
            for (x, flag) in row.into_iter().enumerate() {
                let v = a.get(FlagLayer::Value, x as u32, y as u32);
                let nv = (v & !all) | flag;
                if nv != v {
                    a.set(FlagLayer::Value, x as u32, y as u32, nv);
                }
            }
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> crate::world::WorldMeta {
        crate::world::WorldMeta::new("T", 256, 16.0)
    }

    fn named(n: usize) -> TierSettings {
        let mut t = TierSettings { on: true, smooth: 0.0, ..Default::default() };
        t.names = (1..=n).map(|i| (i as u32 - 1, format!("Tier{i}"))).collect();
        t.reset_shares(n);
        t
    }

    #[test]
    fn tiers_go_inland_from_the_coast() {
        let mut l = super::super::tests::layout();
        // A big base in the far north.
        l.buildings = (0..12).map(|i| ([2000.0 + (i % 4) as f32 * 30.0, 3800.0 + (i / 4) as f32 * 30.0], Built::Military)).collect();
        let t = named(4);
        let map = plan(&l, &meta(), &t, &[]).unwrap();
        assert_eq!(map.start, Start::Coast);
        assert_eq!(map.bits, [0, 1, 2, 3]);
        // The sea is in the south: the tiers rise to the north.
        assert_eq!(map.at(1000.0, 600.0), 0);
        assert_eq!(map.at(1000.0, 3000.0), 2);
        assert_eq!(map.at(2040.0, 3830.0), 3, "the base");
        assert_eq!(map.at(500.0, 3900.0), 2, "away from the base");
        let shares = map.shares(&l);
        for (got, want) in shares.iter().zip([20.0, 38.0, 42.0]) {
            assert!((got - want).abs() < 6.0, "{shares:?}");
        }
        // Without bases all four are bands.
        let map = plan(&l, &meta(), &TierSettings { bases: false, ..named(4) }, &[]).unwrap();
        assert!(map.to_base.is_none() && map.limits.len() == 3);
    }

    #[test]
    fn a_map_without_sea_counts_from_the_spawns() {
        let mut l = super::super::tests::layout();
        l.sea_dist = vec![f32::MAX; l.cols * l.rows];
        let map = plan(&l, &meta(), &named(3), &[[3800.0, 3800.0]]).unwrap();
        assert_eq!(map.start, Start::Spawns);
        assert_eq!(map.at(3700.0, 3700.0), 0);
        assert_eq!(map.at(200.0, 200.0), 2);
        let edge = plan(&l, &meta(), &named(3), &[]).unwrap();
        assert_eq!(edge.start, Start::Edge);
        assert_eq!(edge.at(2000.0, 2000.0), 2);
    }

    #[test]
    fn tiers_go_into_the_area_flags() {
        let l = super::super::tests::layout();
        let mut m = crate::mission::templates::new_mission(&meta());
        let mut t = TierSettings { on: true, smooth: 0.0, ..Default::default() };
        t.sync(&m);
        // The new mission has Tier1 to Tier4 and Unique.
        assert_eq!(t.names.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(), ["Tier1", "Tier2", "Tier3", "Tier4"]);
        let map = plan(&l, &meta(), &t, &[]).unwrap();
        // A cell with Unique keeps it.
        let unique = m.limits("valueflags").iter().position(|n| n == "Unique").unwrap() as u32;
        let a = m.areaflags_mut().unwrap();
        let (x, y) = a.cell_at(1000.0, 3000.0).unwrap();
        a.set(FlagLayer::Value, x, y, 1 << unique | 1);
        let mut edits = Vec::new();
        apply(&mut m, &map, &mut edits);
        assert_eq!(edits.len(), 1);
        let a = m.areaflags().unwrap();
        assert_eq!(a.get(FlagLayer::Value, x, y), 1 << unique | 1 << map.bits[2]);
        let (x, y) = a.cell_at(1000.0, 600.0).unwrap();
        assert_eq!(a.get(FlagLayer::Value, x, y), 1 << map.bits[0]);
    }
}
