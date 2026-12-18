//! Keeps the number of surfaces on each texture tile within what the terrain material allows.
use crate::export::TileLayout;
use crate::terrain::MaskMap;
use crate::world::World;
use rayon::prelude::*;
use std::collections::HashMap;

/// Pixel span of the tiles along one axis.
#[derive(Clone, Copy, Debug)]
struct Grid {
    step: f32,
    margin: f32,
    tiles: i32,
}

impl Grid {
    fn of(w: &World) -> Self {
        let layout = TileLayout::of(w);
        let px = w.mask.width as f32 / layout.size;
        Self { step: layout.step * px, margin: layout.margin.max(0.0) * px, tiles: layout.tiles as i32 }
    }
    /// Tiles along an axis whose texture, overlap included, shows this pixel.
    fn range(&self, p: f32) -> (i32, i32) {
        let a = ((p - self.margin) / self.step).floor() as i32;
        let b = ((p + self.margin) / self.step).floor() as i32;
        (a.clamp(0, self.tiles - 1), b.clamp(0, self.tiles - 1))
    }
    fn span(&self, t: i32, side: usize) -> (usize, usize) {
        let a = (t as f32 * self.step - self.margin).floor().max(0.0) as usize;
        let b = (((t + 1) as f32 * self.step + self.margin).ceil() as usize).min(side);
        (a, b)
    }
}

fn histogram(mask: &MaskMap, g: &Grid, col: i32, row: i32) -> [u32; 256] {
    let (x0, x1) = g.span(col, mask.width);
    let (y0, y1) = g.span(row, mask.height);
    let mut n = [0u32; 256];
    for y in y0..y1 {
        for v in &mask.data[y * mask.width + x0..y * mask.width + x1] {
            n[*v as usize] += 1;
        }
    }
    n
}

/// One horizontal span `x0..x1` of excess-surface pixels in row `y` of the mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRun {
    pub y: u32,
    pub x0: u32,
    pub x1: u32,
    pub layer: u8,
}

/// Detailed report for one tile that exceeds the project's surface limit.
#[derive(Clone, Debug)]
pub struct TileIssue {
    pub col: u32,
    pub row: u32,
    /// Surfaces present on the tile (overlap included), sorted most used first: `(layer, pixels)`.
    pub surfaces: Vec<(u8, u32)>,
    /// Surfaces that would be removed under the current fix options.
    pub excess_layers: Vec<u8>,
    /// Total number of pixels belonging to `excess_layers` on this tile.
    pub excess_pixels: u32,
    /// Horizontal runs of pixels belonging to `excess_layers`, for highlighting in the viewport.
    pub runs: Vec<PixelRun>,
    /// Mean mask pixel coordinate `[x, y]` of the excess pixels (or tile centre when none).
    pub focus_px: [f32; 2],
}

/// How pixels of removed surfaces are replaced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplaceMode {
    /// Each removed pixel takes the nearest kept surface on the tile.
    #[default]
    Nearest,
    /// Every removed pixel becomes the tile's most used kept surface.
    MostUsed,
    /// Every removed pixel becomes one specific surface chosen by the user.
    Layer(u8),
}

/// Which tiles over the limit to fix.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FixScope {
    #[default]
    AllOverLimit,
    SingleTile(u32, u32),
}

/// User-controlled options for checking and fixing tiles over the surface limit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FixOptions {
    pub replace: ReplaceMode,
    /// Surfaces kept before all others, the protected ones too: the bed under water, where the
    /// grass of another surface would stand out of the water.
    pub first: Vec<u8>,
    /// Surfaces kept right after `first` and before `protected`: the main surface of each biome,
    /// so a biome keeps its ground on tiles where several biomes and forests meet.
    pub second: Vec<u8>,
    /// Surfaces to keep on tiles whenever possible (up to the tile limit).
    pub protected: Vec<u8>,
    /// Surfaces to remove before other surfaces when a tile is over the limit.
    pub remove_first: Vec<u8>,
    /// Kept surfaces that should not expand onto removed pixels when replacing with `Nearest`
    /// (for example forest floors, which belong only under trees).
    pub no_spread: Vec<u8>,
    /// Override the project's `max_tile_surfaces` limit for this run (e.g. to leave free slots).
    pub limit: Option<usize>,
    pub scope: FixScope,
}

/// Summary of what a fix run changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FixReport {
    pub tiles_fixed: usize,
    pub pixels_changed: usize,
    pub remaining_over: usize,
}

/// Refuses paint that would bring a tile over the limit. Lives for one stroke.
pub struct TileGuard {
    limit: usize,
    grid: Grid,
    seen: HashMap<(i32, i32), ([bool; 256], usize)>,
}

impl TileGuard {
    pub fn new(w: &World) -> Self {
        Self { limit: w.meta.max_tile_surfaces.max(1) as usize, grid: Grid::of(w), seen: HashMap::new() }
    }
    /// Whether a pixel is shown by one of these tiles.
    pub(crate) fn within(&self, tiles: &std::collections::HashSet<(i32, i32)>, x: usize, y: usize) -> bool {
        let (c0, c1) = self.grid.range(x as f32 + 0.5);
        let (r0, r1) = self.grid.range(y as f32 + 0.5);
        (r0..=r1).any(|row| (c0..=c1).any(|col| tiles.contains(&(col, row))))
    }
    pub fn allow(&mut self, mask: &MaskMap, x: usize, y: usize, layer: u8) -> bool {
        let (c0, c1) = self.grid.range(x as f32 + 0.5);
        let (r0, r1) = self.grid.range(y as f32 + 0.5);
        for row in r0..=r1 {
            for col in c0..=c1 {
                let grid = self.grid;
                let entry = self.seen.entry((col, row)).or_insert_with(|| {
                    let n = histogram(mask, &grid, col, row);
                    let mut present = [false; 256];
                    for (i, v) in n.iter().enumerate() {
                        present[i] = *v > 0;
                    }
                    (present, present.iter().filter(|p| **p).count())
                });
                if !entry.0[layer as usize] && entry.1 >= self.limit {
                    return false;
                }
            }
        }
        for row in r0..=r1 {
            for col in c0..=c1 {
                if let Some(e) = self.seen.get_mut(&(col, row)) {
                    if !e.0[layer as usize] {
                        e.0[layer as usize] = true;
                        e.1 += 1;
                    }
                }
            }
        }
        true
    }
}

