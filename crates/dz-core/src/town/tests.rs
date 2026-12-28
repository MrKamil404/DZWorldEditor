use super::*;
use crate::edit::{Change, History};
use crate::footprint::Footprint;
use crate::library::{GenTarget, GeneratorInstance, GeneratorKind};
use crate::objects::Obj;
use crate::world::{RoadRoute, WorldMeta};
use dayz_road_tool::geometry::filename_model;
use dayz_road_tool::roads::CatalogPart;

const HOUSE: &str = r"test\house.p3d";
const ROW: &str = r"test\row.p3d";
const SHOP: &str = r"test\shop.p3d";
const MARKET: &str = r"test\market.p3d";
const HALL: &str = r"test\office_municipal9.p3d";
const HALLS: [&str; 2] = [r"test\office_municipal1.p3d", r"test\office_municipal2.p3d"];
const ANGLE: &str = r"test\angle.p3d";
const FENCE: &str = r"test\fence.p3d";
const WICKET: &str = r"test\wicket.p3d";
const GATE: &str = r"test\gate.p3d";
const PAVEMENT: &str = r"dz\structures\roads\sidewalks\sidewalk3_narrow_4m.p3d";
const CORNER: &str = r"dz\structures\roads\sidewalks\sidewalk3_narrow_corner.p3d";
const LINE: &str = "misc_football_line";
const CAR: &str = "wreck_sed01_aban1_white";
const TREE: &str = r"dz\plants\tree\t_betulapendula_2s.p3d";

/// A work drive with box models: a house with its middle off its origin, a terraced house, a
/// shop, a fence and a tree.
fn drive() -> (tempfile::TempDir, ModelDb) {
    let d = tempfile::tempdir().unwrap();
    for (path, [x0, x1], [z0, z1], h) in [(HOUSE, [-3.0, 7.0], [-4.0, 5.0], 6.0f32), (ROW, [-6.0, 6.0], [-8.0, 8.0], 9.0), (SHOP, [-8.0, 8.0], [-6.0, 6.0], 5.0), (MARKET, [-12.0, 12.0], [-7.0, 7.0], 6.0), (HALL, [-10.0, 10.0], [-9.0, 9.0], 14.0), (data::path("misc_greenhouse"), [-2.6, 3.0], [-2.0, 2.2], 2.4), (data::path("misc_fountain"), [-1.6, 1.6], [-1.6, 1.6], 1.8), (ANGLE, [-9.0, 7.0], [-6.0, 8.0], 9.0), (FENCE, [-1.5, 1.5], [-0.1, 0.1], 1.5), (TREE, [-2.0, 2.0], [-2.0, 2.0], 9.0),
        (WICKET, [-0.6, 0.6], [-0.1, 0.1], 1.5), (SHED, [-1.5, 1.5], [-1.0, 1.0], 2.4), (BIN, [-0.2, 0.2], [-0.2, 0.2], 0.8), (GATE, [-2.4, 2.4], [-0.1, 0.1], 1.8), (PAVEMENT, [-3.0, 3.0], [-0.53, 2.05], 0.2), (CORNER, [-2.08, 1.48], [-0.51, 3.02], 0.2),
        (data::path(LINE), [-0.07, 0.08], [0.0, 5.0], 0.0), (data::path(CAR), [-0.9, 0.9], [-2.2, 2.2], 1.4), (data::path("garbage_bin"), [-0.3, 0.3], [-0.3, 0.3], 1.0),
        (data::path("tenement_small"), [-11.3, 11.6], [-8.7, 9.0], 21.0), (data::path("tenement_small_entry"), [-1.3, 1.3], [-2.0, 2.0], 3.0), (data::path("garage_row_small"), [-8.0, 8.0], [-3.0, 3.0], 3.0), (data::path("misc_sandbox"), [-2.4, 2.4], [-2.4, 2.4], 0.3),
        (data::path("fuelstation_build"), [-3.2, 3.2], [-2.7, 2.7], 4.0), (data::path("fuelstation_shed"), [-9.2, 9.2], [-4.8, 4.8], 6.9), (data::path("fuelstation_feed"), [-0.5, 0.5], [-0.2, 0.2], 1.8), (data::path("fuelstation_sign"), [-0.2, 0.2], [-0.5, 0.5], 5.0),
        (data::WIRES[0], [-0.03, 0.03], [-25.0, 25.0], 0.4), (data::WIRES[1], [-0.03, 0.03], [-25.0, 25.0], 0.4), (data::WIRES[2], [-0.03, 0.03], [-25.0, 25.0], 0.4),
        (data::POLES[0], [-1.07, 1.07], [-0.12, 0.4], 9.4), (data::path("power_pole_wood4_end"), [-1.07, 1.07], [-0.18, 0.46], 9.4), (data::path("power_pole_wood4_a_j"), [-1.97, 1.07], [-1.1, 1.1], 11.4),
        (data::path("wall_garbcont"), [-0.1, 0.1], [-0.6, 0.6], 1.4), (data::path("garbage_container"), [-0.7, 0.7], [-0.6, 0.6], 1.3), (data::path("path_panels_damaged"), [-0.6, 0.6], [-1.5, 1.5], 0.1), (data::path("misc_football_gate"), [-3.7, 3.7], [-0.9, 0.9], 2.4), (data::path("misc_greenhouse"), [-2.0, 2.0], [-1.2, 1.2], 2.2), (HALLS[0], [-9.0, 9.0], [-7.0, 7.0], 9.0), (HALLS[1], [-9.0, 9.0], [-7.0, 7.0], 9.0)] {
        let file = d.path().join(path.replace('\\', "/"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let corners: Vec<[f32; 3]> = (0..8).map(|k| [if k & 1 == 0 { x0 } else { x1 }, if k & 2 == 0 { 0.0 } else { h }, if k & 4 == 0 { z0 } else { z1 }]).collect();
        std::fs::write(file, crate::model_info::tests::mlod(&[&corners], Some("0"))).unwrap();
    }
    let db = ModelDb::new(d.path());
    (d, db)
}

/// Road parts by the names and sizes of the game's.
fn catalog() -> Vec<CatalogPart> {
    let mut out = Vec::new();
    for family in ["asf2", "asf3", "mud"] {
        for part in ["6", "12", "25", "6konec", "10 25", "10 50", "10 75", "10 100", "22 50", "7 100", "15 75", "30 25", "60 10"] {
            let path = format!("dz\\structures\\roads\\parts\\{family}_{part}.p3d");
            let model = filename_model(&path).unwrap();
            let category = if part.contains("konec") { 6 } else if part.contains(' ') { 4 } else { 3 };
            out.push(CatalogPart { path, family: family.into(), category, index: out.len() as u32, road_type_index: 0, model });
        }
    }
    out
}

fn land(hills: f32) -> World {
    let mut w = World::new(WorldMeta::new("Town", 256, 4.0), 40.0);
    let (cols, cell) = (w.base.cols, w.base.cell);
    for (k, v) in w.base.data.iter_mut().enumerate() {
        let (x, z) = ((k % cols) as f32 * cell, (k / cols) as f32 * cell);
        *v += (x / 90.0).sin() * hills + (z / 110.0).cos() * hills;
    }
    w.recompose(None);
    w
}

fn with_layers() -> World {
    let mut w = land(0.0);
    for name in ["cp_grass", "cp_dirt", "cp_conifer_moss1"] {
        w.layers.push(crate::world::SurfaceLayer { name: name.into(), texture: format!("{name}_ca.paa"), material: format!("{name}.rvmat"), color: [90; 3] });
    }
    w
}

fn settings(size: TownSize) -> TownGen {
    let b = |model: &str, role| TownBuilding { model: model.into(), role, front: TownFront::South, ..Default::default() };
    let mut g = TownGen::preset(TownRegion::Chernarus, size);
    (g.streets.main_road, g.streets.side_road, g.streets.lane_road) = ("asf2".into(), "asf3".into(), "mud".into());
    g.buildings = vec![b(HOUSE, TownRole::Home), b(ROW, TownRole::Terrace), b(SHOP, TownRole::Shop)];
    g.plots.fences = vec![TownFence { model: FENCE.into(), weight: 1.0, street: true, ..Default::default() }];
    g.plots.service_fences.clear();
    g.radius = g.radius.min(300.0);
    g.car_parks.share = 0.0;
    g.industrial.count = 0;
    g
}

fn centre() -> Area {
    Area::round([512.0, 512.0], 0.0)
}

fn make(w: &World, db: &ModelDb, g: &TownGen) -> (World, Town) {
    let mut copy = copy_for(w, 5, &Area { radius: g.radius, ..centre() });
    let town = build(&mut copy, db, &catalog(), &Area { radius: g.radius, ..centre() }, g, &Job::default()).unwrap();
    (copy, town)
}

fn named<'a>(w: &'a World, town: &'a Town, db: &'a ModelDb, model: &'a str) -> Vec<(&'a Obj, Footprint)> {
    town.objects.iter().filter(|o| w.objects.model_path(o).eq_ignore_ascii_case(model)).map(|o| (o, Footprint::of(o, &db.get(&model.to_ascii_lowercase())))).collect()
}

/// How far a point is from the nearest street, and the direction to it.
fn to_street(town: &Town, p: Point) -> (f32, f32) {
    town.roads.iter().map(|r| { let (d, _, q) = streets::nearest(&r.road.centerline, p); (d, (q[0] - p[0]).atan2(q[1] - p[1])) }).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
}

#[test]
fn streets_are_built_of_road_parts_and_meet() {
    let (_d, db) = drive();
    for size in [TownSize::Village, TownSize::SmallTown, TownSize::City] {
        let (w, town) = make(&land(5.0), &db, &settings(size));
        assert!(town.roads.len() > 2, "{size:?}: {} streets", town.roads.len());
        for (i, r) in town.roads.iter().enumerate() {
            assert!(!r.road.objects.is_empty() && r.road.objects.iter().all(|o| w.objects.model_path(o).contains(r"\roads\parts\")));
            if i == 0 {
                continue;
            }
            // Every street but the main one starts at the edge of one laid before it.
            let gap = town.roads[..i].iter().map(|o| streets::nearest(&o.road.centerline, r.road.centerline[0]).0 - o.width * 0.5).fold(f32::MAX, f32::min);
            assert!(gap < 0.6, "{size:?} {}: starts {gap} m off the edge of the road", r.name);
        }
    }
}

#[test]
fn houses_look_at_their_street_and_keep_apart() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::Village);
    // Askew houses and those behind others have tests of their own.
    (g.askew, g.plots.second_row) = (0.0, 0.0);
    let (w, town) = make(&land(4.0), &db, &g);
    let houses = named(&w, &town, &db, HOUSE);
    assert!(houses.len() > 15, "{} houses", houses.len());
    assert_eq!(town.homes, houses.len());
    let mut facing = 0;
    for (i, (o, f)) in houses.iter().enumerate() {
        let (d, dir) = to_street(&town, f.centre);
        // The front of the model is its south side, which looks along yaw + 180.
        let off = (o.yaw.to_radians() + std::f32::consts::PI - dir).rem_euclid(std::f32::consts::TAU);
        facing += usize::from(off.min(std::f32::consts::TAU - off) < 25f32.to_radians());
        assert!(d < 45.0);
        for (_, other) in &houses[i + 1..] {
            assert!(f.gap(other) > 0.5, "houses {} m apart", f.gap(other));
        }
        for r in &town.roads {
            for s in r.road.centerline.windows(2) {
                assert!(f.distance_to(s[0], s[1]) > 2.0, "a house stands on {}", r.name);
            }
        }
    }
    // A house on a corner may be nearer to the other street.
    assert!(facing * 10 >= houses.len() * 8, "{facing} of {} look at the road", houses.len());
}

#[test]
fn terraced_houses_share_their_walls() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::City);
    g.turn = 0.0;
    let (w, town) = make(&land(0.0), &db, &g);
    let row = named(&w, &town, &db, ROW);
    assert!(row.len() > 6, "{} terraced houses", row.len());
    for (i, (_, f)) in row.iter().enumerate() {
        // The nearest house along its own front. On a bend the middles are nearer or further.
        let near = row.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, (_, o))| f.local(o.centre)).filter(|l| l[1].abs() < 4.0).map(|l| l[0].abs()).fold(f32::MAX, f32::min);
        assert!((near - 11.96).abs() < 1.2, "the next house is {near} m on");
    }
}

#[test]
fn city_houses_touch_or_leave_a_way_between_them() {
    let (_d, db) = drive();
    let (mut all, mut joined) = (0, 0);
    for seed in 1..=4 {
        let mut g = settings(TownSize::City);
        g.seed = seed;
        g.street_side.street_parking = 0.0;
        // Whole blocks, and blocks with rows on a part of them.
        g.zones.iter_mut().for_each(|z| (z.terraces, z.closed) = (1.0, (seed % 2) as f32));
        g.buildings.push(TownBuilding { model: ANGLE.into(), role: TownRole::TerraceCorner, ..Default::default() });
        let (w, town) = make(&land(0.0), &db, &g);
        let houses: Vec<Footprint> = [ROW, ANGLE].iter().flat_map(|m| named(&w, &town, &db, m)).map(|h| h.1).collect();
        let corners: Vec<Footprint> = named(&w, &town, &db, ANGLE).into_iter().map(|h| h.1).collect();
        all += houses.len();
        for (i, a) in houses.iter().enumerate() {
            for b in &houses[i + 1..] {
                let gap = a.gap(b);
                // Behind a corner house the first houses of its two rows may come close.
                if gap > 12.0 || corners.iter().any(|c| c.gap(a) < 0.4 && c.gap(b) < 0.4 && c.centre != a.centre && c.centre != b.centre) {
                    continue;
                }
                joined += usize::from(gap < 0.35);
                // On a bend the walls of neighbours open a little towards their backs.
                assert!(gap < 0.35 || gap > 3.4, "a slit of {gap} m between city houses at {:?}", a.centre);
            }
        }
    }
    assert!(all > 300 && joined * 10 > all * 7, "{joined} shared walls among {all} city houses");
}

#[test]
fn terraced_houses_take_whole_blocks_or_a_part_of_them() {
    let (_d, db) = drive();
    let count = |closed: f32| {
        let mut all = Vec::new();
        for seed in 1..=3 {
            let mut g = settings(TownSize::City);
            g.seed = seed;
            // All of the place, so that there are enough blocks to compare.
            g.zones.iter_mut().for_each(|z| (z.terraces, z.closed) = (1.0, closed));
            g.buildings.push(TownBuilding { model: ANGLE.into(), role: TownRole::TerraceCorner, ..Default::default() });
            let (w, town) = make(&land(0.0), &db, &g);
            let homes = named(&w, &town, &db, HOUSE);
            let rows: Vec<Footprint> = [ROW, ANGLE].iter().flat_map(|m| named(&w, &town, &db, m)).map(|h| h.1).collect();
            // Houses with gardens keep a way to the bare wall of a row.
            for (_, h) in &homes {
                assert!(rows.iter().all(|r| r.gap(h) > 3.4), "a house right by a row at {:?}", h.centre);
            }
            all.push(rows.len());
        }
        all
    };
    let (whole, part) = (count(1.0), count(0.0));
    for (w, p) in whole.iter().zip(&part) {
        assert!(p * 10 < w * 8 && *p > 12, "{p} city houses on parts of blocks, {w} on whole ones");
    }
}

