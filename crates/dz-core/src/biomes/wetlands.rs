//! Shallow marshy wetlands of the Biomes generator using vanilla `pond_50x50.p3d`.
//!
//! Instead of building custom water meshes in `generated_ponds`, each wetland patch places
//! the game's own `dz\water\ponds\pond_50x50.p3d` tile on flat, low ground inside biomes that
//! enable `wetlands` (such as Swamp). Every tile stays aligned to a `50 × 50 m` grid with
//! `yaw = 0`, while its water elevation sits slightly below the tile's perimeter ground and a
//! shallow irregular basin is dipped inside the tile so the square sheet edges never poke out
//! into the air and standing water appears only as organic muddy pools.

use super::map::BiomeMap;
use super::BiomeGen;
use crate::analysis::TerrainMaps;
use crate::gen::KeepOut;
use crate::noise::Perlin;
use crate::objects::{Obj, FLAG_ABSOLUTE};
use crate::ponds::PondStyle;
use crate::shapes::{point_in_polygon, MapShape, ShapeKind};
use crate::world::{ModMode, ModShape, PondArea, TerrainModifier, World};
use rand::{Rng, SeedableRng};

/// Vanilla DayZ `50 × 50 m` flat pond water sheet.
pub const MODEL: &str = r"dz\water\ponds\pond_50x50.p3d";

/// Tile size matching [`MODEL`], in metres.
pub const TILE_M: f32 = 50.0;

/// Soft slope width around each shallow marsh pool, in metres.
pub const BLEND_M: f32 = 5.5;

/// Margin kept between the outer perimeter of a `50 × 50 m` sheet and its shallow pool outline.
const RIM_PAD_M: f32 = 4.0;

/// Maximum elevation span across one `50 × 50 m` tile before it is considered too sloped.
const MAX_SPAN_M: f32 = 1.6;

/// One placed wetland patch backed by a single vanilla `pond_50x50.p3d` tile.
#[derive(Clone, Debug)]
pub struct Wetland {
    pub x: f32,
    pub z: f32,
    pub level: f32,
    pub depth: f32,
    pub biome: usize,
    /// Primary organic irregular pool outline strictly inside the tile's `50 × 50 m` bounds.
    pub shape: MapShape,
    /// Optional secondary lobe inside the same `50 × 50 m` tile: untouched ground between the
    /// two lobes naturally rises out of the water as a mossy hummock island or peninsula.
    pub extra_lobes: Vec<MapShape>,
}

impl Wetland {
    /// Iterates over every submerged pool polygon belonging to this tile.
    pub fn all_shapes(&self) -> impl Iterator<Item = &MapShape> {
        std::iter::once(&self.shape).chain(self.extra_lobes.iter())
    }
}

/// Generates an organic, elongated and randomly offset pool outline strictly inside
/// `[cx - half, cx + half] × [cz - half, cz + half]`.
fn make_lobe(cx: f32, cz: f32, base_a: f32, stretch: f32, ox: f32, oz: f32, rng: &mut impl Rng, noise: &Perlin) -> MapShape {
    let half = TILE_M * 0.5 - RIM_PAD_M;
    let seed: f32 = rng.gen_range(0.0..1000.0);
    let turn: f32 = rng.gen_range(0.0..std::f32::consts::TAU);
    let (sin_t, cos_t) = turn.sin_cos();
    let base_b = (base_a / stretch).max(5.5);
    let n = 26usize;
    let points = (0..n)
        .map(|k| {
            let t = k as f32 / n as f32 * std::f32::consts::TAU;
            let (st, ct) = t.sin_cos();
            let wobble = noise.fbm(ct * 1.8 + seed, st * 1.8 - seed, 3, 0.58, 2.2);
            let scale = (1.0 + wobble * 0.72).clamp(0.42, 1.38);
            let lx = ct * base_a * scale;
            let lz = st * base_b * scale;
            let rx = lx * cos_t - lz * sin_t;
            let rz = lx * sin_t + lz * cos_t;
            let px = (cx + ox + rx).clamp(cx - half, cx + half);
            let pz = (cz + oz + rz).clamp(cz - half, cz + half);
            [px, pz]
        })
        .collect();
    MapShape {
        holes: Vec::new(),
        heights: Vec::new(),
        spline: None,
        kind: ShapeKind::Polygon,
        points,
        attributes: Vec::new(),
    }
}

