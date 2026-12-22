//! The ground under and round ponds and lakes, and the stones and reeds along their shore.
//!
//! Used by the Pond generator ([`crate::library::PondGen`]) and by the ponds of the Biomes
//! generator. The bed is the surface under the water, seen through clear water and where the
//! water is shallow; the shore is a ragged strip round it. Each water style comes with vanilla
//! surfaces and models of its own world (mud and tall grass by a Chernarus pond, gravel and a
//! dark beach by a Sakhal ice lake...), and any of them can be chosen instead.
//!
//! Objects stand on the ground (not at an absolute height), so they follow the basin the pond
//! digs. Reeds grow from just inside the water line to the middle of the shore strip, in clumps;
//! stones lie from the water line to the outer edge of the strip, half sunk.

use crate::biomes::{match_layer, SurfaceRef};
use crate::library::ObjectSet;
use crate::modules::{Picker, Spacing};
use crate::noise::Perlin;
use crate::objects::Obj;
use crate::ponds::PondStyle;
use crate::rivers::{Course, RiverStyle};
use crate::shapes::{point_in_polygon, MapShape};
use crate::world::SurfaceLayer;
use crate::world::World;
use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// What is made under and round ponds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PondShore {
    /// Paint the bed and the shore into the mask.
    pub paint: bool,
    /// Surface layer under the water; empty takes the one of the water style.
    pub bed: String,
    /// Surface layer of the shore; empty takes the one of the water style.
    pub shore: String,
    /// How far the shore reaches from the water, in metres.
    pub width_m: f32,
    /// How far its outer edge wanders in and out, in metres.
    pub ragged_m: f32,
    /// Stones along the water, per hectare of shore; no models takes those of the water style.
    pub stones: ObjectSet,
    pub stone_density: f32,
    /// Reeds and bushes in clumps at the water line, per hectare of shore; no models takes
    /// those of the water style.
    pub plants: ObjectSet,
    pub plant_density: f32,
    pub seed: u64,
}

impl Default for PondShore {
    fn default() -> Self {
        Self {
            paint: true,
            bed: String::new(),
            shore: String::new(),
            width_m: 6.0,
            ragged_m: 3.0,
            stones: ObjectSet { scale_min: 0.4, scale_max: 1.1, align: true, ..Default::default() },
            stone_density: 60.0,
            plants: ObjectSet { scale_min: 0.8, scale_max: 1.2, ..Default::default() },
            plant_density: 400.0,
            seed: 1,
        }
    }
}

impl PondShore {
    /// The banks of a river: a narrower strip, fewer stones and plants than round a pond, as
    /// along the rivers of Chernarus.
    pub fn river() -> Self {
        Self { width_m: 5.0, ragged_m: 2.0, stone_density: 40.0, plant_density: 150.0, ..Default::default() }
    }
    /// The shore with the presets of its object sets filled in.
    pub fn resolved(&self, presets: &[crate::library::ObjectPreset]) -> Self {
        Self { stones: self.stones.resolved(presets), plants: self.plants.resolved(presets), ..self.clone() }
    }
}

type Words = &'static [&'static [&'static str]];

/// What a shore belongs to: a pond or lake of a water style, or a flowing river or stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShoreKind {
    Pond(PondStyle),
    Flowing,
}

impl From<PondStyle> for ShoreKind {
    fn from(s: PondStyle) -> Self {
        ShoreKind::Pond(s)
    }
}

impl From<RiverStyle> for ShoreKind {
    fn from(s: RiverStyle) -> Self {
        match s {
            RiverStyle::Still(p) => ShoreKind::Pond(p),
            RiverStyle::River | RiverStyle::Stream => ShoreKind::Flowing,
        }
    }
}

