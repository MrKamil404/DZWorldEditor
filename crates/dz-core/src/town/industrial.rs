//! Industrial districts on the edge of a town: fenced yards of aligned factory halls, workshops,
//! warehouses, smokestacks, tank farms, pipe runs, container lanes, guardhouses, lighting and
//! industrial yard clutter.
//!
//! Layout and asset mix are measured on ChernarusPlus (95% orthogonal alignment across the top 15
//! districts), BalticRusMap (96% alignment) and Livonia (87% alignment):
//!
//! * A district sits near the edge of the settlement beside a main or side street, enclosed by a
//!   concrete or mesh industrial perimeter wall (`wall_indcnc_4`, `wall_indvar1_5`, `wall_indfnc_9`,
//!   or `wall_indcnc4_4` / `wall_indfnc2_9` on Livonia) with a wide industrial gate
//!   (`wall_gate_ind2a_l`/`r`, `wall_gate_ind2b_l`/`r`, or `wall_gate_indcnc4`) and a `guardhouse`
//!   just inside the entrance.
//! * A wide driving spine runs from the gate into the yard (lined with `decal_concrete_panels` and
//!   `lamp_ind` poles), dividing the site into orthogonal building wings, a technical utility corner
//!   (smokestack, tank battery, overhead pipes, transformer) and organized shipping container or
//!   timber storage lanes.
//! * Every placed model is a verified vanilla DayZ asset; when user-supplied `TownRole::Works`
//!   buildings exist in `TownGen::buildings`, they are mixed into the district halls.
use super::data::{path, stem};
use super::estates::Ground;
use super::plots::{Builder, Model, Placed, Room, Solids};
use super::services::{BAY, LANE, PITCH};
use super::streets::length;
use super::yards::{face_out, Yard};
use super::{TownFront, TownIndustrial, TownIndustrialKind, TownRegion, TownRole};
use crate::footprint::{Footprint, Point};
use crate::library::{FenceGen, FenceOpening, OpeningKind};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::{FRAC_PI_2, PI};

/// Maximum terrain unevenness tolerated across an industrial district footprint.
const RISE: f32 = 8.5;
/// Inset from district outer boundary to the perimeter wall.
const WALL_IN: f32 = 0.8;
/// Minimum clearance from district outer boundary to any main building.
const BLD_MARGIN: f32 = 3.6;
/// Half-width of the central truck driving spine inside the gate.
const SPINE_HALF: f32 = 6.0;

const CONTAINERS_DOUBLE: [&str; 5] = ["container_2a", "container_2b", "container_2c", "container_2d", "container_2e"];
const CONTAINERS_SINGLE: [&str; 5] = ["container_1a", "container_1b", "container_1c", "container_1d", "container_1bo"];

const TRUCKS_GENERAL: [&str; 7] = [
    "wreck_ural", "wreck_v3s", "wreck_truck01_aban1_green", "wreck_truck01_aban1_blue",
    "wreck_truck01_aban2_orange", "wreck_trailer_flat", "wreck_trailer_cistern",
];
const TRUCKS_HEAVY: [&str; 5] = [
    "wreck_ural", "wreck_bulldozer", "wreck_digger", "wreck_trailer_flat", "wreck_trailer_cistern",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    General,
    Factory,
    Logistics,
    Sawmill,
}

impl Profile {
    fn choose(kind: TownIndustrialKind, rng: &mut StdRng) -> Self {
        match kind {
            TownIndustrialKind::Factory => Self::Factory,
            TownIndustrialKind::Logistics => Self::Logistics,
            TownIndustrialKind::Sawmill => Self::Sawmill,
            TownIndustrialKind::Mixed => {
                let r: f32 = rng.gen();
                if r < 0.40 { Self::General }
                else if r < 0.65 { Self::Logistics }
                else if r < 0.85 { Self::Factory }
                else { Self::Sawmill }
            }
        }
    }

    /// Anchor halls placed at the back or primary wing of the district.
    fn anchors(self, region: TownRegion) -> &'static [&'static str] {
        match self {
            Self::Factory => &[
                "factory_lathes", "cementworks_hall2_grey", "cementworks_hall2_brick",
                "cementworks_hall1", "factory_small", "power_station",
            ],
            Self::Logistics => match region {
                TownRegion::Livonia => &["shed_closed2", "garage_big", "garage_row_big", "shed_open_big_complete", "shed_closed"],
                _ => &["garage_big", "garage_row_big", "shed_closed", "shed_open_big_complete", "shed_closed2"],
            },
            Self::Sawmill => &[
                "sawmill_building", "shed_open_sawmill", "shed_open_big_complete", "shed_closed",
            ],
            Self::General => match region {
                TownRegion::Livonia => &["shed_closed2", "cementworks_hall2_grey", "factory_small", "garage_big", "shed_open_big_complete", "shed_closed"],
                _ => &["factory_small", "garage_big", "shed_closed", "cementworks_hall1", "cementworks_hall2_grey", "shed_open_big_complete"],
            },
        }
    }

    /// Secondary halls, workshops, garages and sheds lining the wings.
    fn secondary(self, region: TownRegion) -> &'static [&'static str] {
        match self {
            Self::Factory => &[
                "workshop1", "workshop2", "workshop3", "workshop4", "workshop5",
                "repair_center", "garage_office", "shed_closed", "power_station", "water_station",
            ],
            Self::Logistics => match region {
                TownRegion::Livonia => &["garage_row_small", "garage_office", "repair_center", "shed_open_small_complete", "shed_closed2", "workshop2", "workshop4"],
                _ => &["garage_row_small", "garage_row_big", "garage_office", "repair_center", "shed_open_small_complete", "shed_closed", "workshop1", "workshop3"],
            },
            Self::Sawmill => &[
                "shed_open_sawmill", "shed_open_small_complete", "shed_open_big_complete",
                "workshop1", "workshop2", "workshop3", "workshop4", "garage_office",
            ],
            Self::General => &[
                "workshop1", "workshop2", "workshop3", "workshop4", "workshop5",
                "repair_center", "garage_office", "garage_row_small", "shed_closed", "shed_open_small_complete",
            ],
        }
    }
}