/// Builds 1–2 irregular bog pools inside a `50 × 50 m` tile. About half the tiles split into
/// two shallow lobes so untouched mossy turf rises naturally between them as hummock islands.
fn pool_lobes(cx: f32, cz: f32, rng: &mut impl Rng, noise: &Perlin) -> (MapShape, Vec<MapShape>) {
    if rng.gen_bool(0.52) {
        let ang: f32 = rng.gen_range(0.0..std::f32::consts::TAU);
        let sep = rng.gen_range(8.5..12.5);
        let (sa, ca) = ang.sin_cos();
        let a = make_lobe(cx, cz, rng.gen_range(9.5..13.5), rng.gen_range(1.1..1.8), ca * sep, sa * sep, rng, noise);
        let b = make_lobe(cx, cz, rng.gen_range(8.0..11.5), rng.gen_range(1.1..1.8), -ca * sep, -sa * sep, rng, noise);
        (a, vec![b])
    } else {
        let a = make_lobe(
            cx,
            cz,
            rng.gen_range(11.5..20.5),
            rng.gen_range(1.0..1.95),
            rng.gen_range(-5.5..=5.5),
            rng.gen_range(-5.5..=5.5),
            rng,
            noise,
        );
        (a, Vec::new())
    }
}

/// Finds wetland patches inside `bounds` for every active biome whose `wetlands` share is above 0.
#[allow(clippy::too_many_arguments)]
pub fn place(
    w: &World,
    g: &BiomeGen,
    map: &BiomeMap,
    maps: &TerrainMaps,
    keep_out: &KeepOut,
    ponds: &[super::ponds::Pond],
    in_river: &crate::rivers::Footprint,
    bounds: [f32; 4],
) -> Vec<Wetland> {
    if !g.wetlands {
        return Vec::new();
    }
    let shares: Vec<f32> = g
        .biomes
        .iter()
        .map(|e| if e.on { e.biome.wetlands.unwrap_or(0.0).clamp(0.0, 1.0) } else { 0.0 })
        .collect();
    if shares.iter().all(|&s| s <= 0.0) {
        return Vec::new();
    }
    let size = w.meta.size_m();
    let sea = w.meta.sea_level;
    let [x0, z0, x1, z1] = [bounds[0].max(0.0), bounds[1].max(0.0), bounds[2].min(size), bounds[3].min(size)];
    if x1 - x0 < TILE_M || z1 - z0 < TILE_M {
        return Vec::new();
    }
    let (side, blocked) = keep_out.raster(size);
    let at = |v: f32| ((v / 2.0).round().max(0.0) as usize).min(side - 1);
    let patch_noise = Perlin::new(g.seed as u64 ^ 0x5a17_b061);
    let shape_noise = Perlin::new(g.seed as u64 ^ 0x5a17_0e77);
    let mut rng = rand::rngs::StdRng::seed_from_u64(g.seed as u64 ^ 0x5a17_c0de);

    let i0 = (x0 / TILE_M).floor() as usize;
    let j0 = (z0 / TILE_M).floor() as usize;
    let i1 = ((x1 / TILE_M).ceil() as usize).min((size / TILE_M).floor() as usize);
    let j1 = ((z1 / TILE_M).ceil() as usize).min((size / TILE_M).floor() as usize);

    // Collect candidate 50×50 tiles per biome along with a natural patchiness + wetness score.
    let mut candidates: Vec<Vec<(f32, f32, f32, f32, f32)>> = vec![Vec::new(); g.biomes.len()];
    let mut hs = Vec::with_capacity(25);
    for j in j0..j1 {
        let cz = j as f32 * TILE_M + TILE_M * 0.5;
        if cz - TILE_M * 0.5 < 0.0 || cz + TILE_M * 0.5 > size {
            continue;
        }
        for i in i0..i1 {
            let cx = i as f32 * TILE_M + TILE_M * 0.5;
            if cx - TILE_M * 0.5 < 0.0 || cx + TILE_M * 0.5 > size {
                continue;
            }
            let Some(b) = map.at(cx, cz) else { continue };
            if shares[b] <= 0.0 {
                continue;
            }
            if w.height.slope(cx, cz) > 8.0 {
                continue;
            }
            // Reject tiles overlapping roads, buildings, ponds, rivers, sea or another biome.
            let mut ok = true;
            let mut edge_min = f32::MAX;
            hs.clear();
            for sy in -2i32..=2 {
                let pz = cz + sy as f32 * 11.5;
                for sx in -2i32..=2 {
                    let px = cx + sx as f32 * 11.5;
                    if map.at(px, pz) != Some(b)
                        || blocked[at(pz) * side + at(px)]
                        || in_river.contains(px, pz)
                        || super::ponds::in_any(ponds, px, pz, 6.0)
                    {
                        ok = false;
                        break;
                    }
                    let h = w.height.sample(px, pz);
                    if h <= sea + 0.35 {
                        ok = false;
                        break;
                    }
                    hs.push(h);
                    if sx.abs() == 2 || sy.abs() == 2 {
                        edge_min = edge_min.min(h);
                    }
                }
                if !ok {
                    break;
                }
            }
            if !ok || hs.is_empty() {
                continue;
            }
            hs.sort_by(|a, b| a.total_cmp(b));
            let min_h = hs[0];
            let max_h = hs[hs.len() - 1];
            if max_h - min_h > MAX_SPAN_M {
                continue;
            }
            let median_h = hs[hs.len() / 2];
            // Also sample the outer corners/midpoints of the 50×50 sheet so edges stay buried.
            for (ox, oz) in [
                (-24.5, -24.5), (0.0, -24.5), (24.5, -24.5),
                (-24.5, 0.0),                 (24.5, 0.0),
                (-24.5, 24.5),  (0.0, 24.5),  (24.5, 24.5),
            ] {
                edge_min = edge_min.min(w.height.sample(cx + ox, cz + oz));
            }
            if edge_min <= sea + 0.25 {
                continue;
            }
            let patch = (patch_noise.fbm(cx / 170.0, cz / 170.0, 3, 0.55, 2.0) * 0.5 + 0.5).clamp(0.0, 1.0);
            let wet = maps.wetness_at(cx, cz).clamp(0.0, 1.0);
            let hollow = (maps.hollow_at(cx, cz) * 0.5 + 0.5).clamp(0.0, 1.0);
            let score = 0.55 * patch + 0.30 * wet + 0.15 * hollow;
            candidates[b].push((cx, cz, edge_min, median_h, score));
        }
    }

    let mut out = Vec::new();
    for (b, mut cells) in candidates.into_iter().enumerate() {
        let share = shares[b];
        if share <= 0.0 || cells.is_empty() {
            continue;
        }
        cells.sort_by(|a, b| b.4.total_cmp(&a.4));
        let mut take = (cells.len() as f32 * share).round() as usize;
        if share >= 0.05 && take == 0 {
            take = 1;
        }
        for (cx, cz, edge_min, median_h, _) in cells.into_iter().take(take) {
            let level = edge_min - 0.04;
            let depth = ((median_h - level).max(0.0) + 0.44).min(1.15);
            let (shape, extra_lobes) = pool_lobes(cx, cz, &mut rng, &shape_noise);
            out.push(Wetland {
                x: cx,
                z: cz,
                level,
                depth,
                biome: b,
                shape,
                extra_lobes,
            });
        }
    }
    out
}