/// The vanilla surface under the water and on the shore of a style: role, material, words that
/// find a layer like it.
pub fn style_ground(kind: impl Into<ShoreKind>) -> [(&'static str, &'static str, Words); 2] {
    const MUD: Words = &[&["mud", "dirt", "soil"]];
    const TALL: Words = &[&["grass_tall", "grass2", "flowers"], &["grass"]];
    const GRAVEL: Words = &[&["gravel", "stones", "pebble"], &["stone", "dirt"]];
    let ShoreKind::Pond(style) = kind.into() else {
        // Chernarus: gravel under the water and on the first metres beside it, tall grass on the bank.
        return [("River bed", r"dz\surfaces\data\terrain\cp_gravel.rvmat", GRAVEL), ("River bank", r"dz\surfaces\data\terrain\cp_grass_tall.rvmat", TALL)];
    };
    match style {
        PondStyle::ChernarusPond => [("Pond bed", r"dz\surfaces\data\terrain\cp_dirt.rvmat", MUD), ("Pond shore", r"dz\surfaces\data\terrain\cp_grass_tall.rvmat", TALL)],
        PondStyle::ChernarusLake => [("Pond bed", r"dz\surfaces\data\terrain\cp_dirt.rvmat", MUD), ("Pond shore", r"dz\surfaces\data\terrain\cp_gravel.rvmat", GRAVEL)],
        PondStyle::LivoniaPond => [("Pond bed", r"dz\surfaces_bliss\data\terrain\en_soil.rvmat", MUD), ("Pond shore", r"dz\surfaces_bliss\data\terrain\en_grass2.rvmat", TALL)],
        PondStyle::LivoniaClear => [("Pond bed", r"dz\surfaces_bliss\data\terrain\en_stones.rvmat", GRAVEL), ("Pond shore", r"dz\surfaces_bliss\data\terrain\en_stones.rvmat", GRAVEL)],
        PondStyle::SakhalIce | PondStyle::SakhalVolcanic => [("Pond bed", r"dz\surfaces_sakhal\data\terrain\sakhal_gravel.rvmat", GRAVEL), ("Pond shore", r"dz\surfaces_sakhal\data\terrain\sakhal_beach.rvmat", &[&["beach", "sand"], &["gravel", "stone"]])],
        PondStyle::Takistan => [("Pond bed", r"dz\surfaces_takistan\data\terrain\nasdara_mud.rvmat", MUD), ("Pond shore", r"dz\surfaces_takistan\data\terrain\nasdara_grass_green.rvmat", &[&["grass_green", "grass1"], &["grass"]])],
    }
}

/// The surfaces of a style as the Biomes generator names them, to find or add their layers.
pub fn style_surfaces(kind: impl Into<ShoreKind>) -> [SurfaceRef; 2] {
    style_ground(kind).map(|(role, material, words)| SurfaceRef { role: role.into(), layer: String::new(), material: material.into(), keywords: words.iter().map(|g| g.iter().map(|k| k.to_string()).collect()).collect() })
}

/// Layers of the bed and the shore of a style in `layers`: the ones chosen, else the vanilla
/// ones of the style, else ones named like them.
pub fn layers_for(layers: &[SurfaceLayer], s: &PondShore, kind: impl Into<ShoreKind>) -> [Option<u8>; 2] {
    let [bed, shore] = style_surfaces(kind);
    let pick = |name: &str, r: &SurfaceRef| {
        if name.is_empty() { match_layer(layers, r, &[], false) } else { crate::world::find_surface(layers, name) }.map(|i| i as u8)
    };
    [pick(&s.bed, &bed), pick(&s.shore, &shore)]
}

/// Vanilla stones and plants of a style's world.
pub fn style_objects(kind: impl Into<ShoreKind>) -> [Vec<(String, f32)>; 2] {
    let l = |v: &[(&str, f32)]| v.iter().map(|(m, k)| (format!("dz\\{m}.p3d"), *k)).collect::<Vec<_>>();
    let ShoreKind::Pond(style) = kind.into() else {
        // What lines the rivers and streams of Chernarus: stones and eroded rocks at the water,
        // reeds and burdock in it and on the first metres, blackthorn and dwarf birch behind.
        return [
            l(&[(r"rocks\stone5", 3.0), (r"rocks\stone4", 3.0), (r"rocks\stone3", 1.0), (r"rocks\stones_erosion", 2.0)]),
            l(&[(r"plants\clutter\p_Phragmites", 4.0), (r"plants\clutter\p_articum", 3.0), (r"plants\bush\b_prunusSpinosa_2s", 0.6), (r"plants\bush\b_betulaHumilis_1s", 0.6)]),
        ];
    };
    match style {
        PondStyle::ChernarusPond | PondStyle::ChernarusLake | PondStyle::LivoniaPond => [
            l(&[(r"rocks\stone5", 4.0), (r"rocks\stone4", 3.0), (r"rocks\stone3", 1.0), (r"rocks_bliss\stone7_moss", 2.0), (r"rocks_bliss\stone6_moss", 1.0)]),
            l(&[(r"plants\clutter\p_Phragmites", 8.0), (r"plants\bush\b_betulaHumilis_1s", 0.6), (r"plants\clutter\p_urtica", 0.8)]),
        ],
        PondStyle::LivoniaClear => [
            l(&[(r"rocks\stone5", 4.0), (r"rocks\stone4", 4.0), (r"rocks\stone3", 2.0), (r"rocks\stones_erosion", 1.0)]),
            l(&[(r"plants\clutter\p_Phragmites", 4.0), (r"plants\bush\b_betulaHumilis_1s", 0.6)]),
        ],
        PondStyle::SakhalIce | PondStyle::SakhalVolcanic => [
            l(&[(r"rocks_sakhal\stone11", 3.0), (r"rocks_sakhal\stone12", 3.0), (r"rocks_sakhal\stone13", 2.0)]),
            l(&[(r"plants_sakhal\latefall\b_betulaNana_1s_latefall", 2.0), (r"plants_sakhal\latefall\b_betulaHumilis_1s_latefall", 1.0), (r"plants\clutter\p_Phragmites", 2.0)]),
        ],
        PondStyle::Takistan => [
            l(&[(r"rocks_takistan\stone5_sand", 3.0), (r"rocks_takistan\stone4_sand", 3.0), (r"rocks_takistan\stone3_sand", 2.0)]),
            l(&[(r"plants\clutter\p_Phragmites", 6.0), (r"plants_takistan\Bush\b_NeriumOleander_1s", 1.0)]),
        ],
    }
}

