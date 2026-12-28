//! What belongs in front of and behind public buildings.
//!
//! From how such places are laid out in towns of Poland, Russia and the Czech Republic, with the
//! models that stand round the same buildings on Chernarus and Livonia:
//! - a town hall has a paved forecourt with flags, benches along the way to the door, trees in
//!   grates and a notice board, and no fence;
//! - a hospital has benches at the door, an ambulance at a way in of its own and its bins at the
//!   back; behind a big one lies a yard with a drive along the wall, where its cars stand, and
//!   beyond that a green with a path between benches, or the camp of the last days: tents side by
//!   side, garages with ambulances before them, a pit for the dead, and army lorries by the kerb;
//! - a fire station has a clear apron before its doors, a training yard and tyres at the back;
//! - a police station has a flag, visitors in front and its cars in a yard behind it;
//! - a school has a pitch with stands or a playground behind it, pavement all round its walls,
//!   and old trees round its ground;
//! - a shop has its bins and what was delivered at the back; behind a big one is a fenced yard
//!   with containers, stacks of pallets, a lorry, rubbish everywhere and now and then an old bus;
//! - a pub has a garden with tables under sunshades.
use super::data::path;
use super::estates::Ground;
use super::plots::Builder;
use super::services::CARS;
use super::yards::Yard;
use super::{TownFront, TownRole};
use crate::footprint::{Footprint, Point};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::{FRAC_PI_2, PI};

const POLICE_CARS: [&str; 3] = ["wreck_sed01_aban1_police", "wreck_sed01_aban2_police", "wreck_hb01_aban1_police"];

/// From how many square metres on a clinic is a hospital, and a shop a supermarket.
pub(super) const HOSPITAL: f32 = 600.0;
pub(super) const MARKET: f32 = 250.0;

/// How far behind a building of a kind its ground reaches where there is room.
/// `area` is how many square metres the building stands on.
pub(super) fn ground_behind(role: TownRole, area: f32) -> f32 {
    match role {
        TownRole::School => 32.0,
        TownRole::Clinic if area > HOSPITAL => 38.0,
        TownRole::Shop if area > MARKET => 22.0,
        TownRole::Church => 18.0,
        TownRole::FireStation | TownRole::Police => 18.0,
        TownRole::Clinic | TownRole::Pub => 14.0,
        TownRole::Shop | TownRole::Office => 12.0,
        _ => 6.0,
    }
}