/// Returns true if `(x, z)` lies inside any wetland puddle (or within `margin` metres of its rim).
pub fn in_any(wetlands: &[Wetland], x: f32, z: f32, margin: f32) -> bool {
    wetlands.iter().any(|wl| {
        if (x - wl.x).abs() > TILE_M * 0.5 + margin || (z - wl.z).abs() > TILE_M * 0.5 + margin {
            return false;
        }
        wl.all_shapes().any(|shape| {
            let r = &shape.points;
            if point_in_polygon(r, x, z) {
                return true;
            }
            if margin <= 0.0 {
                return false;
            }
            (0..r.len()).any(|k| {
                let (a, b) = (r[k], r[(k + 1) % r.len()]);
                let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [x - a[0], z - a[1]]);
                let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
                (ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t) < margin
            })
        })
    })
}

/// Places one vanilla `pond_50x50.p3d` object per wetland tile at its exact water elevation.
pub fn objects(w: &mut World, wetlands: &[Wetland]) -> Vec<Obj> {
    if wetlands.is_empty() {
        return Vec::new();
    }
    let model = w.objects.intern(MODEL);
    wetlands
        .iter()
        .map(|wl| Obj {
            x: wl.x,
            z: wl.z,
            elevation: wl.level,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            model,
            flags: FLAG_ABSOLUTE,
        })
        .collect()
}