/// Tiles over the limit in `after` that hold a surface there which they do not hold now.
pub(crate) fn newly_over(w: &World, after: &MaskMap) -> std::collections::HashSet<(i32, i32)> {
    let g = Grid::of(w);
    let limit = w.meta.max_tile_surfaces.max(1) as usize;
    (0..g.tiles).into_par_iter().flat_map_iter(|row| (0..g.tiles).filter_map(move |col| {
        let n = histogram(after, &g, col, row);
        if n.iter().filter(|v| **v > 0).count() <= limit {
            return None;
        }
        let now = histogram(&w.mask, &g, col, row);
        n.iter().zip(&now).any(|(a, b)| *a > 0 && *b == 0).then_some((col, row))
    })).collect()
}

/// Decides which surfaces of a tile are kept (up to `limit`), which are removed, and what fallback
/// surface receives removed pixels.
fn plan_tile(n: &[u32; 256], limit: usize, opts: &FixOptions) -> ([bool; 256], Vec<u8>, u8) {
    let limit = limit.max(1);
    let mut present: Vec<u8> = (0..256usize).filter(|i| n[*i] > 0).map(|i| i as u8).collect();
    let mut keep = [false; 256];
    if present.len() <= limit {
        for &l in &present {
            keep[l as usize] = true;
        }
        let main = present.iter().copied().max_by_key(|&l| n[l as usize]).unwrap_or(0);
        return (keep, Vec::new(), main);
    }

    let forced_target = match opts.replace {
        ReplaceMode::Layer(target) => Some(target),
        ReplaceMode::Nearest | ReplaceMode::MostUsed => None,
    };

    // Priority tier: 0 = first, 1 = second, 2 = protected, 3 = normal, 4 = remove first.
    // Within a tier, keep the most used.
    let tier = |l: u8| -> u8 {
        if opts.remove_first.contains(&l) {
            4
        } else if opts.first.contains(&l) {
            0
        } else if opts.second.contains(&l) {
            1
        } else if opts.protected.contains(&l) {
            2
        } else {
            3
        }
    };
    present.sort_by_key(|&l| (tier(l), std::cmp::Reverse(n[l as usize]), l));

    let mut kept_count = 0usize;
    if let Some(t) = forced_target {
        keep[t as usize] = true;
        kept_count = 1;
    }
    for &l in &present {
        if kept_count >= limit {
            break;
        }
        if !keep[l as usize] {
            keep[l as usize] = true;
            kept_count += 1;
        }
    }

    let excess: Vec<u8> = present.into_iter().filter(|&l| !keep[l as usize]).collect();
    let fallback = match forced_target {
        Some(t) => t,
        None => (0..256usize)
            .filter(|&i| keep[i] && n[i] > 0 && !opts.no_spread.contains(&(i as u8)))
            .max_by_key(|&i| n[i])
            .or_else(|| (0..256usize).filter(|&i| keep[i] && n[i] > 0).max_by_key(|&i| n[i]))
            .unwrap_or(0) as u8,
    };
    (keep, excess, fallback)
}

fn no_spread_table(list: &[u8]) -> [bool; 256] {
    let mut table = [false; 256];
    for &l in list {
        table[l as usize] = true;
    }
    table
}

