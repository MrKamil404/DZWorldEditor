//! Writes everything a map PBO needs into the work drive folder.
//!
//! The terrain tiles are written as the game's own maps have them (Chernarus, Livonia and
//! Sakhal alike): every tile material uses the `TerrainX` shader with up to six surfaces, told
//! apart in the mask by colour (black, red, green, blue) and, for the three blue ones, by alpha.
//! The game has no use for `TerrainSNX` (four or five surfaces with a satellite normal map), which
//! Arma 3's Terrain Builder can also write: with it, surfaces and their edges come out wrong.
use crate::model_info::ModelDb;
use crate::objects::{rotation, ObjectStore, FLAG_UNDERGROUND};
use crate::paa_write::{self, Format};
use crate::terrain::RgbImage;
use crate::world::World;
use crate::wrp::{Wrp, WrpObject};
use crate::{fsutil::atomic_write, Job};
use anyhow::{ensure, Context, Result};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Surfaces a tile can hold with the `TerrainX` shader.
pub const MAX_SLOTS: usize = 6;

/// Grid of satellite and mask tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileLayout {
    pub tiles: u32,
    pub step: f32,
    pub tile_m: f32,
    pub margin: f32,
    pub px: u32,
    pub size: f32,
}

impl TileLayout {
    pub fn of(w: &World) -> Self {
        let step = w.meta.tile_step();
        let px = w.meta.tile_px as f32;
        let mut mpp = w.satellite.as_ref().map(|s| w.meta.size_m() / s.width as f32).unwrap_or(1.0);
        // The tile must overlap its neighbours but not by a wasteful amount.
        if px * mpp < step + 32.0 * mpp || px * mpp > step * 2.0 {
            mpp = step / (px - 128.0);
        }
        let tile_m = px * mpp;
        Self { tiles: w.meta.tiles(), step, tile_m, margin: (tile_m - step) * 0.5, px: px as u32, size: w.meta.size_m() }
    }
    /// World position of a tile pixel's centre.
    #[inline]
    pub fn world(&self, col: u32, row: u32, x: f32, y: f32) -> (f32, f32) {
        let mpp = self.tile_m / self.px as f32;
        (col as f32 * self.step - self.margin + (x + 0.5) * mpp, self.size + self.margin - row as f32 * self.step - (y + 0.5) * mpp)
    }
    pub fn uv_pos(&self, col: u32, row: u32) -> (f32, f32) {
        ((self.margin - col as f32 * self.step) / self.tile_m, (self.size + self.margin - row as f32 * self.step) / self.tile_m)
    }
}

#[derive(Clone, Debug)]
pub struct ExportOptions {
    /// Work drive root.
    pub root: PathBuf,
    pub layers: bool,
    pub world: bool,
    pub config: bool,
    /// Also writes ASC, images and object list for Terrain Builder.
    pub source: bool,
    /// Rebuild generated road models fresh instead of packing the full-resolution cache saved in
    /// the project (if any).
    pub rebuild_roads: bool,
}

#[derive(Debug, Default)]
pub struct ExportReport {
    pub folder: PathBuf,
    pub tiles: usize,
    pub rvmats: usize,
    pub objects: usize,
    pub missing_models: Vec<String>,
    pub warnings: Vec<String>,
    /// Fresh full-resolution road cache produced during this export, if generated roads were
    /// rebuilt.
    pub road_cache: Option<std::sync::Arc<crate::road_net::cache::RoadCache>>,
}

fn sample_rgb(s: &RgbImage, wx: f32, wz: f32, size: f32) -> [u8; 3] {
    let fx = (wx / size * s.width as f32 - 0.5).clamp(0.0, s.width as f32 - 1.001);
    let fy = ((1.0 - wz / size) * s.height as f32 - 0.5).clamp(0.0, s.height as f32 - 1.001);
    let (x, y) = (fx as usize, fy as usize);
    let (a, b) = (fx - x as f32, fy - y as f32);
    let at = |x: usize, y: usize, c: usize| s.data[(y * s.width + x) * 3 + c] as f32;
    let mut out = [0u8; 3];
    for c in 0..3 {
        let top = at(x, y, c) + (at(x + 1, y, c) - at(x, y, c)) * a;
        let bot = at(x, y + 1, c) + (at(x + 1, y + 1, c) - at(x, y + 1, c)) * a;
        out[c] = (top + (bot - top) * b) as u8;
    }
    out
}

/// Satellite colour when the project has no image: the layer colour with hillshade.
fn synthetic_rgb(w: &World, wx: f32, wz: f32) -> [u8; 3] {
    let size = w.meta.size_m();
    let l = w.mask.sample(wx, wz, size) as usize;
    let c = w.layers.get(l).map(|l| l.color).unwrap_or([128, 128, 128]);
    let n = w.height.normal(wx, wz);
    let shade = (0.55 + 0.6 * (n[0] * -0.5 + n[1] * 0.7 + n[2] * 0.5)).clamp(0.25, 1.25);
    [(c[0] as f32 * shade).min(255.0) as u8, (c[1] as f32 * shade).min(255.0) as u8, (c[2] as f32 * shade).min(255.0) as u8]
}

/// RGBA of mask slot `slot` (0-based), as Terrain Builder and the game's maps encode it.
#[inline]
fn slot_rgba(slot: usize) -> [u8; 4] {
    match slot {
        0 => [0, 0, 0, 255],
        1 => [255, 0, 0, 255],
        2 => [0, 255, 0, 255],
        3 => [0, 0, 255, 255],
        4 => [0, 0, 255, 128],
        _ => [0, 0, 255, 0],
    }
}

/// The colour a slot has in the mask, by which DXT tells slots apart: black, red, green, blue
/// (the three blue slots share it and differ only in alpha).
#[inline]
fn colour_class(slot: u8) -> u8 {
    slot.min(3)
}

/// Masks are compressed in blocks of 4 by 4 pixels (4 metres), and a block can only hold two
/// colours exactly; a third comes out as a mix of the others, which the game draws as a blend of
/// surfaces with ragged, wrong edges. So in each block only the two colours most used stay, and a
/// pixel of any other takes the slot most of its neighbours in the block have. Specks of a third
/// surface at the edge of two others are lost; the edges stay clean.
pub(crate) fn two_colours_a_block(slots: &mut [u8], px: usize) {
    for by in (0..px).step_by(4) {
        let bh = (by + 4).min(px) - by;
        for bx in (0..px).step_by(4) {
            let bw = (bx + 4).min(px) - bx;
            let n_cells = bw * bh;
            // Copy the 4x4 block onto the stack so changed pixels do not vote and no heap allocations occur.
            let mut before = [0u8; 16];
            let mut count = [0u32; 4];
            for ly in 0..bh {
                let row = (by + ly) * px + bx;
                for lx in 0..bw {
                    let s = slots[row + lx];
                    before[ly * bw + lx] = s;
                    count[colour_class(s) as usize] += 1;
                }
            }
            if count.iter().filter(|n| **n > 0).count() <= 2 {
                continue;
            }
            let mut classes = [0u8, 1, 2, 3];
            classes.sort_by_key(|k| std::cmp::Reverse(count[*k as usize]));
            let keep = [classes[0], classes[1]];
            // The slot each kept colour stands for in this block: the one used most (highest slot on tie).
            let slot_for = |class: u8| -> u8 {
                let mut best_slot = class;
                let mut best_cnt = 0u32;
                for &s in &before[..n_cells] {
                    if colour_class(s) != class {
                        continue;
                    }
                    let mut cnt = 0u32;
                    for &other in &before[..n_cells] {
                        if other == s {
                            cnt += 1;
                        }
                    }
                    if cnt > best_cnt || (cnt == best_cnt && s > best_slot) {
                        best_cnt = cnt;
                        best_slot = s;
                    }
                }
                best_slot
            };
            let fill = [slot_for(keep[0]), slot_for(keep[1])];
            for ly in 0..bh {
                let row = (by + ly) * px + bx;
                for lx in 0..bw {
                    let cur = before[ly * bw + lx];
                    if keep.contains(&colour_class(cur)) {
                        continue;
                    }
                    // The kept colour more of its neighbours in the block have; the block's main one on a tie.
                    let mut votes = [0u32; 2];
                    let y0 = ly.saturating_sub(1);
                    let y1 = (ly + 1).min(bh - 1);
                    let x0 = lx.saturating_sub(1);
                    let x1 = (lx + 1).min(bw - 1);
                    for ny in y0..=y1 {
                        for nx in x0..=x1 {
                            let k = colour_class(before[ny * bw + nx]);
                            if k == keep[0] {
                                votes[0] += 1;
                            } else if k == keep[1] {
                                votes[1] += 1;
                            }
                        }
                    }
                    slots[row + lx] = if votes[1] > votes[0] { fill[1] } else { fill[0] };
                }
            }
        }
    }
}

/// In six-material masks the blue channel holds three surfaces, told apart by alpha (255, 128, 0).
/// Terrain Builder spreads each blue pixel's alpha up to 8 pixels into neighbouring non-blue
/// surfaces from the nearest blue pixel, so filtering across a border keeps the alpha of the
/// blue surface that actually meets that border rather than letting a farther lower-alpha blue
/// surface bleed into it.
fn spread_blue_alpha(mask: &mut [u8], px: usize) {
    const REACH: u8 = 8;
    let total = px * px;
    let blue = |m: &[u8], i: usize| m[i * 4 + 2] == 255;
    if !(0..total).any(|i| blue(mask, i) && mask[i * 4 + 3] < 255) {
        return;
    }
    let mut dist = vec![u8::MAX; total];
    let mut alpha = vec![255u8; total];
    let mut frontier: Vec<usize> = Vec::new();
    for i in 0..total {
        if blue(mask, i) {
            dist[i] = 0;
            alpha[i] = mask[i * 4 + 3];
            frontier.push(i);
        }
    }
    let mut next: Vec<usize> = Vec::new();
    for step in 1..=REACH {
        next.clear();
        for &i in &frontier {
            let a = alpha[i];
            let (x, y) = (i % px, i / px);
            let y0 = y.saturating_sub(1);
            let y1 = (y + 1).min(px - 1);
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(px - 1);
            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    let ni = ny * px + nx;
                    if dist[ni] == u8::MAX {
                        dist[ni] = step;
                        alpha[ni] = a;
                        next.push(ni);
                    } else if dist[ni] == step && a < alpha[ni] {
                        // Deterministic tie-breaker when equidistant blue pixels meet.
                        alpha[ni] = a;
                    }
                }
            }
        }
        if next.is_empty() {
            break;
        }
        std::mem::swap(&mut frontier, &mut next);
    }
    for i in 0..total {
        if !blue(mask, i) && dist[i] <= REACH {
            mask[i * 4 + 3] = alpha[i];
        }
    }
}

fn nopx_of(root: &Path, texture: &str) -> String {
    let lower = texture.to_ascii_lowercase();
    let candidate = lower.replace("_ca.paa", "_nopx.paa");
    if root.join(candidate.replace('\\', "/")).is_file() {
        candidate
    } else {
        "#(argb,1,1,1)color(0.5,0.5,1,0.5,nopx)".to_string()
    }
}