impl Builder<'_> {
    pub fn place_industrial(&mut self, rng: &mut StdRng) {
        let want = self.g.industrial.clone();
        if want.count == 0 {
            return;
        }
        // Only run if at least one industrial hall/workshop model is available on disk (keeps
        // lightweight synthetic unit tests without industrial models clean and predictable).
        if !self.has_any_industrial_building() {
            return;
        }
        let (lo, hi) = (want.buildings[0].min(want.buildings[1]).max(1), want.buildings[0].max(want.buildings[1]).max(1));
        let mut placed_centres: Vec<Point> = Vec::new();
        for n in 0..want.count {
            let profile = Profile::choose(want.kind, rng);
            let target = rng.gen_range(lo..=hi) as usize;
            if let Some(centre) = self.build_industrial_district(n, profile, target, &want, &placed_centres, rng) {
                placed_centres.push(centre);
            }
        }
    }

    fn has_any_industrial_building(&mut self) -> bool {
        let user_works: Vec<String> = self.g.buildings.iter()
            .filter(|b| b.role == TownRole::Works && b.weight > 0.0 && b.prefab.is_none() && !b.model.trim().is_empty())
            .map(|b| b.model.clone())
            .collect();
        if user_works.iter().any(|p| self.model(p).is_some()) {
            return true;
        }
        const PROBE: [&str; 8] = [
            "factory_small", "factory_lathes", "workshop1", "workshop2",
            "garage_big", "shed_closed", "sawmill_building", "cementworks_hall1",
        ];
        PROBE.iter().any(|n| self.model(path(n)).is_some())
    }

    fn build_industrial_district(
        &mut self,
        index: u32,
        profile: Profile,
        target: usize,
        want: &TownIndustrial,
        previous: &[Point],
        rng: &mut StdRng,
    ) -> Option<Point> {
        // Choose district footprint scaled to target building count, shrinking cleanly if the town
        // or terrain leaves tighter room.
        let (base_w, base_d) = if target <= 4 {
            (rng.gen_range(84.0..102.0f32), rng.gen_range(72.0..88.0f32))
        } else if target <= 6 {
            (rng.gen_range(102.0..124.0f32), rng.gen_range(84.0..104.0f32))
        } else {
            (rng.gen_range(118.0..144.0f32), rng.gen_range(96.0..120.0f32))
        };
        let out = rng.gen_range(0.72..0.92f32);
        // Prefer main and side roads; penalise dirt lanes slightly rather than forbidding them.
        let roads = |k: usize| {
            let rk = self.road_kind(k);
            Some(if rk == 0 { 0.0 } else if rk == 1 { 0.15 } else { 0.55 })
        };
        // Multiple industrial districts either cluster into one larger industrial belt (50%) or sit
        // on opposite edges of the town.
        let cluster = index > 0 && rng.gen_bool(0.5);
        let mut chosen = None;
        for shrink in [1.0f32, 0.86, 0.74, 0.62] {
            let (w, d) = ((base_w * shrink).max(58.0), (base_d * shrink).max(54.0));
            let mut spots = self.grounds(w, d, out, RISE, roads, rng);
            if spots.is_empty() {
                continue;
            }
            if !previous.is_empty() {
                let rad = self.area.radius.max(100.0);
                spots.sort_by(|a, b| {
                    let score = |s: &(f32, usize, f32, f32, Footprint)| {
                        let nearest = previous.iter()
                            .map(|q| (q[0] - s.4.centre[0]).hypot(q[1] - s.4.centre[1]))
                            .fold(f32::MAX, f32::min);
                        if cluster {
                            s.0 + (nearest / rad) * 0.8
                        } else {
                            s.0 + (1.0 - (nearest / (rad * 1.1)).min(1.0)) * 0.9
                        }
                    };
                    score(a).total_cmp(&score(b))
                });
            }
            if let Some(&(_, street, side, t, foot)) = spots.first() {
                chosen = Some((street, side, t, foot));
                break;
            }
        }
        let (street, side, t, foot) = chosen?;
        let mirror = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
        let g = Ground { foot, mirror };
        let [hx, hy] = foot.half;
        let (wide, deep) = (hx * 2.0, hy * 2.0);
        let yard = Yard::open(&foot);
        let outline = foot.corners().to_vec();

        // Gate position along the street front and central driving spine.
        let gate_x = wide * rng.gen_range(0.38..0.62);
        let spine_end = (deep * rng.gen_range(0.68..0.82)).min(deep - 14.0).max(deep * 0.55);

        // Paint concrete/tarmac surface across the whole district + entry apron to the street edge.
        self.plazas.push(outline.clone());
        let runs = self.runs(street, t, &g);
        let gate_t = t + mirror * runs * (gate_x - wide * 0.5);
        let road_half = (self.net.streets[street].half - 0.1).max(0.5);
        let apron_far = self.edge(street, gate_t) + 1.4;
        let at_s = |tt: f32, dd: f32| self.at(street, side, tt, dd).0;
        self.plazas.push(vec![
            at_s(gate_t - 5.4, road_half),
            at_s(gate_t + 5.4, road_half),
            at_s(gate_t + 5.4, apron_far),
            at_s(gate_t - 5.4, apron_far),
        ]);

        // Lay concrete road panels along the central driving spine.
        self.lay_spine_panels(&g, gate_x, 1.5, spine_end, rng);

        // Reserve the driving spine and gate clearance before placing props or buildings.
        let spine_free = g.part([gate_x - (SPINE_HALF - 0.5), gate_x + (SPINE_HALF - 0.5)], [0.0, spine_end]);
        self.free.push(spine_free);

        // Determine which side near the gate holds the guardhouse and which holds staff/truck parking.
        let left_w = gate_x - SPINE_HALF - BLD_MARGIN;
        let right_w = wide - (gate_x + SPINE_HALF) - BLD_MARGIN;
        let guard_side = if right_w >= left_w { 1.0f32 } else { -1.0 };

        // 1. Entrance guardhouse + concrete barriers + front staff/delivery parking bay.
        let fenced = rng.gen::<f32>() < want.fenced;
        if fenced || rng.gen_bool(0.5) {
            self.place_guardhouse(&g, &yard, gate_x, guard_side, wide, rng);
        }
        self.place_front_parking(&g, street, side, t, gate_x, -guard_side, wide, want, rng);

        // 2. Decide which rear/side quadrant acts as the dedicated technical & container zone so the
        //    district has a clear industrial zoning (halls vs tanks/containers/timber yard).
        let tech_on_right = if (right_w - left_w).abs() > 8.0 { right_w > left_w } else { rng.gen_bool(0.5) };
        let tech_x = if tech_on_right {
            [(gate_x + SPINE_HALF + 2.0).min(wide - 24.0), wide - BLD_MARGIN]
        } else {
            [BLD_MARGIN, (gate_x - SPINE_HALF - 2.0).max(24.0)]
        };
        let tech_y = [deep * 0.44, deep - BLD_MARGIN];

        // 3. Place main buildings (anchor halls + wing workshops/warehouses/garages) orthogonally
        //    around the central spine and cross-apron, all facing inward toward the yard.
        let buildings_placed = self.place_industrial_halls(
            &g, street, side, t, profile, target, gate_x, spine_end, tech_x, tech_y, rng,
        );
        if buildings_placed == 0 {
            // Roll back surface plaza if nothing could stand here (e.g. steep/blocked site).
            self.plazas.pop();
            self.plazas.pop();
            return None;
        }

        // 4. Industrial landmarks: smokestack, tank battery, overhead pipe run, transformer station,
        //    and illuminant tower / crane.
        if rng.gen::<f32>() < want.landmarks {
            self.place_industrial_landmarks(&g, &yard, profile, wide, deep, tech_x, tech_y, rng);
        }

        // 5. Organized shipping container lanes (parallel rows with forklift/truck aisle).
        if want.containers > 0.01 {
            let boost = if profile == Profile::Logistics { 1.25 } else if profile == Profile::Sawmill { 0.45 } else { 1.0 };
            self.place_container_yard(&g, wide, deep, gate_x, (want.containers * boost).clamp(0.0, 1.0), rng);
        }

        // 6. Industrial trucks, trailers and heavy machinery wrecks parked cleanly at aprons/bays.
        if want.trucks > 0.01 {
            self.place_industrial_trucks(&g, profile, wide, deep, gate_x, spine_end, want.trucks, rng);
        }

        // 7. Grouped material stacks (boards/timbers for Sawmill; pipes/panels/coils/pallets/tires
        //    for Factory/Logistics/General), industrial floodlights (`lamp_ind`), waste skips,
        //    oil stains, concrete cracks and wall-edge weeds.
        if want.details > 0.01 {
            self.place_industrial_details(&g, &yard, profile, wide, deep, gate_x, spine_end, want.details, rng);
        }

        // 8. Industrial perimeter wall with damaged panels and wide double-leaf gate at `gate_x`.
        if fenced {
            self.fence_industrial(&g, wide, deep, gate_x, rng);
        }

        // Reserve the district footprint so houses, plots and trees stay out.
        self.kept.push(foot.grown(1.0));
        self.free.push(foot.grown(0.5));
        Some(foot.centre)
    }

    fn lay_spine_panels(&mut self, g: &Ground, gate_x: f32, y_start: f32, y_end: f32, rng: &mut StdRng) {
        if let Some(m) = self.model(path("decal_concrete_panels")) {
            let step = 12.6f32;
            let mut y = y_start;
            while y + 10.0 <= y_end {
                let (o, _) = self.pose(&m, 0, g.at(gate_x, y + 6.25), g.towards(0.0, 1.0), 0.0);
                self.out.objects.push(o);
                y += step;
            }
        } else if let Some(m) = self.model(path("path_panels_damaged")) {
            for dx in [-1.4f32, 1.4] {
                self.panels(&m, &[g.at(gate_x + dx, y_start), g.at(gate_x + dx, y_end)]);
            }
        }
        // Subtle wear decals & manholes along the driving lane.
        let mut y = y_start + rng.gen_range(5.0..10.0);
        while y < y_end - 4.0 {
            if rng.gen_bool(0.45) {
                self.litter("decal_damage_long1", g.at(gate_x + rng.gen_range(-2.6..2.6), y), g.towards(0.0, 1.0) + rng.gen_range(-0.12..0.12));
            }
            if rng.gen_bool(0.28) {
                self.litter("decal_manhole", g.at(gate_x + rng.gen_range(-3.5..3.5), y + 2.0), g.towards(0.0, 1.0));
            }
            y += rng.gen_range(12.0..19.0);
        }
    }

    fn place_guardhouse(&mut self, g: &Ground, yard: &Yard, gate_x: f32, side: f32, wide: f32, rng: &mut StdRng) {
        let gx = (gate_x + side * 8.4).clamp(5.2, wide - 5.2);
        let gy = 5.6f32;
        if let Some(m) = self.model(path("guardhouse")) {
            let face = self.front_of(&m, TownFront::Auto, rng);
            let (o, f) = self.pose(&m, face, g.at(gx, gy), g.towards(-side, 0.0), 0.0);
            if !self.site.solids.hit(&f, 0.8) && !self.free.hit(&f, 0.1) && self.off_roads(&f, 1.5) {
                self.put_building(o, f, path("guardhouse"), rng);
                // Concrete barrier and bin beside the guardhouse.
                self.set("roadblock_cncblock", yard, g.at(gate_x + side * 5.8, 3.0), g.towards(0.0, -1.0), 0.0, 0.15, rng);
                self.set("garbage_bin", yard, g.at(gx, gy + 2.8), g.towards(-side, 0.0), 0.0, 0.1, rng);
            }
        }
        // Entrance industrial lamp facing into the gate apron.
        self.place_ind_lamp(g, gate_x + side * 5.8, 2.2, g.towards(-side, 0.2), rng);
    }

    #[allow(clippy::too_many_arguments)]
    fn place_front_parking(
        &mut self,
        g: &Ground,
        street: usize,
        _side: f32,
        _t: f32,
        gate_x: f32,
        side: f32,
        wide: f32,
        want: &TownIndustrial,
        rng: &mut StdRng,
    ) {
        // Place a neat strip of painted parking bays inside the front fence on the opposite side
        // of the gate from the guardhouse, just like Chernarus #4/#5 and BalticRus #3/#6.
        let (x0, x1) = if side > 0.0 {
            (gate_x + SPINE_HALF + 2.5, wide - 3.5)
        } else {
            (3.5, gate_x - SPINE_HALF - 2.5)
        };
        let avail = x1 - x0;
        if avail < 12.0 {
            return;
        }
        let bays = ((avail - 1.0) / PITCH).floor().clamp(3.0, 7.0) as u32;
        let len = bays as f32 * PITCH;
        let start_x = if side > 0.0 { x0 + 0.5 } else { x1 - len - 0.5 };
        let bay_y = 4.6f32;
        let foot = g.part([start_x, start_x + len], [bay_y - BAY * 0.5, bay_y + BAY * 0.5]);
        if self.site.solids.hit(&foot, 0.4) || self.free.hit(&foot, 0.2) || self.unevenness(&foot) > 1.8 {
            return;
        }
        let mut parks = self.g.car_parks.clone();
        parks.kerbs = false;
        parks.cars = (want.trucks * 0.55).clamp(0.15, 0.55);
        // Draw bay divider lines along y, facing inward into the yard.
        if let Some(m) = self.model(path("misc_football_line")) {
            let dir = g.towards(0.0, 1.0);
            for k in 0..=bays {
                let lx = start_x + k as f32 * PITCH;
                let (o, _) = self.pose(&m, 0, g.at(lx, bay_y), dir, 0.0);
                self.out.objects.push(o);
            }
        }
        // Park 1..=3 worker cars / utility vehicles in the bays.
        let outline = g.foot.corners().to_vec();
        for k in 0..bays {
            if rng.gen::<f32>() < parks.cars {
                let cx = start_x + (k as f32 + 0.5) * PITCH;
                let car = if rng.gen_bool(0.22) { "wreck_uaz" } else { Self::car_for(TownRole::Garage, rng) };
                let flip = if rng.gen_bool(0.5) { 0.0 } else { PI };
                self.car(car, g.at(cx, bay_y), g.towards(0.0, 1.0) + flip, rng.gen_range(-4.0..4.0), Some(&outline));
            }
        }
        // Keep a driving lane clear immediately behind the parking bays.
        self.free.push(g.part([start_x, start_x + len], [bay_y + BAY * 0.5, bay_y + BAY * 0.5 + LANE * 0.85]));
        let _ = street;
    }

    #[allow(clippy::too_many_arguments)]
    fn place_industrial_halls(
        &mut self,
        g: &Ground,
        street: usize,
        side: f32,
        t: f32,
        profile: Profile,
        target: usize,
        gate_x: f32,
        spine_end: f32,
        tech_x: [f32; 2],
        tech_y: [f32; 2],
        rng: &mut StdRng,
    ) -> usize {
        let [hx, hy] = g.foot.half;
        let (wide, deep) = (hx * 2.0, hy * 2.0);
        let region = self.g.region;

        // Collect user-configured `TownRole::Works` models alongside profile vanilla pools.
        let user_works: Vec<(String, TownFront)> = self.g.buildings.iter()
            .filter(|b| b.role == TownRole::Works && b.weight > 0.0 && b.prefab.is_none() && !b.model.trim().is_empty())
            .map(|b| (b.model.clone(), b.front))
            .collect();

        let pick_pool = |names: &[&str], allow_user: bool, bld: &mut Self, rng: &mut StdRng| -> Vec<(String, TownFront, Model)> {
            let mut out: Vec<(String, TownFront, Model)> = Vec::new();
            for &n in names {
                let p = path(n);
                if !p.is_empty() {
                    if let Some(m) = bld.model(p) {
                        out.push((p.to_string(), TownFront::Auto, m));
                    }
                }
            }
            if allow_user {
                for (p, fr) in &user_works {
                    if !out.iter().any(|(q, ..)| q.eq_ignore_ascii_case(p)) {
                        if let Some(m) = bld.model(p) {
                            out.push((p.clone(), *fr, m));
                        }
                    }
                }
            }
            out.shuffle(rng);
            out
        };

        let anchor_pool = pick_pool(profile.anchors(region), profile == Profile::General || profile == Profile::Factory, self, rng);
        let mut sec_pool = pick_pool(profile.secondary(region), true, self, rng);
        if sec_pool.is_empty() {
            sec_pool = anchor_pool.clone();
        }
        if anchor_pool.is_empty() && sec_pool.is_empty() {
            return 0;
        }

        let runs = self.runs(street, t, g);
        let road_edge = self.edge(street, t);
        let inner = g.foot.grown(-BLD_MARGIN);
        let tech_rect = g.part(tech_x, tech_y);
        let mut count = 0usize;

        let try_place = |bld: &mut Self, model_path: &str, front: TownFront, m: &Model, at: Point, towards: f32, gap: f32, avoid_tech: bool, rng: &mut StdRng| -> bool {
            let face = bld.front_of(m, front, rng);
            let (o, f) = bld.pose(m, face, at, towards, 0.0);
            // Must stay wholly inside the walled yard with margin.
            let inside = f.corners().iter().all(|c| {
                let l = inner.local(*c);
                l[0].abs() <= inner.half[0] && l[1].abs() <= inner.half[1]
            });
            if !inside || bld.site.solids.hit(&f, gap) || bld.free.hit(&f, 0.3) || !bld.off_roads(&f, 2.0) {
                return false;
            }
            if avoid_tech && f.gap(&tech_rect) < 0.0 {
                return false;
            }
            if !bld.fits(&f, &Room { others: gap, road: 2.0, behind: 0.0 }) {
                return false;
            }
            bld.put_building(o, f, model_path, rng);
            let l = g.foot.local(f.centre);
            let near = road_edge + l[1] + hy;
            let (hw, hd) = m.half(face);
            bld.placed.push(Placed {
                role: TownRole::Works,
                street,
                side,
                t: t + runs * l[0],
                half: hw,
                front: near - hd,
                back: near + hd,
                foot: f,
            });
            true
        };

        // --- Slot 1: Main Anchor Hall closing the back or the non-tech rear quadrant ---
        let anchor_cx = if tech_x[0] > gate_x {
            // Tech zone is on the right: anchor sits on the left/centre-back.
            (gate_x * 0.55).clamp(wide * 0.25, wide * 0.55)
        } else {
            // Tech zone is on the left: anchor sits on the right/centre-back.
            (gate_x + (wide - gate_x) * 0.45).clamp(wide * 0.45, wide * 0.75)
        };
        let mut placed_anchor = false;
        for (p, fr, m) in anchor_pool.iter().chain(sec_pool.iter()) {
            let face = self.front_of(m, *fr, rng);
            let (hw, hd) = m.half(face);
            // Try placing against the back edge facing forward (-y) toward the gate/spine.
            for &cx in &[anchor_cx, gate_x, wide * 0.5, wide - anchor_cx] {
                let x = cx.clamp(BLD_MARGIN + hw + 0.5, (wide - BLD_MARGIN - hw - 0.5).max(BLD_MARGIN + hw + 0.5));
                let y = deep - BLD_MARGIN - hd - 0.8;
                if y - hd > 14.0 && try_place(self, p, *fr, m, g.at(x, y), g.towards(0.0, -1.0), 3.6, false, rng) {
                    count += 1;
                    placed_anchor = true;
                    break;
                }
            }
            if placed_anchor {
                break;
            }
        }

        // --- Slots 2..N: Orthogonal wing rows facing the central driving spine ---
        // Left wing buildings face +x (into spine); right wing buildings face -x (into spine).
        let mut wing_slots: Vec<(f32, f32, f32, f32, bool)> = Vec::new();
        // (x_anchor_edge, y_start, y_end, inward_dir_x, is_left)
        let left_avail = gate_x - SPINE_HALF - BLD_MARGIN;
        let right_avail = wide - (gate_x + SPINE_HALF) - BLD_MARGIN;
        if left_avail >= 9.0 {
            wing_slots.push((BLD_MARGIN, 15.0, deep - BLD_MARGIN, 1.0, true));
        }
        if right_avail >= 9.0 {
            wing_slots.push((wide - BLD_MARGIN, 15.0, deep - BLD_MARGIN, -1.0, false));
        }
        // Shuffle wing order so left/right vary by seed.
        wing_slots.shuffle(rng);

        // First pass: place larger/medium halls cleanly along the outer walls facing the spine,
        // keeping the designated tech quadrant free so smokestacks/tanks/containers have room.
        // Second pass relaxes tech exclusion and uses a tighter 2.8 m gap for smaller workshops
        // and sheds so the district reaches its target building count even next to massive halls.
        for (avoid_tech, gap) in [(true, 4.0f32), (false, 2.8f32)] {
            if count >= target {
                break;
            }
            for &(wall_x, y0, y1, dir_x, is_left) in &wing_slots {
                let mut y = y0 + rng.gen_range(0.0..4.0);
                while y < y1 - 8.0 && count < target {
                    let mut placed_here = false;
                    // Mix anchor & secondary pools for variety, prioritising larger halls early.
                    let use_large = avoid_tech && count < 2 && rng.gen_bool(0.55);
                    let candidates: Vec<(String, TownFront, Model)> = if use_large {
                        anchor_pool.iter().chain(sec_pool.iter()).cloned().collect()
                    } else {
                        sec_pool.iter().chain(anchor_pool.iter()).cloned().collect()
                    };
                    let start = rng.gen_range(0..candidates.len().max(1));
                    for step in 0..candidates.len() {
                        let (p, fr, m) = &candidates[(start + step) % candidates.len()];
                        let face = self.front_of(m, *fr, rng);
                        let (hw, hd) = m.half(face);
                        // Building faces inward (+dir_x), so its depth `hd` extends along x and its
                        // width `hw` extends along y!
                        let wing_depth = if is_left { gate_x - SPINE_HALF - BLD_MARGIN } else { wide - (gate_x + SPINE_HALF) - BLD_MARGIN };
                        if hd * 2.0 > wing_depth + 0.5 {
                            continue;
                        }
                        let cx = wall_x + dir_x * (hd + 0.8);
                        let cy = y + hw;
                        if cy + hw > y1 {
                            continue;
                        }
                        if try_place(self, p, *fr, m, g.at(cx, cy), g.towards(dir_x, 0.0), gap, avoid_tech, rng) {
                            count += 1;
                            y = cy + hw + rng.gen_range(3.5..7.5);
                            placed_here = true;
                            break;
                        }
                    }
                    if !placed_here {
                        y += 6.0;
                    }
                }
            }
            // Also try placing a secondary building along the front/back facing y if we still need more.
            if count < target {
                for &by in &[deep - BLD_MARGIN - 8.0, spine_end + 8.0, 14.0] {
                    if count >= target || by < 10.0 || by > deep - 8.0 {
                        continue;
                    }
                    let mut x = BLD_MARGIN + 6.0;
                    while x < wide - BLD_MARGIN - 6.0 && count < target {
                        let mut ok = false;
                        let start = rng.gen_range(0..sec_pool.len().max(1));
                        for step in 0..sec_pool.len() {
                            let (p, fr, m) = &sec_pool[(start + step) % sec_pool.len()];
                            let face = self.front_of(m, *fr, rng);
                            let (hw, _hd) = m.half(face);
                            let dir_y = if by > deep * 0.5 { -1.0 } else { 1.0 };
                            if try_place(self, p, *fr, m, g.at(x + hw, by), g.towards(0.0, dir_y), gap, avoid_tech, rng) {
                                count += 1;
                                x += hw * 2.0 + rng.gen_range(4.0..7.5);
                                ok = true;
                                break;
                            }
                        }
                        if !ok {
                            x += 8.0;
                        }
                    }
                }
            }
        }
        let _ = stem;
        count
    }

    #[allow(clippy::too_many_arguments)]
    fn place_industrial_landmarks(
        &mut self,
        g: &Ground,
        yard: &Yard,
        profile: Profile,
        wide: f32,
        deep: f32,
        tech_x: [f32; 2],
        tech_y: [f32; 2],
        rng: &mut StdRng,
    ) {
        let inner = g.foot.grown(-3.2);
        let fits_here = |bld: &Self, f: &Footprint, gap: f32| {
            let inside = f.corners().iter().all(|c| {
                let l = inner.local(*c);
                l[0].abs() <= inner.half[0] && l[1].abs() <= inner.half[1]
            });
            inside && !bld.site.solids.hit(f, gap) && !bld.free.hit(f, 0.3) && bld.off_roads(f, 2.0) && bld.unevenness(f) < 3.0
        };

        // 1. Tall industrial silhouette: smokestack or sawmill illuminant tower.
        let want_stack = match profile {
            Profile::Factory => 0.95,
            Profile::General => 0.70,
            Profile::Sawmill => 0.85,
            Profile::Logistics => 0.30,
        };
        if rng.gen::<f32>() < want_stack {
            let stacks: &[&str] = match profile {
                Profile::Factory => &["smokestack_medium", "smokestack_brick", "smokestack_metal", "smokestack_big"],
                Profile::Sawmill => &["sawmill_illuminanttower", "smokestack_brick", "smokestack_metal"],
                _ => &["smokestack_brick", "smokestack_medium", "smokestack_metal", "sawmill_illuminanttower"],
            };
            let name = *stacks.choose(rng).unwrap();
            if let Some(m) = self.model(path(name)) {
                let candidates = [
                    g.at((tech_x[0] + tech_x[1]) * 0.5, tech_y[1] - 6.0),
                    g.at(tech_x[0] + 6.0, tech_y[1] - 6.0),
                    g.at(tech_x[1] - 6.0, tech_y[1] - 6.0),
                    g.at(wide * 0.5, deep - 9.0),
                    g.at(9.0, deep - 9.0),
                    g.at(wide - 9.0, deep - 9.0),
                ];
                for p in candidates {
                    let (o, f) = self.pose(&m, 0, p, g.towards(0.0, -1.0), 0.0);
                    if fits_here(self, &f, 2.5) {
                        self.put_building(o, f, path(name), rng);
                        break;
                    }
                }
            }
        }

        // 2. Tank battery: either 1-2 large cylindrical tanks (`tank_big`) or a parallel row of
        //    2-4 horizontal fuel/chemical tanks (`tank_medium_stairs` / `tank_medium`).
        let want_tanks = match profile {
            Profile::Factory => 0.95,
            Profile::General => 0.80,
            Profile::Logistics => 0.55,
            Profile::Sawmill => 0.35,
        };
        if rng.gen::<f32>() < want_tanks {
            let mut placed_big = false;
            if matches!(profile, Profile::Factory | Profile::General) && rng.gen_bool(0.55) {
                if let Some(m) = self.model(path("tank_big")) {
                    for &[tx, ty] in &[
                        [(tech_x[0] + tech_x[1]) * 0.5, (tech_y[0] + tech_y[1]) * 0.5],
                        [tech_x[0] + 9.0, tech_y[0] + 9.0],
                        [tech_x[1] - 9.0, tech_y[0] + 9.0],
                        [wide - 12.0, deep - 14.0],
                        [12.0, deep - 14.0],
                    ] {
                        let (o, f) = self.pose(&m, 0, g.at(tx, ty), g.towards(0.0, -1.0), 0.0);
                        if fits_here(self, &f, 2.2) {
                            self.put(o, f);
                            placed_big = true;
                            // Try a twin tank right next to it (17.5 m centre-to-centre).
                            for [dx, dy] in [[17.5f32, 0.0], [-17.5, 0.0], [0.0, 17.5], [0.0, -17.5]] {
                                let (o2, f2) = self.pose(&m, 0, g.at(tx + dx, ty + dy), g.towards(0.0, -1.0), 0.0);
                                if fits_here(self, &f2, 1.8) {
                                    self.put(o2, f2);
                                    break;
                                }
                            }
                            break;
                        }
                    }
                }
            }
            if !placed_big || rng.gen_bool(0.45) {
                // Neat parallel battery of 2-4 medium tanks (`tank_medium_stairs` / `tank_medium`).
                let name = if rng.gen_bool(0.65) { "tank_medium_stairs" } else { "tank_medium" };
                if let Some(m) = self.model(path(name)) {
                    let count = rng.gen_range(2..=4usize);
                    let spots = [
                        (tech_x[0] + 6.0, tech_y[0] + 6.0),
                        (tech_x[1] - 6.0, tech_y[0] + 6.0),
                        (tech_x[0] + 6.0, tech_y[1] - 12.0),
                        (9.0, deep * 0.35),
                        (wide - 9.0, deep * 0.35),
                    ];
                    for (bx, by) in spots {
                        let mut any = false;
                        for k in 0..count {
                            let p = g.at(bx, by + k as f32 * 3.6);
                            let (o, f) = self.pose(&m, 0, p, g.towards(0.0, -1.0), 0.0);
                            if fits_here(self, &f, 0.8) {
                                self.put(o, f);
                                any = true;
                            }
                        }
                        if any {
                            // Small gas/rusty utility tank right beside the battery.
                            self.set("tank_small_rusty", yard, g.at(bx + 5.8, by + 1.5), g.towards(0.0, -1.0), 0.0, 0.3, rng);
                            break;
                        }
                    }
                }
            }
        }

        // 3. Transformer substation in a technical corner.
        if rng.gen_bool(0.75) {
            let xform = if rng.gen_bool(0.6) { "power_transformer_build" } else { "power_transformer_small" };
            if let Some(m) = self.model(path(xform)) {
                for [tx, ty] in [
                    [wide - 5.2, deep - 5.2], [5.2, deep - 5.2],
                    [tech_x[1] - 4.5, tech_y[0] + 4.0], [tech_x[0] + 4.5, tech_y[0] + 4.0],
                ] {
                    let (o, f) = self.pose(&m, 0, g.at(tx, ty), g.towards(0.0, -1.0), 0.0);
                    if fits_here(self, &f, 1.5) {
                        self.put(o, f);
                        break;
                    }
                }
            }
        }

        // 4. Clean straight overhead/ground pipe run along the rear or technical wall (Chernarus
        //    #1/#4/#5 & Livonia #2/#3 pattern).
        let want_pipes = match profile {
            Profile::Factory => 0.85,
            Profile::General => 0.55,
            _ => 0.25,
        };
        if rng.gen::<f32>() < want_pipes {
            // `pipe_med_9m` runs along local X (8.83 m); `pipe_small2_8m` on Livonia runs ~8 m.
            let pipe_name = if self.g.region == TownRegion::Livonia && self.model(path("pipe_small2_8m")).is_some() {
                "pipe_small2_8m"
            } else {
                "pipe_med_9m"
            };
            if let Some(m) = self.model(path(pipe_name)) {
                let (hx, hz) = m.info.footprint();
                let along_x = hx >= hz;
                let step = (hx.max(hz) * 2.0 - 0.15).max(6.0);
                // Try straight runs of 2-4 segments along the back wall and both side walls.
                let runs_to_try = [
                    (tech_x[0] + 4.0, deep - 3.6, 1.0f32, 0.0f32),
                    (6.0, deep - 3.6, 1.0, 0.0),
                    (wide - 3.6, 16.0, 0.0, 1.0),
                    (3.6, 16.0, 0.0, 1.0),
                    (wide - 3.6, deep * 0.45, 0.0, 1.0),
                    (3.6, deep * 0.45, 0.0, 1.0),
                ];
                for (sx, sy, dx, dy) in runs_to_try {
                    let segs = rng.gen_range(2..=4usize);
                    let dir = if along_x {
                        g.towards(-dy, dx)
                    } else {
                        g.towards(dx, dy)
                    };
                    let mut placed = 0;
                    for k in 0..segs {
                        let p = g.at(sx + dx * (k as f32 + 0.5) * step, sy + dy * (k as f32 + 0.5) * step);
                        let (o, f) = self.pose(&m, 0, p, dir, 0.0);
                        if fits_here(self, &f, 0.6) {
                            self.put(o, f);
                            placed += 1;
                        } else {
                            break;
                        }
                    }
                    if placed >= 2 {
                        break;
                    }
                }
            }
        }
    }

    fn place_container_yard(&mut self, g: &Ground, wide: f32, deep: f32, gate_x: f32, density: f32, rng: &mut StdRng) {
        // Build 1-3 parallel container rows (2-4 containers per row, side-by-side 3.1 m pitch,
        // 8.2 m aisle between rows) matching Chernarus #1/#5 and BalticRus #1 container yards.
        let inner = g.foot.grown(-3.0);
        let double_ok = rng.gen_bool(0.65);
        let rows_want = if density > 0.75 { 3 } else if density > 0.4 { 2 } else { 1 };
        let per_row = if density > 0.65 { rng.gen_range(3..=5usize) } else { rng.gen_range(2..=4usize) };

        // Candidate origins in left/right/rear open patches away from the central spine.
        let mut origins: Vec<(f32, f32, bool)> = vec![
            (gate_x + SPINE_HALF + 5.0, deep * 0.46, true),
            (6.0, deep * 0.46, true),
            (gate_x + SPINE_HALF + 5.0, 15.0, true),
            (6.0, 15.0, true),
            (wide * 0.25, deep - 16.0, false),
            (wide * 0.62, deep - 16.0, false),
        ];
        origins.shuffle(rng);

        let mut rows_done = 0usize;
        for (ox, oy, along_x_pitch) in origins {
            if rows_done >= rows_want {
                break;
            }
            for row_idx in 0..2 {
                if rows_done >= rows_want {
                    break;
                }
                let mut placed_in_row = 0usize;
                for k in 0..per_row {
                    if rng.gen::<f32>() > 0.88 {
                        continue; // natural gap in container stack
                    }
                    let use_double = double_ok && rng.gen_bool(0.55);
                    let name = if use_double {
                        *CONTAINERS_DOUBLE.choose(rng).unwrap()
                    } else {
                        *CONTAINERS_SINGLE.choose(rng).unwrap()
                    };
                    let Some(m) = self.model(path(name)).or_else(|| self.model(path("container_1a"))) else { continue };
                    let (cx, cy, towards) = if along_x_pitch {
                        (ox + k as f32 * 3.15, oy + row_idx as f32 * 9.8, g.towards(0.0, 1.0))
                    } else {
                        (ox + row_idx as f32 * 9.8, oy + k as f32 * 3.15, g.towards(1.0, 0.0))
                    };
                    let (o, f) = self.pose(&m, 0, g.at(cx, cy), towards, rng.gen_range(-1.5..1.5));
                    let inside = f.corners().iter().all(|c| {
                        let l = inner.local(*c);
                        l[0].abs() <= inner.half[0] && l[1].abs() <= inner.half[1]
                    });
                    if inside && !self.site.solids.hit(&f, 0.22) && !self.free.hit(&f, 0.2) && self.off_roads(&f, 1.5) && self.unevenness(&f) < 1.8 {
                        self.put(o, f);
                        placed_in_row += 1;
                    }
                }
                if placed_in_row >= 2 {
                    rows_done += 1;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn place_industrial_trucks(
        &mut self,
        g: &Ground,
        profile: Profile,
        wide: f32,
        deep: f32,
        gate_x: f32,
        spine_end: f32,
        density: f32,
        rng: &mut StdRng,
    ) {
        let count = ((wide * deep / 2400.0) * density * 1.4).round().clamp(1.0, 6.0) as usize;
        let pool: &[&str] = match profile {
            Profile::Factory => &TRUCKS_HEAVY,
            _ => &TRUCKS_GENERAL,
        };
        let inner = g.foot.grown(-4.5);
        for _ in 0..count {
            let name = *pool.choose(rng).unwrap();
            let Some(m) = self.model(path(name)).or_else(|| self.model(path("wreck_ural"))) else { continue };
            let (hx, hz) = m.info.footprint();
            let face = usize::from(hx > hz);
            for _ in 0..16 {
                // Prefer aprons beside the central spine and near rear/side loading yards, never
                // blocking the gate throat itself.
                let px = rng.gen_range(6.0..(wide - 6.0).max(7.0));
                let py = rng.gen_range(12.0..(deep - 6.0).max(13.0));
                if (px - gate_x).abs() < 4.5 && py < 18.0 {
                    continue;
                }
                let dir_idx = rng.gen_range(0..4);
                let dir = g.towards(0.0, 1.0) + dir_idx as f32 * FRAC_PI_2;
                let (o, f) = self.pose(&m, face, g.at(px, py), dir, rng.gen_range(-7.0..7.0));
                let inside = f.corners().iter().all(|c| {
                    let l = inner.local(*c);
                    l[0].abs() <= inner.half[0] && l[1].abs() <= inner.half[1]
                });
                if inside && !self.site.solids.hit(&f, 1.6) && !self.free.hit(&f, 0.2) && self.off_roads(&f, 2.0) && self.unevenness(&f) < 1.6 {
                    self.put(o, f);
                    // Oil stain under the parked truck/machinery.
                    let stain = if rng.gen_bool(0.5) { "wreck_decal_small1" } else { "wreck_decal_small2" };
                    self.litter(stain, g.at(px, py), dir);
                    break;
                }
            }
        }
        let _ = spine_end;
    }

    #[allow(clippy::too_many_arguments)]
    fn place_industrial_details(
        &mut self,
        g: &Ground,
        yard: &Yard,
        profile: Profile,
        wide: f32,
        deep: f32,
        gate_x: f32,
        spine_end: f32,
        density: f32,
        rng: &mut StdRng,
    ) {
        // 1. Industrial lamps (`lamp_ind`) spaced every 22-28 m along both edges of the driving
        //    spine (arm pointing into the lane) plus corner yard lighting.
        let mut y = 14.0f32;
        while y < spine_end - 2.0 {
            for s in [-1.0f32, 1.0] {
                if rng.gen::<f32>() < 0.78 * density + 0.15 {
                    let lx = (gate_x + s * (SPINE_HALF + 0.4)).clamp(2.5, wide - 2.5);
                    self.place_ind_lamp(g, lx, y, g.towards(-s, 0.0), rng);
                }
            }
            y += rng.gen_range(22.0..28.0);
        }
        for [lx, ly, dx, dy] in [
            [3.2, deep - 3.2, 1.0, -1.0],
            [wide - 3.2, deep - 3.2, -1.0, -1.0],
            [3.2, deep * 0.5, 1.0, 0.0],
            [wide - 3.2, deep * 0.5, -1.0, 0.0],
        ] {
            if rng.gen::<f32>() < 0.6 * density {
                self.place_ind_lamp(g, lx, ly, g.towards(dx, dy), rng);
            }
        }

        // 2. Grouped material stockpiles: neat pairs/triples aligned to the district axes.
        let clusters: &[(&str, usize, f32)] = match profile {
            Profile::Sawmill => &[
                ("misc_boardspack1", 3, 2.8), ("misc_boardspack2", 3, 2.8), ("misc_boardspack3", 2, 2.8),
                ("misc_timbers1", 2, 3.4), ("misc_timbers2", 2, 3.4), ("misc_timbers3", 2, 3.4),
                ("misc_timbers_log1", 2, 3.8), ("misc_timbers_log2", 2, 3.8),
                ("misc_pallets3", 2, 2.4), ("misc_gcontainer_big", 1, 4.0),
            ],
            Profile::Factory => &[
                ("misc_concretepanels", 2, 3.2), ("misc_concretepipe", 2, 3.4), ("misc_pipes", 2, 3.0),
                ("misc_coil", 2, 4.0), ("misc_pallets3", 2, 2.4), ("misc_pallets1", 2, 2.4),
                ("misc_tirepile_large", 1, 3.2), ("misc_gcontainer_big", 2, 4.0),
                ("misc_boxwooden", 3, 1.8), ("misc_weldingtrolley_01", 1, 1.8),
            ],
            Profile::Logistics => &[
                ("misc_pallets3", 3, 2.3), ("misc_pallets1", 3, 2.3), ("misc_pallet", 3, 1.8),
                ("misc_boxwooden", 3, 1.8), ("misc_boardspack1", 2, 2.8), ("misc_coil", 2, 4.0),
                ("misc_tirepile", 2, 2.8), ("misc_gcontainer_big", 2, 4.0), ("garbage_container", 2, 2.2),
            ],
            Profile::General => &[
                ("misc_concretepanels", 2, 3.2), ("misc_boardspack1", 2, 2.8), ("misc_pipes", 2, 3.0),
                ("misc_coil", 2, 4.0), ("misc_pallets3", 2, 2.4), ("misc_pallets1", 2, 2.4),
                ("misc_concretepipe", 2, 3.4), ("misc_tirepile", 1, 2.8), ("misc_gcontainer_big", 1, 4.0),
                ("misc_boxwooden", 3, 1.8), ("garbage_container", 2, 2.2),
            ],
        };

        let inner = g.foot.grown(-2.6);
        let group_count = ((wide * deep / 680.0) * density).round().clamp(6.0, 24.0) as usize;
        for _ in 0..group_count {
            let &(name, max_k, step) = clusters.choose(rng).unwrap();
            let Some(m) = self.model(path(name)) else { continue };
            let k_want = rng.gen_range(1..=max_k);
            for _ in 0..14 {
                let px = rng.gen_range(3.5..(wide - 3.5).max(4.0));
                let py = rng.gen_range(4.0..(deep - 3.5).max(5.0));
                let horiz = rng.gen_bool(0.5);
                let dir = g.towards(0.0, 1.0) + rng.gen_range(0..4) as f32 * FRAC_PI_2;
                let mut placed = 0;
                for k in 0..k_want {
                    let at = if horiz { g.at(px + k as f32 * step, py) } else { g.at(px, py + k as f32 * step) };
                    let (o, f) = self.pose(&m, 0, at, dir, rng.gen_range(-4.0..4.0));
                    let inside = f.corners().iter().all(|c| {
                        let l = inner.local(*c);
                        l[0].abs() <= inner.half[0] && l[1].abs() <= inner.half[1]
                    });
                    if inside && !self.site.solids.hit(&f, 0.35) && !self.free.hit(&f, 0.2) && self.off_roads(&f, 1.2) && self.unevenness(&f) < 1.6 {
                        self.put(o, f);
                        placed += 1;
                    }
                }
                if placed > 0 {
                    break;
                }
            }
        }

        // 3. Oil/grime stains across work aprons.
        let stains = ((wide * deep / 1600.0) * density).round().clamp(2.0, 10.0) as usize;
        for _ in 0..stains {
            let p = g.at(rng.gen_range(4.0..(wide - 4.0).max(5.0)), rng.gen_range(4.0..(deep - 4.0).max(5.0)));
            let decal = match rng.gen_range(0..4) {
                0 => "wreck_decal_small1",
                1 => "wreck_decal_small2",
                2 => "decal_damage_long1",
                _ => "wreck_decal_big",
            };
            self.litter(decal, p, rng.gen_range(0.0..std::f32::consts::TAU));
        }

        // 4. Weeds tucked along the inside base of the industrial perimeter wall for abandoned
        //    DayZ atmosphere.
        if self.g.yards.weeds > 0.01 {
            let weeds = ["p_heracleum", "p_urtica"];
            for (a, b) in [
                ([1.6, 1.6], [1.6, deep - 1.6]),
                ([1.6, deep - 1.6], [wide - 1.6, deep - 1.6]),
                ([wide - 1.6, deep - 1.6], [wide - 1.6, 1.6]),
            ] {
                let len = f32::hypot(b[0] - a[0], b[1] - a[1]);
                let mut s = rng.gen_range(2.0..7.0);
                while s < len - 2.0 {
                    if rng.gen::<f32>() < self.g.yards.weeds * 0.55 {
                        let u = s / len;
                        let p = g.at(a[0] + (b[0] - a[0]) * u + rng.gen_range(-0.35..0.35), a[1] + (b[1] - a[1]) * u + rng.gen_range(-0.35..0.35));
                        self.litter(*weeds.choose(rng).unwrap(), p, rng.gen_range(0.0..std::f32::consts::TAU));
                    }
                    s += rng.gen_range(6.0..11.0);
                }
            }
        }
        let _ = yard;
    }

    fn place_ind_lamp(&mut self, g: &Ground, x: f32, y: f32, towards: f32, rng: &mut StdRng) {
        let Some(m) = self.model(path("lamp_ind")).or_else(|| self.model(path("lamp_city1"))) else { return };
        let face = self.front_of(&m, TownFront::Auto, rng);
        let (o, f) = self.pose(&m, face, g.at(x, y), towards, 0.0);
        if !self.site.solids.hit(&f, 0.4) && self.off_roads(&f, 0.8) {
            self.put(o, f);
        }
    }

    fn fence_industrial(&mut self, g: &Ground, wide: f32, deep: f32, gate_x: f32, rng: &mut StdRng) {
        // Choose regional industrial wall matching ChernarusPlus / Livonia / Sakhal audit.
        let candidates: &[&str] = match self.g.region {
            TownRegion::Livonia => &["wall_indcnc4_4", "wall_indcnc_4", "wall_indfnc2_9", "wall_indvar1_5"],
            TownRegion::Sakhal => &["wall_indcnc_4", "wall_indfnc_9", "wall_tin_4", "wall_indvar1_5"],
            _ => &["wall_indcnc_4", "wall_indcnc_4", "wall_indvar1_5", "wall_indfnc_9", "wall_tin_4"],
        };
        let wall_path = candidates
            .iter()
            .filter_map(|&n| { let p = path(n); (!p.is_empty() && self.model(p).is_some()).then_some(p.to_string()) })
            .collect::<Vec<_>>()
            .choose(rng)
            .cloned()
            .or_else(|| self.g.plots.service_fences.first().map(|f| f.model.clone()))
            .or_else(|| self.g.plots.fences.first().map(|f| f.model.clone()))
            .unwrap_or_default();
        if wall_path.is_empty() {
            return;
        }

        // Determine industrial gate style and exact gap width (measured on ChernarusPlus & Livonia).
        let use_livonia_gate = self.g.region == TownRegion::Livonia && self.model(path("wall_gate_indcnc4")).is_some();
        let pairs = [("wall_gate_ind2a_l", "wall_gate_ind2a_r"), ("wall_gate_ind2b_l", "wall_gate_ind2b_r")];
        let avail_pairs: Vec<(&str, &str)> = if use_livonia_gate {
            Vec::new()
        } else {
            pairs.into_iter().filter(|(l, r)| self.model(path(l)).is_some() && self.model(path(r)).is_some()).collect()
        };
        let ind_pair = avail_pairs.choose(rng).copied();
        let gap_width = if use_livonia_gate { 10.4 } else if ind_pair.is_some() { 8.1 } else { 6.6 };

        let mut ring = vec![
            g.at(WALL_IN, WALL_IN),
            g.at(wide - WALL_IN, WALL_IN),
            g.at(wide - WALL_IN, deep - WALL_IN),
            g.at(WALL_IN, deep - WALL_IN),
            g.at(WALL_IN, WALL_IN),
        ];
        let front_len = wide - WALL_IN * 2.0;
        let gate_at = (gate_x - WALL_IN).clamp(gap_width * 0.5 + 2.0, (front_len - gap_width * 0.5 - 2.0).max(gap_width * 0.5 + 2.0));

        let mut openings = Vec::new();
        let mut main_gap = FenceOpening { at: gate_at, width: gap_width, ..Default::default() };
        main_gap.set_kind(OpeningKind::Gap, false);
        openings.push(main_gap);

        // Damaged wall stretches away from the main gate.
        let total = length(&ring);
        let dmg_share = self.g.plots.fence_damage.clamp(0.0, 0.5);
        if dmg_share > 0.0 {
            let mut s = 6.0f32;
            while s < total - 6.0 {
                if (s - gate_at).abs() > gap_width * 0.5 + 4.0 && rng.gen::<f32>() < dmg_share {
                    let mut d = FenceOpening { at: s, width: 0.0, ..Default::default() };
                    d.set_kind(OpeningKind::Damaged, false);
                    openings.push(d);
                }
                s += 6.0;
            }
        }

        let outline = g.foot.corners().to_vec();
        face_out(&mut ring, &mut openings);
        let fg = FenceGen {
            model: wall_path,
            join_corners: true,
            follow_slope: true,
            fill_with_shorter: true,
            openings,
            seed: rng.gen(),
            ..Default::default()
        };
        let mut pieces = Solids::default();
        self.lay_fence_with_open(&ring, &fg, &[], Some(&outline), Some(g.foot.centre), 0.0, &mut pieces, rng);

        // Place the wide industrial gate cleanly inside the gap at `gate_x`.
        let gate_pt = g.at(WALL_IN + gate_at, WALL_IN);
        let gate_dir = g.towards(0.0, -1.0);
        if use_livonia_gate {
            if let Some(m) = self.model(path("wall_gate_indcnc4")) {
                let (o, f) = self.pose(&m, 0, gate_pt, gate_dir, 0.0);
                self.put(o, f);
            }
        } else if let Some((gl, gr)) = ind_pair {
            // On ChernarusPlus, `wall_gate_ind2a_l` and `wall_gate_ind2a_r` (and 2b) share the
            // exact same centre and yaw (measured dist = 0.01 m) to form one 8.27 m double gate.
            if let (Some(ml), Some(mr)) = (self.model(path(gl)), self.model(path(gr))) {
                let (ol, fl) = self.pose(&ml, 0, gate_pt, gate_dir, 0.0);
                let (or, _) = self.pose(&mr, 0, gate_pt, gate_dir, 0.0);
                self.put(ol, fl);
                self.out.objects.push(or);
            }
        } else if let Some(m) = self.model(path("wall_gate_feng_big")) {
            let (o, f) = self.pose(&m, 0, gate_pt, gate_dir, 0.0);
            self.put(o, f);
        }
    }
}