/// Builds the shallow `PondArea` entries (with `bank: 0.0`) for wetland puddles.
pub fn pond_areas(wetlands: &[Wetland]) -> Vec<PondArea> {
    wetlands
        .iter()
        .flat_map(|wl| {
            wl.all_shapes().map(move |s| PondArea {
                points: s.points.clone(),
                level: wl.level,
                depth: Some(wl.depth),
                blend: Some(BLEND_M),
                bank: Some(0.0),
            })
        })
        .collect()
}

/// Adds wetland shallow puddle basins into `existing` pond modifier, or creates a new modifier
/// if the run produced no custom ponds.
pub fn merge_modifier(existing: Option<TerrainModifier>, wetlands: &[Wetland]) -> Option<TerrainModifier> {
    if wetlands.is_empty() {
        return existing;
    }
    let areas = pond_areas(wetlands);
    match existing {
        Some(mut m) => {
            if let ModShape::Pond { areas: list, .. } = &mut m.shape {
                list.extend(areas);
            }
            Some(m)
        }
        None => {
            let b = areas
                .iter()
                .flat_map(|a| &a.points)
                .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
            Some(TerrainModifier {
                id: 0,
                name: String::new(),
                enabled: true,
                x: (b[0] + b[2]) * 0.5,
                z: (b[1] + b[3]) * 0.5,
                yaw: 0.0,
                shape: ModShape::Pond { areas, depth: 0.45, blend: BLEND_M, bank: 0.0 },
                mode: ModMode::Flatten,
                target: None,
                amount: 0.0,
                falloff: BLEND_M,
                attached: None,
                follow: false,
            })
        }
    }
}

/// Returns `(shape, style)` pairs so `pond_shore` can paint mud and place reeds along wetlands.
pub fn with_styles(wetlands: &[Wetland]) -> Vec<(&MapShape, PondStyle)> {
    wetlands.iter().flat_map(|wl| wl.all_shapes().map(|s| (s, PondStyle::ChernarusPond))).collect()
}

/// Paints a soft mossy/turf halo (`cp_conifer_moss*`) around every wetland puddle so pools sit in
/// damp green-olive sphagnum moss rather than bare brown dirt ditches.
pub fn paint_moss_rim(w: &World, data: &mut [u8], wetlands: &[Wetland], seed: u32) -> Option<u8> {
    if wetlands.is_empty() {
        return None;
    }
    let layer = crate::world::find_surface(&w.layers, "moss")
        .or_else(|| w.layers.iter().position(|l| l.name.to_ascii_lowercase().contains("moss") || l.material.to_ascii_lowercase().contains("moss")))? as u8;
    let noise = Perlin::new(seed as u64 ^ 0x9055_b061);
    let (mw, mh) = (w.mask.width, w.mask.height);
    let size = w.meta.size_m();
    let rim_m = 6.5f32;
    for wl in wetlands {
        for shape in wl.all_shapes() {
            let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in &shape.points {
                x0 = x0.min(p[0]);
                z0 = z0.min(p[1]);
                x1 = x1.max(p[0]);
                z1 = z1.max(p[1]);
            }
            let px0 = (((x0 - rim_m) / size * mw as f32).floor().max(0.0) as usize).min(mw.saturating_sub(1));
            let px1 = (((x1 + rim_m) / size * mw as f32).ceil().max(0.0) as usize).min(mw.saturating_sub(1));
            let py0 = (((1.0 - (z1 + rim_m) / size) * mh as f32).floor().max(0.0) as usize).min(mh.saturating_sub(1));
            let py1 = (((1.0 - (z0 - rim_m) / size) * mh as f32).ceil().max(0.0) as usize).min(mh.saturating_sub(1));
            for py in py0..=py1 {
                let z = (1.0 - (py as f32 + 0.5) / mh as f32) * size;
                for px in px0..=px1 {
                    let x = (px as f32 + 0.5) / mw as f32 * size;
                    if point_in_polygon(&shape.points, x, z) {
                        continue;
                    }
                    let d = shape.points.iter().enumerate().map(|(k, a)| {
                        let b = shape.points[(k + 1) % shape.points.len()];
                        let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [x - a[0], z - a[1]]);
                        let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
                        (ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t)
                    }).fold(f32::MAX, f32::min);
                    let limit = rim_m + noise.fbm(x / 10.0, z / 10.0, 2, 0.5, 2.0) * 3.5;
                    if d <= limit {
                        data[py * mw + px] = layer;
                    }
                }
            }
        }
    }
    Some(layer)
}