/// Distance from a point to the outline, below 0 inside it.
fn signed_distance(ring: &[[f32; 2]], x: f32, z: f32) -> f32 {
    let mut best = f32::MAX;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let t = (((x - a[0]) * dx + (z - a[1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
        best = best.min((x - a[0] - dx * t).hypot(z - a[1] - dz * t));
    }
    if point_in_polygon(ring, x, z) { -best } else { best }
}

/// Water reaching this far over the outline is still shallow enough to show the shore under it.
const SHALLOW_M: f32 = 1.5;
/// The bed of a river reaches this far onto its banks, as the gravel of Chernarus does.
const RIVER_BEACH_M: f32 = 1.5;
/// Segments of a river either way of the one at hand that are looked at for the nearest water.
const RIVER_WINDOW: usize = 3;

/// A body of water a shore runs round: the outline of a pond (with any island holes), or the
/// course of a river with its two banks.
#[derive(Clone, Copy)]
pub enum Water<'a> {
    Pond(&'a [[f32; 2]]),
    PondWithHoles(&'a [[f32; 2]], &'a [Vec<[f32; 2]>]),
    River(&'a Course),
}

impl Water<'_> {
    fn usable(&self) -> bool {
        match self {
            Water::Pond(r) | Water::PondWithHoles(r, _) => r.len() >= 3,
            Water::River(c) => c.points.len() >= 2 && c.half.len() == c.points.len(),
        }
    }
    /// Parts looked at one by one: a pond is one, a river each segment of its course.
    fn pieces(&self) -> usize {
        match self {
            Water::Pond(_) | Water::PondWithHoles(_, _) => 1,
            Water::River(c) => c.points.len() - 1,
        }
    }
    fn piece_box(&self, i: usize) -> [f32; 4] {
        let fold = |pts: &[[f32; 2]], grow: f32| pts.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0] - grow), b[1].min(p[1] - grow), b[2].max(p[0] + grow), b[3].max(p[1] + grow)]);
        match self {
            Water::Pond(r) | Water::PondWithHoles(r, _) => fold(r, 0.0),
            Water::River(c) => fold(&c.points[i..i + 2], c.half[i].max(c.half[i + 1])),
        }
    }
    /// Distance from the edge of the water, below 0 in it; for a river the segments near
    /// piece `i` are looked at.
    fn distance(&self, i: usize, x: f32, z: f32) -> f32 {
        match self {
            Water::Pond(r) => signed_distance(r, x, z),
            Water::PondWithHoles(r, holes) => {
                let mut d = signed_distance(r, x, z);
                for h in *holes {
                    if h.len() >= 3 {
                        // Inside an island hole, `-signed_distance` is positive (land distance).
                        d = d.max(-signed_distance(h, x, z));
                    }
                }
                d
            }
            Water::River(c) => {
                let (lo, hi) = (i.saturating_sub(RIVER_WINDOW), (i + RIVER_WINDOW + 1).min(c.points.len() - 1));
                (lo..hi)
                    .map(|k| {
                        let (d, t) = crate::world::segment_distance(c.points[k], c.points[k + 1], x, z);
                        d - (c.half[k] + (c.half[k + 1] - c.half[k]) * t)
                    })
                    .fold(f32::MAX, f32::min)
            }
        }
    }
    /// Where the bed ends, from the edge of the water.
    fn bed_to(kind: ShoreKind) -> f32 {
        match kind {
            ShoreKind::Pond(_) => -SHALLOW_M,
            ShoreKind::Flowing => RIVER_BEACH_M,
        }
    }
    /// Length of the shore.
    fn length(&self) -> f32 {
        let ring_len = |r: &[[f32; 2]]| -> f32 { (0..r.len()).map(|i| { let (a, b) = (r[i], r[(i + 1) % r.len()]); (b[0] - a[0]).hypot(b[1] - a[1]) }).sum() };
        match self {
            Water::Pond(r) => ring_len(r),
            Water::PondWithHoles(r, holes) => ring_len(r) + holes.iter().filter(|h| h.len() >= 3).map(|h| ring_len(h)).sum::<f32>(),
            Water::River(c) => 2.0 * c.points.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f32>(),
        }
    }
    /// A point on the shore at `t` metres along it, the way out of the water there and the
    /// piece it lies by. A river's right bank comes first, then its left one.
    fn along(&self, t: f32) -> ([f32; 2], [f32; 2], usize) {
        let walk = |pts: &[[f32; 2]], closed: bool, t: f32| -> (usize, f32) {
            let n = if closed { pts.len() } else { pts.len() - 1 };
            let mut t = t;
            for i in 0..n {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                let e = (b[0] - a[0]).hypot(b[1] - a[1]);
                if t <= e || i + 1 == n {
                    return (i, (t / e.max(1e-6)).clamp(0.0, 1.0));
                }
                t -= e;
            }
            (0, 0.0)
        };
        let ring_len = |r: &[[f32; 2]]| -> f32 { (0..r.len()).map(|i| { let (a, b) = (r[i], r[(i + 1) % r.len()]); (b[0] - a[0]).hypot(b[1] - a[1]) }).sum() };
        let on_ring = |ring: &[[f32; 2]], t: f32, is_hole: bool| {
            let (i, k) = walk(ring, true, t);
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let e = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-6);
            let p = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
            let n = [(b[1] - a[1]) / e, -(b[0] - a[0]) / e];
            let into = point_in_polygon(ring, p[0] + n[0] * 0.5, p[1] + n[1] * 0.5);
            // For the outer shore, out of water is outside the ring; for an island hole, inside it.
            let out = if into != is_hole { [-n[0], -n[1]] } else { n };
            (p, out, 0)
        };
        match self {
            Water::Pond(ring) => on_ring(ring, t.rem_euclid(self.length().max(1e-6)), false),
            Water::PondWithHoles(ring, holes) => {
                let mut left = t.rem_euclid(self.length().max(1e-6));
                let outer_len = ring_len(ring);
                if left <= outer_len {
                    return on_ring(ring, left, false);
                }
                left -= outer_len;
                for h in holes.iter().filter(|h| h.len() >= 3) {
                    let hl = ring_len(h);
                    if left <= hl {
                        return on_ring(h, left, true);
                    }
                    left -= hl;
                }
                on_ring(ring, 0.0, false)
            }
            Water::River(c) => {
                let half_length = self.length() * 0.5;
                let t = t.rem_euclid((half_length * 2.0).max(1e-6));
                let (side, t) = if t < half_length { (1.0, t) } else { (-1.0, t - half_length) };
                let (i, k) = walk(&c.points, false, t);
                let (a, b) = (c.points[i], c.points[i + 1]);
                let e = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-6);
                let out = [(b[1] - a[1]) / e * side, -(b[0] - a[0]) / e * side];
                let half = c.half[i] + (c.half[i + 1] - c.half[i]) * k;
                ([a[0] + (b[0] - a[0]) * k + out[0] * half, a[1] + (b[1] - a[1]) * k + out[1] * half], out, i)
            }
        }
    }
}