/// Replaces excess pixels in the tile rectangle `(x0..x1, y0..y1)` according to `opts.replace`.
/// Returns how many pixels changed.
fn replace_tile_pixels(mask: &mut MaskMap, x0: usize, x1: usize, y0: usize, y1: usize, keep: &[bool; 256], no_spread: &[bool; 256], fallback: u8, mode: ReplaceMode) -> usize {
    let width = mask.width;
    let w = x1.saturating_sub(x0);
    let h = y1.saturating_sub(y0);
    if w == 0 || h == 0 {
        return 0;
    }
    match mode {
        ReplaceMode::MostUsed | ReplaceMode::Layer(_) => {
            let mut changed = 0usize;
            for y in y0..y1 {
                for v in &mut mask.data[y * width + x0..y * width + x1] {
                    if !keep[*v as usize] {
                        *v = fallback;
                        changed += 1;
                    }
                }
            }
            changed
        }
        ReplaceMode::Nearest => {
            let total = w * h;
            let mut fill = vec![u8::MAX; total];
            let mut visited = vec![false; total];
            let mut queue: Vec<usize> = Vec::with_capacity(total / 4);
            let mut excess_count = 0usize;
            for ly in 0..h {
                let row_off = (y0 + ly) * width + x0;
                for lx in 0..w {
                    let v = mask.data[row_off + lx];
                    let idx = ly * w + lx;
                    if keep[v as usize] {
                        fill[idx] = v;
                        visited[idx] = true;
                        if !no_spread[v as usize] {
                            queue.push(idx);
                        }
                    } else {
                        excess_count += 1;
                    }
                }
            }
            if excess_count == 0 {
                return 0;
            }
            if queue.is_empty() {
                // No spreading kept pixel exists inside the tile: fall back cleanly.
                for y in y0..y1 {
                    for v in &mut mask.data[y * width + x0..y * width + x1] {
                        if !keep[*v as usize] {
                            *v = fallback;
                        }
                    }
                }
                return excess_count;
            }
            // Multi-source BFS (8-neighbourhood) from kept pixels into removed pixels.
            let mut head = 0usize;
            while head < queue.len() {
                let idx = queue[head];
                head += 1;
                let src = fill[idx];
                let (lx, ly) = (idx % w, idx / w);
                let ny0 = ly.saturating_sub(1);
                let ny1 = (ly + 1).min(h - 1);
                let nx0 = lx.saturating_sub(1);
                let nx1 = (lx + 1).min(w - 1);
                for ny in ny0..=ny1 {
                    let base = ny * w;
                    for nx in nx0..=nx1 {
                        let ni = base + nx;
                        if !visited[ni] {
                            visited[ni] = true;
                            fill[ni] = src;
                            queue.push(ni);
                        }
                    }
                }
            }
            let mut changed = 0usize;
            for ly in 0..h {
                let row_off = (y0 + ly) * width + x0;
                let f_off = ly * w;
                for lx in 0..w {
                    let v = &mut mask.data[row_off + lx];
                    if !keep[*v as usize] {
                        let next = fill[f_off + lx];
                        *v = if next == u8::MAX { fallback } else { next };
                        changed += 1;
                    }
                }
            }
            changed
        }
    }
}

/// Brings tiles back under the limit after part of the mask was painted over `before`, touching
/// only the pixels that were painted. What the rest of a tile holds stays, so a tile that was
/// over the limit before can stay over it.
pub fn enforce_changed(w: &mut World, before: &[u8], protected: &[u8]) {
    enforce_changed_first(w, before, &[], protected);
}

/// [`enforce_changed`] that keeps the surfaces `first` before the protected ones.
pub fn enforce_changed_first(w: &mut World, before: &[u8], first: &[u8], protected: &[u8]) {
    enforce_changed_tiered(w, before, first, &[], protected, &[], w.meta.max_tile_surfaces.max(1) as usize);
}

/// [`enforce_changed`] with three priority tiers (`first`, `second`, `protected`), surfaces that
/// must not expand onto removed pixels (`no_spread`), and an explicit per-tile surface budget.
pub fn enforce_changed_tiered(w: &mut World, before: &[u8], first: &[u8], second: &[u8], protected: &[u8], no_spread: &[u8], limit: usize) {
    let g = Grid::of(w);
    let limit = limit.max(1);
    let width = w.mask.width;
    let no_spread_map = no_spread_table(no_spread);
    let tier = |l: u8| -> u8 {
        if first.contains(&l) {
            0
        } else if second.contains(&l) {
            1
        } else if protected.contains(&l) {
            2
        } else {
            3
        }
    };
    for _ in 0..6 {
        let mut changed = 0;
        for (col, row, _) in scan_over(w, limit) {
            let ((x0, x1), (y0, y1)) = (g.span(col as i32, width), g.span(row as i32, w.mask.height));
            let mut kept = [false; 256];
            for y in y0..y1 {
                let at = y * width;
                w.mask.data[at + x0..at + x1].iter().zip(&before[at + x0..at + x1]).filter(|(a, b)| a == b).for_each(|(a, _)| kept[*a as usize] = true);
            }
            let n = histogram(&w.mask, &g, col as i32, row as i32);
            let mut room = limit.saturating_sub(kept.iter().filter(|k| **k).count());
            let mut painted: Vec<u8> = (0..=255u8).filter(|l| n[*l as usize] > 0 && !kept[*l as usize]).collect();
            painted.sort_by_key(|l| (tier(*l), std::cmp::Reverse(n[*l as usize]), *l));
            for l in painted {
                if room > 0 {
                    kept[l as usize] = true;
                    room -= 1;
                }
            }
            let main = (0..=255u8)
                .filter(|l| kept[*l as usize] && !no_spread_map[*l as usize])
                .max_by_key(|l| n[*l as usize])
                .or_else(|| (0..=255u8).filter(|l| kept[*l as usize]).max_by_key(|l| n[*l as usize]))
                .unwrap_or(0);
            changed += replace_tile_pixels(&mut w.mask, x0, x1, y0, y1, &kept, &no_spread_map, main, ReplaceMode::Nearest);
        }
        if changed == 0 {
            break;
        }
    }
}

/// Hides the straight edges the limit leaves. A surface that had to go from one tile ends on its
/// edge when the next tile still has it: there it now thins out over up to `reach` metres, along
/// a ragged line. `painted` is the mask before the limit, and `base` gives the surface that takes
/// the place of what goes at a pixel, `None` where the mask has to stay as it is. When `base`
/// returns the same surface that is being softened (for example a biome's main surface) or one
/// not held on the tiles, falls back to the surface most used on the neighbouring tile that lost
/// it and already present here.
pub fn soften(w: &mut World, painted: &[u8], reach: f32, seed: u64, base: impl Fn(usize, usize) -> Option<u8> + Sync) {
    soften_within(w, painted, reach, seed, w.meta.max_tile_surfaces.max(1) as usize, base);
}