/// Scatters authentic drowned-bog deadwood directly inside and along the shallow wetland pools:
/// standing dead trees (snags), bare shrubs, stumps, and fallen nurse logs bridging water and moss.
pub fn dressing_objects(
    w: &mut World,
    wetlands: &[Wetland],
    seed: u32,
    open: impl Fn(f32, f32) -> bool,
) -> Vec<Obj> {
    if wetlands.is_empty() {
        return Vec::new();
    }
    const SNAGS: &[&str] = &[
        r"dz\plants\tree\t_naked_1s.p3d",
        r"dz\plants\tree\t_naked_2s.p3d",
        r"dz\plants\tree\t_piceaabies_2d.p3d",
        r"dz\plants\tree\t_piceaabies_3d.p3d",
        r"dz\plants\tree\t_PinusSylvestris_3d.p3d",
        r"dz\plants\bush\b_naked_2s.p3d",
    ];
    const STUMPS: &[&str] = &[
        r"dz\plants\tree\d_piceaabies_stump.p3d",
        r"dz\plants\tree\d_piceaabies_stumpb.p3d",
        r"dz\plants\tree\d_PinusSylvestris_stump.p3d",
        r"dz\plants_bliss\Tree\d_BetulaPendula_stump.p3d",
    ];
    const LOGS: &[&str] = &[
        r"dz\plants\tree\d_piceaabies_fallen.p3d",
        r"dz\plants\tree\d_piceaabies_fallenb.p3d",
        r"dz\plants\tree\d_PinusSylvestris_fallen.p3d",
        r"dz\plants_bliss\Tree\d_BetulaPendula_fallen.p3d",
    ];
    const BOG_BUSHES: &[&str] = &[
        r"dz\plants\bush\b_betulaHumilis_1s.p3d",
        r"dz\plants_bliss\Bush\b_phragmitesAustralis_summer.p3d",
    ];

    let snag_ids: Vec<u32> = SNAGS.iter().map(|p| w.objects.intern(p)).collect();
    let stump_ids: Vec<u32> = STUMPS.iter().map(|p| w.objects.intern(p)).collect();
    let log_ids: Vec<u32> = LOGS.iter().map(|p| w.objects.intern(p)).collect();
    let bush_ids: Vec<u32> = BOG_BUSHES.iter().map(|p| w.objects.intern(p)).collect();
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed as u64 ^ 0xdead_b061);
    let mut out = Vec::new();
    let size = w.meta.size_m();

    let pick_edge = |shape: &MapShape, rng: &mut rand::rngs::StdRng, out_off: f32| -> Option<[f32; 2]> {
        let r = &shape.points;
        if r.len() < 3 {
            return None;
        }
        let k = rng.gen_range(0..r.len());
        let (a, b) = (r[k], r[(k + 1) % r.len()]);
        let t: f32 = rng.gen();
        let ex = a[0] + (b[0] - a[0]) * t;
        let ez = a[1] + (b[1] - a[1]) * t;
        let n = r.len() as f32;
        let cx = r.iter().map(|p| p[0]).sum::<f32>() / n;
        let cz = r.iter().map(|p| p[1]).sum::<f32>() / n;
        let (dx, dz) = (ex - cx, ez - cz);
        let len = dx.hypot(dz).max(0.01);
        let px = (ex + dx / len * out_off).clamp(0.0, size - 0.1);
        let pz = (ez + dz / len * out_off).clamp(0.0, size - 0.1);
        Some([px, pz])
    };

    for wl in wetlands {
        for shape in wl.all_shapes() {
            // Standing dead trees / bare snags rising directly out of the shallow bog and wet edge.
            let n_snags = rng.gen_range(1usize..=4);
            for _ in 0..n_snags {
                let off = rng.gen_range(-5.5..=2.2);
                let Some([x, z]) = pick_edge(shape, &mut rng, off) else { continue };
                if !open(x, z) {
                    continue;
                }
                let model = snag_ids[rng.gen_range(0..snag_ids.len())];
                let elev = (wl.level - rng.gen_range(0.05..0.38)).max(w.height.sample(x, z) - 0.25);
                out.push(Obj {
                    x,
                    z,
                    elevation: elev,
                    yaw: rng.gen_range(0.0..360.0),
                    pitch: rng.gen_range(-4.0..4.0),
                    roll: rng.gen_range(-4.0..4.0),
                    scale: rng.gen_range(0.75..1.15),
                    model,
                    flags: FLAG_ABSOLUTE,
                });
            }
            // Weathered stumps poking through water and mossy hummocks.
            let n_stumps = rng.gen_range(1usize..=3);
            for _ in 0..n_stumps {
                let off = rng.gen_range(-4.5..=2.5);
                let Some([x, z]) = pick_edge(shape, &mut rng, off) else { continue };
                if !open(x, z) {
                    continue;
                }
                let model = stump_ids[rng.gen_range(0..stump_ids.len())];
                let elev = wl.level - rng.gen_range(0.02..0.28);
                out.push(Obj {
                    x,
                    z,
                    elevation: elev,
                    yaw: rng.gen_range(0.0..360.0),
                    pitch: 0.0,
                    roll: 0.0,
                    scale: rng.gen_range(0.8..1.2),
                    model,
                    flags: FLAG_ABSOLUTE,
                });
            }
            // Fallen nurse logs lying across the water margin and mossy shore.
            let n_logs = rng.gen_range(1usize..=2);
            for _ in 0..n_logs {
                let off = rng.gen_range(-2.5..=3.2);
                let Some([x, z]) = pick_edge(shape, &mut rng, off) else { continue };
                if !open(x, z) {
                    continue;
                }
                let model = log_ids[rng.gen_range(0..log_ids.len())];
                let elev = (wl.level - 0.05).max(w.height.sample(x, z) - 0.08);
                out.push(Obj {
                    x,
                    z,
                    elevation: elev,
                    yaw: rng.gen_range(0.0..360.0),
                    pitch: rng.gen_range(-3.0..3.0),
                    roll: rng.gen_range(-3.0..3.0),
                    scale: rng.gen_range(0.85..1.15),
                    model,
                    flags: FLAG_ABSOLUTE,
                });
            }
            // Clumped sedges / reeds and dwarf bog birch hugging the wet margin.
            let n_bushes = rng.gen_range(4usize..=9);
            for _ in 0..n_bushes {
                let off = rng.gen_range(-1.2..=4.0);
                let Some([x, z]) = pick_edge(shape, &mut rng, off) else { continue };
                if !open(x, z) {
                    continue;
                }
                let model = bush_ids[rng.gen_range(0..bush_ids.len())];
                out.push(Obj {
                    x,
                    z,
                    elevation: 0.0,
                    yaw: rng.gen_range(0.0..360.0),
                    pitch: 0.0,
                    roll: 0.0,
                    scale: rng.gen_range(0.8..1.25),
                    model,
                    flags: 0,
                });
            }
        }
    }
    out
}