/// Text of one tile material, matching what Terrain Builder generates.
#[allow(clippy::too_many_arguments)]
pub fn rvmat(id: &str, name_col: u32, name_row: u32, layout: &TileLayout, slots: usize, used: &[Option<(String, String)>]) -> String {
    let tile = format!("{name_col:03}_{name_row:03}");
    let id_lc = id.to_ascii_lowercase();
    let scale = 1.0 / layout.tile_m;
    let (u, v) = layout.uv_pos(name_col, name_row);
    let world_gen = |n: u32| format!(
        "class TexGen{n}\n{{\n\tuvSource=\"worldPos\";\n\tclass uvTransform\n\t{{\n\t\taside[]={{{scale:.9},0,0}};\n\t\tup[]={{0,0,{scale:.9}}};\n\t\tdir[]={{0,{:.9},0}};\n\t\tpos[]={{{u:.6},{v:.6},0}};\n\t}};\n}};\n", -scale
    );
    let tex_gen = |n: u32, k: u32| format!(
        "class TexGen{n}\n{{\n\tuvSource=\"tex\";\n\tclass uvTransform\n\t{{\n\t\taside[]={{{k},0,0}};\n\t\tup[]={{0,{k},0}};\n\t\tdir[]={{0,0,{k}}};\n\t\tpos[]={{0,0,0}};\n\t}};\n}};\n"
    );
    let mut s = String::with_capacity(2048);
    s += "ambient[]={1,1,1,1};\ndiffuse[]={1,1,1,1};\n";
    s += "forcedDiffuse[]={0.02,0.02,0.02,1};\nemmisive[]={0,0,0,0};\nspecular[]={0,0,0,0};\nspecularPower=0;\n";
    s += &format!("class Stage0\n{{\n\ttexture=\"{id_lc}\\data\\layers\\s_{tile}_lco.paa\";\n\ttexGen=3;\n}};\n");
    s += &format!("class Stage1\n{{\n\ttexture=\"{id_lc}\\data\\layers\\m_{tile}_lca.paa\";\n\ttexGen=4;\n}};\n");
    s += &world_gen(3);
    s += &world_gen(4);
    s += &tex_gen(0, 1);
    s += &tex_gen(1, 10);
    s += &tex_gen(2, 10);
    s += "PixelShaderID=\"TerrainX\";\nVertexShaderID=\"Terrain\";\n";
    s += "class Stage2\n{\n\ttexture=\"#(rgb,1,1,1)color(0.5,0.5,0.5,1,cdt)\";\n\ttexGen=0;\n};\n";
    for k in 0..slots {
        let (nopx, ca) = match &used[k] {
            Some(p) => (p.0.as_str(), p.1.as_str()),
            None => ("", ""),
        };
        s += &format!("class Stage{}\n{{\n\ttexture=\"{nopx}\";\n\ttexGen=1;\n}};\n", 3 + k * 2);
        s += &format!("class Stage{}\n{{\n\ttexture=\"{ca}\";\n\ttexGen=2;\n}};\n", 4 + k * 2);
    }
    s
}

/// The most materials a WRP can name: each land cell keeps the number of its material in 16 bits,
/// and 0 is not used.
pub const MAX_MATERIALS: usize = 65534;

/// What the export of one tile leaves for its materials.
struct TileOutput {
    col: u32,
    row: u32,
    /// The surfaces of the tile in slot order.
    order: Vec<usize>,
    /// Land cell (i, j) and the slots seen in it, one bit a slot.
    cells: Vec<((u32, u32), u8)>,
}

impl TileOutput {
    /// How many materials the tile needs when every cell gets the set of surfaces it shows.
    fn sets(&self) -> usize {
        self.cells.iter().map(|c| c.1).collect::<BTreeSet<u8>>().len()
    }
    /// Every slot seen anywhere in the tile.
    fn all_slots(&self) -> u8 {
        self.cells.iter().fold(0, |a, c| a | c.1)
    }
}

/// Which tiles give all their cells one material with every surface of the tile, so that the
/// map stays within `limit` materials. Each land cell gets a material with only the surfaces it
/// shows, which keeps the ground cheap to draw, but a big map painted with many surfaces can need
/// more of those than a WRP can hold. A tile with one material looks the same in the game: the
/// mask still says which surface is where. The tiles that need the most materials go first.
/// `None` when even one material a tile is too many.
fn whole_tile_materials(sets: &[usize], limit: usize) -> Option<Vec<bool>> {
    let mut whole = vec![false; sets.len()];
    if sets.len() > limit {
        return None;
    }
    let mut total: usize = sets.iter().sum();
    let mut order: Vec<usize> = (0..sets.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(sets[i]), i));
    for i in order {
        if total <= limit {
            break;
        }
        total -= sets[i].saturating_sub(1);
        whole[i] = true;
    }
    Some(whole)
}

/// The error when the map has more texture tiles than a WRP can name materials: every tile needs
/// at least one material of its own, as the material names the tile's textures.
fn too_many_tiles(tiles: usize, limit: usize) -> anyhow::Error {
    anyhow::anyhow!("The map has {tiles} texture tiles, but a WRP can hold at most {limit} terrain materials and each tile needs one. Choose more land cells per tile in File > Project settings > Tile surfaces.")
}

/// File name of a tile material holding the slots in `bits`.
fn material_name(col: u32, row: u32, order: &[usize], bits: u8) -> String {
    let mut name = format!("P_{col:03}-{row:03}");
    for (k, l) in order.iter().enumerate() {
        if bits & (1 << k) != 0 {
            name += &format!("_L{l:02}");
        } else {
            name += "_N";
        }
    }
    name + ".rvmat"
}

/// Writes the materials of a tile; returns the material of each of its land cells.
fn write_tile_materials(w: &World, layout: &TileLayout, dir: &Path, o: &TileOutput, whole: bool, layer_tex: &[(String, String)]) -> Result<Vec<((u32, u32), String)>> {
    let all = o.all_slots();
    let mut written: BTreeMap<u8, String> = BTreeMap::new();
    let mut cells = Vec::with_capacity(o.cells.len());
    for (cell, bits) in &o.cells {
        let bits = if whole { all } else { *bits };
        if !written.contains_key(&bits) {
            let name = material_name(o.col, o.row, &o.order, bits);
            let used: Vec<Option<(String, String)>> = (0..o.order.len()).map(|k| if bits & (1 << k) != 0 { layer_tex.get(o.order[k]).cloned() } else { None }).collect();
            let text = rvmat(&w.meta.map_id, o.col, o.row, layout, o.order.len(), &used);
            let path = dir.join(&name);
            let unchanged = std::fs::read(&path).is_ok_and(|existing| existing == text.as_bytes());
            if !unchanged {
                atomic_write(&path, text.as_bytes())?;
            }
            written.insert(bits, name);
        }
        cells.push((*cell, written[&bits].clone()));
    }
    Ok(cells)
}

/// The surfaces of a tile in slot order, and the slot of every pixel of its mask as the game gets
/// it: at most as many surfaces as the material takes (the rarest replaced by the most used), and
/// at most two colours in each block of 4 by 4 pixels. The export writes this, and the editor
/// draws it, so that both show the same ground.
pub fn tile_slots(w: &World, layout: &TileLayout, col: u32, row: u32) -> (Vec<usize>, Vec<u8>) {
    let px = layout.px as usize;
    let size = w.meta.size_m();
    let mut indices = vec![0u8; px * px];
    let mut count = [0u32; 256];
    for y in 0..px {
        for x in 0..px {
            let (wx, wz) = layout.world(col, row, x as f32, y as f32);
            let l = w.mask.sample(wx.clamp(0.0, size - 0.01), wz.clamp(0.0, size - 0.01), size);
            indices[y * px + x] = l;
            count[l as usize] += 1;
        }
    }
    // The most used surfaces of the tile, as many as the material can take.
    let mut order: Vec<usize> = (0..256).filter(|l| count[*l] > 0).collect();
    order.sort_by_key(|&l| (std::cmp::Reverse(count[l]), l));
    order.truncate(MAX_SLOTS.min(w.meta.max_tile_surfaces.max(1) as usize));
    if order.len() <= 4 {
        order.sort();
    } else {
        // Slots 0..3 (black, red, green) do not use alpha: keep the three most used surfaces
        // there, matching Terrain Builder. The remaining surfaces share the blue channel
        // (alpha 255, 128, 0), so the rarest ones go last to minimise lowered-alpha borders.
        order[..3].sort();
    }
    let mut slot_of = [0u8; 256];
    for l in 0..256usize {
        slot_of[l] = match order.iter().position(|o| *o == l) {
            Some(s) => s as u8,
            None => {
                // Replaced by the surface used most in the tile.
                let best = order.iter().copied().max_by_key(|o| count[*o]).unwrap_or(0);
                order.iter().position(|o| *o == best).unwrap_or(0) as u8
            }
        };
    }
    let mut pixel_slot: Vec<u8> = indices.iter().map(|l| slot_of[*l as usize]).collect();
    two_colours_a_block(&mut pixel_slot, px);
    (order, pixel_slot)
}

/// The pixels of the mask whose surface in the game can change when those of `r` change: the
/// whole of every tile whose texture (overlap included) shows them, as a tile's surfaces and
/// blocks are chosen over all of it.
pub fn game_mask_area(w: &World, r: crate::terrain::Rect) -> crate::terrain::Rect {
    let layout = TileLayout::of(w);
    let (mw, mh) = (w.mask.width as f32, w.mask.height as f32);
    let per = mw / layout.size;
    let reach = ((layout.margin + 4.0) * per).ceil() as usize;
    let (x0, y0) = (r.x0.saturating_sub(reach), r.y0.saturating_sub(reach));
    let (x1, y1) = ((r.x1 + reach).min(mw as usize - 1), (r.y1 + reach).min(mh as usize - 1));
    let step = layout.step * per;
    let snap_lo = |v: usize| ((v as f32 / step).floor() * step) as usize;
    let snap_hi = |v: usize, max: f32| ((((v as f32 + 1.0) / step).ceil() * step) as usize).min(max as usize) - 1;
    crate::terrain::Rect { x0: snap_lo(x0), y0: snap_lo(y0), x1: snap_hi(x1, mw), y1: snap_hi(y1, mh) }
}

/// The surface the game shows at each pixel of the mask within `area` (row by row), as the
/// exported tiles give it: each point is drawn by the tile of its land cell.
pub fn game_mask(w: &World, area: crate::terrain::Rect) -> Vec<u8> {
    let layout = TileLayout::of(w);
    let (mw, mh) = (w.mask.width, w.mask.height);
    let size = w.meta.size_m();
    let px = layout.px as usize;
    let mpp = layout.tile_m / layout.px as f32;
    let world = |x: usize, y: usize| ((x as f32 + 0.5) / mw as f32 * size, (1.0 - (y as f32 + 0.5) / mh as f32) * size);
    let tile_of = |wx: f32, wz: f32| (((wx / layout.step) as u32).min(layout.tiles - 1), (((size - wz) / layout.step) as u32).min(layout.tiles - 1));
    // The tiles the area takes its pixels from, each worked out once.
    let (a, b) = (world(area.x0, area.y0), world(area.x1, area.y1));
    let (c0, r0) = tile_of(a.0, a.1);
    let (c1, r1) = tile_of(b.0, b.1);
    let tiles: Vec<(u32, u32)> = (r0..=r1).flat_map(|r| (c0..=c1).map(move |c| (c, r))).collect();
    let done: HashMap<(u32, u32), (Vec<usize>, Vec<u8>)> = tiles.par_iter().map(|&(c, r)| ((c, r), tile_slots(w, &layout, c, r))).collect();
    let width = area.width();
    let mut out = vec![0u8; width * area.height()];
    out.par_chunks_mut(width).enumerate().for_each(|(k, line)| {
        let y = area.y0 + k;
        for (i, v) in line.iter_mut().enumerate() {
            let (wx, wz) = world(area.x0 + i, y);
            let (col, row) = tile_of(wx, wz);
            let (order, slots) = &done[&(col, row)];
            let tx = (((wx - (col as f32 * layout.step - layout.margin)) / mpp) as usize).min(px - 1);
            let ty = ((((size + layout.margin - row as f32 * layout.step) - wz) / mpp) as usize).min(px - 1);
            *v = order.get(slots[ty * px + tx] as usize).copied().unwrap_or(0) as u8;
        }
    });
    out
}

/// Writes the satellite and mask textures of a tile and finds the surfaces each of its land cells
/// shows; the materials are written once all tiles are known (`write_tile_materials`).
fn hash_tile_bytes(px: usize, bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    px.hash(&mut h);
    bytes.hash(&mut h);
    h.finish()
}

fn layer_cache_path(layers_dir: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    layers_dir.to_string_lossy().to_ascii_lowercase().hash(&mut h);
    std::env::temp_dir().join("dzwe-layer-cache").join(format!("{:016x}.json", h.finish()))
}