/// [`soften`] that keeps every tile within `budget` surfaces. When a tile kept a surface that a
/// neighbouring tile lost and the two tiles share no other surface yet, a tile with room under
/// `budget` may borrow the neighbour's dominant surface along the shared edge so the seam still
/// breaks up into a ragged border.
pub fn soften_within(w: &mut World, painted: &[u8], reach: f32, seed: u64, budget: usize, base: impl Fn(usize, usize) -> Option<u8> + Sync) {
    let g = Grid::of(w);
    let (width, height) = (w.mask.width, w.mask.height);
    let n = g.tiles;
    let budget = budget.max(1);
    // What each tile holds (with pixel counts), and what it lost. A little of a surface can be
    // left on the overlap with a tile that keeps it, so what counts is how much of it went.
    let tiles: Vec<([u32; 256], [bool; 256])> = (0..n * n).into_par_iter().map(|t| {
        let ((x0, x1), (y0, y1)) = (g.span(t % n, width), g.span(t / n, height));
        let (mut now, mut had, mut gone) = ([0u32; 256], [0u32; 256], [0u32; 256]);
        for y in y0..y1 {
            let at = y * width;
            for (a, b) in w.mask.data[at + x0..at + x1].iter().zip(&painted[at + x0..at + x1]) {
                now[*a as usize] += 1;
                had[*b as usize] += 1;
                gone[*b as usize] += (a != b) as u32;
            }
        }
        (now, std::array::from_fn(|i| gone[i] * 3 > had[i]))
    }).collect();
    if tiles.iter().all(|t| !t.1.contains(&true)) {
        return;
    }
    // Surfaces each tile may use during softening: those it already holds, plus at most enough
    // dominant surfaces borrowed from neighbours that lost a surface this tile kept (never
    // exceeding `budget`).
    let mut allowed: Vec<[bool; 256]> = tiles.iter().map(|(now, _)| std::array::from_fn(|i| now[i] > 0)).collect();
    let mut used_count: Vec<usize> = allowed.iter().map(|a| a.iter().filter(|v| **v).count()).collect();
    for r in 0..n {
        for c in 0..n {
            let t = (r * n + c) as usize;
            if used_count[t] >= budget { continue; }
            for (dr, dc) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let (nr, nc) = (r + dr, c + dc);
                if nr < 0 || nr >= n || nc < 0 || nc >= n { continue; }
                let nb = (nr * n + nc) as usize;
                for s in 0..256usize {
                    if tiles[t].0[s] == 0 || !tiles[nb].1[s] { continue; }
                    let shares_other = (0..256usize).any(|l| l != s && allowed[t][l] && tiles[nb].0[l] > 0);
                    if !shares_other && used_count[t] < budget {
                        if let Some(bridge) = (0..256usize).filter(|&l| l != s && tiles[nb].0[l] > 0).max_by_key(|&l| tiles[nb].0[l]) {
                            allowed[t][bridge] = true;
                            used_count[t] += 1;
                        }
                    }
                }
            }
        }
    }
    let m_px = w.meta.size_m() / width as f32;
    let reach = (reach / m_px).min(g.step * 0.4);
    let noise = crate::noise::Perlin::new(seed ^ 0x50f7);
    // The tiles round a place along one axis, with how far off each is in pixels.
    let near = |p: f32| {
        let (a, b) = g.range(p);
        [(a - 1, p - (a as f32 * g.step + g.margin)), (a, 0.0), (b, 0.0), (b + 1, (b + 1) as f32 * g.step - g.margin - p)]
    };
    w.mask.data.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
        let ny = near(y as f32 + 0.5);
        for (x, v) in row.iter_mut().enumerate() {
            let was = painted[y * width + x] as usize;
            let nx = near(x as f32 + 0.5);
            let mut loser: Option<(f32, usize)> = None;
            for r in ny.iter().filter(|r| r.0 >= 0 && r.0 < n) {
                for c in nx.iter().filter(|c| c.0 >= 0 && c.0 < n) {
                    let ti = (r.0 * n + c.0) as usize;
                    if tiles[ti].1[was] {
                        let d = r.1.max(0.0).hypot(c.1.max(0.0));
                        if loser.is_none_or(|(best, _)| d < best) {
                            loser = Some((d, ti));
                        }
                    }
                }
            }
            let goes = *v as usize != was || loser.is_some_and(|(gap, _)| {
                gap < reach && {
                    let (a, b) = (x as f32 * m_px, y as f32 * m_px);
                    let f = 0.15 + 0.85 * (0.5 + 0.85 * noise.fbm(a / 35.0, b / 35.0, 4, 0.55, 2.1)).clamp(0.0, 1.0);
                    gap < reach * f
                }
            });
            if !goes { continue; }
            let Some(preferred) = base(x, y) else { continue };
            // Only a surface all tiles that show the pixel are allowed to hold within `budget`.
            let held = |l: u8| (ny[1].0..=ny[2].0).all(|r| (nx[1].0..=nx[2].0).all(|c| allowed[(r * n + c) as usize][l as usize]));
            if preferred != *v && held(preferred) {
                *v = preferred;
            } else if *v as usize == was {
                // `was` itself is the biome's base (or the base is not held here): blend into
                // the surface most used on the neighbouring tile that lost `was`.
                if let Some((_, loser_idx)) = loser {
                    let loser_counts = &tiles[loser_idx].0;
                    if let Some(alt) = (0..=255u8)
                        .filter(|&l| l != *v && loser_counts[l as usize] > 0 && held(l))
                        .max_by_key(|&l| loser_counts[l as usize])
                    {
                        *v = alt;
                    }
                }
            }
        }
    });
}

