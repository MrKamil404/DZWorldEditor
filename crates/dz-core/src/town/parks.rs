//! Green places inside towns: parks with paths, benches and old trees, and plots no one built on,
//! grown over with bushes and young trees.
//!
//! In real towns 12 to 22 of every 100 m² lie more than 35 m from any house: parks, meadows by
//! a stream and land that was cleared and never built on again. Parks stand by a street, with
//! two paths that cross at a monument or a fountain, benches along them and a row of old trees
//! round the edge.
use super::data::{monuments, path};
use super::estates::Ground;
use super::plots::{Builder, Solids};
use super::streets::length;
use super::yards::{face_out, Yard, FRUIT, SHADE};
use crate::footprint::{Footprint, Point};
use crate::library::{FenceGen, FenceOpening, OpeningKind};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;

const WILD: [&str; 6] = ["b_prunusspinosa_1s", "b_corylusavellana_1f", "b_sambucusnigra_1s", "b_rosacanina_2s", "t_betulapendula_2s", "t_fraxinusexcelsior_2s"];
const GRAVES: [&str; 7] = [
    "cemetery_grave1", "cemetery_grave2", "cemetery_tombstone1", "cemetery_tombstone6",
    "cemetery_smallcross", "cemetery_fence1", "cemetery_fence2",
];