#[test]
fn corner_houses_join_the_rows_of_both_streets() {
    let (_d, db) = drive();
    let (mut corners, mut both, mut alone, mut wanted) = (0, 0, 0, 0);
    for seed in 1..=4 {
        let mut g = settings(TownSize::City);
        g.seed = seed;
        g.zones[0].terraces = 1.0;
        g.street_side.street_parking = 0.0;
        // Streets that grew freely leave room for one of the rows on many corners.
        g.streets.regular = 1.0;
        g.buildings.push(TownBuilding { model: ANGLE.into(), role: TownRole::TerraceCorner, ..Default::default() });
        let (w, town) = make(&land(0.0), &db, &g);
        let rows = named(&w, &town, &db, ROW);
        assert_eq!(town.corners[1], named(&w, &town, &db, ANGLE).len());
        wanted += town.corners[0];
        for (_, f) in named(&w, &town, &db, ANGLE) {
            corners += 1;
            // Its south and its east side look at a street each: right behind the pavement, or as
            // far from a lane without one as houses of that part stand.
            for q in [f.at(0.0, -f.half[1]), f.at(f.half[0], 0.0)] {
                let (off, r) = town.roads.iter().map(|r| (streets::nearest(&r.road.centerline, q).0 - r.width * 0.5, r)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                // Where the streets meet at a slant, the middle of one front is a little further off.
                let wanted = if r.family == "mud" { 1.9..6.3 } else { 1.2..3.5 };
                assert!(wanted.contains(&off), "a front {off} m off a road of {}", r.family);
            }
            // A house joins it on its west side, or on its north side, or on both.
            let joined = |p: Point| rows.iter().any(|(_, r)| { let l = r.local(p); l[0].abs() < r.half[0] + 0.2 && l[1].abs() < r.half[1] + 0.2 });
            let (west, north) = (joined(f.at(-f.half[0] - 0.6, 0.0)), joined(f.at(0.0, f.half[1] + 0.6)));
            alone += usize::from(!west && !north);
            both += usize::from(west && north);
            // At a slant the back of the next house reaches into it a little.
            assert!(!rows.iter().any(|(_, r)| r.gap(&f) < -2.2), "a row runs into the corner house at {:?}", f.centre);
        }
    }
    assert!(alone * 12 <= corners, "{alone} of {corners} corner houses stand on their own");
    assert!(corners >= 25 && both * 2 >= corners, "{corners} corner houses, {both} with a row on both sides");
    assert!(corners * 10 >= wanted * 7, "{corners} corner houses on {wanted} corners with city houses near them");
}

#[test]
fn fences_leave_the_street_free() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::Village);
    (g.plots.fenced, g.plots.front_fence) = (1.0, 1.0);
    let (w, town) = make(&land(0.0), &db, &g);
    let fences = named(&w, &town, &db, FENCE);
    assert!(fences.len() > 100, "{} pieces", fences.len());
    for (_, f) in &fences {
        // Off the edge of every road, narrow lanes and broad streets alike.
        for r in &town.roads {
            // The whole piece, not only its middle.
            let off = r.road.centerline.windows(2).map(|s| f.distance_to(s[0], s[1])).fold(f32::MAX, f32::min) - r.width * 0.5;
            assert!(off > 0.0, "a fence reaches {} m into {}", -off, r.name);
        }
    }
    let houses = named(&w, &town, &db, HOUSE);
    let through = fences.iter().filter(|(_, f)| houses.iter().any(|(_, h)| h.gap(f) < -0.6)).count();
    assert!(through * 50 < fences.len(), "{through} of {} pieces run into houses", fences.len());
}

#[test]
fn fences_of_terraces_stay_behind_the_houses_and_no_fences_cross() {
    let (_d, db) = drive();
    for (seed, hills) in [(1, 0.0), (2, 6.0), (3, 0.0)] {
        let mut g = settings(TownSize::SmallTown);
        (g.plots.fenced, g.plots.front_fence, g.seed) = (3.0, 1.0, seed);
        (g.zones[0].terraces, g.zones[0].closed) = (1.0, 1.0);
        let (w, town) = make(&land(hills), &db, &g);
        let (fences, rows) = (named(&w, &town, &db, FENCE), named(&w, &town, &db, ROW));
        assert!(rows.len() > 10 && fences.len() > 200, "{} houses, {} pieces", rows.len(), fences.len());
        for (_, h) in &rows {
            for (_, f) in fences.iter().filter(|(_, f)| (f.centre[0] - h.centre[0]).hypot(f.centre[1] - h.centre[1]) < 20.0) {
                let inside = (-6..=6).filter(|k| { let l = h.local(f.at(*k as f32 * 0.25, 0.0)); l[0].abs() < h.half[0] - 0.1 && l[1].abs() < h.half[1] - 0.1 }).count();
                assert!(inside < 6, "a fence at {:?} runs into the house at {:?}", f.centre, h.centre);
            }
        }
        // In front of a row there is only the street.
        for (o, h) in &rows {
            let front = { let (s, c) = o.yaw.to_radians().sin_cos(); [-s, -c] };
            let near = [h.centre[0] + front[0] * (h.half[1] + 2.0), h.centre[1] + front[1] * (h.half[1] + 2.0)];
            assert!(!fences.iter().any(|(_, f)| (f.centre[0] - near[0]).hypot(f.centre[1] - near[1]) < 2.0), "a fence stands in front of the house at {:?}", h.centre);
        }
        for (i, (_, a)) in fences.iter().enumerate() {
            for (_, b) in &fences[i + 1..] {
                if (a.centre[0] - b.centre[0]).hypot(a.centre[1] - b.centre[1]) < 3.0 {
                    let (p, q) = (a.local(b.at(-1.5, 0.0)), a.local(b.at(1.5, 0.0)));
                    if p[1] * q[1] < 0.0 && p[1].abs().min(q[1].abs()) > 0.6 {
                        let x = p[0] + (q[0] - p[0]) * p[1] / (p[1] - q[1]);
                        assert!(x.abs() > 1.0, "fences cross at {:?}", a.centre);
                    }
                }
            }
        }
    }
}

#[test]
fn gates_stand_in_openings_of_the_fence() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::Village);
    (g.plots.fenced, g.plots.front_fence) = (1.0, 1.0);
    g.plots.fences = vec![TownFence { model: FENCE.into(), weight: 1.0, street: true, gate: WICKET.into(), wide_gate: GATE.into() }];
    let (w, town) = make(&land(3.0), &db, &g);
    let fences = named(&w, &town, &db, FENCE);
    let (wickets, gates) = (named(&w, &town, &db, WICKET), named(&w, &town, &db, GATE));
    assert!(wickets.len() > 8 && gates.len() > 8, "{} wickets, {} gates", wickets.len(), gates.len());
    for (_, gate) in wickets.iter().chain(&gates) {
        // Nothing stands in the way through, half a metre before it or behind it.
        let way = Footprint { half: [gate.half[0] - 0.3, 0.5], ..*gate };
        assert!(!fences.iter().any(|(_, f)| f.gap(&way) < -0.02), "a fence runs behind the gate at {:?}", gate.centre);
    }
}

#[test]
fn pavements_line_paved_streets_only() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::Village);
    g.street_side.pavements = [true; 3];
    g.streets.lanes = 0.5;
    let (w, town) = make(&land(3.0), &db, &g);
    let pieces = named(&w, &town, &db, PAVEMENT);
    assert!(pieces.len() > 80, "{} pieces", pieces.len());
    assert!(!named(&w, &town, &db, CORNER).is_empty(), "no corner where two pavements meet");
    let houses = named(&w, &town, &db, HOUSE);
    for (o, f) in &pieces {
        // The kerb lies on the road's edge and nothing of the flat part on another road.
        let near = town.roads.iter().map(|r| (streets::nearest(&r.road.centerline, [o.x, o.z]).0 - r.width * 0.5, &r.family)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        assert!(near.0 > -0.2 && near.0 < 2.5, "{} m from the edge of {}", near.0, near.1);
        // The last 1.05 m of a piece slope into the ground.
        assert!(houses.iter().all(|(_, h)| h.gap(f) > -1.05), "a house stands on the pavement at {:?}", f.centre);
        let edge = town.roads.iter().filter(|r| r.family != "mud").map(|r| streets::nearest(&r.road.centerline, [o.x, o.z]).0 - r.width * 0.5).fold(f32::MAX, f32::min);
        assert!(edge < 2.5, "a pavement along a dirt road");
    }
    g.street_side.pavements = [false; 3];
    let (w, town) = make(&land(3.0), &db, &g);
    assert!(named(&w, &town, &db, PAVEMENT).is_empty());
}

/// The share of the kerbs of paved streets, away from other streets, with no pavement behind.
/// `kerb` gives how far from the middle of a road its kerb is.
fn bare_kerbs(w: &World, town: &Town, db: &ModelDb, kerb: impl Fn(&TownRoad) -> f32) -> (f32, Vec<Point>) {
    // The last metre of a piece slopes into the ground.
    let flat = |f: Footprint| Footprint { half: [f.half[0] - 1.0, f.half[1]], ..f };
    let laid: Vec<Footprint> = named(w, town, db, PAVEMENT).into_iter().map(|(_, f)| flat(f)).chain(named(w, town, db, CORNER).into_iter().map(|(o, f)| {
        // The kerbs of a corner cross at its +x and -z end, and it is flat for 2.45 m from there.
        let info = db.get(&CORNER.to_ascii_lowercase());
        let (x, z) = (info.max[0] - 0.15 - 1.225, info.min[2] + 0.08 + 1.225);
        let (s, c) = o.yaw.to_radians().sin_cos();
        Footprint { centre: [o.x + x * c + z * s, o.z + z * c - x * s], half: [1.225; 2], ..f }
    })).collect();
    let paved: Vec<&TownRoad> = town.roads.iter().filter(|r| r.family != "mud").collect();
    let (mut all, mut bare) = (0, Vec::new());
    for r in &paved {
        let long = streets::length(&r.road.centerline);
        for side in [1.0f32, -1.0] {
            // Right from another paved street on, but not up to the last metres of a dead end.
            let start = |t: f32| if paved.iter().any(|o| !std::ptr::eq(*o, *r) && streets::nearest(&o.road.centerline, streets::along(&r.road.centerline, t).0).0 < o.width * 0.5) { 0.0 } else { 4.0 };
            let (mut t, last) = (start(0.0), long - start(long));
            while t < last {
                let (p, d) = streets::along(&r.road.centerline, t);
                let at = |off: f32| [p[0] + d[1] * side * off, p[1] - d[0] * side * off];
                let q = at(kerb(r) + 1.15);
                let free = town.roads.iter().filter(|o| !std::ptr::eq(*o, *r)).all(|o| streets::nearest(&o.road.centerline, q).0 > kerb(o) + 1.05);
                if free {
                    all += 1;
                    if !laid.iter().any(|f| { let l = f.local(q); l[0].abs() < f.half[0] + 0.3 && l[1].abs() < f.half[1] + 0.3 }) {
                        bare.push(q);
                    }
                }
                t += 0.5;
            }
        }
    }
    (bare.len() as f32 / all.max(1) as f32, bare)
}

#[test]
fn pavements_turn_every_corner_and_run_on_opposite_side_streets() {
    let (_d, db) = drive();
    // Metres from the middle of main and side streets to their kerbs; 0 for the edge of the road.
    let cases = [
        (TownSize::City, [0.0; 2], 1), (TownSize::City, [5.0, 4.5], 2), (TownSize::SmallTown, [0.0; 2], 3), (TownSize::SmallTown, [0.0; 2], 4), (TownSize::Village, [0.0; 2], 5),
        // On the road, further out, and one kind of road only.
        (TownSize::City, [2.2, 2.0], 1), (TownSize::SmallTown, [1.5, 0.0], 3), (TownSize::SmallTown, [0.0, 1.5], 4), (TownSize::City, [9.0, 0.0], 2), (TownSize::City, [1.0; 2], 3),
    ];
    let at_edge = ["asf2", "asf3", "mud"].map(|f| kerb_at_edge(&catalog(), f));
    use rayon::prelude::*;
    cases.into_par_iter().for_each(|(size, from_middle, seed)| {
        let mut g = settings(size);
        g.seed = seed;
        g.street_side.pavements = [true; 3];
        g.street_side.street_parking = 0.0;
        g.street_side.road_pavements = [TownPavement::Narrow, TownPavement::Narrow, TownPavement::None];
        g.street_side.pavement_from_middle = [from_middle[0], from_middle[1], 0.0];
        let kerb = |r: &TownRoad| {
            let (own, usual) = match r.family.as_str() { "asf2" => (from_middle[0], at_edge[0]), "asf3" => (from_middle[1], at_edge[1]), _ => (0.0, at_edge[2]) };
            if own > 0.0 { own } else { usual }
        };
        let (w, town) = make(&land(0.0), &db, &g);
        let (share, bare) = bare_kerbs(&w, &town, &db, kerb);
        assert!(share < 0.0005, "{size:?} {seed} {from_middle:?}: {:.2} % of the kerbs are bare, first at {:?}", share * 100.0, &bare[..bare.len().min(12)]);
        // The kerb keeps the distance asked for. Only where a street begins right by the end of
        // another one may a piece or two lie across.
        let (mut pieces, mut astray) = (0, 0);
        for (o, _) in named(&w, &town, &db, PAVEMENT) {
            let off = town.roads.iter().filter(|r| r.family != "mud").map(|r| streets::nearest(&r.road.centerline, [o.x, o.z]).0 - kerb(r)).min_by(|a, b| (a - 0.47).abs().total_cmp(&(b - 0.47).abs())).unwrap();
            pieces += 1;
            astray += usize::from((off - 0.47).abs() >= 0.45);
        }
        assert!(pieces > 40 && astray * 200 <= pieces, "{size:?} {seed} {from_middle:?}: {astray} of {pieces} pieces are not at the kerb");
        // No pavement lies on the part of a road that is left to drive on.
        let on_road = named(&w, &town, &db, PAVEMENT).iter().filter(|(o, _)| town.roads.iter().any(|r| r.family != "mud" && streets::nearest(&r.road.centerline, [o.x, o.z]).0 < kerb(r) - 0.3)).count();
        assert!(on_road * 200 <= pieces, "{size:?} {seed} {from_middle:?}: {on_road} of {pieces} pieces lie on a road");
        // Moved on to the road they turn the same corners, and none across from a junction.
        if from_middle.iter().zip(at_edge).any(|(d, e)| *d > 0.0 && *d < e) {
            let mut auto = g.clone();
            auto.street_side.pavement_from_middle = [0.0; 3];
            let (v, usual) = make(&land(0.0), &db, &auto);
            assert_eq!(named(&w, &town, &db, CORNER).len(), named(&v, &usual, &db, CORNER).len(), "{size:?} {seed} {from_middle:?}: corners");
        }
        // Homes stand beside the road and behind the pavement.
        for (_, h) in named(&w, &town, &db, HOUSE) {
            assert!(town.roads.iter().all(|r| r.road.centerline.windows(2).all(|l| h.distance_to(l[0], l[1]) > r.width * 0.5)), "a house on a road at {:?}", h.centre);
        }
    });
}

#[test]
fn each_kind_of_road_has_the_pavement_chosen_for_it() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::Village);
    g.street_side.pavements = [true; 3];
    g.streets.lanes = 0.6;
    let families = |g: &TownGen| {
        let (w, town) = make(&land(0.0), &db, g);
        let mut out: Vec<String> = named(&w, &town, &db, PAVEMENT).iter().map(|(o, _)| town.roads.iter().min_by(|a, b| {
            let d = |r: &TownRoad| (streets::nearest(&r.road.centerline, [o.x, o.z]).0 - r.width * 0.5).abs();
            d(a).total_cmp(&d(b))
        }).unwrap().family.clone()).collect();
        out.sort();
        out.dedup();
        out
    };
    g.street_side.road_pavements = [TownPavement::Narrow, TownPavement::None, TownPavement::None];
    assert_eq!(families(&g), ["asf2"]);
    g.street_side.road_pavements = [TownPavement::None, TownPavement::None, TownPavement::Narrow];
    assert_eq!(families(&g), ["mud"]);
}