/// How many tiles use more surfaces than `limit`.
pub fn count_over(w: &World, limit: usize) -> usize {
    let g = Grid::of(w);
    let mask = &w.mask;
    (0..g.tiles).into_par_iter().map(|row| (0..g.tiles).filter(|col| histogram(mask, &g, *col, row).iter().filter(|v| **v > 0).count() > limit).count()).sum()
}

/// Tiles with more surfaces than `limit`: (column, row counted from the north, surfaces).
pub fn scan_over(w: &World, limit: usize) -> Vec<(u32, u32, u32)> {
    let g = Grid::of(w);
    let limit = limit.max(1) as u32;
    let mask = &w.mask;
    (0..g.tiles).into_par_iter().flat_map_iter(|row| (0..g.tiles).filter_map(move |col| {
        let n = histogram(mask, &g, col, row).iter().filter(|v| **v > 0).count() as u32;
        (n > limit).then_some((col as u32, row as u32, n))
    })).collect()
}

/// Tiles with too many surfaces: (column, row counted from the north, surfaces).
pub fn scan(w: &World) -> Vec<(u32, u32, u32)> {
    scan_over(w, w.meta.max_tile_surfaces.max(1) as usize)
}

/// Detailed scan of every tile over the surface limit, including the exact horizontal pixel runs
/// of the surfaces that would be removed under `opts`.
pub fn scan_detailed(w: &World, opts: &FixOptions) -> Vec<TileIssue> {
    let g = Grid::of(w);
    let limit = w.meta.max_tile_surfaces.max(1) as usize;
    let mask = &w.mask;
    let width = mask.width;
    let mut issues: Vec<TileIssue> = (0..g.tiles)
        .into_par_iter()
        .flat_map_iter(|row| {
            (0..g.tiles).filter_map(move |col| {
                let n = histogram(mask, &g, col, row);
                let mut surfaces: Vec<(u8, u32)> = (0..256usize)
                    .filter(|i| n[*i] > 0)
                    .map(|i| (i as u8, n[i]))
                    .collect();
                if surfaces.len() <= limit {
                    return None;
                }
                surfaces.sort_by_key(|&(l, c)| (std::cmp::Reverse(c), l));
                let (keep, excess_layers, _) = plan_tile(&n, limit, opts);
                let (x0, x1) = g.span(col, mask.width);
                let (y0, y1) = g.span(row, mask.height);
                let mut runs = Vec::new();
                let mut excess_pixels = 0u32;
                let (mut sx, mut sy) = (0.0f64, 0.0f64);
                for y in y0..y1 {
                    let row_slice = &mask.data[y * width..y * width + width];
                    let mut x = x0;
                    while x < x1 {
                        let l = row_slice[x];
                        if !keep[l as usize] {
                            let start = x;
                            while x < x1 && row_slice[x] == l {
                                x += 1;
                            }
                            let len = (x - start) as u32;
                            excess_pixels += len;
                            sx += ((start + x) as f64 * 0.5) * len as f64;
                            sy += (y as f64 + 0.5) * len as f64;
                            runs.push(PixelRun { y: y as u32, x0: start as u32, x1: x as u32, layer: l });
                        } else {
                            x += 1;
                        }
                    }
                }
                let focus_px = if excess_pixels > 0 {
                    [(sx / excess_pixels as f64) as f32, (sy / excess_pixels as f64) as f32]
                } else {
                    [(x0 + x1) as f32 * 0.5, (y0 + y1) as f32 * 0.5]
                };
                Some(TileIssue { col: col as u32, row: row as u32, surfaces, excess_layers, excess_pixels, runs, focus_px })
            })
        })
        .collect();
    issues.sort_by_key(|i| (i.row, i.col));
    issues
}

/// Replaces excess surfaces on tiles over the limit according to `opts`.
pub fn enforce_with(w: &mut World, opts: &FixOptions) -> FixReport {
    let g = Grid::of(w);
    let limit = opts.limit.unwrap_or(w.meta.max_tile_surfaces as usize).max(1);
    let no_spread = no_spread_table(&opts.no_spread);
    let mut tiles_fixed = 0usize;
    let mut pixels_changed = 0usize;

    match opts.scope {
        FixScope::SingleTile(col, row) => {
            if (col as i32) < g.tiles && (row as i32) < g.tiles {
                let n = histogram(&w.mask, &g, col as i32, row as i32);
                let (keep, excess, fallback) = plan_tile(&n, limit, opts);
                if !excess.is_empty() {
                    let (x0, x1) = g.span(col as i32, w.mask.width);
                    let (y0, y1) = g.span(row as i32, w.mask.height);
                    let c = replace_tile_pixels(&mut w.mask, x0, x1, y0, y1, &keep, &no_spread, fallback, opts.replace);
                    if c > 0 {
                        tiles_fixed = 1;
                        pixels_changed = c;
                    }
                }
            }
        }
        FixScope::AllOverLimit => {
            // Overlaps belong to two tiles, so fixing one can touch the next.
            for _ in 0..6 {
                let issues = scan_over(w, limit);
                if issues.is_empty() {
                    break;
                }
                let mut pass_changed = 0usize;
                for (col, row, _) in issues {
                    let n = histogram(&w.mask, &g, col as i32, row as i32);
                    let (keep, excess, fallback) = plan_tile(&n, limit, opts);
                    if excess.is_empty() {
                        continue;
                    }
                    let (x0, x1) = g.span(col as i32, w.mask.width);
                    let (y0, y1) = g.span(row as i32, w.mask.height);
                    let c = replace_tile_pixels(&mut w.mask, x0, x1, y0, y1, &keep, &no_spread, fallback, opts.replace);
                    if c > 0 {
                        tiles_fixed += 1;
                        pixels_changed += c;
                        pass_changed += c;
                    }
                }
                if pass_changed == 0 {
                    break;
                }
            }
        }
    }

    let remaining_over = count_over(w, limit);
    FixReport { tiles_fixed, pixels_changed, remaining_over }
}