impl Builder<'_> {
    /// The planned part of the ground of a public building; what is strewn about it comes later.
    pub fn surroundings(&mut self, role: TownRole, yard: &Yard, rng: &mut StdRng) {
        let much = self.g.car_parks.details.clamp(0.0, 1.0);
        let has = |share: f32, rng: &mut StdRng| rng.gen::<f32>() < share * much;
        let ([hx, hy], seat) = (yard.house, "misc_bench2");
        let (road, away) = (yard.away() + PI, yard.away());
        // From the plot's border by the road to the building.
        let before = -hy - yard.y[0];
        let side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        let area = 4.0 * hx * hy;
        let paved = matches!(role, TownRole::Office | TownRole::Clinic | TownRole::Police | TownRole::FireStation | TownRole::Shop);
        if paved && before > 0.5 && much > 0.0 {
            let x = [yard.x[0].max(-hx - 2.0), yard.x[1].min(hx + 2.0)];
            let at = |x: f32, y: f32| yard.at(x, y);
            self.plazas.push(vec![at(x[0], yard.y[0]), at(x[1], yard.y[0]), at(x[1], -hy + 0.5), at(x[0], -hy + 0.5)]);
        }
        if role == TownRole::School && much > 0.0 {
            // A broad way to the door, and pavement all round the walls.
            for (x, y) in [([-2.2, 2.2], [yard.y[0], -hy]), ([-hx - 2.4, hx + 2.4], [-hy - 2.4, hy + 2.4])] {
                self.pave(yard, x, y);
            }
        }
        match role {
            TownRole::Office => {
                if has(0.95, rng) {
                    self.flags(yard, side * (hx * 0.55).max(3.0), rng.gen_range(1..=3), rng);
                }
                // Continuous railings framing front stairs/plaza (BalticRus pattern).
                if before > 1.8 && has(0.85, rng) && self.model(path("wall_railing_2")).is_some() {
                    let has_ends = self.model(path("wall_railing_endl")).is_some() && self.model(path("wall_railing_endr")).is_some();
                    for (x0, x1) in [(-6.2f32, -2.2f32), (2.2f32, 6.2f32)] {
                        let line = [yard.at(x0, -hy - 1.2), yard.at(x1, -hy - 1.2)];
                        let fg = crate::library::FenceGen {
                            model: path("wall_railing_2").into(),
                            start_model: if has_ends { path("wall_railing_endl").into() } else { String::new() },
                            end_model: if has_ends { path("wall_railing_endr").into() } else { String::new() },
                            ends_inside: true, join_corners: true, follow_slope: true, seed: rng.gen(), ..Default::default()
                        };
                        let mut placed_rails = Vec::new();
                        for o in crate::gen::fence_objects(self.w, self.db, &line, &fg) {
                            let mpath = self.w.objects.models[o.model as usize].path.clone();
                            let rf = Footprint::of(&o, &self.db.get(&mpath));
                            if !self.site.solids.hit(&rf, 0.05) && self.off_roads(&rf, 0.3) {
                                placed_rails.push((o, rf));
                            }
                        }
                        for (o, rf) in placed_rails {
                            self.put(o, rf);
                        }
                    }
                }
                // Benches on both sides of the way to the door look at each other.
                let mut y = -hy - 2.6;
                while y > yard.y[0] + 1.2 {
                    for s in [-1.0f32, 1.0] {
                        if has(0.85, rng) {
                            self.set(seat, yard, yard.at(s * 3.1, y), away - s * FRAC_PI_2, 0.0, 0.1, rng);
                        }
                    }
                    if has(0.6, rng) {
                        self.set("garbage_bin", yard, yard.at(side * 3.1, y - 1.7), away, 0.0, 0.05, rng);
                    }
                    y -= 5.5;
                }
                // Manholes & surface wear on the paved forecourt (Chernarus pattern).
                if before > 2.8 && yard.y[0] + 1.2 < -hy - 1.2 && hx > 0.5 && has(0.8, rng) {
                    for _ in 0..rng.gen_range(1..=3) {
                        let p = yard.at(rng.gen_range(-hx..hx), rng.gen_range(yard.y[0] + 1.2..-hy - 1.2));
                        self.litter("decal_manhole", p, rng.gen_range(0.0..2.0 * PI));
                    }
                }
                // Evacuated office narrative variant (~40%): barricade across front approach.
                if before > 3.6 && has(0.4, rng) {
                    let y_bar = (yard.y[0] + 2.2).min(-hy - 2.2);
                    for k in -1..=1 {
                        let name = if k == 0 { "roadblock_bags_long" } else { "roadblock_cncblock" };
                        self.set(name, yard, yard.at(k as f32 * 3.2, y_bar), road, rng.gen_range(-10.0..10.0), 0.2, rng);
                    }
                }
                // Trees in grates by the street, clear of the walls.
                if before > 6.5 {
                    let mut x = 6.2;
                    while x < hx + 1.5 {
                        for s in [-1.0f32, 1.0] {
                            if has(0.85, rng) {
                                self.pavement_tree(yard.at(s * x, yard.y[0] + 1.6), 2.4, rng);
                            }
                        }
                        x += 7.5;
                    }
                }
                if has(0.8, rng) {
                    self.set("misc_noticeboard2", yard, yard.at(-side * 4.6, yard.y[0] + 0.9), road, 0.0, 0.15, rng);
                }
                self.yard_lamps(yard, &[[-hx * 0.75, -hy - 1.4], [hx * 0.75, -hy - 1.4]], rng);
            }
            TownRole::Clinic => {
                // Front guardhouse at main gate + railings along hospital/clinic entrance (BalticRus pattern).
                if before > 2.8 && has(0.8, rng) {
                    if area > HOSPITAL {
                        let g_name = if rng.gen_bool(0.55) { "guardhouse" } else { "mil_guardhouse1" };
                        let _ = self.set(g_name, yard, yard.at(-side * (hx * 0.75).max(8.0), yard.y[0] + 2.8), road, 0.0, 0.4, rng);
                    }
                    if self.model(path("wall_railing_2")).is_some() {
                        let has_ends = self.model(path("wall_railing_endl")).is_some() && self.model(path("wall_railing_endr")).is_some();
                        for (x0, x1) in [(-6.2f32, -2.2f32), (2.2f32, 6.2f32)] {
                            let line = [yard.at(x0, -hy - 1.3), yard.at(x1, -hy - 1.3)];
                            let fg = crate::library::FenceGen {
                                model: path("wall_railing_2").into(),
                                start_model: if has_ends { path("wall_railing_endl").into() } else { String::new() },
                                end_model: if has_ends { path("wall_railing_endr").into() } else { String::new() },
                                ends_inside: true, join_corners: true, follow_slope: true, seed: rng.gen(), ..Default::default()
                            };
                            let mut placed_rails = Vec::new();
                            for o in crate::gen::fence_objects(self.w, self.db, &line, &fg) {
                                let mpath = self.w.objects.models[o.model as usize].path.clone();
                                let rf = Footprint::of(&o, &self.db.get(&mpath));
                                if !self.site.solids.hit(&rf, 0.05) && self.off_roads(&rf, 0.3) {
                                    placed_rails.push((o, rf));
                                }
                            }
                            for (o, rf) in placed_rails {
                                self.put(o, rf);
                            }
                        }
                    }
                }
                for s in [-1.0f32, 1.0] {
                    if has(0.9, rng) {
                        self.set(seat, yard, yard.at(s * 3.0, -hy - 0.6), road, 0.0, 0.05, rng);
                    }
                }
                if has(0.8, rng) {
                    self.set("garbage_bin", yard, yard.at(side * 4.6, -hy - 0.5), road, 0.0, 0.05, rng);
                }
                if has(0.85, rng) {
                    // The ambulance waits beside the building, or before it.
                    let beside = yard.x[if side > 0.0 { 1 } else { 0 }].abs() - hx;
                    let spots = [[side * (hx + (beside * 0.5).min(2.6)), -hy + 2.0], [side * hx * 0.7, -hy - 4.2], [-side * hx * 0.7, -hy - 4.2]];
                    let _ = spots.into_iter().any(|[x, y]| self.car("wreck_s1023_medic", yard.at(x, y), road, rng.gen_range(-4.0..4.0), Some(&yard.outline)));
                }
                if has(0.6, rng) {
                    self.set("misc_noticeboard1", yard, yard.at(-side * 4.4, yard.y[0] + 0.8), road, 0.0, 0.15, rng);
                }
                self.yard_lamps(yard, &[[side * hx * 0.8, -hy - 1.6]], rng);
                if area > HOSPITAL && much > 0.0 {
                    self.hospital_yard(yard, much, rng);
                } else if much > 0.0 {
                    // Smaller clinic (Livonia pattern): rear supply containers, broken glass, asphalt wear.
                    if has(0.55, rng) {
                        self.by_fence("container_1c", yard, super::yards::Spot::Back, 0.4, 0.4, rng);
                    }
                    if has(0.5, rng) && before > 2.0 && hx > 0.5 {
                        self.litter("rubble_glass", yard.at(rng.gen_range(-hx * 0.5..hx * 0.5), -hy - 1.5), rng.gen_range(0.0..2.0 * PI));
                    }
                }
                self.bins_at_the_back(yard, -side, 0.9 * much, rng);
                if has(0.5, rng) {
                    self.by_wall("tank_small_gas", yard, &[2], 1.0, 0.3, rng);
                }
            }
            TownRole::Police => {
                if has(0.95, rng) {
                    self.flags(yard, side * (hx * 0.6).max(3.0), 1, rng);
                }
                if has(0.8, rng) {
                    self.set("misc_noticeboard1", yard, yard.at(-side * 3.0, -hy - 0.5), road, 0.0, 0.1, rng);
                }
                for s in [-1.0f32, 1.0] {
                    if has(0.6, rng) {
                        self.set(seat, yard, yard.at(s * 2.6, -hy - 0.6), road, 0.0, 0.05, rng);
                    }
                }
                // Narrative profile 1 (Livonia 85%, other 65%): fortified sandbag arc + roadblock + stop sign.
                let fortified = before > 2.6 && rng.gen::<f32>() < if self.g.region == super::TownRegion::Livonia { 0.85 } else { 0.65 } * much;
                if fortified {
                    let y_arc = (yard.y[0] + 2.4).min(-hy - 1.6);
                    for (k, name) in [(-2, "roadblock_bags_endl"), (-1, "roadblock_bags_curve"), (0, "roadblock_cncblock"), (1, "roadblock_bags_curve"), (2, "roadblock_bags_endr")] {
                        self.set(name, yard, yard.at(k as f32 * 2.5, y_arc + (k as f32).abs() * 0.3), road + k as f32 * 0.18, 0.0, 0.12, rng);
                    }
                    self.set("sign_roadblock_stop", yard, yard.at(side * 5.0, yard.y[0] + 1.6), road, 0.0, 0.1, rng);
                }
                // Narrative profile 2 (BalticRus): rear squad garage row when yard is deep enough.
                let deep = yard.y[1] - hy;
                if deep > 14.0 && has(0.55, rng) {
                    self.by_fence("garage_row_small", yard, super::yards::Spot::Back, 0.4, 0.6, rng);
                }
                // Its own cars in a row behind it, against the fence.
                if deep > 7.0 {
                    let mut x = side * (yard.x[1].min(-yard.x[0]) - 2.4);
                    for _ in 0..rng.gen_range(2..=4) {
                        if has(0.8, rng) {
                            let nose = if rng.gen_bool(0.7) { road } else { away };
                            let at = yard.at(x, yard.y[1] - 3.1);
                            if self.car(POLICE_CARS.choose(rng).unwrap(), at, nose, rng.gen_range(-3.0..3.0), Some(&yard.outline)) {
                                self.litter("wreck_decal_small1", at, nose);
                            }
                        }
                        x -= side * 3.3;
                    }
                }
                self.yard_lamps(yard, &[[-side * hx * 0.8, -hy - 1.4], [side * hx * 0.5, hy + 4.0]], rng);
                self.bins_at_the_back(yard, -side, 0.6 * much, rng);
            }
            TownRole::FireStation => {
                let deep = yard.y[1] - hy;
                if deep > 8.0 && has(0.9, rng) {
                    // Blocks and tyres to train on, in line.
                    let y = hy + deep * 0.6;
                    for k in 0..4 {
                        let (name, x) = (if k % 2 == 0 { "misc_concreteblock1" } else { "misc_tirepile_large" }, (k as f32 - 1.5) * 4.2);
                        self.set(name, yard, yard.at(x, y), away, 0.0, 0.4, rng);
                    }
                }
                // On-site fuel pump & rusty tank beside the apron (Chernarus/BalticRus firestation pattern).
                if has(0.6, rng) {
                    self.by_wall("fuelstation_feed", yard, &[1, 3], 2.2, 0.4, rng);
                }
                if has(0.8, rng) {
                    // Clear of the doors.
                    let x = yard.x[usize::from(side > 0.0)];
                    self.flags(yard, side * (x.abs() - 1.2).min(hx + 1.6), 1, rng);
                }
                for _ in 0..3 {
                    if yard.x[0] + 2.0 < yard.x[1] - 2.0 && has(0.5, rng) {
                        self.litter("l_long_pile_a", yard.at(rng.gen_range(yard.x[0] + 2.0..yard.x[1] - 2.0), rng.gen_range(hy + 1.0..yard.y[1].max(hy + 1.5))), rng.gen_range(0.0..2.0 * PI));
                    }
                }
                self.yard_lamps(yard, &[[-side * (hx + 1.2), -hy - 1.0], [side * hx * 0.5, hy + 3.0]], rng);
                self.bins_at_the_back(yard, side, 0.7 * much, rng);
            }
            TownRole::School => {
                let from = hy + 5.0;
                let (wide, deep) = (yard.x[1] - yard.x[0] - 3.0, yard.y[1] - 1.5 - from);
                if wide > 16.0 && deep > 8.0 {
                    let foot = Footprint { centre: yard.at((yard.x[0] + yard.x[1]) * 0.5, from + deep * 0.5), axes: [yard.right, yard.back], half: [wide * 0.5, deep * 0.5] };
                    let g = Ground { foot, mirror: side };
                    if wide > 19.0 && has(1.1, rng) {
                        // Full football pitch matching simulator: perimeter white lines, halfway line,
                        // centre circle, two goals, stadium stands, and playground beside it.
                        let x0 = 2.4f32;
                        let long = (wide - x0 * 2.0).min(if wide > 50.0 { 32.0 } else { 38.0 });
                        let x1 = x0 + long;
                        let pitch_h = (deep - 4.0).clamp(11.0, 16.0);
                        let mid_y = deep * 0.5;
                        for (x, look) in [(x0, 1.0f32), (x1, -1.0)] {
                            self.set("misc_football_gate", yard, g.at(x, mid_y), g.towards(look, 0.0), 0.0, 0.15, rng);
                        }
                        if let Some(lm) = self.model(path("misc_football_line")) {
                            let (lx, lz) = lm.info.footprint();
                            let seg_len = (lx.max(lz) * 2.0).max(2.0);
                            let face = usize::from(lx > lz);
                            let mut draw_pitch_line = |ax: f32, ay: f32, bx: f32, by: f32| {
                                let dist = (bx - ax).hypot(by - ay);
                                let n = (dist / seg_len).ceil().max(1.0) as usize;
                                let dir = g.towards(bx - ax, by - ay);
                                for k in 0..n {
                                    let t = (k as f32 + 0.5) / n as f32;
                                    let (mut o, _) = self.pose(&lm, face, g.at(ax + (bx - ax) * t, ay + (by - ay) * t), dir, 0.0);
                                    o.scale = ((dist / n as f32) / seg_len).clamp(0.4, 1.05);
                                    o.elevation = 0.025;
                                    self.out.objects.push(o);
                                }
                            };
                            let (y0, y1) = (mid_y - pitch_h * 0.5, mid_y + pitch_h * 0.5);
                            draw_pitch_line(x0, y0, x1, y0);
                            draw_pitch_line(x0, y1, x1, y1);
                            draw_pitch_line(x0, y0, x0, y1);
                            draw_pitch_line(x1, y0, x1, y1);
                            draw_pitch_line((x0 + x1) * 0.5, y0, (x0 + x1) * 0.5, y1);
                        }
                        if let Some(hc) = self.model(path("misc_football_line_hcircle")) {
                            for flip in [0.0f32, 180.0] {
                                let (mut o, _) = self.pose(&hc, 0, g.at((x0 + x1) * 0.5, mid_y), g.towards(1.0, 0.0), flip);
                                o.elevation = 0.025;
                                self.out.objects.push(o);
                            }
                        }
                        self.free.push(g.part([x0, x1], [(mid_y - pitch_h * 0.5).max(0.0), (mid_y + pitch_h * 0.5).min(deep)]));
                        // Evacuation shelter variant (~30%): medical tent + barbed wire + bus.
                        if has(0.3, rng) {
                            self.set("medical_tent_big", yard, g.at((x0 + x1) * 0.5, mid_y), g.towards(0.0, -1.0), 0.0, 0.4, rng);
                            self.car("wreck_ikarus", yard.at(-side * hx * 0.5, -hy - 4.0), road, rng.gen_range(-8.0..8.0), Some(&yard.outline));
                            for b in -2..=2 {
                                self.set("misc_barbedwire", yard, g.at((x0 + x1) * 0.5 + b as f32 * 3.8, (mid_y - pitch_h * 0.5 - 1.2).max(1.0)), g.towards(0.0, -1.0), 0.0, 0.1, rng);
                            }
                        }
                        // Stands along one side of it, or else benches.
                        let y = (mid_y - pitch_h * 0.5 - 2.0).max(0.8);
                        let stands = if long > 18.0 && has(0.9, rng) { rng.gen_range(2..=4) } else { 0 };
                        for k in 0..stands {
                            self.set("misc_stadiumbenches", yard, g.at((x0 + x1) * 0.5 + (k as f32 - (stands - 1) as f32 * 0.5) * 4.1, y), g.towards(0.0, 1.0), 0.0, 0.0, rng);
                        }
                        for x in [long * 0.35, long * 0.65] {
                            if stands == 0 && has(0.7, rng) {
                                self.set(seat, yard, g.at(x, y), g.towards(0.0, 1.0), 0.0, 0.1, rng);
                            }
                        }
                        if wide - long > 14.0 {
                            self.playground(yard, &g, [long + 2.5, wide], [0.0, deep], rng);
                        } else if deep - (mid_y + pitch_h * 0.5) > 6.5 {
                            self.set("misc_carousel_small", yard, g.at(1.0 + long * 0.75, deep - 3.0), g.towards(0.0, 1.0), 0.0, 0.4, rng);
                        }
                    } else if has(1.0, rng) {
                        self.playground(yard, &g, [0.0, wide], [0.0, deep], rng);
                    }
                }
                // Benches in a row before the front.
                let mut x = 4.0;
                while x < hx - 1.0 {
                    for s in [-1.0f32, 1.0] {
                        if has(0.55, rng) {
                            self.set(seat, yard, yard.at(s * x, -hy - 0.7), road, 0.0, 0.05, rng);
                        }
                    }
                    x += 6.0;
                }
                if has(0.8, rng) {
                    self.flags(yard, side * 5.0, 1, rng);
                }
                if has(0.6, rng) {
                    self.set("misc_noticeboard1", yard, yard.at(-side * 3.4, yard.y[0] + 0.9), road, 0.0, 0.15, rng);
                }
                self.bins_at_the_back(yard, side, 0.9 * much, rng);
            }
            TownRole::Shop => {
                if has(0.6, rng) {
                    self.set(seat, yard, yard.at(side * (hx - 1.2).max(1.8), -hy - 0.6), road, 0.0, 0.05, rng);
                }
                // Looted shopfront variant (~55%): smashed window glass along front entrance (Chernarus pattern).
                if before > 1.5 && hx > 0.5 && has(0.55, rng) {
                    for _ in 0..rng.gen_range(2..=4) {
                        self.litter("rubble_glass", yard.at(rng.gen_range(-hx * 0.7..hx * 0.7), -hy - rng.gen_range(0.8..2.4)), rng.gen_range(0.0..2.0 * PI));
                    }
                }
                if area > MARKET && much > 0.0 {
                    self.goods_yard(yard, side, much, rng);
                } else if much > 0.0 {
                    // Smaller village shops still get delivery crates, pallets, noticeboard & container at the back.
                    if has(0.7, rng) {
                        self.set("misc_noticeboard1", yard, yard.at(-side * (hx - 1.0).max(1.8), -hy - 0.6), road, 0.0, 0.1, rng);
                    }
                    for name in ["misc_pallets3", "misc_boxwooden", "garbage_container"] {
                        if has(0.65, rng) {
                            self.by_fence(name, yard, super::yards::Spot::Back, 0.25, 0.25, rng);
                        }
                    }
                }
                self.bins_at_the_back(yard, side, 0.75 * much, rng);
            }
            TownRole::Pub => {
                // The garden is behind it, beside it, or on a front terrace with tables, sunshades and plastic chairs.
                let (behind, beside) = (yard.y[1] - hy, yard.x[usize::from(side > 0.0)].abs() - hx);
                let (x, y) = if behind > 6.0 {
                    ([-hx, hx], [hy + 2.2, yard.y[1] - 1.5])
                } else if beside > 3.5 {
                    let (a, b) = (side * (hx + 2.0), side * (hx + beside - 1.4));
                    ([a.min(b), a.max(b)], [-hy + 0.5, hy])
                } else {
                    ([-hx, hx], [yard.y[0] + 1.2, -hy - 1.6])
                };
                if has(1.0, rng) && x[1] - x[0] > 1.5 && y[1] - y[0] > 1.5 {
                    let (nx, ny) = ((((x[1] - x[0]) / 4.4) as usize + 1).min(3), (((y[1] - y[0]) / 4.2) as usize + 1).min(2));
                    for k in 0..nx * ny {
                        let at = |k: usize, n: usize, r: [f32; 2]| if n > 1 { r[0] + (r[1] - r[0]).min(4.4 * (n - 1) as f32) * k as f32 / (n - 1) as f32 } else { (r[0] + r[1]) * 0.5 };
                        let p = yard.at(at(k % nx, nx, x), at(k / nx, ny, y));
                        if has(0.85, rng) && self.set("misc_woodtable_outdoor", yard, p, away, rng.gen_range(-5.0..5.0), 0.5, rng) {
                            // A sunshade stands through the middle of the table.
                            if let Some(m) = self.model(path("misc_sunshade")).filter(|_| rng.gen_bool(0.6)) {
                                let (o, _) = self.pose(&m, 0, p, away, rng.gen_range(0.0..90.0));
                                self.out.objects.push(o);
                            }
                            for cs in [-1.05f32, 1.05] {
                                let cp = [p[0] + yard.right[0] * cs, p[1] + yard.right[1] * cs];
                                self.set("misc_chair_plastic", yard, cp, away + cs * FRAC_PI_2, rng.gen_range(-18.0..18.0), 0.05, rng);
                            }
                        }
                    }
                }
                if has(0.4, rng) {
                    let at = yard.at(side * (hx + beside * 0.5), -hy + 1.0);
                    if self.car(CARS.choose(rng).unwrap(), at, road, rng.gen_range(-6.0..6.0), Some(&yard.outline)) {
                        self.litter("wreck_decal_small1", at, road);
                    }
                }
            }
            _ => {}
        }
        // Shared realism layer for all civic compounds: surface cracks on paved forecourts + border weeds.
        if paved && before > 2.5 && yard.y[0] + 1.0 < -hy - 0.8 && hx > 0.5 && much > 0.0 {
            let dmg = self.local("decal_damage_long6");
            for _ in 0..rng.gen_range(1..=3) {
                if has(0.6, rng) {
                    let p = yard.at(rng.gen_range(-hx..hx), rng.gen_range(yard.y[0] + 1.0..-hy - 0.8));
                    self.litter(super::data::stem(dmg).as_str(), p, rng.gen_range(0.0..2.0 * PI));
                }
            }
        }
        self.place_weeds(yard, 0.75 * much, rng);
    }

    /// Paves a part of a yard, from where to where to its right and towards its back.
    fn pave(&mut self, yard: &Yard, x: [f32; 2], y: [f32; 2]) {
        let x = [x[0].max(yard.x[0]), x[1].min(yard.x[1])];
        let y = [y[0].max(yard.y[0]), y[1].min(yard.y[1])];
        if x[1] - x[0] > 0.8 && y[1] - y[0] > 0.8 {
            self.plazas.push(vec![yard.at(x[0], y[0]), yard.at(x[1], y[0]), yard.at(x[1], y[1]), yard.at(x[0], y[1])]);
        }
    }

    /// The yard of a hospital: a drive from the street along its back wall with its cars, and a
    /// green beyond it with a path between two rows of benches.
    fn hospital_yard(&mut self, yard: &Yard, much: f32, rng: &mut StdRng) {
        const DRIVE: f32 = 8.0;
        let [hx, hy] = yard.house;
        let deep = yard.y[1] - hy;
        if deep < 14.0 {
            return;
        }
        let has = |share: f32, rng: &mut StdRng| rng.gen::<f32>() < share * much;
        let away = yard.away();
        let gate = yard.gate();
        let s = gate.map_or(1.0, f32::signum);
        self.pave(yard, [-hx, hx], [hy, hy + DRIVE]);
        if let Some(x) = gate {
            self.pave(yard, [x - 2.3, x + 2.3], [yard.y[0], hy + DRIVE]);
            self.pave(yard, [x.min(s * hx), x.max(s * hx)], [hy, hy + DRIVE]);
        }
        // Its cars stand in a row with their backs to the green.
        let row = rng.gen_range(3..=5);
        for k in 0..row {
            if has(0.7, rng) {
                let name = if k == 0 || rng.gen_bool(0.3) { "wreck_s1023_medic" } else { CARS.choose(rng).unwrap() };
                let nose = if rng.gen_bool(0.7) { away + PI } else { away };
                self.car(name, yard.at(s * (hx - 3.0 - k as f32 * 3.3), hy + DRIVE - 2.8), nose, rng.gen_range(-3.0..3.0), Some(&yard.outline));
            }
        }
        self.free.push(Footprint { centre: yard.at(0.0, hy + DRIVE * 0.5), axes: [yard.right, yard.back], half: [hx, DRIVE * 0.5] });
        if deep > DRIVE + 11.0 && has(0.7, rng) {
            self.hospital_camp(yard, hy + DRIVE, s, much, rng);
            return;
        }
        let (near, far) = (hy + DRIVE, yard.y[1] - 2.0);
        if far - near < 6.0 {
            return;
        }
        // Off the middle, so that the corner by the drive holds the tent or the garages.
        let x = -s * hx * 0.3;
        self.pave(yard, [x - 1.2, x + 1.2], [near, far]);
        let mut y = near + 2.0;
        while y < far - 1.0 {
            for k in [-1.0f32, 1.0] {
                if has(0.85, rng) {
                    self.set("misc_bench2", yard, yard.at(x + k * 1.9, y), away - k * FRAC_PI_2, 0.0, 0.1, rng);
                }
                if has(0.35, rng) {
                    self.set("garbage_bin", yard, yard.at(x + k * 1.9, y + 1.6), away - k * FRAC_PI_2, 0.0, 0.05, rng);
                }
            }
            y += 5.2;
        }
        self.yard_lamps(yard, &[[x + 2.4, (near + far) * 0.5 + 2.2], [s * (hx - 1.0), hy + 0.8]], rng);
        // Technical/Chernogorsk rear service variant: repair_center + garage_row_small + workshop1.
        if has(0.55, rng) {
            let _ = self.set("repair_center", yard, yard.at(s * (hx - 8.5), far - 4.8), away + PI, 0.0, 0.8, rng)
                || self.set("garage_row_small", yard, yard.at(s * (hx - 9.0), far - 3.4), away + PI, 0.0, 0.8, rng);
            let _ = self.by_fence("workshop1", yard, super::yards::Spot::Any, 0.4, 0.6, rng);
        } else if has(0.4, rng) {
            self.set("medical_tent_big", yard, yard.at(s * (hx - 7.0), far - 4.4), away + PI, rng.gen_range(-3.0..3.0), 0.8, rng);
        } else if has(0.6, rng) {
            self.set("garage_row_small", yard, yard.at(s * (hx - 9.0), far - 3.4), away + PI, 0.0, 0.8, rng);
        }
        let kind = *super::yards::SHADE.choose(rng).unwrap();
        for k in [-1.0f32, 1.0] {
            let mut y = near + rng.gen_range(2.0..5.0);
            while y < far {
                if rng.gen_bool(0.8) {
                    self.plant(kind, yard.at(x + k * rng.gen_range(6.0..8.0), y), 3.2, Some(&yard.outline), rng);
                }
                y += rng.gen_range(7.0..10.0);
            }
        }
    }

    /// The camp behind a hospital: tents side by side with their open ends to the building, a row
    /// of garages with ambulances before it at the end by the gate (`s`), and a pit for the dead.
    fn hospital_camp(&mut self, yard: &Yard, near: f32, s: f32, much: f32, rng: &mut StdRng) {
        const APART: f32 = 9.2;
        const AMBULANCE: &str = "wreck_s1023_medic";
        let has = |share: f32, rng: &mut StdRng| rng.gen::<f32>() < share * much;
        let away = yard.away();
        let (x0, x1, far) = (yard.x[0], yard.x[1], yard.y[1]);
        // The garages by the gate, the tents from the far end on. The borders are seldom square to
        // the building, so each takes the first place that is wide enough.
        let end = if s > 0.0 { x0 } else { x1 };
        let wide = x1 - x0;
        let mut mid = None;
        if wide > 33.0 && has(0.85, rng) {
            for k in 0..16 {
                let (x, y) = (end + s * (wide - 9.6 - (k / 2) as f32 * 0.7), far - 3.6 - (k % 2) as f32 * 1.6);
                if self.set("garage_row_small", yard, yard.at(x, y), away + PI, 0.0, 0.2, rng) {
                    mid = Some(x);
                    break;
                }
            }
        }
        let room = wide - if mid.is_some() { 20.0 } else { 1.0 };
        let deep = far - near;
        let y = far - 6.2;
        let (most, mut tents, mut at) = (rng.gen_range(3..=4), 0, 4.4);
        while tents < most && at < room - 4.0 {
            if self.set("medical_tent_big", yard, yard.at(end + s * at, y), away + PI, rng.gen_range(-2.0..2.0), 0.2, rng) {
                tents += 1;
                at += APART;
            } else {
                at += 0.8;
            }
        }
        if deep > 19.0 && has(0.8, rng) {
            // Deep rear mass graves (BalticRus hospital pattern: 1-2 graves + dead_pile2).
            let grave_a = yard.at(end + s * 7.4, near + 3.2);
            let g_model = if rng.gen_bool(0.5) && self.model(path("dead_massgrave_15m")).is_some() { "dead_massgrave_15m" } else { "dead_massgrave_8m" };
            if self.set(g_model, yard, grave_a, away + FRAC_PI_2, rng.gen_range(-6.0..6.0), 0.3, rng) {
                self.set("dead_pile2", yard, yard.at(end + s * 16.0, near + 3.4), away, rng.gen_range(0.0..180.0), 0.3, rng);
                if wide > 38.0 {
                    let _ = self.set("dead_massgrave_8m", yard, yard.at(end + s * 22.0, near + 3.4), away + FRAC_PI_2, rng.gen_range(-6.0..6.0), 0.3, rng);
                }
            }
        }
        // Supply containers & perimeter barbed wire behind quarantine tents (BalticRus pattern).
        if has(0.65, rng) {
            self.by_fence("container_1c", yard, super::yards::Spot::Any, 0.3, 0.4, rng);
            self.by_fence("misc_barbedwire", yard, super::yards::Spot::Any, 0.2, 0.2, rng);
        }
        if has(0.6, rng) {
            self.set("medical_tent_shower", yard, yard.at(end + s * (tents as f32 * APART * 0.7), y - 9.0), away + PI, rng.gen_range(-8.0..8.0), 0.5, rng);
        }
        // Ambulances where they were left before the garages, or on the drive.
        let row = if mid.is_some() { far - 11.0 } else { near + 3.0 };
        let garages = mid.is_some();
        let mid = mid.unwrap_or((x0 + x1) * 0.5);
        if garages {
            self.pave(yard, [mid - 9.6, mid + 9.6], [near, far - 6.8]);
        }
        for k in 0..rng.gen_range(2..=3) {
            if has(0.85, rng) {
                self.car(AMBULANCE, yard.at(mid + (k as f32 - 1.0) * 5.4, row + rng.gen_range(-1.2..0.6)), away + PI, rng.gen_range(-32.0..32.0), Some(&yard.outline));
            }
        }
        // Army lorries and more ambulances along the kerb before the hospital.
        let along = if rng.gen_bool(0.5) { away + FRAC_PI_2 } else { away - FRAC_PI_2 };
        let front = yard.y[0] + 2.2;
        if -yard.house[1] - yard.y[0] > 4.8 {
            let mut x = yard.x[0].max(-yard.house[0]) + 4.2;
            while x < yard.x[1].min(yard.house[0]) - 3.0 {
                if x.abs() > 6.5 && has(0.6, rng) {
                    let name = *[AMBULANCE, AMBULANCE, "wreck_hmmwv", "wreck_ural", "wreck_bmp1"].choose(rng).unwrap();
                    self.car(name, yard.at(x, front), along, rng.gen_range(-9.0..9.0), Some(&yard.outline));
                }
                x += rng.gen_range(8.0..11.0);
            }
        }
        for (name, count) in [("misc_boxwooden", 5), ("garbage_pile5", 2), ("garbage_pile6", 1), ("misc_pallets1", 2), ("misc_pallets3", 1)] {
            for _ in 0..count {
                if has(0.6, rng) {
                    self.by_fence(name, yard, super::yards::Spot::Any, 0.15, 0.2, rng);
                }
            }
        }
        self.strew(yard, [x0, x1], [near, far], 7, much, rng);
        if has(0.8, rng) {
            let p = yard.at(end + s * room * rng.gen_range(0.4..0.8), near + rng.gen_range(2.0..5.0));
            self.plant(super::yards::SHADE.choose(rng).unwrap(), p, 3.0, Some(&yard.outline), rng);
        }
        self.yard_lamps(yard, &[[s * (yard.house[0] - 1.0), yard.house[1] + 0.8], [-s * yard.house[0] * 0.4, yard.house[1] + 0.8]], rng);
    }

    /// Patches of rubbish on the ground of a part of a yard.
    fn strew(&mut self, yard: &Yard, x: [f32; 2], y: [f32; 2], count: u32, much: f32, rng: &mut StdRng) {
        if x[1] - x[0] < 4.0 || y[1] - y[0] < 4.0 {
            return;
        }
        for _ in 0..count {
            if rng.gen::<f32>() < 0.8 * much {
                let p = yard.at(rng.gen_range(x[0] + 1.8..x[1] - 1.8), rng.gen_range(y[0] + 1.8..y[1] - 1.8));
                self.litter("garbage_groundsq_3m", p, rng.gen_range(0.0..2.0 * PI));
            }
        }
    }

    /// Where goods come in behind a big shop: containers and stacks of pallets along the fence,
    /// crates by the wall and now and then a lorry.
    fn goods_yard(&mut self, yard: &Yard, side: f32, much: f32, rng: &mut StdRng) {
        const CONTAINERS: [&str; 5] = ["container_1a", "container_1b", "container_1c", "container_1d", "container_1bo"];
        const LORRIES: [&str; 3] = ["wreck_truck01_aban1_blue", "wreck_truck01_aban2_orange", "wreck_truck01_aban1_green"];
        let [hx, hy] = yard.house;
        let deep = yard.y[1] - hy;
        if deep < 6.0 {
            return;
        }
        let has = |share: f32, rng: &mut StdRng| rng.gen::<f32>() < share * much;
        let away = yard.away();
        self.pave(yard, [-hx, hx], [hy, yard.y[1]]);
        if let Some(x) = yard.gate() {
            self.pave(yard, [x.min(0.0) - 2.3, x.max(0.0) + 2.3], [hy, hy + deep.min(8.0)]);
            self.pave(yard, [x - 2.3, x + 2.3], [yard.y[0], hy + 1.0]);
        }
        // The far end from the bins.
        if has(0.7, rng) {
            for k in 0..rng.gen_range(1..=2) {
                self.set(CONTAINERS.choose(rng).unwrap(), yard, yard.at(-side * (hx - 2.0 - k as f32 * 2.9), yard.y[1] - 3.9), away + PI, rng.gen_range(-2.0..2.0), 0.15, rng);
            }
        }
        if deep > 9.0 && has(0.55, rng) {
            let nose = if rng.gen_bool(0.5) { FRAC_PI_2 } else { -FRAC_PI_2 };
            self.car(LORRIES.choose(rng).unwrap(), yard.at(side * hx * 0.1, hy + 3.4), away + nose, rng.gen_range(-4.0..4.0), Some(&yard.outline));
        }
        // Stacks side by side along the fence.
        let mut x = -side * (hx - 9.0);
        for _ in 0..rng.gen_range(3..=6) {
            if has(0.85, rng) {
                let name = *["misc_pallets3", "misc_pallets1", "misc_pallets3", "misc_woodencrate", "misc_pallet"].choose(rng).unwrap();
                self.set(name, yard, yard.at(x, yard.y[1] - 1.5), away + PI, rng.gen_range(-6.0..6.0), 0.1, rng);
            }
            x += side * 2.1;
        }
        // An old bus along the wall, and cars that never got away.
        if deep > 13.0 && has(0.5, rng) {
            self.car("wreck_ikarus", yard.at(side * hx * 0.45, hy + 2.6), away + FRAC_PI_2, rng.gen_range(-3.0..3.0), Some(&yard.outline));
        }
        if deep > 15.0 {
            for k in 0..rng.gen_range(2..=5) {
                if has(0.6, rng) {
                    self.car(CARS.choose(rng).unwrap(), yard.at((k as f32 - 2.0) * 3.6, hy + deep * 0.55), away, rng.gen_range(-14.0..14.0), Some(&yard.outline));
                }
            }
        }
        for name in ["garbage_pile5", "garbage_pile6", "garbage_pile1", "misc_tirepile_large", "misc_boxwooden", "misc_boxwooden"] {
            if has(0.45, rng) {
                self.by_fence(name, yard, super::yards::Spot::Any, 0.2, 0.2, rng);
            }
        }
        self.strew(yard, yard.x, [hy, yard.y[1]], 6, much, rng);
        self.strew(yard, yard.x, [yard.y[0], -hy], 3, much, rng);
        self.yard_lamps(yard, &[[-side * hx * 0.6, hy + 0.8], [side * hx * 0.6, hy + 0.8]], rng);
    }

    /// Flag poles in a row before a building.
    fn flags(&mut self, yard: &Yard, x: f32, count: u32, rng: &mut StdRng) {
        let y = (yard.y[0] + 1.6).max(-yard.house[1] - 4.5);
        for k in 0..count {
            self.set("misc_flagpole", yard, yard.at(x + (k as f32 - (count - 1) as f32 * 0.5) * 2.2, y), yard.away(), 0.0, 0.1, rng);
        }
    }

    /// Lamps of the streets on the ground of a building, with their arms away from it.
    fn yard_lamps(&mut self, yard: &Yard, at: &[[f32; 2]], rng: &mut StdRng) {
        if self.g.street_side.lamp_spacing < 8.0 || rng.gen::<f32>() > self.g.car_parks.details * 1.1 {
            return;
        }
        let lamp = self.g.street_side.lamp.clone();
        let Some(m) = self.model(&lamp) else { return };
        for [x, y] in at {
            let face = self.front_of(&m, TownFront::Auto, rng);
            let towards = if *y < 0.0 { yard.away() + PI } else { yard.away() };
            let (o, f) = self.pose(&m, face, yard.at(*x, *y), towards, 0.0);
            let inside = f.corners().iter().all(|c| crate::shapes::point_in_polygon(&yard.outline, c[0], c[1]));
            if inside && !self.site.solids.hit(&f, 0.1) && !self.free.hit(&f, 0.0) {
                self.put(o, f);
            }
        }
    }

    /// Two or three bins in a pen in a corner behind the building, away from its door.
    fn bins_at_the_back(&mut self, yard: &Yard, side: f32, share: f32, rng: &mut StdRng) {
        let behind = yard.y[1] - yard.house[1];
        if behind < 5.0 || rng.gen::<f32>() >= share {
            return;
        }
        let x = side * (yard.house[0] - 2.8).max(0.0);
        // The back border is seldom square to the building: as far from it as the whole pen needs.
        let whole = |y: f32| [[-3.4, -1.5], [3.4, -1.5], [3.4, 1.0], [-3.4, 1.0]].iter().all(|[a, b]| {
            let p = yard.at(x + a, y - b);
            crate::shapes::point_in_polygon(&yard.outline, p[0], p[1])
        });
        let Some(y) = (0..12).map(|k| yard.y[1] - 1.7 - k as f32 * 0.4).find(|y| *y > yard.house[1] + 2.5 && whole(*y)) else { return };
        self.bin_pen(yard, yard.at(x, y), yard.away() + PI, rng);
    }

    /// Bins side by side with a low wall behind them and at both ends. `open` is where they look.
    pub fn bin_pen(&mut self, yard: &Yard, at: Point, open: f32, rng: &mut StdRng) {
        const APART: f32 = 1.6;
        const KINDS: [&str; 4] = ["garbage_container", "garbage_container", "garbage_container_glass", "garbage_container_paper"];
        let count = rng.gen_range(2..=3);
        let (s, c) = open.sin_cos();
        // `a` to the side, `b` to where they look.
        let spot = |a: f32, b: f32| [at[0] + c * a + s * b, at[1] - s * a + c * b];
        let mut stands = false;
        for k in 0..count {
            stands |= self.set(KINDS[rng.gen_range(0..KINDS.len())], yard, spot((k as f32 - (count - 1) as f32 * 0.5) * APART, 0.0), open, rng.gen_range(-5.0..5.0), 0.0, rng);
        }
        let Some(m) = self.model(path("wall_garbcont")).filter(|_| stands) else { return };
        let piece = m.info.footprint().1 * 2.0;
        let n = ((count as f32 * APART + 0.3) / piece).ceil() as usize;
        let end = n as f32 * piece * 0.5 + 0.1;
        let behind = (0..n).map(|k| (spot((k as f32 - (n - 1) as f32 * 0.5) * piece, -1.05), open + FRAC_PI_2));
        let ends = [-1.0f32, 1.0].into_iter().flat_map(|s| (0..2).map(move |k| (s, k))).map(|(s, k)| (spot(s * end, -0.45 + k as f32 * piece), open));
        for (p, along) in behind.chain(ends).collect::<Vec<_>>() {
            let (o, f) = self.pose(&m, 0, p, along, 0.0);
            // The fence itself is up to half a metre thick; keep clear of both the polygon border
            // and any already-placed fence pieces.
            let inside = f.grown(0.5).corners().iter().all(|c| crate::shapes::point_in_polygon(&yard.outline, c[0], c[1]));
            if inside && !self.site.solids.hit(&f, 0.15) {
                self.put(o, f);
            }
        }
    }
}