#[test]
fn buildings_stand_along_the_roads_chosen_for_them() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::SmallTown);
    g.turn = 0.0;
    g.streets.lanes = 0.6;
    for z in &mut g.zones { z.terraces = 0.8; }
    g.buildings[1].roads = [true, true, false];
    let (w, town) = make(&land(0.0), &db, &g);
    let rows = named(&w, &town, &db, ROW);
    assert!(rows.len() > 6 && town.roads.iter().any(|r| r.family == "mud"));
    for (o, f) in &rows {
        // The row faces along yaw + 180; that way lies its street.
        let (s, c) = (o.yaw + 180.0).to_radians().sin_cos();
        let front = [f.centre[0] + s * (f.half[1] + 4.0), f.centre[1] + c * (f.half[1] + 4.0)];
        let nearest = |mud: bool| town.roads.iter().filter(|r| (r.family == "mud") == mud).map(|r| streets::nearest(&r.road.centerline, front).0).fold(f32::MAX, f32::min);
        // A lane may begin right across the street.
        assert!(nearest(false) < nearest(true) + 1.5, "a terraced house looks at a dirt road at {:?}", f.centre);
    }
}

#[test]
fn skipped_surfaces_keep_their_trees_and_get_no_houses() {
    let (_d, db) = drive();
    let mut w = with_layers();
    // A wood in the east.
    let wood = w.layer_index("cp_conifer_moss1").unwrap() as u8;
    w.mask = crate::terrain::MaskMap::new(512, 512, 0);
    for (k, v) in w.mask.data.iter_mut().enumerate() { if k % 512 > 280 { *v = wood; } }
    let tree = w.objects.intern(TREE);
    for k in 0..3000 {
        w.objects.insert(Obj { x: 300.0 + (k * 37 % 420) as f32, z: 300.0 + (k * 91 % 431) as f32, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: tree, flags: 0 });
    }
    let g = settings(TownSize::Village);
    let count = |g: &TownGen| {
        let (copy, town) = make(&w, &db, g);
        let gone = town.cleared.plants(&copy, &Default::default());
        let east = |x: f32| x > 562.0;
        let paint: Vec<(u8, &[Vec<Point>])> = town.paint.iter().map(|p| (p.layer, p.polygons.as_slice())).collect();
        let mut tiles = crate::landscape::polygon_tiles(&copy, &paint);
        KeptSurfaces::of(&copy, g).unpaint(&copy, &mut tiles);
        let over = tiles.iter().flat_map(|(k, t)| t.iter().enumerate().map(move |(i, v)| (k.0 as usize * crate::maskmod::TILE + i % crate::maskmod::TILE, *v))).filter(|(x, v)| *x > 280 && *v != crate::maskmod::NONE).count();
        (gone.iter().filter(|i| east(copy.objects.get(**i).unwrap().x)).count(), named(&copy, &town, &db, HOUSE).iter().filter(|(_, f)| east(f.centre[0])).count(), over)
    };
    let (gone, houses, over) = count(&g);
    assert!(gone > 20 && houses > 0 && over > 100, "{gone} {houses} {over}");
    assert!(is_forest_floor("cp_conifer_moss1") && !is_forest_floor("cp_grass"));
    let mut kept = g.clone();
    kept.ground.skip = vec!["cp_conifer_moss1".into()];
    assert_eq!(count(&kept), (0, 0, 0));
}

#[test]
fn the_surface_under_a_street_is_as_wide_as_the_street() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::Village);
    // Farms and garages lie on the same surface as the roadside.
    g.buildings.retain(|b| !matches!(b.role, TownRole::Farm | TownRole::Works | TownRole::Garage | TownRole::FireStation));
    (g.streets.square, g.plots.second_row) = (0.0, 0.0);
    g.street_side.pavements = [false; 3];
    // So do the forecourts of shops and concrete driveways inside yards.
    g.car_parks.details = 0.0;
    g.yards.driveways = 0.0;
    (g.ground.yard, g.ground.roadside, g.ground.middle) = ("cp_grass".into(), "cp_dirt".into(), "cp_dirt".into());
    let widest = |g: &TownGen| {
        let (w, town) = make(&with_layers(), &db, g);
        let dirt = w.layer_index("cp_dirt").unwrap() as u8;
        let points: Vec<Point> = town.paint.iter().filter(|p| p.layer == dirt).flat_map(|p| p.polygons.iter().flatten().copied()).collect();
        assert!(points.len() > 40);
        points.iter().map(|p| town.roads.iter().map(|r| streets::nearest(&r.road.centerline, *p).0 - r.width * 0.5).fold(f32::MAX, f32::min)).fold(f32::MIN, f32::max)
    };
    let plain = widest(&g);
    assert!(plain < 0.4, "{plain} m past the road");
    g.ground.past_road = 4.0;
    let wide = widest(&g);
    assert!((wide - plain - 4.0).abs() < 0.4, "{wide} m past the road");
}

#[test]
fn shops_have_car_parks_with_a_way_in() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::SmallTown);
    g.services = TownServices { shops: 5, ..Default::default() };
    g.street_side.pavements = [true; 3];
    g.street_side.street_parking = 0.0;
    g.car_parks = TownCarParks { share: 1.0, bays: [4, 10], cars: 1.0, details: 1.0, surface: "cp_dirt".into(), ..Default::default() };
    // Only one of the many cars has a model here, so not every place has one.
    let mut parked = 0;
    for seed in 1..=6 {
        g.seed = seed;
        let (w, town) = make(&with_layers(), &db, &g);
        let lines = named(&w, &town, &db, data::path(LINE));
        let cars = named(&w, &town, &db, data::path(CAR));
        assert!(lines.len() >= 3 * 5, "{} lines", lines.len());
        parked += cars.len();
        let solid: Vec<_> = [HOUSE, ROW, SHOP, FENCE, PAVEMENT].iter().flat_map(|m| named(&w, &town, &db, m)).collect();
        for (_, l) in &lines {
            // The back of a pavement slopes into the ground; its last 0.65 m lie under it, and on a
            // bend a little more.
            assert!(solid.iter().all(|(o, f)| f.gap(l) > if w.objects.model_path(o) == PAVEMENT { -0.8 } else { -0.15 }), "something stands in the car park at {:?}", l.centre);
            assert!(to_street(&town, l.centre).0 > 3.0);
            // Painted in the surface chosen for it.
            let dirt = w.layer_index("cp_dirt").unwrap() as u8;
            assert!(town.paint.iter().any(|p| p.layer == dirt && p.polygons.iter().any(|o| crate::shapes::point_in_polygon(o, l.centre[0], l.centre[1]))));
        }
        // A car parks along the lines and between two of them.
        for (o, c) in cars.iter().filter(|(_, c)| lines.iter().any(|(_, l)| l.gap(c) < 1.0)) {
            let (l, _) = lines.iter().min_by(|a, b| a.1.gap(c).total_cmp(&b.1.gap(c))).unwrap();
            let turn = (o.yaw - l.yaw).rem_euclid(180.0);
            assert!(!(6.0..174.0).contains(&turn), "a car stands across its bay, {turn} degrees");
            assert!(lines.iter().all(|(_, l)| l.gap(c) > 0.0), "a car stands on a line at {:?}", c.centre);
        }
    }
    assert!(parked >= 2, "{parked} cars");
    g.car_parks = TownCarParks { share: 0.0, details: 0.0, ..g.car_parks.clone() };
    let (w, town) = make(&with_layers(), &db, &g);
    assert!(named(&w, &town, &db, data::path(LINE)).is_empty());
}

#[test]
fn big_shops_stand_behind_their_car_park_with_a_way_past_them() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::City);
    g.street_side.street_parking = 0.0;
    g.buildings.retain(|b| b.role != TownRole::Shop);
    g.buildings.push(TownBuilding { model: MARKET.into(), role: TownRole::Shop, front: TownFront::South, ..Default::default() });
    g.services = TownServices { shops: 2, ..Default::default() };
    g.car_parks = TownCarParks { share: 1.0, in_front: 1.0, cars: 0.0, bays: [4, 12], ..Default::default() };
    for seed in 1..=4 {
        g.seed = seed;
        let (w, town) = make(&with_layers(), &db, &g);
        let shops = named(&w, &town, &db, MARKET);
        assert_eq!(shops.len(), 2);
        let lines = named(&w, &town, &db, data::path(LINE));
        let solid: Vec<_> = [HOUSE, ROW, MARKET, FENCE].iter().flat_map(|m| named(&w, &town, &db, m)).collect();
        for (_, f) in &shops {
            // Two rows of bays and the lane between them lie before its front.
            let front = to_street(&town, f.at(0.0, -f.half[1])).0;
            // A side street may be nearer than the one before it.
            assert!(front > 16.0, "seed {seed}: {front} m from the middle of the street");
            let before = lines.iter().filter(|(_, l)| { let p = f.local(l.centre); p[0].abs() < 26.0 && p[1] < -f.half[1] && p[1] > -f.half[1] - 22.0 }).count();
            assert!(before >= 8, "seed {seed}: {before} lines before the shop");
            // On one side of it a car gets to the yard behind.
            let open = |s: f32| (0..=8).all(|k| { let p = f.at(s * (f.half[0] + 2.7), -f.half[1] + f.half[1] * 0.25 * k as f32); solid.iter().all(|(_, q)| !q.grown(1.2).contains(p)) });
            assert!(open(1.0) || open(-1.0), "seed {seed}: no way past the shop at {:?}", f.centre);
        }
        assert!(lines.iter().all(|(_, l)| solid.iter().all(|(_, f)| f.gap(l) > -0.05)), "seed {seed}: something stands in a car park");
    }
    // Small shops stand by the street as before, and big ones too when it is switched off.
    g.car_parks.in_front = 0.0;
    let (w, town) = make(&with_layers(), &db, &g);
    assert!(named(&w, &town, &db, MARKET).iter().all(|(_, f)| to_street(&town, f.at(0.0, -f.half[1])).0 < 16.0));
}

#[test]
fn a_town_hall_stands_at_the_end_of_the_square() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::City);
    g.buildings.push(TownBuilding { model: HALL.into(), role: TownRole::Office, front: TownFront::South, ..Default::default() });
    g.services = TownServices { offices: 1, ..Default::default() };
    (g.streets.square, g.streets.town_hall) = (40.0, 1.0);
    for seed in 1..=4 {
        g.seed = seed;
        let (w, town) = make(&with_layers(), &db, &g);
        let halls = named(&w, &town, &db, HALL);
        // It is the one that was asked for, not one more.
        assert_eq!(halls.len(), 1, "seed {seed}");
        let f = &halls[0].1;
        assert!(to_street(&town, f.at(0.0, -f.half[1] - 38.0)).0 < 14.0, "seed {seed}: the square is not before the town hall");
        let houses: Vec<_> = [HOUSE, ROW, SHOP, FENCE].iter().flat_map(|m| named(&w, &town, &db, m)).collect();
        for (o, h) in &houses {
            let p = f.local(h.centre);
            assert!(!(p[0].abs() < 18.0 && p[1] < f.half[1] + 2.0 && p[1] > -f.half[1] - 38.0), "seed {seed}: {} on the square", w.objects.model_path(o));
        }
        // The square is paved, with trees and lamps or not.
        for y in [-5.0f32, -20.0, -35.0] {
            let p = f.at(6.0, -f.half[1] + y);
            assert!(town.paint.iter().any(|q| q.polygons.iter().any(|o| o.len() == 4 && crate::shapes::point_in_polygon(o, p[0], p[1]))), "seed {seed}: bare ground {y} m before the town hall");
        }
    }
    // Without it the town hall stands by a street like the other offices.
    g.streets.town_hall = 0.0;
    let (w, town) = make(&with_layers(), &db, &g);
    let f = named(&w, &town, &db, HALL)[0].1;
    assert!(to_street(&town, f.at(0.0, -f.half[1])).0 < 24.0);
}

#[test]
fn cars_park_at_the_kerb_and_leave_junctions_free() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::City);
    g.yards = TownYards { wrecks: 0.0, courts: 0.0, ..g.yards };
    g.services = Default::default();
    g.street_side.street_parking = 0.0;
    g.street_side.parked = 8.0;
    let mut count = 0;
    for seed in 1..=3 {
        g.seed = seed;
        let (w, town) = make(&with_layers(), &db, &g);
        for (o, c) in named(&w, &town, &db, data::path(CAR)) {
            let mut near: Vec<(f32, f32, f32)> = town.roads.iter().map(|r| { let (d, t, _) = streets::nearest(&r.road.centerline, c.centre); let dir = streets::along(&r.road.centerline, t).1; (d, r.width * 0.5, dir[0].atan2(dir[1]).to_degrees()) }).collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (d, half, along) = near[0];
            assert!(d < half - 0.8 && d > half - 1.3, "seed {seed}: a car {d} m from the middle of a road {half} m to its edge");
            assert!(!(5.0..175.0).contains(&(o.yaw - along).rem_euclid(180.0)), "a car stands across the road");
            assert!(near[1..].iter().all(|n| n.0 > n.1 + 1.5), "seed {seed}: a car on a junction at {:?}", c.centre);
            count += 1;
        }
    }
    assert!(count > 4, "{count} cars");
    g.street_side.parked = 0.0;
    let (w, town) = make(&with_layers(), &db, &g);
    assert!(named(&w, &town, &db, data::path(CAR)).is_empty());
}

#[test]
fn long_yards_behind_terraced_houses_end_in_small_gardens() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::City);
    (g.zones[0].terraces, g.zones[1].terraces, g.estates.count) = (0.9, 0.7, 0);
    g.street_side.street_parking = 0.0;
    g.yards = TownYards { gardens: 0.0, back_gardens: 1.0, ..g.yards };
    let (w, town) = make(&with_layers(), &db, &g);
    let glass = named(&w, &town, &db, data::path("misc_greenhouse"));
    assert!(glass.len() >= 8, "{} greenhouses", glass.len());
    let rows = named(&w, &town, &db, ROW);
    let fences = named(&w, &town, &db, FENCE);
    for (n, (_, f)) in glass.iter().enumerate() {
        let near = rows.iter().map(|(_, h)| h.gap(f)).fold(f32::MAX, f32::min);
        assert!((3.4..60.0).contains(&near), "a garden {near} m from the next terraced house at {:?}", f.centre);
        assert!(fences.iter().all(|(_, h)| h.gap(f) > -0.05), "a greenhouse stands in a fence at {:?}", f.centre);
        // Two neighbours have a fence between them.
        for (_, q) in glass[n + 1..].iter().filter(|(_, q)| (q.centre[0] - f.centre[0]).hypot(q.centre[1] - f.centre[1]) < 7.0) {
            assert!(fences.iter().any(|(_, h)| h.distance_to(f.centre, q.centre) < 1.6), "no fence between {:?} and {:?}", f.centre, q.centre);
        }
    }
    g.yards.back_gardens = 0.0;
    let count = |g: &TownGen| { let (w, town) = make(&with_layers(), &db, g); named(&w, &town, &db, data::path("misc_greenhouse")).len() };
    let without = count(&g);
    assert!(without * 3 < glass.len(), "{without} greenhouses without small gardens");
}