/// Replaces the rarest surfaces of tiles over the limit with the tile's main surface. Returns
/// how many tiles had to change.
pub fn enforce(w: &mut World) -> usize {
    enforce_with(w, &FixOptions { replace: ReplaceMode::MostUsed, ..Default::default() }).tiles_fixed
}

/// What one texture tile holds, for showing it while painting.
#[derive(Clone, Debug, PartialEq)]
pub struct TileInfo {
    pub col: u32,
    /// Counted from the north, as the tile files are named.
    pub row: u32,
    /// The project's surface limit per tile.
    pub limit: usize,
    /// Surfaces on the tile, overlap included, most used first: `(layer, pixels)`.
    pub surfaces: Vec<(u8, u32)>,
    /// Mask pixels the tile covers, overlap included.
    pub total_px: u32,
    /// The tile in metres: `[x0, z0, x1, z1]`.
    pub bounds_m: [f32; 4],
    /// The tile with its overlap with the neighbours, which counts too: `[x0, z0, x1, z1]`.
    pub overlap_m: [f32; 4],
}

impl TileInfo {
    /// Whether the brush may paint `layer` here: it is on the tile already or there is room.
    pub fn allows(&self, layer: u8) -> bool {
        self.surfaces.iter().any(|s| s.0 == layer) || self.surfaces.len() < self.limit
    }
}

/// The tile `(column, row counted from the north)` under a point in metres, `None` off the map.
pub fn tile_at(w: &World, x: f32, z: f32) -> Option<(u32, u32)> {
    let size = w.meta.size_m();
    if !(0.0..size).contains(&x) || !(0.0..size).contains(&z) {
        return None;
    }
    let g = Grid::of(w);
    let px = x / size * w.mask.width as f32;
    let py = (size - z) / size * w.mask.height as f32;
    let col = ((px / g.step).floor() as i32).clamp(0, g.tiles - 1);
    let row = ((py / g.step).floor() as i32).clamp(0, g.tiles - 1);
    Some((col as u32, row as u32))
}