/// Paints the bed and shore of `ponds` into `mask` (row 0 on the north edge of the map).
/// `skip` keeps a pixel as it is, at its world x and z.
pub fn paint(w: &World, mask: &mut [u8], ponds: &[(&MapShape, PondStyle)], s: &PondShore, skip: impl Fn(f32, f32) -> bool + Sync) {
    let waters: Vec<(Water, ShoreKind)> = ponds.iter().map(|(p, st)| (if p.holes.is_empty() { Water::Pond(&p.points) } else { Water::PondWithHoles(&p.points, &p.holes) }, ShoreKind::Pond(*st))).collect();
    paint_waters(w, mask, &waters, s, skip);
}

/// Paints the bed and shore round any water: ponds, or rivers along both banks.
pub fn paint_waters(w: &World, mask: &mut [u8], waters: &[(Water, ShoreKind)], s: &PondShore, skip: impl Fn(f32, f32) -> bool + Sync) {
    if !s.paint || waters.is_empty() {
        return;
    }
    let (mw, mh) = (w.mask.width, w.mask.height);
    let size = w.meta.size_m();
    let noise = Perlin::new(s.seed ^ 0x5a0);
    let reach = s.width_m.max(0.0) + s.ragged_m.max(0.0) + RIVER_BEACH_M;
    let jobs: Vec<(usize, usize)> = waters.iter().enumerate().filter(|(_, (wt, _))| wt.usable()).flat_map(|(k, (wt, _))| (0..wt.pieces()).map(move |i| (k, i))).collect();
    let writes: Vec<Vec<(usize, u8, bool)>> = jobs.par_iter().map(|&(k, i)| {
        let (water, kind) = waters[k];
        let [bed, shore] = layers_for(&w.layers, s, kind);
        if bed.is_none() && shore.is_none() {
            return Vec::new();
        }
        let bed_to = Water::bed_to(kind);
        let b = water.piece_box(i);
        let px = |x: f32| ((x / size * mw as f32).floor().max(0.0) as usize).min(mw - 1);
        let py = |z: f32| (((1.0 - z / size) * mh as f32).floor().max(0.0) as usize).min(mh - 1);
        let mut out = Vec::new();
        for y in py(b[3] + reach)..=py(b[1] - reach) {
            let z = (1.0 - (y as f32 + 0.5) / mh as f32) * size;
            for xi in px(b[0] - reach)..=px(b[2] + reach) {
                let x = (xi as f32 + 0.5) / mw as f32 * size;
                if skip(x, z) {
                    continue;
                }
                let d = water.distance(i, x, z);
                let edge = s.width_m + (noise.get(x / 9.0, z / 9.0) * 0.5 + 0.5) * s.ragged_m;
                let layer = if d < bed_to { bed.map(|l| (l, true)) } else if d < edge { shore.or(bed).map(|l| (l, false)) } else { None };
                if let Some((l, is_bed)) = layer {
                    out.push((y * mw + xi, l, is_bed));
                }
            }
        }
        out
    }).collect();
    // The bed last: a piece of a river measures only to its own stretch, so near a bend it can
    // take the middle of the next stretch for its bank.
    for pass in [false, true] {
        for &(i, l, is_bed) in writes.iter().flatten() {
            if is_bed == pass {
                mask[i] = l;
            }
        }
    }
}