/// Paints dark standing marsh water tint onto the satellite tiles under every wetland puddle.
pub fn paint_satellite(
    tiles: &mut std::collections::HashMap<crate::satmod::Key, crate::satmod::Tile>,
    wetlands: &[Wetland],
    g: &BiomeGen,
    width: usize,
    height: usize,
    size: f32,
) {
    for wl in wetlands {
        let sat_style = g.biomes.get(wl.biome).and_then(|e| e.biome.sat_style).unwrap_or(g.sat.style);
        let col = PondStyle::ChernarusPond.satellite_colour(sat_style);
        for shape in wl.all_shapes() {
            crate::satgen::paint_water_with_holes(tiles, &shape.points, &[], col, false, width, height, size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biomes::{built_in_biomes, BiomeEntry};
    use crate::world::WorldMeta;

    fn swamp_gen(share: f32) -> BiomeGen {
        let mut swamp = built_in_biomes().iter().find(|b| b.name == "Swamp").unwrap().clone();
        swamp.wetlands = Some(share);
        BiomeGen {
            biomes: vec![BiomeEntry { share: 1.0, biome: swamp, ..Default::default() }],
            water: false,
            streams: false,
            wetlands: true,
            ..Default::default()
        }
    }

    fn flat_world(size: u32, cell: f32, h: f32) -> World {
        World::new(WorldMeta::new("SwampTest", size, cell), h)
    }

    #[test]
    fn swamp_and_taiga_default_to_partial_wetlands_and_others_to_none() {
        let all = built_in_biomes();
        let swamp = all.iter().find(|b| b.name == "Swamp").unwrap();
        assert!(swamp.wetlands.is_some_and(|v| v > 0.0 && v < 1.0), "swamp={:?}", swamp.wetlands);
        for b in all.iter().filter(|b| b.name != "Swamp" && b.name != "Taiga in late autumn") {
            assert_eq!(b.wetlands, None, "{} should have no default wetlands", b.name);
        }
    }

    #[test]
    fn wetlands_use_pond_50x50_and_follow_configured_share() {
        let mut w = flat_world(128, 4.0, 20.0);
        let bounds = [0.0, 0.0, w.meta.size_m(), w.meta.size_m()];
        let maps = TerrainMaps::default();
        let keep_out = KeepOut::default();

        let g0 = swamp_gen(0.0);
        let map0 = BiomeMap::build(&w, &g0, &crate::analysis::Landmarks::default(), None, &[], &crate::Job::default()).unwrap();
        assert!(place(&w, &g0, &map0, &maps, &keep_out, &[], &crate::rivers::Footprint::new(&[], w.meta.size_m(), 0.0), bounds).is_empty());

        let g_low = swamp_gen(0.25);
        let map_low = BiomeMap::build(&w, &g_low, &crate::analysis::Landmarks::default(), None, &[], &crate::Job::default()).unwrap();
        let wl_low = place(&w, &g_low, &map_low, &maps, &keep_out, &[], &crate::rivers::Footprint::new(&[], w.meta.size_m(), 0.0), bounds);

        let g_high = swamp_gen(0.75);
        let map_high = BiomeMap::build(&w, &g_high, &crate::analysis::Landmarks::default(), None, &[], &crate::Job::default()).unwrap();
        let wl_high = place(&w, &g_high, &map_high, &maps, &keep_out, &[], &crate::rivers::Footprint::new(&[], w.meta.size_m(), 0.0), bounds);

        assert!(!wl_low.is_empty());
        assert!(wl_high.len() > wl_low.len() * 2, "low={} high={}", wl_low.len(), wl_high.len());

        // Every placed sheet uses vanilla pond_50x50, stays below its tile rim, and dips shallowly inside.
        let objs = objects(&mut w, &wl_low);
        assert_eq!(objs.len(), wl_low.len());
        for (wl, o) in wl_low.iter().zip(&objs) {
            assert_eq!(w.objects.model_path(o), MODEL);
            assert_eq!(o.flags, FLAG_ABSOLUTE);
            assert_eq!(o.elevation, wl.level);
            assert!(wl.level < 20.0, "sheet rim must stay below flat ground (20.0), got {}", wl.level);
            assert!(wl.depth > 0.3 && wl.depth < 1.2, "shallow puddle depth, got {}", wl.depth);
            for p in &wl.shape.points {
                assert!((p[0] - wl.x).abs() <= TILE_M * 0.5 - RIM_PAD_M + 0.01);
                assert!((p[1] - wl.z).abs() <= TILE_M * 0.5 - RIM_PAD_M + 0.01);
            }
        }
        // Modifier dips the center below water level while keeping the outer tile edge flat.
        let m = merge_modifier(None, &wl_low).unwrap();
        w.modifiers.push(m);
        w.recompose(None);
        let wl = &wl_low[0];
        let n = wl.shape.points.len() as f32;
        let pc = wl.shape.points.iter().fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        let center_h = w.height.sample(pc[0], pc[1]);
        assert!(center_h < wl.level, "pool center {center_h} should sit under water {}", wl.level);
        assert!((w.height.sample(wl.x + 24.5, wl.z) - 20.0).abs() < 0.05, "outer edge should stay flush");
    }

    #[test]
    fn old_projects_without_wetlands_or_area_overrides_still_load() {
        let old_area = r#"{"points":[[0,0],[10,0],[10,10]],"level":5.0}"#;
        let a: PondArea = serde_json::from_str(old_area).unwrap();
        assert_eq!((a.depth, a.blend, a.bank), (None, None, None));
        let back = serde_json::to_string(&a).unwrap();
        assert!(!back.contains("depth") && !back.contains("blend") && !back.contains("bank"));

        let old_biome = r#"{"name":"Swamp"}"#;
        let b: crate::biomes::Biome = serde_json::from_str(old_biome).unwrap();
        assert_eq!(b.wetlands, None);
    }
}