/// The surfaces of one tile, counted the way the check and the paint guard count them.
pub fn tile_info(w: &World, col: u32, row: u32) -> TileInfo {
    let g = Grid::of(w);
    let mask = &w.mask;
    let n = histogram(mask, &g, col as i32, row as i32);
    let mut surfaces: Vec<(u8, u32)> = (0..256usize).filter(|i| n[*i] > 0).map(|i| (i as u8, n[i])).collect();
    surfaces.sort_by_key(|&(l, c)| (std::cmp::Reverse(c), l));
    let total_px = surfaces.iter().map(|s| s.1).sum();
    let size = w.meta.size_m();
    let (mx, my) = (size / mask.width.max(1) as f32, size / mask.height.max(1) as f32);
    let step = g.step * mx;
    let (x0, x1) = g.span(col as i32, mask.width);
    let (y0, y1) = g.span(row as i32, mask.height);
    TileInfo {
        col,
        row,
        limit: w.meta.max_tile_surfaces.max(1) as usize,
        surfaces,
        total_px,
        bounds_m: [col as f32 * step, size - (row + 1) as f32 * step, ((col + 1) as f32 * step).min(size), size - row as f32 * step],
        overlap_m: [x0 as f32 * mx, size - y1 as f32 * my, x1 as f32 * mx, size - y0 as f32 * my],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    #[test]
    fn tile_info_matches_the_check() {
        let mut w = world();
        let width = w.mask.width;
        // Three surfaces in the north-west corner, over the limit of 2.
        for x in 4..8 { w.mask.data[3 * width + x] = 1; }
        w.mask.data[9 * width + 9] = 2;
        let size = w.meta.size_m();
        let (col, row) = tile_at(&w, 1.0, size - 1.0).unwrap();
        assert_eq!((col, row), (0, 0), "row 0 is the north");
        let info = tile_info(&w, col, row);
        let scan = scan(&w);
        assert_eq!(scan, vec![(0, 0, 3)]);
        assert_eq!(info.surfaces.len(), 3);
        assert_eq!(info.surfaces[0].0, 0);
        assert_eq!(info.surfaces[1], (1, 4));
        assert!(info.allows(1));
        assert!(!info.allows(5));
        assert!(info.bounds_m[3] == size && info.bounds_m[0] == 0.0);
        assert!(info.overlap_m[2] >= info.bounds_m[2]);
        assert_eq!(tile_at(&w, -1.0, 5.0), None);
        assert_eq!(tile_at(&w, 5.0, size), None);
        let last = w.meta.tiles() - 1;
        assert_eq!(tile_at(&w, size - 0.5, 0.5), Some((last, last)));
        assert!(tile_info(&w, last, last).allows(7));
    }

    fn world() -> World {
        let mut w = World::new(WorldMeta::new("A", 256, 8.0), 0.0);
        w.meta.max_tile_surfaces = 2;
        w
    }

    #[test]
    fn guard_stops_a_third_surface_on_a_tile() {
        let mut w = world();
        w.mask.data[0] = 1;
        let mut g = TileGuard::new(&w);
        assert!(g.allow(&w.mask, 1, 1, 1));
        assert!(!g.allow(&w.mask, 1, 1, 2));
        assert!(g.allow(&w.mask, w.mask.width - 2, w.mask.height - 2, 3));
    }

    #[test]
    fn enforcing_removes_the_rarest_surfaces() {
        let mut w = world();
        for i in 0..50 { w.mask.data[i] = 1; }
        w.mask.data[60] = 2;
        assert_eq!(scan(&w).len(), 1);
        assert_eq!(enforce(&mut w), 1);
        assert!(scan(&w).is_empty());
        assert_eq!(w.mask.data[60], 0);
        assert_eq!(w.mask.data[10], 1);
    }

    #[test]
    fn scan_detailed_reports_excess_pixel_runs_and_respects_protection() {
        let mut w = world();
        // Tile (0, 0): mostly layer 0, 50 pixels of layer 1, 3 pixels of layer 2 at (10..13, 5).
        for i in 0..50 { w.mask.data[i] = 1; }
        let width = w.mask.width;
        for x in 10..13 { w.mask.data[5 * width + x] = 2; }

        let default_issues = scan_detailed(&w, &FixOptions::default());
        assert_eq!(default_issues.len(), 1);
        assert_eq!(default_issues[0].excess_layers, vec![2]);
        assert_eq!(default_issues[0].excess_pixels, 3);
        assert_eq!(default_issues[0].runs, vec![PixelRun { y: 5, x0: 10, x1: 13, layer: 2 }]);

        // Protecting layer 2 makes layer 1 the excess surface instead.
        let opts = FixOptions { protected: vec![2], ..Default::default() };
        let protected_issues = scan_detailed(&w, &opts);
        assert_eq!(protected_issues[0].excess_layers, vec![1]);
        assert_eq!(protected_issues[0].excess_pixels, 50);
    }

    #[test]
    fn nearest_replace_fills_removed_speck_from_its_surroundings() {
        let mut w = world();
        let width = w.mask.width;
        // Layer 0 dominates the tile, a patch of layer 1 covers (10..30, 10..30),
        // and a 2x2 speck of layer 2 sits inside the layer 1 patch at (18..20, 18..20).
        for y in 10..30 {
            for x in 10..30 {
                w.mask.data[y * width + x] = 1;
            }
        }
        for y in 18..20 {
            for x in 18..20 {
                w.mask.data[y * width + x] = 2;
            }
        }
        let report = enforce_with(&mut w, &FixOptions { replace: ReplaceMode::Nearest, ..Default::default() });
        assert_eq!(report.tiles_fixed, 1);
        assert_eq!(report.pixels_changed, 4);
        assert_eq!(report.remaining_over, 0);
        // Nearest mode absorbs the speck into surrounding layer 1, not the distant dominant layer 0.
        assert_eq!(w.mask.data[18 * width + 18], 1);
        assert_eq!(w.mask.data[19 * width + 19], 1);
    }

    #[test]
    fn protected_and_chosen_layer_and_single_tile_scope_work() {
        let mut w = world();
        let width = w.mask.width;
        // Put 3 surfaces on tile (0, 0) and on the far corner tile.
        for x in 0..40 { w.mask.data[x] = 1; }
        w.mask.data[5 * width + 5] = 2;
        let last = w.mask.data.len() - 1;
        for i in 0..40 { w.mask.data[last - i] = 1; }
        w.mask.data[last - width * 5] = 2;
        assert_eq!(scan(&w).len(), 2);

        // Fix only tile (0, 0), replacing removed surface with layer 3 (which stays within limit=2).
        let opts = FixOptions {
            replace: ReplaceMode::Layer(3),
            first: vec![],
            second: vec![],
            protected: vec![2],
            remove_first: vec![],
            no_spread: vec![],
            limit: None,
            scope: FixScope::SingleTile(0, 0),
        };
        let r = enforce_with(&mut w, &opts);
        assert_eq!(r.tiles_fixed, 1);
        assert_eq!(r.remaining_over, 1, "far tile was left untouched");
        // On tile (0, 0), layer 2 was protected and layer 3 became the replacement, so layer 2 stayed.
        assert_eq!(w.mask.data[5 * width + 5], 2);
        assert_eq!(w.mask.data[0], 3);
    }

    #[test]
    fn a_surface_one_tile_lost_thins_out_on_the_next() {
        let mut w = World::new(WorldMeta::new("t", 256, 10.0), 10.0);
        w.mask = MaskMap::new(1024, 1024, 0);
        w.meta.max_tile_surfaces = 2;
        let g = Grid::of(&w);
        let edge = g.span(0, 1024).1;
        assert!(g.tiles > 1 && edge < 1000, "{g:?}");
        for y in 0..1024 {
            for x in 0..1024 {
                // Stripes of 1 everywhere, and more of 2 from the second tile on.
                w.mask.data[y * 1024 + x] = if x % 4 == 0 { 1 } else if x > edge && x % 4 == 1 || x > edge && x % 8 == 2 { 2 } else { 0 };
            }
        }
        let painted = w.mask.data.clone();
        enforce_with(&mut w, &FixOptions { protected: vec![0], ..Default::default() });
        soften(&mut w, &painted, 200.0, 1, |_, _| Some(0));
        assert_eq!(count_over(&w, 2), 0);
        let ends: Vec<usize> = (0..1024).map(|y| (0..1024).filter(|x| w.mask.data[y * 1024 + x] == 1).max().unwrap_or(0)).collect();
        assert!(w.mask.data.iter().any(|v| *v == 1), "it stays away from the edge");
        let (a, b) = (ends.iter().min().unwrap(), ends.iter().max().unwrap());
        assert!(b - a > 20, "a ragged end: {a}..{b}");
    }

    #[test]
    fn soften_breaks_straight_edge_even_when_base_returns_the_dropped_surface() {
        let mut w = World::new(WorldMeta::new("t", 256, 10.0), 10.0);
        w.mask = MaskMap::new(1024, 1024, 0);
        w.meta.max_tile_surfaces = 2;
        let g = Grid::of(&w);
        let edge = g.span(0, 1024).1;
        assert!(g.tiles > 1 && edge < 1000, "{g:?}");
        for y in 0..1024 {
            for x in 0..1024 {
                // Layer 1 (e.g. snow, the biome's own base) on both tiles; layer 2 dominates tile 1 so layer 1 is dropped there.
                w.mask.data[y * 1024 + x] = if x % 4 == 0 { 1 } else if x > edge && (x % 4 == 1 || x % 8 == 2) { 2 } else { 0 };
            }
        }
        let painted = w.mask.data.clone();
        enforce_with(&mut w, &FixOptions { protected: vec![0], ..Default::default() });
        // Base returns layer 1 itself (as happened for a biome's main surface like snow).
        soften(&mut w, &painted, 200.0, 1, |_, _| Some(1));
        assert_eq!(count_over(&w, 2), 0);
        let ends: Vec<usize> = (0..1024).map(|y| (0..1024).filter(|x| w.mask.data[y * 1024 + x] == 1).max().unwrap_or(0)).collect();
        assert!(w.mask.data.iter().any(|v| *v == 1), "it stays away from the edge");
        let (a, b) = (ends.iter().min().unwrap(), ends.iter().max().unwrap());
        assert!(b - a > 20, "a ragged end even for a biome base: {a}..{b}");
    }

    #[test]
    fn second_tier_beats_protected_and_explicit_limit_leaves_free_slots() {
        let mut w = world();
        w.meta.max_tile_surfaces = 6;
        let width = w.mask.width;
        // 5 surfaces on tile (0, 0): 0 (dominant), 1 (water), 2 (biome base, rare), 3 (forest floor, common), 4 (detail).
        for x in 0..40 { w.mask.data[x] = 3; }
        for x in 0..20 { w.mask.data[width + x] = 4; }
        w.mask.data[2 * width] = 1;
        w.mask.data[2 * width + 1] = 2;
        let report = enforce_with(&mut w, &FixOptions {
            first: vec![1],
            second: vec![2],
            protected: vec![3],
            limit: Some(3),
            ..Default::default()
        });
        assert_eq!(report.remaining_over, 0);
        assert_eq!(count_over(&w, 3), 0);
        // Layers 1 (first), 2 (second) and 3 (protected) stay; 0 and 4 are dropped even though 0 was dominant.
        assert!(w.mask.data.contains(&1));
        assert!(w.mask.data.contains(&2));
        assert!(w.mask.data.contains(&3));
        assert!(!w.mask.data.contains(&4));
    }

    #[test]
    fn soften_within_borrows_neighbour_surface_when_tiles_share_none() {
        let mut w = World::new(WorldMeta::new("t", 256, 10.0), 10.0);
        w.mask = MaskMap::new(1024, 1024, 1);
        w.meta.max_tile_surfaces = 6;
        let g = Grid::of(&w);
        let edge = g.span(0, 1024).1;
        assert!(g.tiles > 1 && edge < 1000, "{g:?}");
        // Tile 0 has only snow (1). Tile 1 originally had snow (1) + grass (0) + gravel (2).
        for y in 0..1024 {
            for x in edge..1024 {
                w.mask.data[y * 1024 + x] = if x < edge + 80 { 1 } else if x % 3 == 0 { 2 } else { 0 };
            }
        }
        let painted = w.mask.data.clone();
        // Enforce budget 2: tile 1 drops snow (1) and keeps grass (0) + gravel (2), leaving a straight edge against tile 0 (only snow).
        enforce_with(&mut w, &FixOptions { protected: vec![0, 2], limit: Some(2), ..Default::default() });
        soften_within(&mut w, &painted, 200.0, 1, 2, |_, _| Some(1));
        assert_eq!(count_over(&w, 2), 0, "borrowing never exceeds the budget");
        let ends: Vec<usize> = (0..1024).map(|y| (0..1024).filter(|x| w.mask.data[y * 1024 + x] == 1).max().unwrap_or(0)).collect();
        let (a, b) = (ends.iter().min().unwrap(), ends.iter().max().unwrap());
        assert!(b - a > 20, "seam between disjoint tiles becomes ragged: {a}..{b}");
    }

    #[test]
    fn no_spread_keeps_forest_floor_without_expanding_onto_removed_pixels() {
        let mut w = world();
        w.meta.max_tile_surfaces = 2;
        let width = w.mask.width;
        // Tile has 3 surfaces: 0 = grass (far right), 1 = forest floor (left), 2 = removed meadow (middle, right next to forest floor).
        for y in 0..32 {
            for x in 0..32 {
                w.mask.data[y * width + x] = if x < 10 { 1 } else if x < 24 { 2 } else { 0 };
            }
        }
        let forest_before = w.mask.data.iter().filter(|&&v| v == 1).count();
        let report = enforce_with(&mut w, &FixOptions {
            second: vec![0, 1],
            no_spread: vec![1],
            limit: Some(2),
            ..Default::default()
        });
        assert_eq!(report.remaining_over, 0);
        assert!(!w.mask.data.contains(&2), "excess meadow removed");
        let forest_after = w.mask.data.iter().filter(|&&v| v == 1).count();
        assert_eq!(forest_after, forest_before, "forest floor stays under trees and never expands onto removed meadow");
    }
}