/// The layers `paint` may write, which a fix of the number of surfaces on a tile should keep.
pub fn painted_layers(layers: &[SurfaceLayer], ponds: &[(&MapShape, PondStyle)], s: &PondShore) -> Vec<u8> {
    painted_layers_of(layers, ponds.iter().map(|(_, st)| ShoreKind::Pond(*st)), s)
}

/// The layers painting shores of these kinds may write.
pub fn painted_layers_of(layers: &[SurfaceLayer], kinds: impl IntoIterator<Item = ShoreKind>, s: &PondShore) -> Vec<u8> {
    let mut out: Vec<u8> = kinds.into_iter().flat_map(|k| layers_for(layers, s, k)).flatten().collect();
    out.sort();
    out.dedup();
    out
}

/// The bed and bank layers `paint` may write, returned as `(beds, banks)`.
pub fn painted_bed_and_bank(layers: &[SurfaceLayer], ponds: &[(&MapShape, PondStyle)], s: &PondShore) -> (Vec<u8>, Vec<u8>) {
    painted_bed_and_bank_of(layers, ponds.iter().map(|(_, st)| ShoreKind::Pond(*st)), s)
}

/// The bed and bank layers painting shores of these kinds may write, returned as `(beds, banks)`.
pub fn painted_bed_and_bank_of(layers: &[SurfaceLayer], kinds: impl IntoIterator<Item = ShoreKind>, s: &PondShore) -> (Vec<u8>, Vec<u8>) {
    let (mut beds, mut banks) = (Vec::new(), Vec::new());
    for k in kinds {
        let [bed, bank] = layers_for(layers, s, k);
        if let Some(b) = bed { beds.push(b); }
        if let Some(b) = bank { banks.push(b); }
    }
    beds.sort();
    beds.dedup();
    banks.sort();
    banks.dedup();
    (beds, banks)
}