#[test]
fn terraced_houses_do_not_stand_back_to_back_without_yards() {
    let (_d, db) = drive();
    let (mut all, mut long) = (0, 0);
    for seed in 1..=3 {
        let mut g = settings(TownSize::City);
        g.zones.iter_mut().for_each(|z| z.terraces = 1.0);
        (g.seed, g.estates.count, g.streets.block) = (seed, 0, 70.0);
        let (w, town) = make(&land(0.0), &db, &g);
        let rows = named(&w, &town, &db, ROW);
        for (o, a) in &rows {
            all += 1;
            // What is behind it: another house that looks the other way.
            let behind = rows.iter().filter(|(q, _)| (q.yaw - o.yaw).rem_euclid(360.0) > 130.0 && (q.yaw - o.yaw).rem_euclid(360.0) < 230.0).map(|(_, b)| a.local(b.centre)).filter(|d| d[0].abs() < 8.0 && d[1] > 0.0).map(|d| d[1] - 16.0).fold(f32::MAX, f32::min);
            assert!(behind > 20.0, "seed {seed}: only {behind} m between two rows at {:?}", a.centre);
            long += usize::from(behind > 32.0);
        }
    }
    assert!(all > 100 && long * 2 > all, "{long} of {all} houses have room behind them");
}

#[test]
fn a_place_has_one_town_hall() {
    let (_d, db) = drive();
    let mut stood = 0;
    for seed in 1..=6 {
        let mut g = settings(TownSize::City);
        g.seed = seed;
        g.services = TownServices { offices: 5, ..Default::default() };
        g.streets.town_hall = if seed % 2 == 0 { 1.0 } else { 0.0 };
        g.buildings.extend(HALLS.map(|m| TownBuilding { model: m.into(), role: TownRole::Office, front: TownFront::South, ..Default::default() }));
        let count = |g: &TownGen| { let (w, town) = make(&land(0.0), &db, g); (HALLS.iter().map(|m| named(&w, &town, &db, m).len()).sum::<usize>(), named(&w, &town, &db, MARKET).len()) };
        let (n, _) = count(&g);
        assert!(n <= 1, "seed {seed}: {n} town halls");
        stood += n;
        // The other offices are built all the same.
        g.buildings.push(TownBuilding { model: MARKET.into(), role: TownRole::Office, front: TownFront::South, ..Default::default() });
        let (n, others) = count(&g);
        assert!(n <= 1 && n + others >= 3, "seed {seed}: {n} town halls and {others} offices");
    }
    assert!(stood >= 5, "only {stood} of 6 places have a town hall");
}

#[test]
fn fences_look_out_of_the_plots() {
    let (_d, db) = drive();
    for size in [TownSize::Village, TownSize::City] {
        let mut g = settings(size);
        (g.plots.fenced, g.plots.front_fence, g.yards.back_gardens) = (1.0, 1.0, 0.0);
        let (w, town) = make(&land(0.0), &db, &g);
        let (mut out, mut all) = (0, 0);
        for (o, f) in named(&w, &town, &db, FENCE) {
            // Those along a street: their -z side, without the posts, looks at it.
            let (d, way) = to_street(&town, f.centre);
            let z = o.yaw.to_radians();
            let turn = (z + std::f32::consts::PI - way).cos();
            if d < 9.0 && turn.abs() > 0.9 {
                all += 1;
                out += usize::from(turn > 0.0);
            }
        }
        assert!(all > 30 && out * 50 >= all * 49, "{size:?}: {out} of {all} fences look at the street");
    }
}

#[test]
fn pens_of_bins_stand_inside_the_fence() {
    let (_d, db) = drive();
    let mut walls = 0;
    for seed in 1..=4 {
        let mut g = settings(TownSize::City);
        g.seed = seed;
        (g.plots.fenced, g.plots.front_fence, g.car_parks.details, g.yards.bins) = (1.0, 1.0, 1.0, 1.0);
        let (w, town) = make(&land(0.0), &db, &g);
        let fences = named(&w, &town, &db, FENCE);
        for (_, f) in named(&w, &town, &db, data::path("wall_garbcont")) {
            walls += 1;
            assert!(fences.iter().all(|(_, q)| q.gap(&f) > 0.0), "seed {seed}: the wall of a pen crosses the fence at {:?}", f.centre);
        }
    }
    assert!(walls > 20, "{walls} walls");
}

#[test]
fn wires_hang_from_pole_to_pole() {
    let (_d, db) = drive();
    let kinds = [data::POLES[0], data::path("power_pole_wood4_end"), data::path("power_pole_wood4_a_j")];
    for (size, seed) in [(TownSize::Village, 1), (TownSize::SmallTown, 2), (TownSize::City, 3)] {
        let mut g = settings(size);
        g.seed = seed;
        g.street_side.pole_lamp = String::new();
        let mut w = land(5.0);
        w.generators.push(GeneratorInstance { id: 5, name: "Town".into(), kind: GeneratorKind::Town(Box::new(g.clone())), target: GenTarget::Point([512.0, 512.0]), objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
        let (copy, town) = make(&w, &db, &g);
        let strung = town.wires.len();
        assert!(strung > 40 && strung % 3 == 0, "{strung} wires");
        for (a, b) in town.wires.iter().map(|x| (x.ends[0].0, x.ends[1].0)) {
            assert!(a != b && kinds.contains(&copy.objects.model_path(&town.objects[a])));
        }
        // Poles stand behind the pavement, and one at least is where lines meet.
        let count = kinds.map(|k| named(&copy, &town, &db, k).len());
        assert!(count[0] > 5 && count[1] > 1 && count[2] > 0, "poles: {count:?}");
        let walks = named(&copy, &town, &db, PAVEMENT);
        for (o, f) in kinds.iter().flat_map(|k| named(&copy, &town, &db, k)) {
            // The arms of a pole may hang over it.
            let middle = Footprint { half: [0.15, 0.15], centre: [o.x, o.z], ..f };
            assert!(walks.iter().all(|(_, p)| p.gap(&middle) > -0.02), "a pole on the pavement at {:?}", f.centre);
        }
        // On the map the streets have levelled the ground, and the wires still end at the poles.
        let models: Vec<String> = copy.objects.models.iter().map(|m| m.path.clone()).collect();
        put(&mut w, &db, 5, town, &models);
        let all: Vec<Obj> = w.objects.iter().map(|(_, o)| *o).collect();
        let stem = |o: &Obj| w.objects.model_path(o).rsplit('\\').next().unwrap().to_string();
        let height = |o: &Obj, p: [f32; 2]| w.height.sample(o.x, o.z) + o.elevation + p[1];
        let mut ends = Vec::new();
        for o in &all {
            let joints: Vec<[f32; 3]> = match stem(o).as_str() {
                "power_pole_wood4.p3d" | "power_pole_wood4_end.p3d" => data::joints(w.objects.model_path(o)).to_vec(),
                "power_pole_wood4_a_j.p3d" => { let j = data::junction(w.objects.model_path(o)).unwrap(); j.through.iter().copied().chain(j.branch.iter().flat_map(|p| [*p, [p[0], p[1], -p[2]]])).collect() }
                _ => continue,
            };
            let (s, c) = o.yaw.to_radians().sin_cos();
            ends.extend(joints.iter().map(|j| [o.x + j[0] * c + j[2] * s, height(o, [0.0, j[1]]), o.z - j[0] * s + j[2] * c]));
        }
        let mut wires = 0;
        for o in all.iter().filter(|o| stem(o).starts_with("power_wire")) {
            wires += 1;
            for end in [25.0f32, -25.0] {
                // The model is as long as its span, and its ends lie 0.4 m over its middle.
                let (s, c) = o.yaw.to_radians().sin_cos();
                let (sp, cp) = o.pitch.to_radians().sin_cos();
                let (y, z) = (0.4 * o.scale, end * o.scale);
                let flat = z * cp + y * sp;
                let p = [o.x + s * flat, height(o, [0.0, y * cp - z * sp]), o.z + c * flat];
                let near = ends.iter().map(|e| ((e[0] - p[0]).powi(2) + (e[1] - p[1]).powi(2) + (e[2] - p[2]).powi(2)).sqrt()).fold(f32::MAX, f32::min);
                assert!(near < 0.12, "{size:?}: a wire ends {near} m from the nearest insulator at {p:?}");
            }
        }
        assert_eq!(wires, strung);
    }
    let mut g = settings(TownSize::Village);
    g.street_side.wires = false;
    let (_, town) = make(&land(4.0), &db, &g);
    assert!(town.wires.is_empty());
}

#[test]
fn a_place_keeps_inside_its_outline_and_off_water_and_buildings() {
    let (_d, db) = drive();
    let mut w = land(3.0);
    let shop = w.objects.intern(SHOP);
    let old = Obj { x: 560.0, z: 512.0, elevation: 0.0, yaw: 20.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: shop, flags: 0 };
    w.objects.insert(old);
    // The west goes under the sea.
    let (cols, cell) = (w.base.cols, w.base.cell);
    for (k, v) in w.base.data.iter_mut().enumerate() {
        if ((k % cols) as f32 * cell) < 430.0 { *v = w.meta.sea_level - 5.0; }
    }
    w.recompose(None);
    let outline = vec![[300.0, 380.0], [760.0, 360.0], [780.0, 660.0], [320.0, 680.0]];
    let area = Area::of(vec![outline.clone()]).unwrap();
    let mut g = settings(TownSize::Village);
    g.streets.link = 0.0;
    let mut copy = copy_for(&w, 5, &area);
    let town = build(&mut copy, &db, &catalog(), &area, &g, &Job::default()).unwrap();
    let houses = named(&copy, &town, &db, HOUSE);
    assert!(houses.len() > 5);
    let there = Footprint::of(&old, &db.get(SHOP));
    for (_, f) in houses {
        assert!(crate::shapes::point_in_polygon(&outline, f.centre[0], f.centre[1]) && f.centre[0] > 428.0, "{:?}", f.centre);
        assert!(f.gap(&there) > 0.5);
    }
}

#[test]
fn a_road_through_the_place_is_its_main_street() {
    let (_d, db) = drive();
    let mut w = land(0.0);
    let line: Vec<Point> = (0..=16).map(|k| [100.0 + k as f32 * 50.0, 520.0]).collect();
    w.routes.push(RoadRoute { motorway: None, name: "Old".into(), family: "asf2".into(), points: vec![line[0], line[16]], centerline: line.clone(), objects: Vec::new(), id: 9, decks: Vec::new(), terrain_route: false, settings: Default::default(), grade: false, grade_width: 9.0, grade_falloff: 12.0, grading: Default::default(), profile: Vec::new(), modifier: None, parts: Vec::new(), fitted: Vec::new(), method: Default::default() });
    let (w, town) = make(&w, &db, &settings(TownSize::Village));
    assert!(town.roads.iter().all(|r| !r.name.starts_with("Main")), "a second main street was laid");
    let on_it = named(&w, &town, &db, HOUSE).iter().filter(|(_, f)| (f.centre[1] - 520.0).abs() < 25.0).count();
    assert!(on_it > 4, "{on_it} houses along the old road");
}

#[test]
fn running_again_replaces_the_place_and_undo_brings_back_the_map() {
    let (_d, db) = drive();
    let mut w = land(6.0);
    let tree = w.objects.intern(TREE);
    for k in 0..4000 {
        let (x, z) = (300.0 + (k * 37 % 420) as f32, 300.0 + (k * 91 % 431) as f32);
        w.objects.insert(Obj { x, z, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: tree, flags: 0 });
    }
    let g = settings(TownSize::Village);
    w.generators.push(GeneratorInstance { id: 5, name: "Town".into(), kind: GeneratorKind::Town(Box::new(g.clone())), target: GenTarget::Point([512.0, 512.0]), objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
    let sorted = |w: &World| { let mut v: Vec<(String, [i32; 3])> = w.objects.iter().map(|(_, o)| (w.objects.model_path(o).to_string(), [o.x, o.z, o.elevation].map(|v| (v * 100.0).round() as i32))).collect(); v.sort(); v };
    let (start, ground) = (sorted(&w), w.height.data.clone());
    let mut history = History::default();
    let mut states = vec![start.clone()];
    for seed in [1, 2] {
        let (copy, town) = make(&w, &db, &TownGen { seed, ..g.clone() });
        let models: Vec<String> = copy.objects.models.iter().map(|m| m.path.clone()).collect();
        let (placed, streets) = (town.objects.len(), town.roads.len());
        let put = put(&mut w, &db, 5, town, &models);
        history.push("Town", Change::Group(put.changes));
        let inst = &w.generators[0];
        assert_eq!((inst.objects.len(), inst.routes.len(), w.routes.len()), (placed, streets, streets));
        assert!(w.routes.iter().all(|r| r.modifier.is_some_and(|m| w.modifiers.iter().any(|x| x.id == m))));
        assert!(!inst.removed.is_empty(), "no tree stood in the way");
        // Every tree of the map still stands or is kept to come back; the place has birches of its own.
        let planted: std::collections::HashSet<u32> = inst.objects.iter().copied().collect();
        let trees = w.objects.iter().filter(|(id, o)| o.model == tree && !planted.contains(id)).count();
        assert_eq!(trees + inst.removed.len(), 4000);
        states.push(sorted(&w));
    }
    assert_ne!(w.height.data, ground, "the streets level the ground");
    history.undo(&mut w);
    assert_eq!(sorted(&w), states[1]);
    history.undo(&mut w);
    assert_eq!(sorted(&w), start);
    assert!(w.routes.is_empty() && w.modifiers.is_empty() && w.generators[0].objects.is_empty());
    assert_eq!(w.height.data, ground);
}

#[test]
fn a_seed_always_gives_the_same_place() {
    let (_d, db) = drive();
    let w = land(5.0);
    let g = settings(TownSize::SmallTown);
    let places = |g: &TownGen| make(&w, &db, g).1.objects.iter().map(|o| [o.x, o.z, o.yaw].map(f32::to_bits)).collect::<Vec<_>>();
    let one = places(&g);
    assert_eq!(one, places(&g));
    assert_ne!(one, places(&TownGen { seed: 99, ..g.clone() }));
}

#[test]
fn settings_of_other_versions_still_read() {
    // What a setting was before there was one for it.
    assert_eq!(serde_json::from_str::<TownGen>("{}").unwrap(), TownGen { askew: 0.0, ..TownGen::default() });
    let old: TownGen = serde_json::from_str(r#"{"streets": {"layout": "Grid"}, "plots": {"verge": 1.0}, "services": {"farms": 2}, "yards": {"sheds": 1.0}}"#).unwrap();
    assert_eq!((old.streets.regular, old.streets.exits, old.plots.second_row, old.services.parks, old.services.works, old.yards.overgrown), (1.0, 2, 0.0, 0, 0, 0.0));
    let g = TownGen::preset(TownRegion::Livonia, TownSize::City);
    let mut v = serde_json::to_value(&g).unwrap();
    assert_eq!(serde_json::from_value::<TownGen>(v.clone()).unwrap(), g);
    // A setting that is gone does no harm.
    v["services"]["allotments"] = 2.into();
    assert_eq!(serde_json::from_value::<TownGen>(v.clone()).unwrap(), g);
    // Kinds a newer version may add fall back to the usual ones instead of failing.
    v["size"] = "Megacity".into();
    v["region"] = "Deadfall".into();
    v["streets"]["layout"] = "Rings".into();
    v["streets"]["bridges"]["roads"][1]["kind"] = "Ferry".into();
    v["buildings"][0]["role"] = "Airport".into();
    v["buildings"][0]["front"] = "Up".into();
    let back: TownGen = serde_json::from_value(v).unwrap();
    assert_eq!((back.size, back.region, back.streets.layout), (TownSize::Village, TownRegion::Chernarus, TownLayout::Branching));
    assert_eq!((back.buildings[0].role, back.buildings[0].front), (TownRole::Home, TownFront::Auto));
}

/// How evenly the streets of a place run in all directions: 0 all along two, 1 in none more than
/// in others.
fn disorder(town: &Town) -> f32 {
    let mut bins = [0.0f32; 18];
    for l in town.roads.iter().flat_map(|r| r.road.centerline.windows(2)) {
        let (x, z) = (l[1][0] - l[0][0], l[1][1] - l[0][1]);
        bins[((x.atan2(z).to_degrees().rem_euclid(90.0) / 5.0) as usize).min(17)] += x.hypot(z);
    }
    let all: f32 = bins.iter().sum();
    -bins.iter().filter(|b| **b > 0.0).map(|b| b / all * (b / all).ln()).sum::<f32>() / 18f32.ln()
}

#[test]
fn a_city_that_grew_has_streets_in_all_directions_and_one_drawn_with_a_ruler_has_not() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::City);
    g.streets.town_hall = 0.0;
    let mut of = |regular: f32, curves: f32| {
        (g.streets.regular, g.streets.curves) = (regular, curves);
        (1..=3).map(|seed| { g.seed = seed; disorder(&make(&land(0.0), &db, &g).1) }).sum::<f32>() / 3.0
    };
    let (free, ruled) = (of(0.1, 0.5), of(1.0, 0.1));
    assert!(free > 0.7 && ruled < 0.5, "{free} and {ruled}");
}

#[test]
fn more_main_roads_lead_out_when_they_are_asked_for() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::City);
    let mut mains = |exits: u32| {
        g.streets.exits = exits;
        let town = make(&land(0.0), &db, &g).1;
        town.roads.iter().filter(|r| r.family == "asf2").map(|r| {
            let out = |p: &Point| (p[0] - 512.0).hypot(p[1] - 512.0) > g.radius * 0.45;
            [r.road.centerline.first(), r.road.centerline.last()].into_iter().flatten().filter(|p| out(p)).count()
        }).sum::<usize>()
    };
    assert_eq!(mains(2), 2);
    assert_eq!(mains(4), 4);
}

#[test]
fn houses_in_the_second_row_stand_behind_others_at_the_end_of_a_way() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::Village);
    (g.yards.overgrown, g.askew) = (0.0, 0.0);
    let mut far = |share: f32| {
        g.plots.second_row = share;
        let (w, town) = make(&land(0.0), &db, &g);
        let homes = named(&w, &town, &db, HOUSE);
        for (k, (_, a)) in homes.iter().enumerate() {
            assert!(homes[k + 1..].iter().all(|(_, b)| a.gap(b) > 0.8), "two houses touch");
        }
        // Those with a house between them and the road, or nearly.
        let behind: Vec<Point> = homes.iter().map(|h| h.1.centre).filter(|c| to_street(&town, *c).0 > 30.0).collect();
        for c in &behind {
            assert!(homes.iter().any(|(_, f)| { let d = (f.centre[0] - c[0]).hypot(f.centre[1] - c[1]); d > 1.0 && d < 48.0 && to_street(&town, f.centre).0 < 30.0 }), "a house behind none");
        }
        (behind.len(), homes.len())
    };
    let (none, some) = (far(0.0), far(1.0));
    assert!(none.0 == 0 && some.0 > 3 && some.1 > none.1, "{none:?} and {some:?}");
}

