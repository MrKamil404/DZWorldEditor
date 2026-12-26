//! The water round a place: the sea, the rivers and lakes of the map's generators, and the water
//! models of the game.
//!
//! What a generator made is known by its outline, so houses can come close to its banks and a
//! bridge starts where the water does. Of other water only the boxes of its models are known,
//! which on the game's own river pieces cover the banks as well.
use crate::footprint::{to_segment, Point};
use crate::model_info::ModelDb;
use crate::objects::FLAG_ABSOLUTE;
use crate::world::World;

/// Metres between two samples.
const CELL: f32 = 2.0;
/// Metres beside a river or lake nothing is built on.
const BANK: f32 = 4.0;

/// The height of the water, and whether the cell lies in it or only near it.
#[derive(Clone, Copy)]
enum Cell {
    Dry,
    Bank,
    Wet(f32),
}

pub(super) struct Water {
    origin: Point,
    side: usize,
    /// Empty when there is no inland water near.
    cells: Vec<Cell>,
    sea: f32,
}

impl Water {
    /// The water within `reach` metres of `centre`.
    pub fn read(w: &World, db: &ModelDb, centre: Point, reach: f32) -> Self {
        let side = (reach * 2.0 / CELL).ceil() as usize + 1;
        let mut out = Self { origin: [centre[0] - reach, centre[1] - reach], side, cells: Vec::new(), sea: w.meta.sea_level };
        for c in w.generators.iter().flat_map(|g| &g.courses) {
            for k in 0..c.points.len().saturating_sub(1) {
                let (Some(&[h0, h1]), Some(&[l0, l1])) = (c.half.get(k..k + 2), c.level.get(k..k + 2)) else { continue };
                let (p, q) = (c.points[k], c.points[k + 1]);
                let r = h0.max(h1) + BANK;
                out.fill([p[0].min(q[0]) - r, p[1].min(q[1]) - r, p[0].max(q[0]) + r, p[1].max(q[1]) + r], |x| {
                    let (d, t) = to_segment(x, p, q);
                    let half = h0 + (h1 - h0) * t;
                    if d <= half { Cell::Wet(l0 + (l1 - l0) * t) } else if d <= half + BANK { Cell::Bank } else { Cell::Dry }
                });
            }
        }
        for p in w.generators.iter().flat_map(|g| &g.ponds).filter(|p| p.points.len() > 2) {
            // The outline runs under the banks, so the water is no higher than the ground there.
            let level = p.points.iter().map(|q| w.height.sample(q[0], q[1])).fold(f32::MAX, f32::min);
            let inside = |x: Point| crate::shapes::point_in_polygon(&p.points, x[0], x[1]) && !p.holes.iter().any(|h| h.len() > 2 && crate::shapes::point_in_polygon(h, x[0], x[1]));
            out.fill(bounds(&p.points), |x| if inside(x) { Cell::Wet(level) } else { Cell::Dry });
        }
        for (_, o) in w.objects.iter() {
            let path = w.objects.model_path(o);
            if !crate::objects::is_water_model(path) {
                continue;
            }
            let info = db.get(path);
            if !info.known {
                continue;
            }
            let f = crate::footprint::Footprint::of(o, &info);
            let up = if o.flags & FLAG_ABSOLUTE == 0 { w.height.sample(o.x, o.z) } else { 0.0 };
            let level = up + o.elevation + info.max[1] * o.scale;
            out.fill(bounds(&f.corners()), |x| if f.contains(x) { Cell::Wet(level) } else { Cell::Dry });
        }
        out
    }

    /// Marks the cells of a box ([x0, z0, x1, z1]) with what `what` says of them. Water stays
    /// water, at the highest level it was given.
    fn fill(&mut self, b: [f32; 4], what: impl Fn(Point) -> Cell) {
        let at = |v: f32, k: usize| (v - self.origin[k]) / CELL;
        let last = self.side as f32 - 1.0;
        let (x0, z0, x1, z1) = (at(b[0], 0).floor().max(0.0), at(b[1], 1).floor().max(0.0), at(b[2], 0).ceil().min(last), at(b[3], 1).ceil().min(last));
        if x0 > x1 || z0 > z1 {
            return;
        }
        if self.cells.is_empty() {
            self.cells = vec![Cell::Dry; self.side * self.side];
        }
        for j in z0 as usize..=z1 as usize {
            for i in x0 as usize..=x1 as usize {
                let new = what([self.origin[0] + i as f32 * CELL, self.origin[1] + j as f32 * CELL]);
                let old = &mut self.cells[j * self.side + i];
                *old = match (*old, new) {
                    (Cell::Wet(a), Cell::Wet(b)) => Cell::Wet(a.max(b)),
                    (Cell::Wet(a), _) | (_, Cell::Wet(a)) => Cell::Wet(a),
                    (Cell::Bank, _) | (_, Cell::Bank) => Cell::Bank,
                    _ => Cell::Dry,
                };
            }
        }
    }

    fn cell(&self, p: Point) -> Cell {
        let (i, j) = (((p[0] - self.origin[0]) / CELL).round(), ((p[1] - self.origin[1]) / CELL).round());
        if self.cells.is_empty() || i < 0.0 || j < 0.0 || i >= self.side as f32 || j >= self.side as f32 {
            return Cell::Dry;
        }
        self.cells[j as usize * self.side + i as usize]
    }

    /// Whether a point lies in a river or lake or right beside it.
    pub fn near(&self, p: Point) -> bool {
        !matches!(self.cell(p), Cell::Dry)
    }

    /// The height of the water at a point, the sea included; `None` on land.
    pub fn level(&self, w: &World, p: Point) -> Option<f32> {
        match self.cell(p) {
            Cell::Wet(l) => Some(l),
            _ => (w.height.sample(p[0], p[1]) <= self.sea).then_some(self.sea),
        }
    }
}

fn bounds(points: &[Point]) -> [f32; 4] {
    points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}