/// What the shore of `ponds` makes, for the Pond and Dam generators: the mask of `w` with their
/// beds and banks painted (as far as each tile may hold another surface) and the stones and
/// reeds along them. `w` keeps its own mask.
pub fn make(w: &mut World, ponds: &[(&MapShape, PondStyle)], s: &PondShore) -> Result<(Vec<u8>, Vec<Obj>)> {
    let before = w.mask.data.clone();
    let mut data = before.clone();
    paint(w, &mut data, ponds, s, |_, _| false);
    w.mask.data = data;
    let protected = painted_layers(&w.layers, ponds, s);
    crate::mask_limit::enforce_changed(w, &before, &protected);
    let mask = std::mem::replace(&mut w.mask.data, before);
    let objects = objects(w, ponds, s, |_, _| true)?;
    Ok((mask, objects))
}

/// Stones and clumps of reeds along the shores of `ponds`. `free` leaves out a place.
pub fn objects(w: &mut World, ponds: &[(&MapShape, PondStyle)], s: &PondShore, free: impl Fn(f32, f32) -> bool) -> Result<Vec<Obj>> {
    let waters: Vec<(Water, ShoreKind)> = ponds.iter().map(|(p, st)| (if p.holes.is_empty() { Water::Pond(&p.points) } else { Water::PondWithHoles(&p.points, &p.holes) }, ShoreKind::Pond(*st))).collect();
    objects_of(w, &waters, s, free)
}