#[test]
fn askew_houses_are_turned_like_their_neighbours_and_no_further_than_asked() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::Village);
    (g.turn, g.askew_by, g.plots.second_row, g.streets.curves) = (0.0, 20.0, 0.0, 0.0);
    let mut turned = |share: f32| {
        g.askew = share;
        let (w, town) = make(&land(0.0), &db, &g);
        named(&w, &town, &db, HOUSE).iter().filter(|(_, f)| to_street(&town, f.centre).0 < 22.0).map(|(_, f)| {
            // The angle between its front and the way straight to the road.
            let (_, to) = to_street(&town, f.centre);
            let own = f.axes[1][0].atan2(f.axes[1][1]);
            let d = (to - own).to_degrees().rem_euclid(90.0);
            d.min(90.0 - d)
        }).collect::<Vec<f32>>()
    };
    let (straight, askew) = (turned(0.0), turned(1.0));
    let over = |v: &[f32]| v.iter().filter(|d| **d > 4.0).count() as f32 / v.len() as f32;
    assert!(over(&straight) < 0.15 && over(&askew) > 0.8, "{} and {}", over(&straight), over(&askew));
    assert!(askew.iter().filter(|d| **d > 21.0).count() * 10 < askew.len(), "{askew:?}");
}

#[test]
fn a_factory_is_halls_round_a_fenced_yard() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::City);
    g.buildings.push(TownBuilding { model: MARKET.into(), role: TownRole::Works, front: TownFront::South, ..Default::default() });
    g.services = TownServices { works: 1, ..Default::default() };
    g.estates.count = 0;
    let (w, town) = make(&land(0.0), &db, &g);
    let halls = named(&w, &town, &db, MARKET);
    assert!((2..=3).contains(&halls.len()), "{} halls", halls.len());
    let mid = [0, 1].map(|k| halls.iter().map(|h| h.1.centre[k]).sum::<f32>() / halls.len() as f32);
    assert!(halls.iter().all(|h| (h.1.centre[0] - mid[0]).hypot(h.1.centre[1] - mid[1]) < 45.0));
    // A fence on most of the way round, outside the halls.
    let fence = named(&w, &town, &db, FENCE).into_iter().filter(|f| (f.1.centre[0] - mid[0]).hypot(f.1.centre[1] - mid[1]) < 70.0).count();
    assert!(fence > 30, "{fence} pieces");
}

#[test]
fn every_factory_is_fenced_also_between_terraced_houses() {
    let (_d, db) = drive();
    for seed in 1..=4 {
        let mut g = settings(TownSize::City);
        g.buildings.push(TownBuilding { model: MARKET.into(), role: TownRole::Works, front: TownFront::South, ..Default::default() });
        (g.services, g.seed, g.estates.count) = (TownServices { works: 3, ..Default::default() }, seed, 0);
        // Only the factories have fences.
        g.plots.service_fences = std::mem::take(&mut g.plots.fences);
        for z in &mut g.zones {
            z.terraces = 1.0;
        }
        let (w, town) = make(&land(0.0), &db, &g);
        let fences = named(&w, &town, &db, FENCE);
        let halls = named(&w, &town, &db, MARKET);
        assert!(halls.len() >= 4, "seed {seed}: {} halls", halls.len());
        for (_, h) in halls {
            let near = fences.iter().filter(|f| (f.1.centre[0] - h.centre[0]).hypot(f.1.centre[1] - h.centre[1]) < 70.0).count();
            assert!(near > 20, "seed {seed}: {near} pieces of fence near the hall at {:?}", h.centre);
        }
    }
}

#[test]
fn parks_have_paths_and_no_houses() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::SmallTown);
    (g.services, g.estates.count, g.streets.square) = (TownServices { parks: 2, ..Default::default() }, 0, 0.0);
    let (w, town) = make(&land(0.0), &db, &g);
    let paths = named(&w, &town, &db, data::path("path_panels_damaged"));
    assert!(paths.len() > 30, "{} panels", paths.len());
    let houses: Vec<Footprint> = [HOUSE, ROW].iter().flat_map(|m| named(&w, &town, &db, m)).map(|h| h.1).collect();
    assert!(paths.iter().all(|(_, p)| houses.iter().all(|h| h.gap(p) > 0.2)));
}

#[test]
fn every_preset_has_what_it_asks_for() {
    for region in TownRegion::ALL {
        for size in TownSize::ALL {
            let g = TownGen::preset(region, size);
            for role in TownRole::COUNTED {
                assert!(g.services.count(role) == 0 || g.buildings.iter().any(|b| b.role == role), "{region:?} {size:?}: no {role:?}");
            }
            for role in [TownRole::Home, TownRole::Terrace, TownRole::Flats] {
                let wanted = match role { TownRole::Terrace => g.zones.iter().any(|z| z.terraces > 0.0), TownRole::Flats => g.zones.iter().any(|z| z.flats > 0.0), _ => true };
                assert!(!wanted || g.buildings.iter().any(|b| b.role == role), "{region:?} {size:?}: no {role:?}");
            }
            assert!(g.buildings.iter().all(|b| !b.model.is_empty()) && g.plots.fences.iter().all(|f| !f.model.is_empty()));
        }
    }
}

#[test]
fn blocks_of_flats_stand_in_estates_with_paths_playgrounds_and_garages() {
    let (_d, db) = drive();
    let small = data::path("tenement_small");
    let (mut estates, mut garages, mut sandboxes) = (0, 0, 0);
    for seed in 1..=3 {
        let mut g = settings(TownSize::City);
        g.seed = seed;
        g.estates = TownEstates { count: 2, scattered: 0.0, garages: 1.0, playgrounds: 1.0, ..g.estates };
        g.street_side.pavement_narrow = PAVEMENT.into();
        g.buildings.push(TownBuilding { model: small.into(), role: TownRole::Flats, ..Default::default() });
        g.buildings.push(TownBuilding { model: data::path("garage_row_small").into(), role: TownRole::Garage, front: TownFront::North, ..Default::default() });
        g.services.garages = 0;
        let (w, town) = make(&land(3.0), &db, &g);
        let flats = named(&w, &town, &db, small);
        assert!(flats.len() >= 8, "{} blocks", flats.len());
        let paths = named(&w, &town, &db, PAVEMENT);
        let entries = named(&w, &town, &db, data::path("tenement_small_entry"));
        for (o, f) in &flats {
            // In a row with another block, wall to wall.
            assert!(flats.iter().any(|(p, _)| { let d = f.local([p.x, p.z]); let me = f.local([o.x, o.z]); ((d[0] - me[0]).abs() - 22.58).abs() < 0.1 && (d[1] - me[1]).abs() < 0.1 && (o.yaw - p.yaw).abs() < 0.1 }), "a block on its own at {:?}", f.centre);
            for (q, h) in &flats {
                assert!(std::ptr::eq(*o, *q) || h.gap(f) > -0.5, "blocks run into each other at {:?}", f.centre);
            }
            assert!(!named(&w, &town, &db, HOUSE).iter().any(|(_, h)| h.gap(f) < 1.0), "a house at a block of flats at {:?}", f.centre);
            for r in &town.roads {
                assert!(r.road.centerline.windows(2).all(|s| f.distance_to(s[0], s[1]) > r.width * 0.5), "a block on {}", r.name);
            }
        }
        // A path passes right at the steps of every entrance and does not run through them.
        for (_, e) in &entries {
            // Its last 1.05 m slope into the ground.
            let near = paths.iter().map(|(_, p)| p.gap(e) + 1.05).fold(f32::MAX, f32::min);
            assert!((-0.1..0.3).contains(&near), "the next path is {near} m from an entrance at {:?}", e.centre);
        }
        estates += 2;
        garages += named(&w, &town, &db, data::path("garage_row_small")).len();
        sandboxes += named(&w, &town, &db, data::path("misc_sandbox")).len();
    }
    assert!(garages >= estates && sandboxes >= estates, "{garages} rows of garages and {sandboxes} sandboxes in {estates} estates");
}

#[test]
fn scattered_estates_have_blocks_at_angles_of_their_own_with_ways_to_the_doors() {
    let (_d, db) = drive();
    let small = data::path("tenement_small");
    let (mut turned, mut all, mut doors, mut with_path) = (0, 0, 0, 0);
    for seed in 1..=4 {
        let mut g = settings(TownSize::City);
        g.seed = seed;
        g.estates = TownEstates { count: 2, scattered: 1.0, garages: 0.0, playgrounds: 1.0, ..g.estates };
        g.buildings.push(TownBuilding { model: small.into(), role: TownRole::Flats, ..Default::default() });
        let (w, town) = make(&land(3.0), &db, &g);
        let flats = named(&w, &town, &db, small);
        assert!(flats.len() >= 5, "seed {seed}: {} blocks", flats.len());
        let panels = named(&w, &town, &db, data::path("path_panels_damaged"));
        for (k, (o, f)) in flats.iter().enumerate() {
            for (q, h) in &flats[k + 1..] {
                // Joined or well apart.
                let joined = (q.yaw - o.yaw).abs() < 0.1 && (h.centre[0] - f.centre[0]).hypot(h.centre[1] - f.centre[1]) < 23.0;
                assert!(joined || h.gap(f) > 5.0, "seed {seed}: blocks {} m apart at {:?}", h.gap(f), f.centre);
            }
            for r in &town.roads {
                assert!(r.road.centerline.windows(2).all(|s| f.distance_to(s[0], s[1]) > r.width * 0.5), "a block on {}", r.name);
            }
            assert!(!panels.iter().any(|(_, p)| p.gap(f) < -0.05), "a path runs through the block at {:?}", f.centre);
            assert!(!named(&w, &town, &db, HOUSE).iter().any(|(_, h)| h.gap(f) < 1.0), "a house at a block of flats at {:?}", f.centre);
            let away = to_street(&town, f.centre).1.to_degrees();
            all += 1;
            turned += usize::from((8.0..82.0).contains(&(o.yaw - away).rem_euclid(90.0)));
        }
        for (_, e) in named(&w, &town, &db, data::path("tenement_small_entry")) {
            doors += 1;
            with_path += usize::from(panels.iter().any(|(_, p)| p.gap(&e) < 6.0));
        }
    }
    assert!(turned * 5 > all * 2, "{turned} of {all} blocks stand at an angle to the street");
    // Where there is no room for a scattered one the blocks of an estate stand in rows.
    assert!(doors > 8 && with_path * 10 >= doors * 8, "{with_path} of {doors} entrances have a path");
}

#[test]
fn goals_look_at_each_other() {
    let (_d, db) = drive();
    let mut pairs = 0;
    for seed in 1..=4 {
        let mut g = settings(TownSize::City);
        g.seed = seed;
        g.estates = TownEstates { count: 3, scattered: 0.0, blocks: [8, 10], playgrounds: 1.0, ..g.estates };
        g.buildings.push(TownBuilding { model: data::path("tenement_small").into(), role: TownRole::Flats, ..Default::default() });
        let (w, town) = make(&land(0.0), &db, &g);
        let goals = named(&w, &town, &db, data::path("misc_football_gate"));
        for (o, f) in &goals {
            let Some((q, h)) = goals.iter().filter(|(q, _)| !std::ptr::eq(*q, *o)).min_by(|a, b| a.1.gap(f).total_cmp(&b.1.gap(f))).filter(|(_, h)| h.gap(f) < 45.0) else { continue };
            // Their open side is +z.
            let (s, c) = o.yaw.to_radians().sin_cos();
            let to = [h.centre[0] - f.centre[0], h.centre[1] - f.centre[1]];
            assert!(to[0] * s + to[1] * c > 0.9 * to[0].hypot(to[1]) && (q.yaw - o.yaw).rem_euclid(360.0) > 170.0, "a goal at {:?} looks away from the other", f.centre);
            pairs += 1;
        }
    }
    assert!(pairs >= 4, "{pairs} goals");
}