fn load_layer_cache(layers_dir: &Path) -> HashMap<String, u64> {
    std::fs::read_to_string(layer_cache_path(layers_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_layer_cache(layers_dir: &Path, cache: &HashMap<String, u64>) {
    if let Ok(json) = serde_json::to_string(cache) {
        let _ = atomic_write(&layer_cache_path(layers_dir), json.as_bytes());
    }
}

fn export_tile(
    w: &World,
    layout: &TileLayout,
    dir: &Path,
    col: u32,
    row: u32,
    write_paa: bool,
    prev_cache: &HashMap<String, u64>,
) -> Result<(TileOutput, Vec<(String, u64)>)> {
    let px = layout.px as usize;
    let size = w.meta.size_m();
    let (order, pixel_slot) = tile_slots(w, layout, col, row);
    let mut new_hashes = Vec::new();
    if write_paa {
        let mut sat = vec![255u8; px * px * 4];
        for y in 0..px {
            for x in 0..px {
                let (wx, wz) = layout.world(col, row, x as f32, y as f32);
                let (cx, cz) = (wx.clamp(0.0, size - 0.01), wz.clamp(0.0, size - 0.01));
                let c = match &w.satellite {
                    Some(s) => sample_rgb(s, cx, cz, size),
                    None => synthetic_rgb(w, cx, cz),
                };
                sat[(y * px + x) * 4..(y * px + x) * 4 + 3].copy_from_slice(&c);
            }
        }
        let mut mask = vec![0u8; px * px * 4];
        for (i, s) in pixel_slot.iter().enumerate() {
            mask[i * 4..i * 4 + 4].copy_from_slice(&slot_rgba(*s as usize));
        }
        spread_blue_alpha(&mut mask, px);
        let tile = format!("{col:03}_{row:03}");
        let sat_name = format!("S_{tile}_lco.paa");
        let mask_name = format!("M_{tile}_lca.paa");
        let sat_hash = hash_tile_bytes(px, &sat);
        let mask_hash = hash_tile_bytes(px, &mask);
        let sat_path = dir.join(&sat_name);
        if prev_cache.get(&sat_name) != Some(&sat_hash) || !sat_path.is_file() {
            atomic_write(&sat_path, &paa_write::encode(&sat, px, px, Format::Dxt1))?;
        }
        let mask_path = dir.join(&mask_name);
        if prev_cache.get(&mask_name) != Some(&mask_hash) || !mask_path.is_file() {
            atomic_write(&mask_path, &paa_write::encode(&mask, px, px, Format::Dxt5))?;
        }
        new_hashes.push((sat_name, sat_hash));
        new_hashes.push((mask_name, mask_hash));
    }

    // One material per set of surfaces actually present in a land cell.
    let cells_per = w.meta.tile_cells();
    let land = w.meta.land_size();
    let cell = w.meta.land_cell();
    let mpp = layout.tile_m / layout.px as f32;
    let mut out = TileOutput { col, row, order, cells: Vec::with_capacity((cells_per * cells_per) as usize) };
    for cy in 0..cells_per {
        for cx in 0..cells_per {
            let i = col * cells_per + cx;
            let j = land - 1 - (row * cells_per + cy);
            // Pixel bounds of the cell, grown a little because terrain blends across edges.
            let pad = 8.0;
            let x0 = (((cx as f32 * cell + layout.margin) / mpp - pad) as i64).clamp(0, px as i64 - 1) as usize;
            let x1 = ((((cx + 1) as f32 * cell + layout.margin) / mpp + pad) as i64).clamp(0, px as i64 - 1) as usize;
            let y0 = (((cy as f32 * cell + layout.margin) / mpp - pad) as i64).clamp(0, px as i64 - 1) as usize;
            let y1 = ((((cy + 1) as f32 * cell + layout.margin) / mpp + pad) as i64).clamp(0, px as i64 - 1) as usize;
            let mut bits = 0u8;
            for y in y0..=y1 {
                for x in x0..=x1 {
                    bits |= 1 << pixel_slot[y * px + x];
                }
            }
            out.cells.push(((i, j), bits));
        }
    }
    Ok((out, new_hashes))
}

/// The WRP objects of the world.
pub fn wrp_objects(w: &World, db: &ModelDb) -> (Vec<WrpObject>, Vec<String>) {
    let info: Vec<_> = w.objects.models.iter().map(|m| db.get(&m.path)).collect();
    let mut missing = BTreeSet::new();
    let mut out = Vec::with_capacity(w.objects.len());
    for (_, o) in w.objects.iter().filter(|(_, o)| w.object_in_world(o)) {
        let i = &info[o.model as usize];
        if !i.known {
            missing.insert(w.objects.models[o.model as usize].path.clone());
        }
        let y = ObjectStore::origin_y(o, &w.height) - w.meta.sea_level;
        out.push(WrpObject { matrix: object_matrix(o, i.center, y), id: out.len() as u32, model: w.objects.models[o.model as usize].path.clone(), underground: o.flags & FLAG_UNDERGROUND != 0 });
    }
    (out, missing.into_iter().collect())
}

/// The WRP matrix of object `o` whose model's mesh origin lies `c` from its ground origin,
/// with that origin at height `y` above the sea.
pub(crate) fn object_matrix(o: &crate::objects::Obj, c: [f32; 3], y: f32) -> [f32; 12] {
    let m = rotation(o.yaw, o.pitch, o.roll, o.scale);
    let mut matrix = [0.0f32; 12];
    for k in 0..3 {
        matrix[k] = m[0][k];
        matrix[3 + k] = m[1][k];
        matrix[6 + k] = m[2][k];
        matrix[9 + k] = m[0][k] * c[0] + m[1][k] * c[1] + m[2][k] * c[2];
    }
    matrix[9] += o.x;
    matrix[10] += y;
    matrix[11] += o.z;
    matrix
}

/// Writes the models of the generated roads into the map's folder, so they go into the PBO,
/// and returns them as WRP objects numbered from `first`. They stand unturned on the ground:
/// the game lays their points on the terrain. The signs beside them follow, standing on the
/// ground as placed objects do, with the models of them `db` does not know.
pub fn generated_road_objects(w: &World, db: &ModelDb, root: &Path, first: u32) -> Result<(Vec<WrpObject>, Vec<String>)> {
    generated_road_objects_with_cache(w, db, root, first, true).map(|(o, m, _)| (o, m))
}

/// Same as [`generated_road_objects`], reusing `w.road_cache` when `!rebuild` and a full-resolution
/// cache is present; otherwise builds fresh and returns the new full-resolution cache.
pub fn generated_road_objects_with_cache(w: &World, db: &ModelDb, root: &Path, first: u32, rebuild: bool) -> Result<(Vec<WrpObject>, Vec<String>, Option<std::sync::Arc<crate::road_net::cache::RoadCache>>)> {
    let styles = crate::road_net::styles_for(Some(root), w);
    let lay = crate::road_net::layout(&w.road_net, &styles);
    let ground = crate::road_net::structure::Ground::of(w, &lay);
    let (placed, new_cache) = match w.road_cache.as_ref().filter(|c| !rebuild && c.full && !w.road_net.is_empty()) {
        Some(cache) => (crate::road_net::packing::write_cached(cache, root, &w.meta.map_id)?, None),
        None if w.road_net.is_empty() => (crate::road_net::packing::write_models(&w.road_net, &styles, root, &w.meta.map_id, &w.pictures, &ground)?, None),
        None => {
            let (placed, cache) = crate::road_net::packing::write_models_and_cache(&w.road_net, &styles, root, &w.meta.map_id, &w.pictures, &ground)?;
            (placed, Some(std::sync::Arc::new(cache)))
        }
    };
    let mut out: Vec<WrpObject> = placed
        .into_iter()
        .map(|p| {
            let [x, z] = p.origin;
            let y = p.height.unwrap_or_else(|| w.height.sample(x, z)) - w.meta.sea_level;
            WrpObject { matrix: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, y, z], id: 0, model: p.model, underground: p.underground }
        })
        .collect();
    let mut missing = BTreeSet::new();
    for s in crate::road_net::signs::placed_with_styles(&w.road_net, &lay, &styles, &ground, Some(&w.height)) {
        let info = db.get(&s.model);
        if !info.known {
            missing.insert(s.model.clone());
        }
        let o = crate::objects::Obj { x: s.x, z: s.z, elevation: s.elevation, yaw: s.yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let y = ObjectStore::origin_y(&o, &w.height) - w.meta.sea_level;
        out.push(WrpObject { matrix: object_matrix(&o, info.center, y), id: 0, model: s.model, underground: false });
    }
    for c in crate::road_net::tunnel::clutter_on_holes(w, &lay, &ground, root) {
        let info = db.get(&c.model);
        if !info.known {
            continue;
        }
        let o = crate::objects::Obj { x: c.x, z: c.z, elevation: c.elevation, yaw: c.yaw, pitch: 0.0, roll: 0.0, scale: c.scale, model: 0, flags: 0 };
        let y = ObjectStore::origin_y(&o, &w.height) - w.meta.sea_level;
        out.push(WrpObject { matrix: object_matrix(&o, info.center, y), id: 0, model: c.model, underground: false });
    }
    for (k, o) in out.iter_mut().enumerate() {
        o.id = first + k as u32;
    }
    Ok((out, missing.into_iter().collect(), new_cache))
}

/// Generated road, bridge, tunnel, railway and sign data formatted for Terrain Builder import.
pub struct TbGeneratedRoads {
    /// Terrain Builder object list lines (`"name";x;y;yaw;pitch;roll;scale;rel_height;underground;\n`).
    pub lines: String,
    /// Template library XML (`.tml`) registering every generated `.p3d` model.
    pub tml: String,
    /// Number of placed instances written into `lines`.
    pub count: usize,
}

/// Computes the `(min, max, center)` bounds of an MLOD `.p3d` file on disk for Terrain Builder `.tml`.
fn mlod_bounds(path: &Path) -> Option<([f32; 3], [f32; 3], [f32; 3])> {
    let bytes = std::fs::read(path).ok()?;
    let m = forest_core::mlod::Model::read(&bytes).ok()?;
    let visual = m.lods.iter().filter(|l| l.is_visual() && !l.points.is_empty()).min_by(|a, b| a.resolution.total_cmp(&b.resolution))?;
    let (lo, hi) = visual.bounds()?;
    Some((lo, hi, [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5]))
}

/// Writes the models of generated roads under `model_root` and builds Terrain Builder object lines
/// plus a ready-to-import `.tml` template library. Returns `None` when the world has no generated
/// roads.
pub fn export_tb_generated_roads(w: &World, db: &ModelDb, model_root: &Path, full_path: bool, offset: bool) -> Result<Option<TbGeneratedRoads>> {
    if w.road_net.edges.is_empty() {
        return Ok(None);
    }
    use std::fmt::Write;
    let styles = crate::road_net::styles_for(Some(db.root()), w);
    let lay = crate::road_net::layout(&w.road_net, &styles);
    let ground = crate::road_net::structure::Ground::of(w, &lay);
    let placed = crate::road_net::packing::write_models(&w.road_net, &styles, model_root, &w.meta.map_id, &w.pictures, &ground)?;
    let (ex, ey) = if offset { (w.meta.easting, w.meta.northing) } else { (0.0, 0.0) };
    let mut lines = String::with_capacity(placed.len() * 80);
    let mut unique_models: BTreeSet<String> = BTreeSet::new();
    let mut count = 0usize;
    for p in &placed {
        unique_models.insert(p.model.clone());
        let name = if full_path {
            p.model.as_str()
        } else {
            p.model.rsplit('\\').next().unwrap_or(&p.model).trim_end_matches(".p3d")
        };
        let [x, z] = p.origin;
        let rel_y = p.height.map_or(0.0, |h| h - w.height.sample(x, z));
        let _ = writeln!(
            lines,
            "\"{name}\";{:.6};{:.6};0.000000;0.000000;0.000000;1.000000;{:.6};{};",
            x as f64 + ex,
            z as f64 + ey,
            rel_y,
            u32::from(p.underground)
        );
        count += 1;
    }
    for s in crate::road_net::signs::placed_with_styles(&w.road_net, &lay, &styles, &ground, Some(&w.height)) {
        let name = if full_path {
            s.model.as_str()
        } else {
            s.model.rsplit('\\').next().unwrap_or(&s.model).trim_end_matches(".p3d")
        };
        let (yaw, pitch, roll) = crate::objects::to_terrain_builder(s.yaw, 0.0, 0.0);
        let o = crate::objects::Obj { x: s.x, z: s.z, elevation: s.elevation, yaw: s.yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let rel_y = ObjectStore::origin_y(&o, &w.height) - w.height.sample(o.x, o.z);
        let _ = writeln!(
            lines,
            "\"{name}\";{:.6};{:.6};{:.6};{:.6};{:.6};1.000000;{:.6};0;",
            s.x as f64 + ex,
            s.z as f64 + ey,
            yaw,
            pitch,
            roll,
            rel_y
        );
        count += 1;
    }
    for c in crate::road_net::tunnel::clutter_on_holes(w, &lay, &ground, model_root) {
        let name = if full_path {
            c.model.as_str()
        } else {
            c.model.rsplit('\\').next().unwrap_or(&c.model).trim_end_matches(".p3d")
        };
        let (yaw, pitch, roll) = crate::objects::to_terrain_builder(c.yaw, 0.0, 0.0);
        let o = crate::objects::Obj { x: c.x, z: c.z, elevation: c.elevation, yaw: c.yaw, pitch: 0.0, roll: 0.0, scale: c.scale, model: 0, flags: 0 };
        let rel_y = ObjectStore::origin_y(&o, &w.height) - w.height.sample(o.x, o.z);
        let _ = writeln!(
            lines,
            "\"{name}\";{:.6};{:.6};{:.6};{:.6};{:.6};{:.6};{:.6};0;",
            c.x as f64 + ex,
            c.z as f64 + ey,
            yaw,
            pitch,
            roll,
            c.scale,
            rel_y
        );
        count += 1;
    }
    let templates: Vec<crate::tv4l::NewTemplate> = unique_models
        .into_iter()
        .map(|file| {
            let disk = model_root.join(file.replace('\\', "/"));
            let bounds = mlod_bounds(&disk);
            crate::tv4l::NewTemplate { file, bounds }
        })
        .collect();
    let lib_name = format!("{}_generated_roads", w.meta.map_id);
    let empty = crate::tv4l::new_library(&lib_name);
    let mut taken = std::collections::HashSet::new();
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (tml, _) = crate::tv4l::add_templates(&empty, &templates, &mut taken, unix);
    Ok(Some(TbGeneratedRoads { lines, tml, count }))
}

/// A text value for a config, with its quotes doubled as the config format wants.
fn quoted(s: &str) -> String {
    format!("\"{}\"", s.trim().replace('"', "\"\""))
}

/// The settings of the world class the config sets itself, beyond those it always writes.
fn world_overrides(cfg: &crate::world::MapConfig, own_ce: Option<String>) -> String {
    let mut out = String::new();
    let mut text = |key: &str, v: &str| {
        if !v.trim().is_empty() {
            out += &format!("\t\t{key}={};\n", quoted(v));
        }
    };
    // The map's own economy, when it has a mission and no other folder was named.
    let ce = if cfg.ce_files.trim().is_empty() { own_ce.unwrap_or_default() } else { cfg.ce_files.clone() };
    text("ceFiles", &ce);
    text("startTime", &cfg.start_time);
    text("startDate", &cfg.start_date);
    text("mapDisplayNameKey", &cfg.map_display_name_key);
    text("mapDescriptionKey", &cfg.map_description_key);
    text("mapTextureClosed", &cfg.map_texture_closed);
    text("mapTextureOpened", &cfg.map_texture_opened);
    text("mapTextureLegend", &cfg.map_texture_legend);
    text("userMapPath", &cfg.user_map_path);
    text("midDetailTexture", &cfg.mid_detail_texture);
    text("terrainNormalTexture", &cfg.terrain_normal_texture);
    text("oceanMaterial", &cfg.ocean_material);
    text("oceanNiceMaterial", if cfg.ocean_nice_material.trim().is_empty() { &cfg.ocean_material } else { &cfg.ocean_nice_material });
    text("oceanStormMaterial", if cfg.ocean_storm_material.trim().is_empty() { &cfg.ocean_material } else { &cfg.ocean_storm_material });
    text("envTexture", &cfg.env_texture);
    text("atmosphereTexture", &cfg.atmosphere_texture);
    let mut number = |key: &str, v: Option<f32>| {
        if let Some(v) = v {
            out += &format!("\t\t{key}={v};\n");
        }
    };
    number("MaxTide", cfg.max_tide);
    number("MaxWave", cfg.max_wave);
    number("waveAmplitude", cfg.wave_amplitude);
    number("waveFrequency", cfg.wave_frequency);
    number("waveOctaves", cfg.wave_octaves.map(|v| v as f32));
    number("wavePersistence", cfg.wave_persistence);
    number("starsIntensity", cfg.stars_intensity);
    number("hazeDistCoef", cfg.haze_dist_coef);
    number("hazeFogCoef", cfg.haze_fog_coef);
    number("volFogOffset", cfg.vol_fog_offset);
    number("satelliteNormalBlendStart", cfg.satellite_normal_blend_start);
    number("satelliteNormalBlendEnd", cfg.satellite_normal_blend_end);
    number("terrainNormalPower", cfg.terrain_normal_power);
    number("soundMapAttenCoef", cfg.sound_map_atten_coef);
    number("clutterGrid", cfg.clutter_grid);
    number("clutterDist", cfg.clutter_dist);
    number("noDetailDist", cfg.no_detail_dist);
    number("fullDetailDist", cfg.full_detail_dist);
    number("minTreesInForestSquare", cfg.min_trees_in_forest_square.map(|v| v as f32));
    number("minRocksInRockSquare", cfg.min_rocks_in_rock_square.map(|v| v as f32));
    if let Some(on) = cfg.height_blending_mode {
        out += &format!("\t\theightBlendingMode={};\n", on as u8);
    }
    if let Some(on) = cfg.bicubic_mode {
        out += &format!("\t\tbicubicMode={};\n", on as u8);
    }
    if let Some(sm) = &cfg.sound_map {
        out += &format!(
            "\t\tclass SoundMapValues: SoundMapValues\n\t\t{{\n\t\t\ttreehard={};\n\t\t\ttreesoft={};\n\t\t\tbushhard={};\n\t\t\tbushsoft={};\n\t\t\tforest={};\n\t\t\thouse={};\n\t\t\tchurch={};\n\t\t}};\n",
            sm.treehard, sm.treesoft, sm.bushhard, sm.bushsoft, sm.forest, sm.house, sm.church
        );
    }
    if !cfg.cutscenes.is_empty() {
        let list = cfg.cutscenes.iter().filter(|c| !c.trim().is_empty()).map(|c| quoted(c)).collect::<Vec<_>>().join(",");
        out += &format!("\t\tcutscenes[]={{{list}}};\n");
    }
    let outside = !cfg.outside_satellite.trim().is_empty() || cfg.outside_synth.is_some() || !cfg.outside_texture.trim().is_empty() || !cfg.outside_nopx.trim().is_empty();
    if outside {
        out += "\t\tclass OutsideTerrain: OutsideTerrain\n\t\t{\n";
        if !cfg.outside_satellite.trim().is_empty() {
            out += &format!("\t\t\tsatellite={};\n", quoted(&cfg.outside_satellite));
        }
        if let Some(on) = cfg.outside_synth {
            out += &format!("\t\t\tenableTerrainSynth={};\n", on as u8);
        }
        if !cfg.outside_texture.trim().is_empty() || !cfg.outside_nopx.trim().is_empty() {
            out += "\t\t\tclass Layers: Layers\n\t\t\t{\n\t\t\t\tclass Layer0: Layer0\n\t\t\t\t{\n";
            if !cfg.outside_nopx.trim().is_empty() {
                out += &format!("\t\t\t\t\tnopx={};\n", quoted(&cfg.outside_nopx));
            }
            if !cfg.outside_texture.trim().is_empty() {
                out += &format!("\t\t\t\t\ttexture={};\n", quoted(&cfg.outside_texture));
            }
            out += "\t\t\t\t};\n\t\t\t};\n";
        }
        out += "\t\t};\n";
    }
    out
}

/// `cfgCharacterScenes` of the map: the places its main menu shows.
fn character_scenes(id: &str, scenes: &[crate::world::CharacterScene]) -> String {
    if scenes.is_empty() {
        return String::new();
    }
    let mut out = format!("class cfgCharacterScenes\n{{\n\tclass {id}\n\t{{\n");
    for (k, s) in scenes.iter().enumerate() {
        let name: String = s.name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let name = if name.is_empty() { format!("loc{}", k + 1) } else { name };
        let [px, pz, py] = s.position;
        let [tx, tz, ty] = s.target;
        let d = s.date;
        out += &format!(
            "\t\tclass {name}\n\t\t{{\n\t\t\ttarget[]={{{tx:.1},{tz:.1},{ty:.1}}};\n\t\t\tposition[]={{{px:.1},{pz:.1},{py:.1}}};\n\t\t\tfov={:.4};\n\t\t\tdate[]={{{},{},{},{},{}}};\n\t\t\tovercast={:.2};\n\t\t\train={:.2};\n\t\t\tfog={:.2};\n\t\t}};\n",
            s.fov, d[0], d[1], d[2], d[3], d[4], s.overcast, s.rain, s.fog
        );
    }
    out += "\t};\n};\n";
    out
}

/// Lines of free text indented into a class, each by `indent`.
fn indented(text: &str, indent: &str) -> String {
    text.lines().filter(|l| !l.trim().is_empty()).map(|l| format!("{indent}{}\n", l.trim_end())).collect()
}

/// The world config (config.cpp of the world folder) of a map, from the project and the
/// settings of its config. `root` is the work drive.
pub fn world_config_text(w: &World, root: Option<&Path>, has_navmesh: bool) -> String {
    let id = &w.meta.map_id;
    let cfg = &w.meta.config;
    let size = w.meta.size_m();
    let (sx, sz) = (w.meta.spawn[0], w.meta.spawn[1]);
    let sy = w.height.sample(sx, sz) - w.meta.sea_level;
    let center = cfg.center.unwrap_or([size * 0.5, size * 0.5]);
    let cy = w.height.sample(center[0], center[1]) - w.meta.sea_level;
    let mut materials = String::new();
    for (i, l) in w.layers.iter().enumerate() {
        materials += &format!("\t\t\tmaterial{i}=\"{}\";\n", l.material);
    }
    let navmesh = {
        let mut gp = String::new();
        if has_navmesh {
            gp += &format!("\t\t\t\tseedPosition[]={{{sx:.1},{sy:.1},{sz:.1}}};\n");
        }
        if let Some(tw) = cfg.navmesh_tile_width {
            gp += &format!("\t\t\t\ttileWidth={tw};\n");
        }
        if let Some(fi) = cfg.navmesh_filter_islands {
            gp += &format!("\t\t\t\tfilterIsolatedIslands={};\n", fi as u8);
        }
        if cfg.navmesh_max_slope.is_some() || cfg.navmesh_max_step.is_some() {
            gp += "\t\t\t\tclass Agent: Agent\n\t\t\t\t{\n";
            if let Some(s) = cfg.navmesh_max_step {
                gp += &format!("\t\t\t\t\tmaxStepHeight={s};\n");
            }
            if let Some(s) = cfg.navmesh_max_slope {
                gp += &format!("\t\t\t\t\tmaxSlope={s};\n");
            }
            gp += "\t\t\t\t};\n";
        }
        let mut nm = String::from("\t\tclass Navmesh: Navmesh\n\t\t{\n");
        if has_navmesh {
            nm += &format!("\t\t\tnavmeshName=\"\\{id}\\navmesh\\navmesh.nm\";\n");
        } else {
            nm += "\t\t\tnavmeshName=\"\";\n";
        }
        if let Some(fi) = cfg.navmesh_filter_islands {
            nm += &format!("\t\t\tfilterIsolatedIslandsOnLoad={};\n", fi as u8);
        }
        if !gp.is_empty() {
            nm += &format!("\t\t\tclass GenParams: GenParams\n\t\t\t{{\n{gp}\t\t\t}};\n");
        }
        nm += "\t\t};\n";
        nm
    };
    let holes = crate::road_net::tunnel::all_holes(w, root);
    let holes = if holes.is_empty() { String::new() } else { crate::holes::class_text(&holes, "\t\t") };
    let names = crate::keypoints::names_text(&w.keypoints, "\t\t\t");
    let base = cfg.base.class();
    let mut addons = vec!["DZ_Data".to_string(), cfg.base.addon().to_string()];
    for a in &cfg.required_addons {
        let a = a.trim().trim_matches('"');
        if !a.is_empty() && !addons.iter().any(|x| x.eq_ignore_ascii_case(a)) {
            addons.push(a.to_string());
        }
    }
    // Auto-include DLC asset addons whenever placed models reference them.
    let (mut uses_water_sakhal, mut uses_struct_sakhal, mut uses_struct_bliss) = (false, false, false);
    for m in &w.objects.models {
        let p = m.path.to_ascii_lowercase();
        if p.contains("water_sakhal") { uses_water_sakhal = true; }
        if p.contains("structures_sakhal") { uses_struct_sakhal = true; }
        if p.contains("structures_bliss") { uses_struct_bliss = true; }
    }
    for (used, addon) in [
        (uses_water_sakhal, "DZ_Water_Sakhal"),
        (uses_struct_sakhal, "DZ_Structures_Sakhal"),
        (uses_struct_bliss, "DZ_Structures_Bliss"),
    ] {
        if used && !addons.iter().any(|x| x.eq_ignore_ascii_case(addon)) {
            addons.push(addon.to_string());
        }
    }
    let addons = addons.iter().filter(|a| !a.is_empty()).map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(",");
    let description = if cfg.description.trim().is_empty() { w.meta.name.clone() } else { cfg.description.clone() };
    let zoom = |k: usize, max: &str, digits: &str| {
        let step = cfg.grid_steps[k].max(1);
        format!("\t\t\tclass Zoom{}\n\t\t\t{{\n\t\t\t\tzoomMax={max};\n\t\t\t\tformat=\"XY\";\n\t\t\t\tformatX=\"{digits}\";\n\t\t\t\tformatY=\"{digits}\";\n\t\t\t\tstepX={step};\n\t\t\t\tstepY=-{step};\n\t\t\t}};\n", k + 1)
    };
    let grid = format!("{}{}{}", zoom(0, "0.15000001", "000"), zoom(1, "0.85000002", "00"), zoom(2, "1e+30", "0"));
    let extra_world = indented(&cfg.extra_world, "\t\t");
    let extra_file = indented(&cfg.extra_file, "");
    let overrides = world_overrides(cfg, w.mission.is_some().then(|| ce_folder(id)));
    let scenes = character_scenes(id, &cfg.scenes);
    let world = format!(
"class CfgPatches
{{
	class {id}_world
	{{
		units[]={{}};
		weapons[]={{}};
		requiredVersion=0.1;
		requiredAddons[]={{{addons}}};
		author=\"{author}\";
		name=\"{name}\";
	}};
}};
{scenes}class CfgWorlds
{{
	class CAWorld;
	class {base}: CAWorld
	{{
		class Navmesh
		{{
			class GenParams
			{{
				class Agent;
			}};
		}};
		class SoundMapValues;
		class UsedTerrainMaterials;
		class OutsideTerrain
		{{
			class Layers
			{{
				class Layer0;
			}};
		}};
	}};
	class {id}: {base}
	{{
		description=\"{description}\";
		hasOcean={ocean};
		worldName=\"{id}\\world\\{id_lc}.wrp\";
		initWorld=\"{id}\";
		cutscenes[]={{}};
		centerPosition[]={{{cx:.1},{cz:.1},{cy:.1}}};
		longitude={lon};
		latitude={lat};
{overrides}{navmesh}{holes}		class Grid
		{{
			offsetX=0;
			offsetY={size:.0};
{grid}		}};
		class UsedTerrainMaterials: UsedTerrainMaterials
		{{
{materials}		}};
		class Names
		{{
{names}		}};
{extra_world}	}};
}};
class CfgWorldList
{{
	class {id}
	{{
	}};
}};
{extra_file}",
        author = w.meta.author, name = w.meta.name, id_lc = id.to_ascii_lowercase(), ocean = cfg.has_ocean as u8,
        cx = center[0], cz = center[1], lon = w.meta.longitude, lat = -w.meta.latitude,
    );
    world
}

/// The folder of the map's Central Economy on the work drive, as `ceFiles` names it.
pub fn ce_folder(id: &str) -> String {
    format!("{id}\\ce")
}

/// First line of the config of a `ce` folder this editor writes; one without it is the user's own
/// and is left alone.
const CE_MARK: &str = "// Central Economy of the map, written by DZ World Editor from the project's mission.";

/// Writes the mission of the project as the map's Central Economy folder (`ce`), as the worlds
/// of the game carry theirs: every file the economy reads, without `init.c` and persistence,
/// with a config of its own so it packs as an addon. Returns whether there was one to write.
pub fn write_ce(w: &World, target: &Path) -> Result<bool> {
    let dir = target.join("ce");
    let config = dir.join("config.cpp");
    let ours = !dir.exists() || std::fs::read_to_string(&config).is_ok_and(|t| t.starts_with(CE_MARK));
    let Some(m) = &w.mission else {
        if ours && dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        return Ok(false);
    };
    anyhow::ensure!(ours, "{} is not one this editor wrote; move it away to have the mission written there", dir.display());
    let mut copy = (**m).clone();
    crate::road_net::tunnel::sync_mission_triggers(w, target.parent(), &mut copy);
    copy.sync_into(&dir, &["init.c"], &["config.cpp"])?;
    let id = &w.meta.map_id;
    let text = format!("{CE_MARK}\nclass CfgPatches\n{{\n\tclass {id}_CE\n\t{{\n\t\tunits[]={{}};\n\t\tweapons[]={{}};\n\t\trequiredVersion=0.1;\n\t\trequiredAddons[]={{\"DZ_Data\"}};\n\t}};\n}};\n");
    crate::fsutil::atomic_write_if_changed(&config, text.as_bytes())?;
    Ok(true)
}

/// The navmesh of a map is `<map>\navmesh\navmesh.nm`: the build packs `*.nm` files and the
/// world config points at that name. NavMeshGenerator saves under whatever name is typed, often
/// without the extension, so a navmesh is known by its first bytes ("TESM", a Recast tile set).
const NAVMESH_MAGIC: &[u8; 4] = b"TESM";

fn is_navmesh(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == NAVMESH_MAGIC
}

/// The navmesh in the navmesh folder of a map: `navmesh.nm`, or else the newest file that starts
/// like a navmesh, whatever its name.
pub fn find_navmesh(dir: &Path) -> Option<PathBuf> {
    let nm = dir.join("navmesh.nm");
    if nm.is_file() {
        return Some(nm);
    }
    std::fs::read_dir(dir).ok()?.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()) && is_navmesh(&e.path()))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// Gives a navmesh saved under another name the name the game reads (`navmesh.nm`). Returns the
/// old name when it renamed one.
pub fn adopt_navmesh(dir: &Path) -> Result<Option<String>> {
    let Some(found) = find_navmesh(dir) else { return Ok(None) };
    let name = found.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if name.eq_ignore_ascii_case("navmesh.nm") {
        return Ok(None);
    }
    std::fs::rename(&found, dir.join("navmesh.nm")).with_context(|| format!("Could not rename the navmesh {}", found.display()))?;
    Ok(Some(name))
}

pub fn write_configs(w: &World, target: &Path, has_navmesh: bool) -> Result<()> {
    let id = &w.meta.map_id;
    let world = world_config_text(w, target.parent(), has_navmesh);
    crate::fsutil::atomic_write_if_changed(&target.join("world").join("config.cpp"), world.as_bytes())?;
    let data = format!(
        "class CfgPatches\n{{\n\tclass {id}_data\n\t{{\n\t\tunits[]={{}};\n\t\tweapons[]={{}};\n\t\trequiredVersion=0.1;\n\t\trequiredAddons[]={{}};\n\t}};\n}};\n"
    );
    crate::fsutil::atomic_write_if_changed(&target.join("data").join("config.cpp"), data.as_bytes())?;
    crate::fsutil::atomic_write_if_changed(&target.join("$PBOPREFIX$"), id.as_bytes())?;
    if has_navmesh {
        let nav = format!("class CfgPatches\n{{\n\tclass {id}_navmesh\n\t{{\n\t\trequiredAddons[] = {{}};\n\t}};\n}};\n");
        crate::fsutil::atomic_write_if_changed(&target.join("navmesh").join("config.cpp"), nav.as_bytes())?;
    }
    Ok(())
}

pub fn run(w: &World, db: &ModelDb, opts: &ExportOptions, job: &Job) -> Result<ExportReport> {
    run_within(w, db, opts, job, MAX_MATERIALS)
}

/// `run` with the most terrain materials the map may have (smaller in tests).
fn run_within(w: &World, db: &ModelDb, opts: &ExportOptions, job: &Job, max_materials: usize) -> Result<ExportReport> {
    let id = w.meta.map_id.clone();
    ensure!(!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'), "The map id may only contain letters, digits and underscores");
    ensure!(w.meta.cells_per_tile > 0 && w.meta.terrain_size % w.meta.cells_per_tile == 0 && w.meta.land_size() % w.meta.tile_cells() == 0, "Terrain size must be divisible by the land grid");
    let tile_count = (w.meta.tiles() as usize).pow(2);
    ensure!(!(opts.layers || opts.world) || tile_count <= max_materials, too_many_tiles(tile_count, max_materials));
    let limit = MAX_SLOTS.min(w.meta.max_tile_surfaces.max(1) as usize);
    let over = crate::mask_limit::count_over(w, limit);
    if over > 0 {
        job.log(format!("{over} tiles use more than {limit} surfaces, so the rarest are replaced in the export."));
    }
    ensure!(opts.root.is_dir(), "Work drive {} is not available", opts.root.display());
    let target = opts.root.join(&id);
    let mut report = ExportReport { folder: target.clone(), ..Default::default() };
    let layers_dir = target.join("data").join("layers");
    std::fs::create_dir_all(&layers_dir)?;
    std::fs::create_dir_all(target.join("world"))?;
    let layout = TileLayout::of(w);
    let tiles = layout.tiles;
    report.tiles = (tiles * tiles) as usize;

    let mut names: Vec<String> = Vec::new();
    let mut cell_mats: HashMap<(u32, u32), u16> = HashMap::new();
    if opts.layers || opts.world {
        job.stage(format!("Generating {} terrain tiles", report.tiles));
        let layer_tex: Vec<(String, String)> = w.layers.iter().map(|l| (crate::layer_material::nopx_of_material(&opts.root, &l.material).map(|n| n.to_ascii_lowercase()).unwrap_or_else(|| nopx_of(&opts.root, &l.texture)), l.texture.to_ascii_lowercase())).collect();
        let prev_cache = if opts.layers { load_layer_cache(&layers_dir) } else { HashMap::new() };
        let new_cache = Mutex::new(HashMap::<String, u64>::with_capacity((tiles * tiles * 2) as usize));
        let done = std::sync::atomic::AtomicU32::new(0);
        let list: Vec<(u32, u32)> = (0..tiles).flat_map(|r| (0..tiles).map(move |c| (c, r))).collect();
        let outputs = Mutex::new(Vec::with_capacity(list.len()));
        list.par_iter().try_for_each(|&(c, r)| -> Result<()> {
            job.check()?;
            let (o, hashes) = export_tile(w, &layout, &layers_dir, c, r, opts.layers, &prev_cache).with_context(|| format!("Tile {c}/{r}"))?;
            outputs.lock().unwrap().push(o);
            if !hashes.is_empty() {
                new_cache.lock().unwrap().extend(hashes);
            }
            let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            job.set_progress(n as f32 / tiles.pow(2) as f32 * 0.85);
            Ok(())
        })?;
        let outputs = outputs.into_inner().unwrap();
        let new_cache = new_cache.into_inner().unwrap();
        let sets: Vec<usize> = outputs.iter().map(TileOutput::sets).collect();
        let whole = whole_tile_materials(&sets, max_materials).ok_or_else(|| too_many_tiles(outputs.len(), max_materials))?;
        let merged = whole.iter().filter(|b| **b).count();
        if merged > 0 {
            job.log(format!("{merged} of {} tiles use one material for the whole tile, so the map stays within the {max_materials} materials a WRP can hold. The ground looks the same.", outputs.len()));
        }
        job.stage("Writing terrain materials");
        let cells: Vec<Vec<((u32, u32), String)>> = outputs.par_iter().zip(whole.par_iter())
            .map(|(o, whole)| write_tile_materials(w, &layout, &layers_dir, o, *whole, &layer_tex).with_context(|| format!("Tile {}/{}", o.col, o.row)))
            .collect::<Result<_>>()?;
        let all: BTreeSet<&String> = cells.iter().flatten().map(|c| &c.1).collect();
        report.rvmats = all.len();
        ensure!(all.len() <= max_materials, "The map needs {} terrain materials, but a WRP can hold at most {max_materials}", all.len());
        // Remove only stale files from an earlier export so unchanged tiles stay cached on disk.
        if opts.layers {
            let mut expected: std::collections::HashSet<String> = new_cache.keys().map(|k| k.to_ascii_lowercase()).collect();
            for n in &all {
                expected.insert(n.to_ascii_lowercase());
            }
            if let Ok(rd) = std::fs::read_dir(&layers_dir) {
                for e in rd.flatten() {
                    if let Some(name) = e.file_name().to_str() {
                        if !expected.contains(&name.to_ascii_lowercase()) {
                            let _ = std::fs::remove_file(e.path());
                        }
                    }
                }
            }
            save_layer_cache(&layers_dir, &new_cache);
        }
        let index: HashMap<&String, u16> = all.iter().enumerate().map(|(i, n)| (*n, i as u16 + 1)).collect();
        for (cell, name) in cells.iter().flatten() {
            cell_mats.insert(*cell, index[name]);
        }
        names = all.iter().map(|n| format!("{}\\data\\layers\\{}", id.to_ascii_lowercase(), n)).collect();
    }
    if opts.world {
        job.stage("Writing WRP");
        job.set_progress(0.9);
        let land = w.meta.land_size();
        let mut material_index = vec![1u16; (land * land) as usize];
        for ((i, j), m) in &cell_mats {
            material_index[(*j * land + *i) as usize] = *m;
        }
        let elevations: Vec<f32> = w.height.data.par_iter().map(|h| h - w.meta.sea_level).collect();
        let snow = crate::snow::write_models(w, db, &opts.root)?;
        if snow > 0 {
            job.log(format!("{snow} snow models made again in {}.", crate::snow::FOLDER));
        }
        crate::underground::sync_folder(w, &opts.root)?;
        crate::ponds::sync_folder(w, &opts.root)?;
        crate::hydro_dam::sync_folder(w, &opts.root)?;
        crate::town_signs::sync_folder(w, &opts.root)?;
        let (mut objects, mut missing) = wrp_objects(w, db);
        let (generated, signs_missing, new_cache) = generated_road_objects_with_cache(w, db, &opts.root, objects.len() as u32, opts.rebuild_roads)?;
        report.road_cache = new_cache;
        objects.extend(generated);
        missing.extend(signs_missing.into_iter().filter(|m| !missing.contains(m)).collect::<Vec<_>>());
        report.objects = objects.len();
        report.missing_models = missing;
        let has_underground = objects.iter().any(|o| o.underground);
        let newer_format = w.meta.write_underground_flag || has_underground;
        let wrp = Wrp {
            land_x: land, land_y: land, terrain_x: w.meta.terrain_size, terrain_y: w.meta.terrain_size,
            land_cell: w.meta.land_cell(), elevations, material_index, materials: names, objects,
            newer_format,
            zd_signature: false,
        };
        let mut buf = Vec::with_capacity(wrp.elevations.len() * 4 + wrp.objects.len() * 110 + (1 << 20));
        wrp.write(&mut buf)?;
        atomic_write(&target.join("world").join(format!("{}.wrp", id.to_ascii_lowercase())), &buf)?;
    }
    if opts.config {
        job.stage("Writing configs");
        let nav = target.join("navmesh");
        if let Some(old) = adopt_navmesh(&nav)? {
            job.log(format!("The navmesh saved as {old} is renamed navmesh.nm, the name the game reads."));
        }
        let nm = nav.join("navmesh.nm").is_file();
        if !nm {
            report.warnings.push("No navmesh yet: the game spawns no infected and no animals until navmesh.nm is generated (Build > Generate navmesh).".to_string());
        }
        write_configs(w, &target, nm)?;
        match write_ce(w, &target) {
            Ok(true) => job.log(format!("Mission written as the Central Economy of the map ({}).", ce_folder(&id))),
            Ok(false) => {
                if crate::road_net::tunnel::has_underground_triggers(&w.road_net) {
                    report.warnings.push("Generated tunnels have underground triggers enabled, but this project has no mission. Add a mission to write cfgundergroundtriggers.json.".to_string());
                }
            }
            Err(e) => report.warnings.push(format!("{e:#}")),
        }
        report.warnings.extend(crate::surfaces::check_layers(&opts.root, &id, &w.layers, &w.meta.build_folders));
        if crate::surfaces::write_config(&id, &w.meta.config.surfaces, &opts.root, &target)? {
            job.log(format!("{} surfaces of the map written to surfaces\\config.cpp.", w.meta.config.surfaces.len()));
        }
    }
    if opts.source {
        job.stage("Writing Terrain Builder source files");
        write_source(w, db, &opts.root.join(format!("{id}_Source")))?;
    }
    job.set_progress(1.0);
    Ok(report)
}

/// Files to continue the work in Terrain Builder.
pub fn write_source(w: &World, db: &ModelDb, dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    crate::terrain::write_asc(&w.height, w.meta.easting, w.meta.northing, &dir.join("heightmap.asc"))?;
    let mut mask = RgbImage::new(w.mask.width, w.mask.height, [0, 0, 0]);
    mask.data.par_chunks_mut(3).zip(w.mask.data.par_iter()).for_each(|(p, l)| {
        p.copy_from_slice(&w.layers.get(*l as usize).map(|l| l.color).unwrap_or([0, 0, 0]));
    });
    mask.save_png(&dir.join("mask.png"))?;
    if let Some(s) = &w.satellite {
        s.save_png(&dir.join("satellite.png"))?;
    }
    atomic_write(&dir.join("layers.cfg"), crate::layers_cfg::write(&w.layers, "mapLegend.png").as_bytes())?;
    let holes = crate::road_net::tunnel::all_holes(w, Some(db.root()));
    if !holes.is_empty() {
        atomic_write(&dir.join("holes.cfg"), crate::holes::class_text(&holes, "").as_bytes())?;
    }
    use std::fmt::Write;
    let mut text = String::with_capacity(w.objects.len() * 80);
    for (_, o) in w.objects.iter().filter(|(_, o)| w.object_exported(o)) {
        let path = w.objects.model_path(o);
        let stem = path.rsplit('\\').next().unwrap_or(path).trim_end_matches(".p3d");
        let (yaw, pitch, roll) = crate::objects::to_terrain_builder(o.yaw, o.pitch, o.roll);
        // Inverse of `tb_origin`.
        let up = rotation(o.yaw, o.pitch, o.roll, o.scale)[1];
        let center_y = if o.pitch == 0.0 && o.roll == 0.0 { 0.0 } else { db.get(path).center[1] };
        let _ = writeln!(text, "\"{stem}\";{:.6};{:.6};{:.6};{:.6};{:.6};{:.6};{:.6};{};",
            o.x as f64 + (up[0] * center_y) as f64 + w.meta.easting, o.z as f64 + (up[2] * center_y) as f64 + w.meta.northing, yaw, pitch, roll, o.scale, crate::objects::ObjectStore::origin_y(o, &w.height) - w.height.sample(o.x, o.z), u32::from(o.flags & FLAG_UNDERGROUND != 0));
    }
    let model_root = if db.root().is_dir() { db.root() } else { dir };
    if let Some(gen) = export_tb_generated_roads(w, db, model_root, false, true)? {
        text.push_str(&gen.lines);
        atomic_write(&dir.join("generated_roads.tml"), gen.tml.as_bytes())?;
    }
    atomic_write(&dir.join("objects.txt"), text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_navmesh_saved_under_another_name_is_renamed_for_the_game() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        std::fs::write(dir.join("config.cpp"), "class CfgPatches {};").unwrap();
        assert_eq!(find_navmesh(dir), None);
        assert_eq!(adopt_navmesh(dir).unwrap(), None);
        // NavMeshGenerator saved it without the extension.
        std::fs::write(dir.join("balticrus"), b"TESM\x09\0\0\0rest of the mesh").unwrap();
        assert_eq!(find_navmesh(dir), Some(dir.join("balticrus")));
        assert_eq!(adopt_navmesh(dir).unwrap().as_deref(), Some("balticrus"));
        assert!(dir.join("navmesh.nm").is_file() && !dir.join("balticrus").exists());
        assert!(dir.join("config.cpp").is_file(), "other files stay");
        // Once it has its name there is nothing more to do.
        assert_eq!(adopt_navmesh(dir).unwrap(), None);
        assert_eq!(find_navmesh(dir), Some(dir.join("navmesh.nm")));
    }

    #[test]
    fn the_game_mask_is_what_the_exported_tiles_hold() {
        let mut w = World::new(WorldMeta::new("Game", 512, 4.0), 10.0);
        w.mask = crate::terrain::MaskMap::new(2048, 2048, 0);
        // Blocks start a margin before the tile, a metre a pixel here.
        let layout = TileLayout::of(&w);
        let start = 1000 + (-layout.margin).rem_euclid(4.0) as usize;
        // A speck of surface 2 in a block where 0 and 1 meet: the game drops it.
        for y in 0..2048 {
            for x in start + 2..2048 {
                w.mask.data[y * 2048 + x] = 1;
            }
        }
        w.mask.data[500 * 2048 + start + 1] = 2;
        let area = crate::terrain::Rect { x0: 990, y0: 490, x1: 1019, y1: 509 };
        let g = game_mask(&w, area);
        let at = |x: usize, y: usize| g[(y - 490) * 30 + (x - 990)];
        assert_eq!((at(start, 500), at(start + 2, 500)), (0, 1), "the edge stays");
        assert_ne!(at(start + 1, 500), 2, "the speck goes as in the game");
    }

    #[test]
    fn mask_blocks_keep_two_colours_and_compress_without_mixes() {
        // Concrete (slot 1) beside grass (slot 2) speckled with gravel (slot 0), and a blue slot.
        let px = 32;
        let mut slots: Vec<u8> = (0..px * px).map(|i| {
            let (x, y) = (i % px, i / px);
            if x < 14 { 1 } else if (x * 7 + y * 13) % 5 == 0 { 0 } else if y > 24 { 4 } else { 2 }
        }).collect();
        two_colours_a_block(&mut slots, px);
        for by in (0..px).step_by(4) {
            for bx in (0..px).step_by(4) {
                let mut seen = std::collections::BTreeSet::new();
                for y in by..by + 4 { for x in bx..bx + 4 { seen.insert(colour_class(slots[y * px + x])); } }
                assert!(seen.len() <= 2, "block {bx},{by}: {seen:?}");
            }
        }
        // The concrete edge stays where it was.
        assert!((0..px).all(|y| slots[y * px + 13] == 1 && slots[y * px + 15] != 1));
        let mut rgba = Vec::new();
        for s in &slots { rgba.extend_from_slice(&slot_rgba(*s as usize)); }
        let t = forest_core::paa::decode(&paa_write::encode(&rgba, px, px, Format::Dxt5), 4096).unwrap();
        // Every pixel comes back as the very colour of its slot: no mixes for the game to blend.
        for (i, s) in slots.iter().enumerate() {
            assert_eq!(&t.rgba[i * 4..i * 4 + 4], &slot_rgba(*s as usize), "pixel {i}");
        }
    }
    use crate::objects::Obj;
    use crate::world::WorldMeta;

    fn world() -> World {
        let mut w = World::new(WorldMeta::new("TestMap", 512, 6.0), 40.0);
        w.mask = crate::terrain::MaskMap::new(1024, 1024, 0);
        for y in 0..1024 { for x in 512..1024 { w.mask.data[y * 1024 + x] = 2; } }
        let m = w.objects.intern("dz\\nope.p3d");
        w.objects.insert(Obj { x: 100.0, z: 200.0, elevation: 1.5, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: FLAG_UNDERGROUND });
        w
    }

    #[test]
    fn layout_matches_a_terrain_builder_map() {
        // 12288 m, land cell 48: real rvmat of tile 000-000 has pos 0.125, 24.125.
        let mut w = World::new(WorldMeta::new("A", 2048, 6.0), 0.0);
        w.satellite = Some(RgbImage { width: 12288, height: 12288, data: vec![] });
        let l = TileLayout::of(&w);
        assert_eq!((l.tiles, l.step, l.tile_m, l.margin), (32, 384.0, 512.0, 64.0));
        assert_eq!(l.uv_pos(0, 0), (0.125, 24.125));
        let (x, z) = l.world(0, 0, 63.5, 63.5);
        assert!((x - 0.0).abs() < 1.1 && (z - 12288.0).abs() < 1.1, "{x} {z}");
    }

    #[test]
    fn real_rvmat_uv_values_are_reproduced() {
        let Ok(text) = std::fs::read_to_string("P:/DolinaBobru/data/layers/P_015-026_N_N_N_L20_N.rvmat") else { return };
        let mut w = World::new(WorldMeta::new("A", 2048, 6.0), 0.0);
        w.satellite = Some(RgbImage { width: 12288, height: 12288, data: vec![] });
        let l = TileLayout::of(&w);
        let (u, v) = l.uv_pos(15, 26);
        let pos = text.lines().find(|t| t.contains("pos[]")).unwrap();
        assert!(pos.contains(&format!("{u}")) && pos.contains(&format!("{v}")), "{pos} vs {u} {v}");
    }

    #[test]
    fn tiles_with_the_most_materials_are_merged_first() {
        assert_eq!(whole_tile_materials(&[3, 1, 9, 4], 100), Some(vec![false; 4]), "within the limit nothing changes");
        // 17 materials, 10 allowed: the tile with 9 goes to one material, which leaves 9.
        assert_eq!(whole_tile_materials(&[3, 1, 9, 4], 10), Some(vec![false, false, true, false]));
        assert_eq!(whole_tile_materials(&[3, 1, 9, 4], 6), Some(vec![false, false, true, true]));
        assert_eq!(whole_tile_materials(&[3, 1, 9, 4], 4), Some(vec![true, false, true, true]));
        assert_eq!(whole_tile_materials(&[3, 1, 9, 4], 3), None, "four tiles need four materials");
    }

    /// Land cell -> the surfaces its material shows, from a WRP written by the export.
    fn cell_surfaces(root: &Path) -> Vec<(String, BTreeSet<String>)> {
        let wrp = Wrp::parse(&std::fs::read(root.join("TestMap/world/testmap.wrp")).unwrap()).unwrap();
        wrp.material_index.iter().map(|m| {
            let name = wrp.materials[*m as usize - 1].rsplit('\\').next().unwrap().trim_end_matches(".rvmat").to_string();
            let tile = name[..9].to_string();
            (tile, name.split('_').filter(|p| p.starts_with('L')).map(str::to_string).collect())
        }).collect()
    }

    #[test]
    fn a_map_over_the_material_limit_still_exports_with_the_same_ground() {
        let mut w = world();
        // Stripes of three surfaces, so the land cells of a tile show different sets.
        for y in 0..1024 { for x in 0..1024 { w.mask.data[y * 1024 + x] = [0u8, 1, 3][(x / 37 + y / 53) % 3]; } }
        let db = ModelDb::new(Path::new("."));
        let export = |limit: usize| {
            let d = tempfile::tempdir().unwrap();
            let opts = ExportOptions { root: d.path().to_path_buf(), layers: true, world: true, config: false, source: false, rebuild_roads: false };
            let r = run_within(&w, &db, &opts, &Job::default(), limit).unwrap();
            (d, r)
        };
        let (free, all) = export(MAX_MATERIALS);
        assert!(all.rvmats > 100, "the stripes need many materials: {}", all.rvmats);
        let limit = all.rvmats / 2;
        let (tight, some) = export(limit);
        assert!(some.rvmats <= limit && some.rvmats >= 64, "{} materials for a limit of {limit}", some.rvmats);
        let wrp = Wrp::parse(&std::fs::read(tight.path().join("TestMap/world/testmap.wrp")).unwrap()).unwrap();
        assert_eq!(wrp.materials.len(), some.rvmats);
        for name in &wrp.materials {
            assert!(tight.path().join("TestMap/data/layers").join(name.rsplit('\\').next().unwrap()).is_file(), "{name}");
        }
        // Every cell keeps a material of its own tile that shows at least the surfaces it did.
        for ((tile_a, a), (tile_b, b)) in cell_surfaces(free.path()).iter().zip(cell_surfaces(tight.path()).iter()) {
            assert_eq!(tile_a, tile_b);
            assert!(b.is_superset(a), "{tile_a}: {a:?} -> {b:?}");
        }
        // Fewer materials than tiles cannot work: it says so before writing anything.
        let d = tempfile::tempdir().unwrap();
        let opts = ExportOptions { root: d.path().to_path_buf(), layers: true, world: true, config: false, source: false, rebuild_roads: false };
        let e = run_within(&w, &db, &opts, &Job::default(), 63).unwrap_err();
        assert!(format!("{e:#}").contains("64 texture tiles"), "{e:#}");
        assert!(!d.path().join("TestMap").exists());
    }

    #[test]
    fn generated_roads_go_into_the_map_folder_and_the_wrp() {
        let d = tempfile::tempdir().unwrap();
        let mut w = world();
        let a = w.road_net.add_node([300.0, 300.0]);
        let b = w.road_net.add_node([400.0, 330.0]);
        let e = w.road_net.connect(a, b, "asf2").unwrap();
        // A sign where the road comes to its end at `b`.
        let sign = crate::road_net::signs::preset_model("sign_stop_new");
        w.road_net.set_signs(e, b, vec![crate::road_net::RoadSign::new(&sign)]);
        // A picture of one's own kept in the project, painted on the road.
        let pic = d.path().join("logo.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 255, 255, 255])).save(&pic).unwrap();
        let kind = crate::pictures::import(&mut w.pictures, &pic).unwrap();
        w.road_net.edges[0].marks.push(crate::road_net::RoadMark { kind, along: 50.0, across: 0.0, angle: 0.0, width: 2.0, length: 2.0 });
        let db = ModelDb::new(d.path());
        let opts = ExportOptions { root: d.path().to_path_buf(), layers: false, world: true, config: false, source: true, rebuild_roads: false };
        let r = run(&w, &db, &opts, &Job::default()).unwrap();
        // Export produces a full-resolution road cache; re-exporting with `rebuild_roads: false` reuses it.
        let cached = r.road_cache.clone().expect("full-resolution road cache");
        assert!(cached.full && !cached.pieces.is_empty());
        w.road_cache = Some(cached);
        let r2 = run(&w, &db, &opts, &Job::default()).unwrap();
        assert!(r2.road_cache.is_none(), "cached build should reuse existing full cache");
        let r3 = run(&w, &db, &ExportOptions { rebuild_roads: true, ..opts.clone() }, &Job::default()).unwrap();
        assert!(r3.road_cache.is_some(), "rebuild_roads=true should produce a fresh cache");
        let wrp = Wrp::parse(&std::fs::read(d.path().join("TestMap/world/testmap.wrp")).unwrap()).unwrap();
        let roads: Vec<_> = wrp.objects.iter().filter(|o| o.model.starts_with("testmap\\generated_roads\\")).collect();
        // The road strip, its two fading end caps, and the model of its marking.
        assert_eq!(roads.len(), 4);
        // Terrain Builder source files also include the generated road models, sign and `.tml`.
        let src_dir = d.path().join("TestMap_Source");
        let tb_objects = std::fs::read_to_string(src_dir.join("objects.txt")).unwrap();
        assert!(tb_objects.contains("\"r_") && tb_objects.contains("\"sign_stop_new\""), "{tb_objects}");
        let tb_tml = std::fs::read_to_string(src_dir.join("generated_roads.tml")).unwrap();
        assert!(tb_tml.contains("testmap\\generated_roads\\r_"), "{tb_tml}");
        let o = roads.iter().find(|o| o.matrix[9] > 345.0 && o.matrix[9] < 355.0 && (o.matrix[11] - 315.0).abs() < 1.0).copied().unwrap_or(roads[0]);
        // The picture is packed into the map with it.
        let packed: Vec<String> = std::fs::read_dir(d.path().join("TestMap/generated_roads")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert!(packed.iter().any(|n| n.starts_with("u_") && n.ends_with("_ca.paa")), "{packed:?}");
        // The work drive is not case sensitive: `testmap\...` is the `TestMap` folder.
        assert!(d.path().join(o.model.replace('\\', "/")).is_file(), "{}", o.model);
        // Unturned, on the ground halfway between the nodes.
        assert_eq!(&o.matrix[..9], &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
        assert!((o.matrix[9] - 350.0).abs() < 1.0 && (o.matrix[11] - 315.0).abs() < 1.0, "{:?}", o.matrix);
        // The sign stands beside the road near `b`, facing back along it, as an object.
        let s = wrp.objects.iter().find(|o| o.model == sign).expect("the sign");
        assert!((s.matrix[9] - 400.0).abs() < 8.0 && (s.matrix[11] - 330.0).abs() < 8.0, "{:?}", s.matrix);
        // Ids go on after the map's own objects.
        let ids: BTreeSet<u32> = wrp.objects.iter().map(|o| o.id).collect();
        assert_eq!(ids.len(), wrp.objects.len());
    }

    #[test]
    fn export_produces_consistent_files() {
        let d = tempfile::tempdir().unwrap();
        let w = world();
        let db = ModelDb::new(d.path());
        let opts = ExportOptions { root: d.path().to_path_buf(), layers: true, world: true, config: true, source: true, rebuild_roads: false };
        let r = run(&w, &db, &opts, &Job::default()).unwrap();
        assert_eq!(r.tiles, 64);
        assert_eq!(r.missing_models, vec!["dz\\nope.p3d".to_string()]);
        let target = d.path().join("TestMap");
        let wrp = Wrp::parse(&std::fs::read(target.join("world/testmap.wrp")).unwrap()).unwrap();
        assert_eq!(wrp.land_x, 64);
        assert_eq!(wrp.land_cell, 48.0);
        assert!(wrp.material_index.iter().all(|m| *m as usize >= 1 && *m as usize <= wrp.materials.len()));
        assert!(wrp.objects[0].underground);
        assert_eq!(wrp.objects[0].matrix[10], 41.5);
        for name in &wrp.materials {
            let f = name.rsplit('\\').next().unwrap();
            assert!(target.join("data/layers").join(f).is_file(), "{f}");
        }
        // West half uses layer 0, east half layer 2, and the name reflects it.
        assert!(wrp.materials.iter().any(|m| m.contains("_L00")));
        assert!(wrp.materials.iter().any(|m| m.contains("_L02")));
        let mat = std::fs::read_to_string(target.join("data/layers").join(wrp.materials[0].rsplit('\\').next().unwrap())).unwrap();
        // The shader of the game's own maps, never TerrainSNX.
        assert!(mat.contains("\"TerrainX\"") && !mat.contains("TerrainSNX") && !mat.contains("Stage14") && mat.contains("en_grass1_ca.paa"));
        assert!(!target.join("data/layers/N_000_000_nohq.paa").exists());
        let cfg = std::fs::read_to_string(target.join("world/config.cpp")).unwrap();
        assert_eq!(cfg.contains("class Holes"), !w.holes.is_empty());
        assert!(cfg.contains("class TestMap: Enoch") && cfg.contains("TestMap\\world\\testmap.wrp"));
        assert!(target.join("data/layers/M_000_000_lca.paa").is_file());
        assert!(d.path().join("TestMap_Source/heightmap.asc").is_file());
        assert!(r.warnings.iter().any(|w| w.contains("navmesh")));
    }

    #[test]
    fn sakhal_and_nasdara_base_worlds_keep_old_format_and_write_config() {
        use crate::world::BaseWorld;
        for (base, class, addon, ce) in [
            (BaseWorld::sakhal(), "Sakhal", "DZ_Worlds_Sakhal", r"DZ\worlds\sakhal\ce"),
            (BaseWorld::nasdara(), "Nasdara", "DZ_Worlds_Nasdara", r"DZ\worlds\nasdara\ce"),
        ] {
            // Serializes as `Custom`, so older editor versions open the project without failing on an unknown enum variant.
            let json = serde_json::to_string(&base).unwrap();
            assert!(json.contains("\"Custom\""), "{json}");
            let back: BaseWorld = serde_json::from_str(&json).unwrap();
            assert_eq!(back, base);
            assert_eq!(crate::world_preview::base_value(&back, "ceFiles"), ce);

            let mut w = World::new(WorldMeta::new("Isle", 64, 8.0), 10.0);
            w.meta.config.base = back;
            let cfg = world_config_text(&w, None, false);
            assert!(cfg.contains(&format!("class {class}: CAWorld")) && cfg.contains(&format!("class Isle: {class}")), "{cfg}");
            assert!(cfg.contains(&format!("\"DZ_Data\",\"{addon}\"")), "{cfg}");
        }
    }

    #[test]
    fn the_world_config_takes_its_settings() {
        let mut w = World::new(WorldMeta::new("Isle", 64, 8.0), 10.0);
        let plain = world_config_text(&w, None, false);
        assert!(plain.contains("class Isle: Enoch") && plain.contains("\"DZ_Data\",\"DZ_Worlds_Enoch\"") && plain.contains("description=\"Isle\"") && plain.contains("hasOcean=1"), "{plain}");
        assert!(plain.contains("centerPosition[]={256.0,256.0,"), "{plain}");
        w.meta.config.base = crate::world::BaseWorld::ChernarusPlus;
        w.meta.config.description = "The isle".into();
        w.meta.config.has_ocean = false;
        w.meta.config.center = Some([100.0, 200.0]);
        w.meta.config.grid_steps = [50, 500, 5000];
        w.meta.config.required_addons = vec!["MyMod_Data".into(), "DZ_Data".into()];
        w.meta.config.extra_world = "minTreesInForestSquare=10;\n\nclass Ambient {};".into();
        w.meta.config.extra_file = "class CfgMods {};".into();
        let cfg = world_config_text(&w, None, false);
        assert!(cfg.contains("class ChernarusPlus: CAWorld") && cfg.contains("class Isle: ChernarusPlus"), "{cfg}");
        assert!(cfg.contains("requiredAddons[]={\"DZ_Data\",\"DZ_Worlds_Chernarusplus_World\",\"MyMod_Data\"};"), "{cfg}");
        // Models from DLC folders auto-append their requiredAddons.
        let m_ice = w.objects.intern(r"dz\water_sakhal\ice_sea\ice_sea_piece_1.p3d");
        let m_bliss = w.objects.intern(r"dz\structures_bliss\specific\castles\castle_wall3.p3d");
        let _ = (m_ice, m_bliss);
        let cfg_dlc = world_config_text(&w, None, false);
        assert!(cfg_dlc.contains("\"DZ_Water_Sakhal\"") && cfg_dlc.contains("\"DZ_Structures_Bliss\""), "{cfg_dlc}");
        assert!(cfg.contains("description=\"The isle\"") && cfg.contains("hasOcean=0") && cfg.contains("centerPosition[]={100.0,200.0,"), "{cfg}");
        assert!(cfg.contains("stepX=50;") && cfg.contains("stepY=-5000;"), "{cfg}");
        assert!(cfg.contains("\t\tminTreesInForestSquare=10;\n\t\tclass Ambient {};\n\t};"), "{cfg}");
        assert!(cfg.trim_end().ends_with("class CfgMods {};"), "{cfg}");
        assert!(!cfg.contains("cfgCharacterScenes") && !cfg.contains("startTime") && !cfg.contains("class OutsideTerrain: OutsideTerrain"), "nothing set, nothing written");
        // What the editor sets is written over what the base world has.
        w.meta.config.scenes = vec![crate::world::CharacterScene { name: "harbour".into(), position: [100.0, 200.0, 1.5], target: [120.0, 230.0, 14.0], ..Default::default() }];
        w.meta.config.cutscenes = vec!["IsleIntro".into()];
        w.meta.config.start_time = "6:30".into();
        w.meta.config.ce_files = "Isle\\ce".into();
        w.meta.config.map_texture_closed = "Isle\\data\\map_co.paa".into();
        w.meta.config.outside_satellite = "Isle\\data\\out_co.paa".into();
        w.meta.config.outside_synth = Some(false);
        w.meta.config.clutter_dist = Some(150.0);
        w.meta.config.min_trees_in_forest_square = Some(8);
        w.meta.config.ocean_material = "Isle\\data\\sea.emat".into();
        w.meta.config.max_tide = Some(2.0);
        w.meta.config.stars_intensity = Some(0.3);
        w.meta.config.sound_map = Some(crate::world::SoundMapConfig { forest: 1.2, ..Default::default() });
        w.meta.config.navmesh_max_slope = Some(55.0);
        let cfg = world_config_text(&w, None, false);
        assert!(cfg.contains("MaxTide=2;") && cfg.contains("starsIntensity=0.3;"), "{cfg}");
        assert!(cfg.contains("class SoundMapValues: SoundMapValues") && cfg.contains("forest=1.2;"), "{cfg}");
        assert!(cfg.contains("maxSlope=55;"), "{cfg}");
        let cfg = world_config_text(&w, None, false);
        assert!(cfg.contains("class cfgCharacterScenes\n{\n\tclass Isle\n\t{\n\t\tclass harbour") && cfg.contains("position[]={100.0,200.0,1.5};") && cfg.contains("date[]={1984,10,28,9,0};"), "{cfg}");
        assert!(cfg.contains("cutscenes[]={\"IsleIntro\"};") && cfg.contains("startTime=\"6:30\";") && cfg.contains("ceFiles=\"Isle\\ce\";"), "{cfg}");
        assert!(cfg.contains("mapTextureClosed=\"Isle\\data\\map_co.paa\";") && cfg.contains("clutterDist=150;") && cfg.contains("minTreesInForestSquare=8;"), "{cfg}");
        assert!(cfg.contains("oceanStormMaterial=\"Isle\\data\\sea.emat\";"), "{cfg}");
        assert!(cfg.contains("class OutsideTerrain: OutsideTerrain\n\t\t{\n\t\t\tsatellite=\"Isle\\data\\out_co.paa\";\n\t\t\tenableTerrainSynth=0;\n\t\t};"), "{cfg}");
        assert_eq!(cfg.matches('{').count(), cfg.matches('}').count());
        // Braces stay in pairs.
        assert_eq!(cfg.matches('{').count(), cfg.matches('}').count());
    }

    #[test]
    fn the_mission_goes_out_as_the_maps_central_economy() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("Ab", 64, 8.0), 10.0);
        // Without a mission the base world's economy stays.
        assert!(!world_config_text(&w, None, false).contains("ceFiles"));
        assert!(!write_ce(&w, d.path()).unwrap());
        w.mission = Some(Box::new(crate::mission::templates::new_mission(&w.meta)));
        assert!(world_config_text(&w, None, false).contains("ceFiles=\"Ab\\ce\";"));
        assert!(write_ce(&w, d.path()).unwrap());
        let ce = d.path().join("ce");
        assert!(ce.join("db/types.xml").is_file() && ce.join("cfgeconomycore.xml").is_file() && ce.join("areaflags.map").is_file());
        assert!(!ce.join("init.c").exists());
        assert!(std::fs::read_to_string(ce.join("config.cpp")).unwrap().contains("class Ab_CE"));
        // A folder named elsewhere wins.
        w.meta.config.ce_files = "Other\\ce".into();
        assert!(world_config_text(&w, None, false).contains("ceFiles=\"Other\\ce\";"));
        // Without the mission again, the folder goes; one the user made stays.
        w.mission = None;
        write_ce(&w, d.path()).unwrap();
        assert!(!ce.exists());
        std::fs::create_dir_all(&ce).unwrap();
        std::fs::write(ce.join("config.cpp"), "class CfgPatches {};").unwrap();
        w.mission = Some(Box::new(crate::mission::templates::new_mission(&w.meta)));
        assert!(write_ce(&w, d.path()).is_err());
    }

    #[test]
    fn holes_go_into_the_world_config() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("A", 64, 8.0), 10.0);
        w.holes.insert([3, 4]);
        std::fs::create_dir_all(d.path().join("world")).unwrap();
        std::fs::create_dir_all(d.path().join("data")).unwrap();
        write_configs(&w, d.path(), false).unwrap();
        let cfg = std::fs::read_to_string(d.path().join("world/config.cpp")).unwrap();
        assert!(cfg.contains("class Holes") && cfg.contains("tiles[]={{3,4}};"), "{cfg}");
    }

    #[test]
    fn the_holes_of_tunnels_go_into_the_world_config_too() {
        let mut w = World::new(WorldMeta::new("Isle", 64, 8.0), 10.0);
        // A ridge with a road through it.
        for j in 0..64 {
            for i in 28..36 {
                w.height.set(i, j, 40.0);
            }
        }
        assert!(!world_config_text(&w, None, false).contains("class Holes"));
        let (a, b) = (w.road_net.add_node([190.0, 256.0]), w.road_net.add_node([320.0, 256.0]));
        let e = w.road_net.connect(a, b, "asf2").unwrap();
        w.road_net.set_built(e, None, Some(Default::default()));
        assert!(world_config_text(&w, None, false).contains("class Holes"));
        // They are worked out, not kept.
        assert!(w.holes.is_empty());
    }

    #[test]
    fn object_position_includes_model_center_rotated() {
        // Uses a fake header through ModelDb's public file path.
        let d = tempfile::tempdir().unwrap();
        let mut head = vec![0u8; 400];
        head[..4].copy_from_slice(b"ODOL");
        head[4] = 56;
        head[8] = 1;
        let at = 12 + 4 + 96;
        for (k, v) in [1.0f32, 2.0, 0.0].iter().enumerate() {
            head[at + k * 4..at + k * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        std::fs::write(d.path().join("m.p3d"), &head).unwrap();
        let mut w = World::new(WorldMeta::new("A", 64, 8.0), 10.0);
        let m = w.objects.intern("m.p3d");
        w.objects.insert(Obj { x: 50.0, z: 50.0, elevation: 0.0, yaw: 90.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
        let (o, missing) = wrp_objects(&w, &ModelDb::new(d.path()));
        assert!(missing.is_empty());
        assert!((o[0].matrix[9] - 50.0).abs() < 1e-3);
        assert!((o[0].matrix[10] - 12.0).abs() < 1e-3);
        assert!((o[0].matrix[11] - 49.0).abs() < 1e-3);
    }

    #[test]
    fn spread_blue_alpha_follows_nearest_blue_pixel() {
        // 32x32 mask: Red everywhere, with Blue A=0 at x=0..4 and Blue A=255 at x=8..12.
        // Pixels at x=5..7: x=5 is closest to A=0 (gets 0), x=7 is closest to A=255 (keeps 255).
        // Pixels at x=13..20 are closest to Blue A=255 (keep 255), and x=25 is beyond REACH=8 (keeps 255).
        let px = 32usize;
        let mut mask = vec![0u8; px * px * 4];
        for y in 0..px {
            for x in 0..px {
                let p = (y * px + x) * 4;
                let c = if x < 4 {
                    [0, 0, 255, 0]
                } else if (8..12).contains(&x) {
                    [0, 0, 255, 255]
                } else {
                    [255, 0, 0, 255]
                };
                mask[p..p + 4].copy_from_slice(&c);
            }
        }
        spread_blue_alpha(&mut mask, px);
        let alpha = |x: usize| mask[(16 * px + x) * 4 + 3];
        assert_eq!(alpha(4), 0, "1px from Blue A=0 inherits A=0");
        assert_eq!(alpha(5), 0, "2px from Blue A=0, 3px from Blue A=255 -> inherits A=0");
        assert_eq!(alpha(7), 255, "1px from Blue A=255 must not be overridden by Blue A=0 four pixels away");
        assert_eq!(alpha(12), 255, "1px on the far side of Blue A=255 keeps A=255");
        assert_eq!(alpha(25), 255, "far from all blue pixels stays opaque");
    }

    #[test]
    fn six_surface_tile_keeps_dominant_surfaces_out_of_alpha_slots() {
        let mut w = World::new(WorldMeta::new("Six", 512, 4.0), 0.0);
        w.mask = crate::terrain::MaskMap::new(2048, 2048, 14);
        // Tile (0, 0) covers roughly the top-left 256x256 m; paint 6 bands inside it with
        // strictly decreasing pixel counts: L14 > L12 > L07 > L02 > L06 > L04.
        for y in 0..256 {
            for x in 0..256 {
                let l = if y < 80 { 14 }
                    else if y < 140 { 12 }
                    else if y < 180 { 7 }
                    else if y < 205 { 2 }
                    else if y < 220 { 6 }
                    else if y < 228 { 4 }
                    else { 14 };
                w.mask.data[y * 2048 + x] = l;
            }
        }
        let layout = TileLayout::of(&w);
        let (order, _) = tile_slots(&w, &layout, 0, 0);
        assert_eq!(order.len(), 6);
        assert_eq!(&order[..3], &[7, 12, 14], "three most used surfaces go to non-alpha slots 0..3");
        assert_eq!(order[3], 2, "4th most used gets Blue A=255");
        assert_eq!(order[4], 6, "5th most used gets Blue A=128");
        assert_eq!(order[5], 4, "rarest surface gets Blue A=0");
    }
}