/// Stones and clumps of reeds along the shores of any water.
pub fn objects_of(w: &mut World, waters: &[(Water, ShoreKind)], s: &PondShore, free: impl Fn(f32, f32) -> bool) -> Result<Vec<Obj>> {
    let mut out = Vec::new();
    let mut rng = StdRng::seed_from_u64(s.seed ^ 0x570e);
    let (mut stones_at, mut plants_at) = (Spacing::new(1.6), Spacing::new(0.7));
    for (water, kind) in waters {
        if !water.usable() {
            continue;
        }
        let length = water.length();
        if length <= 0.0 {
            continue;
        }
        let area_ha = length * s.width_m.max(1.0) / 10_000.0;
        let [own_stones, own_plants] = style_objects(*kind);
        let set = |set: &ObjectSet, own: Vec<(String, f32)>| if set.models.iter().any(|m| m.1 > 0.0 && !m.0.is_empty()) { set.clone() } else { ObjectSet { models: own, ..set.clone() } };
        let count = |density: f32, rng: &mut StdRng| { let k = density.max(0.0) * area_ha; k.floor() as usize + (rng.gen::<f32>() < k.fract()) as usize };
        let fits = |i: usize, x: f32, z: f32, from: f32, to: f32| { let d = water.distance(i, x, z); d >= from && d <= to };
        if s.stone_density > 0.0 {
            let stones = set(&s.stones, own_stones);
            let picker = Picker::new(w, &stones)?;
            for _ in 0..count(s.stone_density, &mut rng) {
                let (p, n, i) = water.along(rng.gen_range(0.0..length));
                let off = rng.gen_range(-0.6..s.width_m.max(0.5)) * rng.gen::<f32>().sqrt();
                let (x, z) = (p[0] + n[0] * off, p[1] + n[1] * off);
                if !fits(i, x, z, -1.0, s.width_m + 0.5) || !free(x, z) || !stones_at.claim(x, z) {
                    continue;
                }
                let model = picker.model(&mut rng);
                let mut o = picker.object(w, &mut rng, model, x, z, None);
                o.elevation = -0.15 * o.scale;
                out.push(o);
            }
        }
        if s.plant_density > 0.0 {
            let plants = set(&s.plants, own_plants);
            let picker = Picker::new(w, &plants)?;
            let clumps = count(s.plant_density, &mut rng).div_ceil(6);
            for _ in 0..clumps {
                let (p, n, i) = water.along(rng.gen_range(0.0..length));
                let centre = rng.gen_range(-0.8..(s.width_m * 0.4).max(0.5));
                let model = picker.model(&mut rng);
                for _ in 0..rng.gen_range(3..=9) {
                    let (a, r) = (rng.gen_range(0.0..std::f32::consts::TAU), rng.gen::<f32>().sqrt() * 2.2);
                    let (x, z) = (p[0] + n[0] * centre + a.cos() * r, p[1] + n[1] * centre + a.sin() * r);
                    if !fits(i, x, z, -1.2, s.width_m * 0.6 + 0.5) || !free(x, z) || !plants_at.claim(x, z) {
                        continue;
                    }
                    // Mostly one kind in a clump.
                    let m = if rng.gen::<f32>() < 0.8 { model } else { picker.model(&mut rng) };
                    out.push(picker.object(w, &mut rng, m, x, z, None));
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::ShapeKind;
    use crate::terrain::MaskMap;
    use crate::world::WorldMeta;

    fn square(c: [f32; 2], half: f32) -> MapShape {
        MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: ShapeKind::Polygon, points: vec![[c[0] - half, c[1] - half], [c[0] + half, c[1] - half], [c[0] + half, c[1] + half], [c[0] - half, c[1] + half]], attributes: Vec::new() }
    }

    fn world() -> World {
        let mut w = World::new(WorldMeta::new("p", 128, 4.0), 10.0);
        w.mask = MaskMap::new(512, 512, 0);
        for (name, material) in [("grass", r"dz\surfaces\data\terrain\cp_grass.rvmat"), ("cp_dirt", r"dz\surfaces\data\terrain\cp_dirt.rvmat"), ("cp_grass_tall", r"dz\surfaces\data\terrain\cp_grass_tall.rvmat")] {
            w.layers.push(SurfaceLayer { name: name.into(), texture: String::new(), material: material.into(), color: [0; 3] });
        }
        w
    }

    #[test]
    fn island_hole_keeps_its_middle_dry_and_paints_a_shore_round_it() {
        let w = world();
        let mut pond = square([256.0, 256.0], 80.0);
        pond.holes.push(vec![[226.0, 226.0], [226.0, 286.0], [286.0, 286.0], [286.0, 226.0]]);
        let mut mask = vec![0u8; 512 * 512];
        let s = PondShore { ragged_m: 0.0, width_m: 6.0, ..Default::default() };
        paint(&w, &mut mask, &[(&pond, PondStyle::ChernarusPond)], &s, |_, _| false);
        let at = |x: f32, z: f32| mask[((1.0 - z / 512.0) * 512.0) as usize * 512 + x as usize];
        let (dirt, tall) = (w.layer_index("cp_dirt").unwrap() as u8, w.layer_index("cp_grass_tall").unwrap() as u8);
        assert_eq!(at(256.0, 256.0), 0, "island middle stays untouched");
        assert_eq!(at(229.0, 256.0), tall, "island rim gets shore surface");
        assert_eq!(at(200.0, 256.0), dirt, "water between island and outer rim gets bed");
        // Water along the island hole gets shore points pointing into the island.
        let water = Water::PondWithHoles(&pond.points, &pond.holes);
        let outer_len = 8.0 * 80.0;
        let (p, n, _) = water.along(outer_len + 30.0);
        assert!(point_in_polygon(&pond.holes[0], p[0] + n[0] * 1.0, p[1] + n[1] * 1.0), "hole normal points into island");
    }

    #[test]
    fn the_bed_lies_under_the_water_and_the_shore_round_it() {
        let w = world();
        let pond = square([256.0, 256.0], 40.0);
        let mut mask = vec![0u8; 512 * 512];
        let s = PondShore { ragged_m: 0.0, ..Default::default() };
        paint(&w, &mut mask, &[(&pond, PondStyle::ChernarusPond)], &s, |_, _| false);
        let at = |x: f32, z: f32| mask[((1.0 - z / 512.0) * 512.0) as usize * 512 + x as usize];
        let (grass, dirt, tall) = (w.layer_index("grass").unwrap() as u8, w.layer_index("cp_dirt").unwrap() as u8, w.layer_index("cp_grass_tall").unwrap() as u8);
        assert_eq!(at(256.0, 256.0), dirt);
        assert_eq!(at(256.0 + 37.0, 256.0), dirt);
        assert_eq!(at(256.0 + 43.0, 256.0), tall);
        assert_eq!(at(256.0, 256.0 - 44.0), tall);
        assert_eq!(at(256.0 + 50.0, 256.0), 0, "the ground past the shore stays");
        // Chosen layers win over those of the style; switched off it paints nothing.
        let mut chosen = vec![0u8; 512 * 512];
        paint(&w, &mut chosen, &[(&pond, PondStyle::ChernarusPond)], &PondShore { bed: "grass".into(), shore: "cp_dirt".into(), ..s.clone() }, |_, _| false);
        assert_eq!(chosen[256 * 512 + 256], grass);
        assert_eq!(chosen[256 * 512 + 256 + 43], dirt);
        let mut off = vec![0u8; 512 * 512];
        paint(&w, &mut off, &[(&pond, PondStyle::ChernarusPond)], &PondShore { paint: false, ..s }, |_, _| false);
        assert!(off.iter().all(|v| *v == 0));
    }

    #[test]
    fn a_river_gets_its_bed_and_both_banks() {
        let mut w = world();
        let course = Course { points: (0..=40).map(|i| [56.0 + i as f32 * 10.0, 256.0]).collect(), level: vec![5.0; 41], half: vec![4.0; 41], tuck: 1.0, style: RiverStyle::River };
        let waters = [(Water::River(&course), ShoreKind::from(course.style))];
        let s = PondShore { ragged_m: 0.0, ..PondShore::river() };
        let mut mask = vec![0u8; 512 * 512];
        paint_waters(&w, &mut mask, &waters, &s, |_, _| false);
        let at = |x: f32, z: f32| mask[((1.0 - z / 512.0) * 512.0) as usize * 512 + x as usize];
        let [dirt, tall] = layers_for(&w.layers, &s, ShoreKind::Flowing).map(Option::unwrap);
        assert_eq!(tall, w.layer_index("cp_grass_tall").unwrap() as u8);
        for side in [-1.0, 1.0] {
            assert_eq!(at(256.0, 256.0 + side * 2.0), dirt, "under the water");
            assert_eq!(at(256.0, 256.0 + side * 4.9), dirt, "gravel on the first metre of the bank");
            assert_eq!(at(256.0, 256.0 + side * 8.0), tall, "the bank");
            assert_eq!(at(256.0, 256.0 + side * 12.0), 0, "the ground behind it stays");
        }
        let made = objects_of(&mut w, &waters, &s, |_, _| true).unwrap();
        let (north, south) = (made.iter().filter(|o| o.z > 256.0).count(), made.iter().filter(|o| o.z < 256.0).count());
        assert!(north > 10 && south > 10, "both banks: {north} and {south}");
        for o in &made {
            let d = (o.z - 256.0).abs() - 4.0;
            assert!((-1.3..=5.6).contains(&d), "{d} m from the water");
        }
        assert!(made.iter().any(|o| w.objects.models[o.model as usize].path.to_ascii_lowercase().contains("p_articum")), "burdock of the rivers of Chernarus");
    }

    #[test]
    fn stones_and_reeds_line_the_shore() {
        let mut w = world();
        let pond = square([256.0, 256.0], 40.0);
        let s = PondShore::default();
        let made = objects(&mut w, &[(&pond, PondStyle::ChernarusPond)], &s, |x, _| x < 280.0).unwrap();
        let path = |w: &World, o: &Obj| w.objects.models[o.model as usize].path.to_ascii_lowercase();
        let reeds = made.iter().filter(|o| path(&w, o).contains("phragmites")).count();
        let stones = made.iter().filter(|o| path(&w, o).contains("rocks")).count();
        // 320 m of shore, 6 m wide: about 77 plants and 12 stones, on the half left free.
        assert!(reeds > 15 && stones > 2, "{reeds} reeds, {stones} stones");
        for o in &made {
            let d = signed_distance(&pond.points, o.x, o.z);
            assert!((-1.3..=7.0).contains(&d) && o.x < 280.0, "{} at {d} m from the water", path(&w, o));
        }
        // The models chosen are used in place of those of the style.
        let own = PondShore { stones: ObjectSet { models: vec![("my\\stone.p3d".into(), 1.0)], ..Default::default() }, plant_density: 0.0, ..s };
        let made = objects(&mut w, &[(&pond, PondStyle::SakhalIce)], &own, |_, _| true).unwrap();
        assert!(!made.is_empty() && made.iter().all(|o| path(&w, o) == "my\\stone.p3d"));
    }
}