#[test]
fn petrol_stations_stand_on_the_main_road_with_two_ways_in() {
    let (_d, db) = drive();
    for size in [TownSize::Village, TownSize::SmallTown, TownSize::City] {
        let mut g = settings(size);
        g.services.petrol_stations = 1;
        g.street_side.pavements = [true; 3];
        g.street_side.pavement = PAVEMENT.into();
        g.buildings.push(TownBuilding { model: data::path("fuelstation_build").into(), role: TownRole::PetrolStation, roads: [true, false, false], ..Default::default() });
        let (w, town) = make(&land(2.0), &db, &g);
        let one = |name: &str| { let all = named(&w, &town, &db, data::path(name)); assert_eq!(all.len(), 1, "{size:?}: {name}"); all[0] };
        let (house, roof, sign) = (one("fuelstation_build").1, one("fuelstation_shed").1, one("fuelstation_sign").1);
        assert!(named(&w, &town, &db, data::path("fuelstation_feed")).len() >= 3);
        // The sign, the roof and the building one behind the other, away from the main road.
        let road = town.roads.iter().min_by(|a, b| { let d = |r: &TownRoad| streets::nearest(&r.road.centerline, sign.centre).0; d(a).total_cmp(&d(b)) }).unwrap();
        assert_eq!(road.family, "asf2");
        let off = |p: Point| streets::nearest(&road.road.centerline, p).0;
        assert!(off(sign.centre) < off(roof.centre) - 6.0 && off(roof.centre) + 10.0 < off(house.centre), "sign {}, roof {}, building {}", off(sign.centre), off(roof.centre), off(house.centre));
        assert!((12.0..22.0).contains(&(off(house.centre) - off(roof.centre))));
        // The pavement before it is open twice.
        let along: Vec<Point> = { let (_, _, q) = streets::nearest(&road.road.centerline, sign.centre); let d = [sign.centre[0] - q[0], sign.centre[1] - q[1]]; let l = d[0].hypot(d[1]); let (n, a) = ([d[0] / l, d[1] / l], [-d[1] / l, d[0] / l]); (-30..=30).map(|k| { let s = k as f32 * 0.5; [q[0] + n[0] * (road.width * 0.5 + 0.8) + a[0] * s, q[1] + n[1] * (road.width * 0.5 + 0.8) + a[1] * s] }).collect() };
        let laid = named(&w, &town, &db, PAVEMENT);
        let covered: Vec<bool> = along.iter().map(|p| laid.iter().any(|(_, f)| { let l = f.local(*p); l[0].abs() < f.half[0] && l[1].abs() < f.half[1] })).collect();
        let ways = covered.windows(2).filter(|c| c[0] && !c[1]).count();
        assert!(ways >= 2 || !covered[0] && ways >= 1, "{size:?}: {ways} ways in");
    }
}

/// A city gets a hospital even where nearly every clinic of its list is a health centre.
#[test]
fn a_city_has_a_hospital_among_its_clinics() {
    const HOSPITAL: &str = "test\\city_hospital.p3d";
    let (d, db) = drive();
    let corners: Vec<[f32; 3]> = (0..8).map(|k| [if k & 1 == 0 { -17.0 } else { 17.0 }, if k & 2 == 0 { 0.0 } else { 12.0 }, if k & 4 == 0 { -10.0 } else { 10.0 }]).collect();
    std::fs::write(d.path().join(HOSPITAL.replace('\\', "/")), crate::model_info::tests::mlod(&[&corners], Some("0"))).unwrap();
    for seed in 1..7 {
        let mut g = settings(TownSize::City);
        g.seed = seed;
        g.buildings.retain(|b| b.role != TownRole::Shop);
        for (model, weight) in [(SHOP, 50.0), (HOSPITAL, 0.1)] {
            g.buildings.push(TownBuilding { model: model.into(), role: TownRole::Clinic, front: TownFront::South, weight, ..Default::default() });
        }
        g.services = TownServices { clinics: 2, ..Default::default() };
        let (w, town) = make(&with_layers(), &db, &g);
        assert!(!named(&w, &town, &db, HOSPITAL).is_empty(), "seed {seed}: no hospital");
        assert_eq!(named(&w, &town, &db, HOSPITAL).len() + named(&w, &town, &db, SHOP).len(), 2, "seed {seed}");
        g.size = TownSize::SmallTown;
        g.services.clinics = 1;
        let (w, town) = make(&with_layers(), &db, &g);
        assert_eq!(named(&w, &town, &db, HOSPITAL).len() + named(&w, &town, &db, SHOP).len(), 1, "seed {seed}");
    }
}

#[test]
fn public_buildings_have_their_ground_behind_them_and_a_clear_front() {
    let (_d, db) = drive();
    for role in [TownRole::Office, TownRole::School, TownRole::FireStation, TownRole::Police, TownRole::Clinic] {
        let mut g = settings(TownSize::City);
        g.buildings.retain(|b| b.role != TownRole::Shop);
        g.buildings.push(TownBuilding { model: SHOP.into(), role, front: TownFront::South, ..Default::default() });
        g.services = TownServices { ..Default::default() };
        *g.services.count_mut(role).unwrap() = 2;
        g.street_side.pavements = [true; 3];
        let (w, town) = make(&with_layers(), &db, &g);
        let public = named(&w, &town, &db, SHOP);
        assert_eq!(public.len(), 2, "{role:?}");
        let houses: Vec<_> = [HOUSE, ROW].iter().flat_map(|m| named(&w, &town, &db, m)).collect();
        for (_, f) in &public {
            // Its front is on its south side; what is behind it is its own.
            let behind = (surroundings::ground_behind(role, 0.0) * 0.5 - 1.0).max(3.0);
            for y in [f.half[1] + 1.5, f.half[1] + behind, -f.half[1] - 2.5] {
                for x in [-0.7f32, 0.0, 0.7] {
                    let p = f.at(x * f.half[0], y);
                    assert!(!houses.iter().any(|(_, h)| { let l = h.local(p); l[0].abs() < h.half[0] && l[1].abs() < h.half[1] }), "{role:?}: a house on its ground at {p:?}");
                }
            }
            // Paved from the pavement to the door.
            let door = f.at(0.0, -f.half[1] - 1.0);
            if role != TownRole::School {
                assert!(town.paint.iter().any(|p| p.polygons.iter().any(|o| o.len() == 4 && crate::shapes::point_in_polygon(o, door[0], door[1]))), "{role:?} has no forecourt");
            }
            // A town hall has no fence.
            if role == TownRole::Office {
                let fences = named(&w, &town, &db, FENCE);
                assert!(!fences.iter().any(|(_, q)| { let l = f.local(q.centre); l[0].abs() < f.half[0] && l[1] < -f.half[1] && l[1] > -f.half[1] - 6.0 }), "a fence before the town hall");
            }
        }
    }
}

#[test]
fn each_region_has_models_of_its_own() {
    let of = |region, size| {
        let g = TownGen::preset(region, size);
        g.buildings.iter().map(|b| b.model.clone()).chain(g.plots.fences.iter().flat_map(|f| [f.model.clone(), f.gate.clone(), f.wide_gate.clone()])).filter(|m| !m.is_empty()).collect::<Vec<_>>()
    };
    let has = |list: &[String], folder: &str| list.iter().any(|m| m.contains(folder));
    let [chernarus, sakhal, both, livonia] = TownRegion::ALL.map(|r| of(r, TownSize::City));
    assert!(!has(&chernarus, "structures_bliss") && !has(&chernarus, "structures_sakhal"));
    assert!(has(&sakhal, "structures_sakhal") && !has(&sakhal, "structures_bliss"));
    // The two maps of one country together, and nothing of Livonia.
    assert!(!has(&both, "structures_bliss"));
    assert!(chernarus.iter().chain(&sakhal).all(|m| both.contains(m)));
    // Livonia is Chernarus with buildings and fences of its own.
    assert!(has(&livonia, "structures_bliss") && !has(&livonia, "structures_sakhal"));
    assert!(livonia.iter().filter(|m| chernarus.contains(m)).count() > 30);
    // Small things too, whatever the tables ask for.
    for name in ["garbage_bin", "garbage_bin2", "garbage_container", "garbage_container2_closed", "misc_bench2", "sign_stop"] {
        for region in TownRegion::ALL {
            let own = data::like_on(region, name);
            assert_eq!(data::like_on(region, own), own);
            assert!(!data::path(own).is_empty(), "{own}");
            assert!(region == TownRegion::Livonia || !data::path(own).contains("structures_bliss"), "{own} on {region:?}");
        }
    }
    assert!(data::path(data::like_on(TownRegion::Livonia, "misc_bench2")).contains("structures_bliss"));
}

/// A plot 18 by 27 metres made on a map where its sides run at `turn` degrees: a house, a fence
/// with a gate for cars and a wicket in the south, a shed in the back corner on the left with a
/// bin on it, a table by the house and a post before the wicket.
fn plot_prefab(turn: f32, fenced: bool) -> crate::library::Prefab {
    let mut items: Vec<(&str, f32, f32, f32)> = vec![(HOUSE, -2.0, 0.0, 0.0), (data::path("garbage_bin"), 6.0, 0.0, 0.0), (SHED, -7.2, 11.2, 90.0), (BIN, -7.2, 11.2, 90.0), (BIN, 3.3, -14.3, 0.0)];
    if fenced {
        items.extend([(GATE, -6.6, -13.5, 0.0), (WICKET, -3.6, -13.5, 0.0), (FENCE, -1.5, -13.5, 0.0), (FENCE, 1.5, -13.5, 0.0), (FENCE, 4.5, -13.5, 0.0), (FENCE, 7.5, -13.5, 0.0)]);
        for k in 0..6 { items.push((FENCE, -7.5 + k as f32 * 3.0, 13.5, 0.0)); }
        for k in 0..9 { for x in [-9.0, 9.0] { items.push((FENCE, x, -12.0 + k as f32 * 3.0, 90.0)); } }
    }
    let m = crate::world::Motion { pivot: [0.0, 0.0], yaw: turn, shift: [500.0, 430.0] };
    let mut w = land(0.0);
    let objects: Vec<(String, Obj)> = items.iter().map(|(model, x, z, yaw)| {
        let p = m.apply([*x, *z]);
        (model.to_string(), Obj { x: p[0], z: p[1], elevation: 0.0, yaw: yaw + turn, pitch: 0.0, roll: 0.0, scale: 1.0, model: w.objects.intern(model), flags: 0 })
    }).collect();
    let mut p = crate::library::Prefab::from_objects(9, "Plot".into(), &objects, &w.height);
    p.place = Some(TownRole::Home);
    p
}

const SHED: &str = r"test\shed.p3d";
const BIN: &str = r"test\bin.p3d";

#[test]
fn a_prefab_is_read_whatever_way_it_was_laid() {
    let (_d, db) = drive();
    for turn in [0.0f32, 37.0, 90.0, 163.0, 245.0] {
        let l = prefabs::Layout::read(&plot_prefab(turn, true), &db).unwrap();
        let [wide, deep] = l.size();
        assert!((wide - 18.0).abs() < 0.6 && (deep - 27.0).abs() < 0.6, "{turn}: {wide} x {deep}");
        let sides = l.sides.as_ref().unwrap();
        assert!(sides.iter().all(|s| s.fence.eq_ignore_ascii_case(FENCE)), "{turn}: {sides:?}");
        let mut gates: Vec<&str> = sides[0].gates.iter().map(|g| g.model.as_str()).collect();
        gates.sort_unstable();
        assert_eq!(gates, [GATE, WICKET], "{turn}");
        assert!(sides[1..].iter().all(|s| s.gates.is_empty()), "{turn}: {sides:?}");
        // Without a fence it is only the ground its things take.
        let open = prefabs::Layout::read(&plot_prefab(turn, false), &db).unwrap();
        assert!(open.sides.is_none() && open.size()[0] < 18.0);
    }
    // A piece that reaches past its corner moves no border.
    let mut p = plot_prefab(0.0, true);
    let corner = p.items.iter_mut().filter(|i| i.model == FENCE).max_by(|a, b| (a.x - a.z).total_cmp(&(b.x - b.z))).unwrap();
    corner.x += 1.4;
    let l = prefabs::Layout::read(&p, &db).unwrap();
    assert_eq!((l.size().map(f32::round), l.gates()), ([18.0, 27.0], 3), "{:?}", l.sides);
    // The side by the road can be chosen.
    let mut p = plot_prefab(0.0, true);
    assert_eq!(prefabs::Layout::read(&p, &db).unwrap().front(), TownFront::South);
    p.front = TownFront::East;
    let l = prefabs::Layout::read(&p, &db).unwrap();
    assert_eq!((l.front(), l.size().map(f32::round)), (TownFront::East, [27.0, 18.0]));
}

#[test]
fn fences_of_prefabs_follow_the_plot_with_what_stands_by_them() {
    let (_d, db) = drive();
    let mut found = 0;
    for (seed, turn) in [(1, 0.0f32), (2, 37.0), (3, 200.0)] {
        let mut g = settings(TownSize::Village);
        g.seed = seed;
        g.buildings.clear();
        g.plots.fences.clear();
        g.services = Default::default();
        g.add_prefab(&plot_prefab(turn, true));
        let (w, town) = make(&land(3.0), &db, &g);
        assert!(town.homes > 5, "{} plots", town.homes);
        let (houses, sheds, fences) = (named(&w, &town, &db, HOUSE), named(&w, &town, &db, SHED), named(&w, &town, &db, FENCE));
        let (gates, wickets) = (named(&w, &town, &db, GATE), named(&w, &town, &db, WICKET));
        assert_eq!(houses.len(), town.homes);
        assert_eq!((gates.len(), wickets.len()), (town.homes, town.homes));
        assert!(sheds.len() * 10 >= town.homes * 9, "{} sheds on {} plots", sheds.len(), town.homes);
        for (_, s) in &sheds {
            // As near the fence as it was made, whatever the shape of the plot.
            let near = fences.iter().map(|(_, f)| f.gap(s)).fold(f32::MAX, f32::min);
            assert!((-0.05..1.4).contains(&near), "a shed {near} m from the fence");
            // The bin on it went along.
            assert!(named(&w, &town, &db, BIN).iter().any(|(_, b)| (b.centre[0] - s.centre[0]).hypot(b.centre[1] - s.centre[1]) < 0.05));
            found += 1;
        }
        for (_, g) in gates.iter().chain(&wickets) {
            let (d, _) = to_street(&town, g.centre);
            assert!(d < 11.0, "a gate {d} m from the street");
        }
        for (_, h) in &houses {
            // Its front, the south side of the model, looks at its wicket.
            // That of a plot behind it may be nearer.
            let mine = wickets.iter().map(|(_, g)| h.local(g.centre)).any(|p| p[0].abs() < 9.0 && (-24.0..-6.0).contains(&p[1]));
            assert!(mine, "no wicket before the house at {:?}", h.centre);
            assert!(fences.iter().all(|(_, f)| f.gap(h) > 0.0), "a fence through a house");
        }
    }
    assert!(found > 20, "{found}");
}

#[test]
fn a_prefab_without_a_fence_is_copied_and_nothing_is_added() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::SmallTown);
    let mut p = plot_prefab(37.0, false);
    p.place = Some(TownRole::Office);
    g.buildings.retain(|b| b.role != TownRole::Home);
    g.add_prefab(&p);
    g.services = TownServices { offices: 1, ..Default::default() };
    let (w, town) = make(&land(0.0), &db, &g);
    let houses = named(&w, &town, &db, HOUSE);
    assert_eq!((houses.len(), town.others), (1, 1));
    let h = houses[0].1;
    // Its things lie round it as they were made.
    let l = |f: &Footprint| h.local(f.centre).map(|v| (v * 10.0).round() / 10.0);
    let bins = named(&w, &town, &db, BIN);
    let sheds = named(&w, &town, &db, SHED);
    assert_eq!((bins.len(), sheds.len()), (2, 1));
    assert_eq!(l(&sheds[0].1), [-7.2, 10.7]);
    assert!(named(&w, &town, &db, FENCE).iter().all(|(_, f)| f.gap(&h) > 5.0), "it got a fence");
}