impl Builder<'_> {
    pub fn place_parks(&mut self, rng: &mut StdRng) {
        let mut there: Vec<Point> = Vec::new();
        for n in 0..self.g.services.parks {
            // The first one near the middle, the others further out.
            let out = if n == 0 { 0.3 } else { rng.gen_range(0.45..0.8) };
            for shrink in [1.0f32, 0.8, 0.62] {
                let (wide, deep) = (rng.gen_range(52.0..78.0f32) * shrink, rng.gen_range(44.0..66.0f32) * shrink);
                let spots = self.grounds(wide, deep, out, 9.0, |k| (self.road_kind(k) < 2).then_some(0.0), rng);
                // Not two of them in one part of the place.
                let far = |f: &Footprint| there.iter().all(|q| (q[0] - f.centre[0]).hypot(q[1] - f.centre[1]) > self.area.radius * 0.6);
                if let Some(&(.., foot)) = spots.iter().find(|s| far(&s.4)).or(spots.first()) {
                    there.push(foot.centre);
                    self.park(&Ground { foot, mirror: 1.0 }, rng);
                    self.kept.push(foot.grown(0.8));
                    self.free.push(foot.grown(0.8));
                    self.greens.push(foot);
                    break;
                }
            }
        }
    }

    fn park(&mut self, g: &Ground, rng: &mut StdRng) {
        let [hx, hy] = g.foot.half;
        let (wide, deep) = (hx * 2.0, hy * 2.0);
        let yard = Yard::open(&g.foot);
        let mid = [wide * rng.gen_range(0.42..0.58), deep * rng.gen_range(0.45..0.6)];
        // What the paths lead to, looking at the street.
        let stands = *monuments(self.g.region).choose(rng).unwrap();
        let round = if self.set(stands, &yard, g.at(mid[0], mid[1]), g.towards(0.0, -1.0), 0.0, 0.5, rng) {
            self.site.solids.near(&Footprint::new(g.at(mid[0], mid[1]), 0.0, [0.3, 0.3]), 0.1).map(|f| f.half[0].max(f.half[1])).fold(1.5f32, f32::max) + 1.0
        } else { 1.5 };
        let kinds = [*SHADE.choose(rng).unwrap(), *SHADE.choose(rng).unwrap()];
        // From the street to the back and from side to side; the ends lie where they like.
        let ends = [[mid[0] + rng.gen_range(-6.0..6.0), 0.4], [mid[0] + rng.gen_range(-14.0..14.0), deep - 0.6], [0.6, mid[1] + rng.gen_range(-9.0..9.0)], [wide - 0.6, mid[1] + rng.gen_range(-9.0..9.0)]];
        let panels = self.model(path("path_panels_damaged"));
        for (k, end) in ends.into_iter().enumerate() {
            let long = (end[0] - mid[0]).hypot(end[1] - mid[1]).max(0.1);
            let dir = [(end[0] - mid[0]) / long, (end[1] - mid[1]) / long];
            let at = |t: f32, off: f32| g.at(mid[0] + dir[0] * t - dir[1] * off, mid[1] + dir[1] * t + dir[0] * off);
            if let Some(m) = panels.as_ref().filter(|_| k != 1 || rng.gen_bool(0.7)) {
                self.panels(m, &[at(round, 0.0), at(long, 0.0)]);
            }
            let mut t = round + rng.gen_range(2.0..4.0);
            let mut side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
            while t < long - 3.0 {
                // A bench beside the path, now and then with a bin, and trees behind them.
                let look = [dir[1] * side, -dir[0] * side];
                if self.set("misc_bench2", &yard, at(t, side * 2.0), g.towards(look[0], look[1]), 0.0, 0.2, rng) && rng.gen_bool(0.35) {
                    self.set("garbage_bin", &yard, at(t + 1.9, side * 2.0), g.towards(look[0], look[1]), 0.0, 0.05, rng);
                }
                if rng.gen_bool(0.5) {
                    self.plant(kinds[0], at(t + rng.gen_range(3.0..5.0), side * rng.gen_range(4.5..6.5)), 5.0, Some(&yard.outline), rng);
                }
                side = -side;
                t += rng.gen_range(6.0..10.0);
            }
        }
        // Old trees round the edge, open towards the street, and a few on the lawns. Their crowns
        // are wide: between them the lawns and the paths get some sun.
        for (a, b) in [([3.0, 3.0], [3.0, deep - 3.0]), ([3.0, deep - 3.0], [wide - 3.0, deep - 3.0]), ([wide - 3.0, deep - 3.0], [wide - 3.0, 3.0]), ([3.0, 3.0], [wide - 3.0, 3.0])] {
            let long = f32::hypot(b[0] - a[0], b[1] - a[1]);
            let share = if a[1] == b[1] && a[1] < 5.0 { 0.4 } else { 0.8 };
            let mut t = rng.gen_range(0.0..5.0);
            while t < long {
                if rng.gen_bool(share) {
                    let k = t / long;
                    let p = g.at(a[0] + (b[0] - a[0]) * k + rng.gen_range(-0.8..0.8), a[1] + (b[1] - a[1]) * k + rng.gen_range(-0.8..0.8));
                    self.plant(kinds[0], p, 5.0, Some(&yard.outline), rng);
                }
                t += rng.gen_range(11.0..17.0);
            }
        }
        for _ in 0..(wide * deep / 700.0) as usize {
            self.plant(kinds[1], g.at(rng.gen_range(5.0..wide - 5.0), rng.gen_range(5.0..deep - 5.0)), 6.0, Some(&yard.outline), rng);
        }
    }

    /// Standalone cemeteries placed toward the edge of the settlement, matching real Chernarus
    /// and Livonia sizes (~34-44 m), walled with `wall_cgry_5` + `wall_gate_cgry` and filled with
    /// aligned grave rows following [`crate::landscape::GridAreaGen::cemetery`].
    pub fn place_cemeteries(&mut self, rng: &mut StdRng) {
        if self.g.services.cemeteries == 0 {
            return;
        }
        let mut there: Vec<Point> = Vec::new();
        for _ in 0..self.g.services.cemeteries {
            let out = rng.gen_range(0.55..0.88f32);
            for shrink in [1.0f32, 0.82, 0.68] {
                let (wide, deep) = (rng.gen_range(34.0..46.0f32) * shrink, rng.gen_range(32.0..44.0f32) * shrink);
                let spots = self.grounds(wide, deep, out, 9.0, |_| Some(0.0), rng);
                let far = |f: &Footprint| there.iter().all(|q| (q[0] - f.centre[0]).hypot(q[1] - f.centre[1]) > self.area.radius * 0.5);
                if let Some(&(.., foot)) = spots.iter().find(|s| far(&s.4)).or(spots.first()) {
                    there.push(foot.centre);
                    self.cemetery(&Ground { foot, mirror: 1.0 }, rng);
                    self.kept.push(foot.grown(0.8));
                    self.free.push(foot.grown(0.8));
                    self.greens.push(foot);
                    break;
                }
            }
        }
    }

    fn cemetery(&mut self, g: &Ground, rng: &mut StdRng) {
        let [hx, hy] = g.foot.half;
        let (wide, deep) = (hx * 2.0, hy * 2.0);
        let yard = Yard::open(&g.foot);
        let away = g.towards(0.0, 1.0);

        // Central entrance path from front gate towards a calvary cross or small chapel.
        let gate_x = wide * 0.5;
        let focal_y = deep * rng.gen_range(0.58..0.74);
        if let Some(m) = self.model(path("path_panels_damaged")) {
            self.panels(&m, &[g.at(gate_x, 0.8), g.at(gate_x, focal_y - 3.0)]);
        }
        self.free.push(g.part([gate_x - 2.0, gate_x + 2.0], [0.0, focal_y]));
        let has_chapel = wide > 30.0 && deep > 30.0 && rng.gen_bool(0.45)
            && self.set("chapel", &yard, g.at(gate_x, focal_y + 2.0), away + std::f32::consts::PI, 0.0, 1.0, rng);
        if !has_chapel {
            self.set("misc_calvary1", &yard, g.at(gate_x, focal_y), away + std::f32::consts::PI, 0.0, 0.6, rng);
        }
        // Waste container outside/inside gate (Livonia pattern) and caretaker shed in back corner.
        let bin_side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        self.set("garbage_container2_closed", &yard, g.at(gate_x + bin_side * 5.2, 2.2), away, 0.0, 0.2, rng);
        if rng.gen_bool(0.55) {
            let corner_x = if bin_side > 0.0 { 4.0 } else { wide - 4.0 };
            self.set("shed_m3", &yard, g.at(corner_x, deep - 3.6), away + std::f32::consts::PI, 0.0, 0.5, rng);
        }

        // Fill aligned grave rows & bench aisles matching GridAreaGen::cemetery().
        let outline = g.foot.corners().to_vec();
        self.fill_cemetery_grid(&outline, &g.foot, away, rng);

        // Old shade trees around the perimeter + fallen leaf patches.
        let tree = *SHADE.choose(rng).unwrap();
        for (a, b) in [([2.8, 2.8], [2.8, deep - 2.8]), ([2.8, deep - 2.8], [wide - 2.8, deep - 2.8]), ([wide - 2.8, deep - 2.8], [wide - 2.8, 2.8])] {
            let long = f32::hypot(b[0] - a[0], b[1] - a[1]);
            let mut t = rng.gen_range(2.0..6.0);
            while t < long - 2.0 {
                let k = t / long;
                let p = g.at(a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k);
                self.plant(tree, p, 2.6, Some(&outline), rng);
                t += rng.gen_range(9.0..14.0);
            }
        }
        if wide > 6.5 && deep > 6.5 {
            for _ in 0..8 {
                let p = g.at(rng.gen_range(3.0..wide - 3.0), rng.gen_range(3.0..deep - 3.0));
                self.litter(if rng.gen_bool(0.5) { "l_plane" } else { "l_long_pile_a" }, p, rng.gen_range(0.0..std::f32::consts::TAU));
            }
        }

        // Wall around the cemetery using `wall_cgry_5` + `wall_gate_cgry` (falling back to plots fence if unavailable).
        let wall_path = if self.model(path("wall_cgry_5")).is_some() {
            path("wall_cgry_5").to_string()
        } else {
            self.g.plots.fences.first().map(|f| f.model.clone()).unwrap_or_default()
        };
        if !wall_path.is_empty() {
            let gate_path = if self.model(path("wall_gate_cgry")).is_some() { path("wall_gate_cgry") } else { "" };
            let mut ring = vec![g.at(0.5, 0.5), g.at(wide - 0.5, 0.5), g.at(wide - 0.5, deep - 0.5), g.at(0.5, deep - 0.5), g.at(0.5, 0.5)];
            let front_len = wide - 1.0;
            let mut openings = Vec::new();
            let mut gate = FenceOpening { gate: true, at: front_len * 0.5, model: gate_path.to_string(), ..Default::default() };
            if gate_path.is_empty() {
                gate.set_kind(OpeningKind::Gap, false);
                gate.width = 3.2;
            }
            openings.push(gate);
            let total = length(&ring);
            let dmg_share = self.g.plots.fence_damage.clamp(0.0, 0.6);
            if dmg_share > 0.0 {
                let mut s = 5.0;
                while s < total - 5.0 {
                    if (s - front_len * 0.5).abs() > 4.5 && rng.gen::<f32>() < dmg_share {
                        let mut d = FenceOpening { at: s, width: 0.0, ..Default::default() };
                        d.set_kind(OpeningKind::Damaged, false);
                        openings.push(d);
                    }
                    s += 5.0;
                }
            }
            face_out(&mut ring, &mut openings);
            let fg = FenceGen { model: wall_path, join_corners: true, follow_slope: true, fill_with_shorter: true, openings, seed: rng.gen(), ..Default::default() };
            let mut pieces = Solids::default();
            self.lay_fence_with_open(&ring, &fg, &[gate_path], Some(&outline), Some(g.foot.centre), self.g.plots.open_gates, &mut pieces, rng);
        }
    }

    /// Places aligned grave rows with aisles and benches inside `outline`, mirroring the spacing
    /// and naturalization parameters of [`crate::landscape::GridAreaGen::cemetery`].
    pub fn fill_cemetery_grid(&mut self, outline: &[Point], frame: &Footprint, towards: f32, rng: &mut StdRng) {
        let cfg = crate::landscape::GridAreaGen::cemetery();
        let [hx, hy] = frame.half;
        let margin = cfg.margin.max(2.0);
        if hx * 2.0 < margin * 2.0 + 3.0 || hy * 2.0 < margin * 2.0 + 3.0 {
            return;
        }
        let mut y = -hy + margin;
        let y_end = hy - margin;
        let mut row_idx = 0u32;
        while y <= y_end {
            let mut x = -hx + margin;
            let x_end = hx - margin;
            while x <= x_end {
                if rng.gen::<f32>() >= cfg.missing {
                    let gx = x + rng.gen_range(-cfg.jitter..cfg.jitter);
                    let gy = y + rng.gen_range(-cfg.jitter..cfg.jitter);
                    let p = frame.at(gx, gy);
                    if crate::shapes::point_in_polygon(outline, p[0], p[1]) {
                        let name = *GRAVES.choose(rng).unwrap();
                        if let Some(m) = self.model(path(name)) {
                            let (o, f) = self.pose(&m, 0, p, towards, rng.gen_range(-cfg.yaw_jitter..cfg.yaw_jitter));
                            let inside = f.corners().iter().all(|c| crate::shapes::point_in_polygon(outline, c[0], c[1]));
                            if inside && !self.site.solids.hit(&f, 0.2) && !self.free.hit(&f, 0.2) && self.off_roads(&f, 1.0) {
                                self.put(o, f);
                            }
                        }
                    }
                }
                x += cfg.col_spacing;
            }
            row_idx += 1;
            y += cfg.row_spacing;
            if cfg.aisle_every > 0 && row_idx % cfg.aisle_every == 0 {
                let aisle_y = y + cfg.aisle_width * 0.35;
                if aisle_y < y_end - 1.0 {
                    let bench_x = rng.gen_range((-hx + margin + 2.0).min(0.0)..=(hx - margin - 2.0).max(0.0));
                    let bp = frame.at(bench_x, aisle_y);
                    if crate::shapes::point_in_polygon(outline, bp[0], bp[1]) {
                        let yard = Yard::open(frame);
                        self.set("misc_bench1", &yard, bp, towards, rng.gen_range(-5.0..5.0), 0.3, rng);
                    }
                }
                y += cfg.aisle_width;
            }
        }
    }

    /// Bushes and trees on the plots that were left empty, thicker towards their middle. Of an
    /// old garden a few fruit trees are left.
    pub fn grow_over(&mut self, rng: &mut StdRng) {
        for (street, side, [t0, t1], deep) in std::mem::take(&mut self.empties) {
            let kinds = [*WILD.choose(rng).unwrap(), *WILD.choose(rng).unwrap(), *WILD.choose(rng).unwrap()];
            let old = *FRUIT.choose(rng).unwrap();
            let mid = (t0 + t1) * 0.5;
            for _ in 0..((t1 - t0) * deep / 38.0) as usize {
                let t = mid + (t1 - t0) * 0.5 * (rng.gen_range(-1.0f32..1.0) + rng.gen_range(-1.0f32..1.0)) * 0.6;
                let near = self.edge(street, t.clamp(0.0, self.lengths[street]));
                let p = self.at(street, side, t, near + 2.0 + deep * rng.gen::<f32>()).0;
                if self.in_a_plot(p) {
                    continue;
                }
                let name = if rng.gen_bool(0.15) { old } else { *kinds.choose(rng).unwrap() };
                self.plant(name, p, if name.starts_with("b_") { 0.8 } else { 2.2 }, None, rng);
            }
        }
    }

    fn in_a_plot(&self, p: Point) -> bool {
        let f = Footprint::new(p, 0.0, [0.5, 0.5]);
        self.kept.iter().any(|k| k.gap(&f) < 0.5) || self.lots.iter().any(|l| l.foot.gap(&f) < 1.0)
            || self.plots.iter().any(|q| crate::shapes::point_in_polygon(&q.outline, p[0], p[1]))
            || self.tracks.iter().any(|(_, t)| crate::shapes::point_in_polygon(t, p[0], p[1]))
            || self.gardens.iter().any(|g| g.foot.gap(&f) < 0.5)
    }
}