#[test]
fn prefabs_are_kept_in_the_settings_and_taken_anew_from_the_library() {
    let mut g = settings(TownSize::Village);
    let mut p = plot_prefab(0.0, true);
    p.place = Some(TownRole::Other);
    g.add_prefab(&p);
    g.add_prefab(&p);
    assert_eq!((g.buildings.iter().filter(|b| b.prefab.is_some()).count(), g.services.others), (1, 1));
    let back: TownGen = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
    assert_eq!(back, g);
    assert!(!g.take_newer_prefabs(&[p.clone()]));
    p.items.pop();
    p.place = Some(TownRole::Shop);
    assert!(g.take_newer_prefabs(&[p.clone()]));
    let b = g.buildings.last().unwrap();
    assert_eq!((b.role, b.prefab.as_deref()), (TownRole::Shop, Some(&p)));
    g.remove_prefab(p.id);
    assert!(!g.has_prefab(p.id));
    // One saved before prefabs said what they are, and one that says nothing.
    let plain = crate::library::Prefab { place: None, ..p };
    let text = serde_json::to_string(&plain).unwrap();
    assert!(!text.contains("place") && !text.contains("front"));
    assert_eq!(serde_json::from_str::<crate::library::Prefab>(&text).unwrap(), plain);
}

#[test]
fn plots_are_as_big_as_their_kind_asks_for() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::Village);
    g.zones.iter_mut().for_each(|z| z.empty = 0.0);
    // The fences of the back and the sides show how big the plots are.
    (g.plots.fenced, g.plots.front_fence, g.turn) = (1.0, 0.0, 0.0);
    g.streets.curves = 0.0;
    let gaps = |width: [f32; 2]| {
        let mut g = g.clone();
        g.plots.width = width;
        let (w, town) = make(&land(0.0), &db, &g);
        let houses = named(&w, &town, &db, HOUSE);
        // To the next house in the same row, facing the same way.
        let mut out: Vec<f32> = houses.iter().filter_map(|(o, h)| houses.iter().filter(|(q, _)| (q.yaw - o.yaw).abs() < 5.0).map(|(_, q)| h.local(q.centre)).filter(|d| d[1].abs() < 12.0 && d[0] > 1.0).map(|d| d[0]).min_by(f32::total_cmp)).collect();
        out.sort_by(f32::total_cmp);
        assert!(out.len() > 8, "{} houses", out.len());
        out[out.len() / 2]
    };
    let (narrow, wide) = (gaps([14.0, 16.0]), gaps([45.0, 50.0]));
    assert!((12.0..19.0).contains(&narrow) && wide > 34.0, "houses stand {narrow} m apart on narrow plots and {wide} m on wide ones");
}

#[test]
fn yards_behind_terraced_houses_can_be_shared_and_deep() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::City);
    g.zones.iter_mut().for_each(|z| z.terraces = 1.0);
    g.buildings.retain(|b| b.role != TownRole::Home);
    (g.plots.fenced, g.estates.count, g.services) = (3.0, 0, TownServices::default());
    let pieces = |change: &dyn Fn(&mut TownGen)| {
        let mut g = g.clone();
        change(&mut g);
        let (w, town) = make(&land(0.0), &db, &g);
        let rows = named(&w, &town, &db, ROW);
        assert!(rows.len() > 60, "{} terraced houses", rows.len());
        for (_, f) in named(&w, &town, &db, FENCE) {
            assert!(rows.iter().all(|(_, r)| r.gap(&f) > -1.0), "a fence runs into a terraced house at {:?}", f.centre);
        }
        // How far from the nearest terraced house the fences get.
        let mut far: Vec<f32> = named(&w, &town, &db, FENCE).iter().map(|(_, f)| rows.iter().map(|(_, r)| r.gap(f)).fold(f32::MAX, f32::min)).filter(|d| *d < 40.0).collect();
        far.sort_by(f32::total_cmp);
        (far.len(), far[far.len() * 9 / 10])
    };
    let shallow = pieces(&|g| g.plots.terraces.depth = [32.0, 34.0]);
    let deep = pieces(&|g| (g.plots.terraces.depth, g.plots.terraces.width) = ([48.0, 50.0], [12.0, 13.0]));
    assert!(deep.1 > shallow.1 + 3.0, "yards reach {} m, and {} m when they are to be deep", shallow.1, deep.1);
    let shared = pieces(&|g| (g.plots.terraces.depth, g.plots.terraces.width) = ([48.0, 50.0], [36.0, 40.0]));
    assert!(shared.0 * 10 < deep.0 * 9, "{} pieces of fence with shared yards, {} without", shared.0, deep.0);
}

#[test]
fn prefabs_can_be_made_another_kind_or_one_of_their_own() {
    let (_d, db) = drive();
    let mut g = settings(TownSize::Village);
    let mut p = plot_prefab(0.0, false);
    // It does not say what it is, and none of its models is known.
    p.place = None;
    g.add_prefab(&p);
    let at = g.buildings.len() - 1;
    assert_eq!((g.buildings[at].role, g.services.others), (TownRole::Other, 1));
    // A model of the game among its buildings tells.
    let mut known = p.clone();
    known.id += 1;
    known.items[0].model = r"dz\structures\residential\offices\office_municipal1.p3d".to_string();
    assert_eq!(prefabs::guess(&known), Some(TownRole::Office));
    // As a shop there are as many as shops are asked for.
    g.services = TownServices::default();
    g.set_kind(at, TownRole::Shop, None);
    g.buildings.retain(|b| b.role != TownRole::Shop || b.prefab.is_some());
    let at = g.buildings.len() - 1;
    g.services.shops = 3;
    let count = |g: &TownGen| { let (w, town) = make(&land(0.0), &db, g); named(&w, &town, &db, SHED).len() };
    assert_eq!(count(&g), 3);
    // A kind of its own has a number of its own.
    let id = g.add_group("Town hall", TownRole::Office);
    g.set_kind(at, TownRole::Home, Some(id));
    assert_eq!((g.buildings[at].role, g.buildings[at].group, g.counted()), (TownRole::Office, Some(id), 4));
    g.services.shops = 0;
    g.groups[0].count = 2;
    assert_eq!(count(&g), 2);
    // Another place keeps both, and a file does.
    g.renew(TownRegion::Livonia, TownSize::City);
    assert!(g.groups.len() == 1 && g.buildings.iter().any(|b| b.group == Some(id) && b.prefab.is_some()));
    let back: TownGen = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
    assert_eq!(back, g);
    // Without the kind the prefab is one of those it was treated like.
    g.remove_group(id);
    assert!(g.groups.is_empty() && g.buildings.iter().any(|b| b.role == TownRole::Office && b.group.is_none() && b.prefab.is_some()));
}

/// Digs a winding river through the land north of the middle, `half` metres from its middle to
/// its edge, as a river generator keeps it.
fn dig_river(w: &mut World, half: f32) {
    let points: Vec<Point> = (0..=128).map(|k| { let x = k as f32 * 8.0; [x, 590.0 + (x / 120.0).sin() * 18.0] }).collect();
    let (cols, cell) = (w.base.cols, w.base.cell);
    for (k, v) in w.base.data.iter_mut().enumerate() {
        let d = streets::nearest(&points, [(k % cols) as f32 * cell, (k / cols) as f32 * cell]).0;
        *v = if d < half { 36.0 } else if d < half + 8.0 { 36.0 + (d - half) * 0.5 } else { *v };
    }
    w.recompose(None);
    let n = points.len();
    let course = crate::rivers::Course { points, level: vec![37.5; n], half: vec![half; n], ..Default::default() };
    w.generators.push(GeneratorInstance { id: 9, name: "River".into(), kind: GeneratorKind::Pond(Default::default()), target: GenTarget::Map, objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: vec![course], river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
}

fn generated_bridges(mut g: TownGen) -> TownGen {
    g.streets.bridges.roads.iter_mut().for_each(|b| b.kind = TownBridgeKind::Generated);
    g
}

/// Which side of the river of [`dig_river`] a point is on, and how far from its middle.
fn from_river(w: &World, p: Point) -> (bool, f32) {
    let c = &w.generators.iter().find(|g| !g.courses.is_empty()).unwrap().courses[0];
    let (d, _, q) = streets::nearest(&c.points, p);
    (p[1] > q[1], d)
}

#[test]
fn a_town_goes_on_beyond_a_river_over_bridges() {
    let (_d, db) = drive();
    let mut land = land(0.0);
    dig_river(&mut land, 8.0);
    for size in [TownSize::Village, TownSize::SmallTown, TownSize::City] {
        let mut crossed = 0;
        for seed in 1..=4 {
            let g = generated_bridges(TownGen { seed, ..settings(size) });
            let (w, town) = make(&land, &db, &g);
            assert!(town.bridges == town.spans.len() && town.bridges <= g.streets.bridges.most as usize, "{size:?} {seed}: {} bridges", town.bridges);
            crossed += usize::from(town.bridges > 0);
            let homes: Vec<Footprint> = [HOUSE, ROW, SHOP].iter().flat_map(|m| named(&w, &town, &db, m)).map(|n| n.1).collect();
            let over = homes.iter().filter(|f| from_river(&w, f.centre).0).count();
            assert!(town.bridges == 0 || over > 2, "{size:?} {seed}: {over} of {} houses beyond the river", homes.len());
            for f in &homes {
                assert!(f.corners().iter().chain([&f.centre]).all(|p| from_river(&w, *p).1 > 8.0), "{size:?} {seed}: a house in the river at {:?}", f.centre);
            }
            for s in &town.spans {
                let (a, b) = (from_river(&w, s.from), from_river(&w, s.to));
                assert!(a.0 != b.0 && a.1 > 8.0 && b.1 > 8.0, "{size:?} {seed}: a bridge from {a:?} to {b:?}");
                let long = (s.to[0] - s.from[0]).hypot(s.to[1] - s.from[1]);
                assert!(long < g.streets.bridges.longest + 6.0, "{size:?} {seed}: a bridge of {long} m");
                // A street begins or ends right at each end of it, well above the water.
                for p in [s.from, s.to] {
                    let met = town.roads.iter().flat_map(|r| [r.profile.first(), r.profile.last()]).flatten().map(|q| ((q[0] - p[0]).hypot(q[1] - p[1]), q[2])).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                    assert!(met.0 < 0.2, "{size:?} {seed}: the street stops {} m before the bridge", met.0);
                    assert!(met.1 > 38.0, "{size:?} {seed}: the bridge starts at {} m, the water is at 37.5 m", met.1);
                }
            }
            // Without bridges everything stays on one bank.
            if town.bridges > 0 {
                let mut g = g.clone();
                g.streets.bridges.on = false;
                let (w, town) = make(&land, &db, &g);
                let sides: std::collections::HashSet<bool> = [HOUSE, ROW, SHOP].iter().flat_map(|m| named(&w, &town, &db, m)).map(|n| from_river(&w, n.1.centre).0).collect();
                assert!(town.bridges == 0 && town.spans.is_empty() && sides.len() == 1, "{size:?} {seed}: houses on both banks without a bridge");
            }
        }
        assert!(crossed > 1, "{size:?}: only {crossed} of 4 places have a bridge");
    }
}

#[test]
fn a_river_too_wide_for_a_bridge_ends_the_streets() {
    let (_d, db) = drive();
    let mut land = land(0.0);
    dig_river(&mut land, 30.0);
    let mut g = generated_bridges(settings(TownSize::SmallTown));
    g.streets.bridges.longest = 50.0;
    assert_eq!(make(&land, &db, &g).1.bridges, 0);
    // Only the kinds of street that have bridges go over.
    g.streets.bridges.longest = 120.0;
    g.streets.bridges.roads.iter_mut().for_each(|b| b.kind = TownBridgeKind::None);
    assert_eq!(make(&land, &db, &g).1.bridges, 0);
}

#[test]
fn generated_bridges_come_and_go_with_the_place() {
    let (_d, db) = drive();
    let mut w = land(0.0);
    dig_river(&mut w, 8.0);
    // A generated road of the user is left alone.
    let (a, b) = (w.road_net.add_node([20.0, 20.0]), w.road_net.add_node([90.0, 20.0]));
    let theirs = w.road_net.connect(a, b, "asf2").unwrap();
    let g = generated_bridges(settings(TownSize::SmallTown));
    w.generators.push(GeneratorInstance { id: 5, name: "Town".into(), kind: GeneratorKind::Town(Box::new(g.clone())), target: GenTarget::Point([512.0, 512.0]), objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
    let mut history = History::default();
    let start = w.road_net.clone();
    let mut nets = Vec::new();
    for seed in [1, 2] {
        let (copy, town) = make(&w, &db, &TownGen { seed, ..g.clone() });
        let models: Vec<String> = copy.objects.models.iter().map(|m| m.path.clone()).collect();
        let bridges = town.spans.len();
        assert!(bridges > 0, "seed {seed} has no bridge");
        let put = put(&mut w, &db, 5, town, &models);
        history.push("Town", Change::Group(put.changes));
        let own = w.generators.iter().find(|g| g.id == 5).unwrap().net_roads.clone();
        assert_eq!((own.len(), w.road_net.edges.len()), (bridges, bridges + 1), "the bridges of the first time are gone");
        assert!(own.iter().all(|e| w.road_net.edge(*e).is_some_and(|e| e.bridge.as_ref().is_some_and(|b| b.walk > 0.0))) && w.road_net.edge(theirs).is_some());
        nets.push(w.road_net.clone());
    }
    // A copy of the place has bridges of its own, and they move with it.
    let own = w.generators.iter().find(|g| g.id == 5).unwrap().net_roads.clone();
    let copies = crate::owned::copy_net_roads(&mut w, &own);
    assert!(copies.len() == own.len() && copies.iter().all(|c| !own.contains(c)));
    let ends = |w: &World, ids: &[u64]| ids.iter().filter_map(|e| w.road_net.edge(*e)).flat_map(|e| [e.a, e.b]).filter_map(|n| Some(w.road_net.node(n)?.pos)).collect::<Vec<_>>();
    assert_eq!(ends(&w, &own), ends(&w, &copies));
    copies.iter().for_each(|e| w.road_net.remove_edge(*e));
    history.undo(&mut w);
    assert_eq!(w.road_net.edges, nets[0].edges);
    history.undo(&mut w);
    assert_eq!(w.road_net.edges, start.edges);
    assert!(w.generators.iter().all(|g| g.net_roads.is_empty()));
}

/// The map with `town` on it.
fn with_town(land: &World, db: &ModelDb, g: TownGen, town: Town, models: &[String]) -> World {
    let mut map = land.clone();
    map.generators.push(GeneratorInstance { id: 5, name: "Town".into(), kind: GeneratorKind::Town(Box::new(g)), target: GenTarget::Point([512.0, 512.0]), objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
    put(&mut map, db, 5, town, models);
    map
}

/// How far the ground rises over the road of a bridge between two points.
fn over_deck(map: &World, ends: [Point; 2], deck: f32) -> f32 {
    bridges::ground_over(&map.height, &bridges::Span { from: ends[0], to: ends[1], water: 0.0 }, 3.0, deck)
}

#[test]
fn the_ground_stays_under_generated_bridges() {
    let (_d, db) = drive();
    let mut found = 0;
    for (seed, hills) in [(1, 0.0), (2, 3.0), (3, 3.0), (4, 3.0)] {
        let mut land = land(hills);
        dig_river(&mut land, 8.0);
        let g = generated_bridges(TownGen { seed, ..settings(TownSize::SmallTown) });
        let (copy, town) = make(&land, &db, &g);
        let spans: Vec<[Point; 2]> = town.spans.iter().map(|s| [s.from, s.to]).collect();
        let models: Vec<String> = copy.objects.models.iter().map(|m| m.path.clone()).collect();
        let map = with_town(&land, &db, g, town, &models);
        found += spans.len();
        for ends in spans {
            let [a, b] = ends.map(|p| map.height.sample(p[0], p[1]));
            assert!((a - b).abs() < 0.05, "seed {seed}, hills {hills}: the bridge at {ends:?} goes from {a} m to {b} m");
            let over = over_deck(&map, ends, a.min(b));
            assert!(over < crate::gen::BRIDGE_LIFT * 0.9, "seed {seed}, hills {hills}: the ground is {over} m over the bridge at {ends:?}");
        }
    }
    assert!(found > 3, "{found} bridges in 4 towns");
}

/// With the models of the game, when P: is mounted.
#[test]
fn bridges_of_the_game_are_part_of_their_street() {
    if !std::path::Path::new("P:/dz/structures/roads/Bridges/Bridge_Stone_25.p3d").exists() {
        return;
    }
    let (_d, db) = drive();
    let catalog = crate::gen::vanilla_road_catalog(std::path::Path::new("P:\\"));
    let mut found = 0;
    for (seed, hills) in [(1, 0.0), (2, 0.0), (3, 0.0), (1, 3.0), (2, 3.0), (4, 3.0)] {
        let mut land = land(hills);
        dig_river(&mut land, 8.0);
        let mut g = TownGen { seed, ..settings(TownSize::SmallTown) };
        (g.streets.main_road, g.streets.side_road, g.streets.lane_road) = ("city".into(), "asf3".into(), "mud".into());
        let mut w = copy_for(&land, 5, &Area { radius: g.radius, ..centre() });
        let town = build(&mut w, &db, &catalog, &Area { radius: g.radius, ..centre() }, &g, &Job::default()).unwrap();
        assert!(town.spans.is_empty());
        let decks: Vec<(&TownRoad, &crate::world::BridgeDeck)> = town.roads.iter().flat_map(|r| r.road.decks.iter().map(move |d| (r, d))).collect();
        assert_eq!(decks.len(), town.bridges);
        found += decks.len();
        for (r, d) in decks {
            let long = (d.to[0] - d.from[0]).hypot(d.to[1] - d.from[1]);
            assert!((long / 25.0 - (long / 25.0).round()).abs() < 0.08, "{}: a bridge of {long} m", r.name);
            assert!(d.free && d.height > 39.0 && from_river(&land, d.from).0 != from_river(&land, d.to).0, "{}: {d:?}", r.name);
            // The ground is levelled up to the bridge at the height of its deck.
            for p in [d.from, d.to] {
                let bed = r.profile.iter().min_by(|a, b| (a[0] - p[0]).hypot(a[1] - p[1]).total_cmp(&(b[0] - p[0]).hypot(b[1] - p[1]))).unwrap();
                assert!((bed[2] - d.height).abs() < 0.05, "{}: the road is at {} m, the deck at {} m", r.name, bed[2], d.height);
            }
            assert!(r.road.objects.iter().any(|o| w.objects.model_path(o).to_ascii_lowercase().contains("bridge")), "{}", r.name);
        }
        // The ground, levelled for the streets, stays under the decks.
        let decks: Vec<([Point; 2], f32, String)> = town.roads.iter().flat_map(|r| r.road.decks.iter().map(|d| ([d.from, d.to], d.height, r.name.clone()))).collect();
        let models: Vec<String> = w.objects.models.iter().map(|m| m.path.clone()).collect();
        let map = with_town(&land, &db, g, town, &models);
        for (ends, height, name) in decks {
            let over = over_deck(&map, ends, height);
            assert!(over < crate::gen::BRIDGE_LIFT * 0.9, "seed {seed}, hills {hills}, {name}: the ground is {over} m over the deck of the bridge at {ends:?}");
        }
    }
    assert!(found > 1, "{found} bridges in 6 towns");
}

#[test]
fn building_pads_use_minimal_defaults_and_clamp_against_neighbours() {
    let (_d, db) = drive();
    let base = land(8.0);
    let g = settings(TownSize::SmallTown);
    let (copy, town) = make(&base, &db, &g);
    assert!(!town.pads.is_empty(), "sloped town should level buildings");
    let models: Vec<String> = copy.objects.models.iter().map(|m| m.path.clone()).collect();
    let map = with_town(&base, &db, g, town, &models);
    let pads: Vec<_> = map.modifiers.iter().filter(|m| m.name.starts_with("Pad:")).collect();
    assert!(!pads.is_empty());
    for m in &pads {
        assert!(m.falloff <= DEFAULT_PAD_FALLOFF + 1e-4, "{} has oversized falloff {}", m.name, m.falloff);
        assert!(m.falloff >= 0.3 - 1e-4, "{} has too small falloff {}", m.name, m.falloff);
    }
}

#[test]
fn old_town_ground_json_gets_minimal_pad_defaults() {
    let old = r#"{"max_slope":14.0,"flatten":true,"clear":true,"paint":true,"yard":"","roadside":"","middle":"","past_road":0.0,"skip":[]}"#;
    let ground: TownGround = serde_json::from_str(old).unwrap();
    assert!((ground.pad_margin - DEFAULT_PAD_MARGIN).abs() < 1e-5);
    assert!((ground.pad_falloff - DEFAULT_PAD_FALLOFF).abs() < 1e-5);
}

#[test]
fn old_town_plots_and_yards_json_keep_defaults_and_ivy_off() {
    let plots: TownPlots = serde_json::from_str(r#"{"fenced":0.8,"front_fence":0.75}"#).unwrap();
    assert!(plots.dual_fence);
    assert!(plots.fence_damage > 0.05 && plots.open_gates > 0.2);
    let yards: TownYards = serde_json::from_str(r#"{"sheds":0.75}"#).unwrap();
    assert_eq!(yards.ivy, 0.0, "building ivy must default to 0 so it does not double up with the planner IvyGen");
    assert!(yards.weeds > 0.3 && yards.driveways > 0.4);
    let svc: TownServices = serde_json::from_str(r#"{"shops":2}"#).unwrap();
    assert_eq!(svc.cemeteries, 0);
    assert!(svc.church_cemetery > 0.5);
    let side: TownStreetSide = serde_json::from_str(r#"{"benches":0.5}"#).unwrap();
    assert_eq!(side.street_parking, 0.0);
    assert!(!side.street_parking_lines);
    assert_eq!(side.street_parking_railings, 0.0);
    assert!(side.crossings > 0.5);
}

#[test]
fn standalone_cemetery_and_crossings_and_street_parking_build_cleanly() {
    let (d, _) = drive();
    // Add cemetery, crosswalk and crossing sign models to the temporary work drive.
    for (path, [x0, x1], [z0, z1], h) in [
        (data::path("cemetery_grave1"), [-0.5, 0.5], [-1.0, 1.0], 0.4f32),
        (data::path("cemetery_tombstone1"), [-0.4, 0.4], [-0.2, 0.2], 1.2),
        (data::path("cemetery_smallcross"), [-0.2, 0.2], [-0.2, 0.2], 1.1),
        (data::path("wall_cgry_5"), [-2.5, 2.5], [-0.2, 0.2], 1.8),
        (data::path("wall_gate_cgry"), [-1.6, 1.6], [-0.2, 0.2], 1.8),
        (data::path("decal_crosswalk"), [-1.7, 1.7], [-3.2, 3.2], 0.05),
        (data::path("sign_pedcrossing"), [-0.3, 0.3], [-0.1, 0.1], 2.4),
        (data::path("sign_parking"), [-0.3, 0.3], [-0.1, 0.1], 2.4),
        (data::path("wall_railing_2"), [-1.0, 1.0], [-0.1, 0.1], 1.1),
        (data::path("sidewalk3_wideb_4m"), [-2.0, 2.0], [-1.5, 1.5], 0.2),
    ] {
        let file = d.path().join(path.replace('\\', "/"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let corners: Vec<[f32; 3]> = (0..8).map(|k| [if k & 1 == 0 { x0 } else { x1 }, if k & 2 == 0 { 0.0 } else { h }, if k & 4 == 0 { z0 } else { z1 }]).collect();
        std::fs::write(file, crate::model_info::tests::mlod(&[&corners], Some("0"))).unwrap();
    }
    let db = ModelDb::new(d.path());
    let mut g = settings(TownSize::City);
    g.services.cemeteries = 1;
    g.street_side.street_parking = 1.0;
    g.street_side.street_parking_lines = true;
    g.street_side.street_parking_railings = 1.0;
    g.street_side.crossings = 1.0;
    g.street_side.pavement = PAVEMENT.into();
    g.street_side.pavement_narrow = PAVEMENT.into();
    let (w, town) = make(&land(2.0), &db, &g);
    let graves = town.objects.iter().filter(|o| w.objects.model_path(o).contains("cemetery_")).count();
    let crosswalks = town.objects.iter().filter(|o| w.objects.model_path(o).contains("decal_crosswalk")).count();
    let bay_lines = town.objects.iter().filter(|o| w.objects.model_path(o).contains("misc_football_line")).count();
    let railings = town.objects.iter().filter(|o| w.objects.model_path(o).contains("wall_railing_2")).count();
    assert!(graves >= 8, "expected standalone cemetery graves, got {graves}");
    assert!(crosswalks >= 1, "expected pedestrian crossings on sidewalk streets, got {crosswalks}");
    assert!(bay_lines >= 4, "expected roadside parking bay lines, got {bay_lines}");
    assert!(railings >= 2, "expected pedestrian railings along roadside parking, got {railings}");
}

#[test]
fn industrial_district_places_aligned_halls_landmarks_containers_and_perimeter_wall() {
    let (d, _) = drive();
    for (p, [x0, x1], [z0, z1], h) in [
        (data::path("factory_small"), [-13.0, 13.0], [-10.0, 10.0], 14.0f32),
        (data::path("workshop1"), [-4.1, 4.1], [-4.2, 4.2], 4.8),
        (data::path("workshop2"), [-4.2, 4.2], [-5.4, 5.4], 5.4),
        (data::path("garage_big"), [-15.0, 15.0], [-12.0, 12.0], 11.0),
        (data::path("garage_office"), [-4.0, 4.0], [-9.0, 9.0], 10.0),
        (data::path("shed_closed"), [-6.2, 6.2], [-14.5, 14.5], 13.0),
        (data::path("sawmill_building"), [-13.0, 13.0], [-17.0, 17.0], 15.0),
        (data::path("sawmill_illuminanttower"), [-2.5, 2.5], [-3.0, 3.0], 22.0),
        (data::path("guardhouse"), [-3.3, 3.3], [-1.9, 1.9], 4.5),
        (data::path("smokestack_medium"), [-4.0, 4.0], [-4.5, 4.5], 48.0),
        (data::path("smokestack_brick"), [-2.5, 2.5], [-3.8, 3.8], 31.0),
        (data::path("tank_big"), [-7.5, 7.5], [-7.5, 7.5], 11.5),
        (data::path("tank_medium_stairs"), [-4.5, 4.5], [-1.2, 1.2], 3.3),
        (data::path("tank_small_rusty"), [-1.0, 1.0], [-1.5, 1.5], 1.8),
        (data::path("pipe_med_9m"), [-4.4, 4.4], [-1.2, 1.2], 6.5),
        (data::path("power_transformer_build"), [-1.8, 1.8], [-2.2, 2.2], 11.0),
        (data::path("container_1a"), [-1.3, 1.3], [-3.2, 3.2], 2.7),
        (data::path("container_2a"), [-1.3, 1.3], [-3.2, 3.2], 5.2),
        (data::path("lamp_ind"), [-1.2, 0.1], [-0.3, 0.2], 9.3),
        (data::path("misc_pallets3"), [-1.0, 1.0], [-1.0, 1.0], 1.2),
        (data::path("misc_boardspack1"), [-1.2, 1.2], [-2.5, 2.5], 1.4),
        (data::path("misc_concretepanels"), [-1.4, 1.4], [-2.2, 2.2], 1.1),
        (data::path("wreck_ural"), [-1.8, 1.8], [-3.6, 3.6], 3.6),
        (data::path("decal_concrete_panels"), [-2.25, 2.25], [0.0, 12.5], 0.05),
        (data::path("wall_indcnc_4"), [-2.0, 4.0], [-0.15, 0.15], 3.5),
        (data::path("wall_gate_ind2a_l"), [-4.1, 4.1], [-1.4, 1.4], 2.5),
        (data::path("wall_gate_ind2a_r"), [-4.1, 4.1], [-1.4, 1.4], 2.5),
    ] {
        let file = d.path().join(p.replace('\\', "/"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let corners: Vec<[f32; 3]> = (0..8).map(|k| [if k & 1 == 0 { x0 } else { x1 }, if k & 2 == 0 { 0.0 } else { h }, if k & 4 == 0 { z0 } else { z1 }]).collect();
        std::fs::write(file, crate::model_info::tests::mlod(&[&corners], Some("0"))).unwrap();
    }
    let db = ModelDb::new(d.path());
    for kind in TownIndustrialKind::ALL {
        let mut g = settings(TownSize::City);
        g.seed = 7;
        g.estates.count = 0;
        g.services = TownServices::default();
        g.industrial = TownIndustrial {
            count: 1,
            kind,
            buildings: [4, 6],
            fenced: 1.0,
            landmarks: 1.0,
            containers: 1.0,
            details: 1.0,
            trucks: 1.0,
        };
        let (w, town) = make(&land(1.5), &db, &g);
        let halls: Vec<(&Obj, Footprint)> = [
            "factory_small", "workshop1", "workshop2", "garage_big", "garage_office", "shed_closed", "sawmill_building",
        ].iter().flat_map(|n| named(&w, &town, &db, data::path(n))).collect();
        assert!(halls.len() >= 3, "{kind:?}: expected >=3 industrial halls, got {}", halls.len());
        // No two industrial halls overlap, and none touches a road or a house.
        let houses = named(&w, &town, &db, HOUSE);
        for (i, (_, a)) in halls.iter().enumerate() {
            for (_, b) in &halls[i + 1..] {
                assert!(a.gap(b) > 0.5, "{kind:?}: two industrial halls overlap");
            }
            for (_, h) in &houses {
                assert!(a.gap(h) > 0.5, "{kind:?}: house overlaps an industrial hall");
            }
            for r in &town.roads {
                assert!(r.road.centerline.windows(2).all(|s| a.distance_to(s[0], s[1]) > r.width * 0.5), "{kind:?}: hall sits on road {}", r.name);
            }
        }
        let walls = named(&w, &town, &db, data::path("wall_indcnc_4")).len();
        let gates = named(&w, &town, &db, data::path("wall_gate_ind2a_l")).len();
        let lamps = named(&w, &town, &db, data::path("lamp_ind")).len();
        let containers = named(&w, &town, &db, data::path("container_1a")).len() + named(&w, &town, &db, data::path("container_2a")).len();
        assert!(walls >= 25, "{kind:?}: expected industrial perimeter wall, got {walls} panels");
        assert!(gates >= 1, "{kind:?}: expected wide industrial gate");
        assert!(lamps >= 2, "{kind:?}: expected industrial lamps, got {lamps}");
        assert!(containers >= 2, "{kind:?}: expected container yard, got {containers}");
    }
}

#[test]
fn industrial_district_serde_compatibility() {
    // Older projects without `industrial` open with 0 industrial districts.
    let old: TownGen = serde_json::from_str(r#"{"size":"City"}"#).unwrap();
    assert_eq!(old.industrial.count, 0);
    assert_eq!(old.industrial.kind, TownIndustrialKind::Mixed);
    // Unknown future district style falls back cleanly to Mixed.
    let future: TownIndustrial = serde_json::from_str(r#"{"count":2,"kind":"Shipyard","buildings":[3,6]}"#).unwrap();
    assert_eq!(future.count, 2);
    assert_eq!(future.kind, TownIndustrialKind::Mixed);
    assert_eq!(future.buildings, [3, 6]);
}
