use super::*;
use crate::shapes::point_in_polygon;
use crate::world::WorldMeta;
use crate::Job;

fn flat() -> World {
    World::new(WorldMeta::new("plan", 512, 8.0), 60.0)
}

fn hills() -> World {
    let mut w = flat();
    let side = w.base.cols;
    for (i, h) in w.base.data.iter_mut().enumerate() {
        *h = 60.0 + 12.0 * ((i % side) as f32 / 60.0).sin();
    }
    w.recompose(None);
    w
}

#[test]
fn a_plan_starts_with_the_terrain_only_on_flat_land() {
    let p = Planner::of(&flat());
    assert!(Step::ALL.iter().all(|s| p.state(&flat(), *s) == if s.is_extra() { State::Off } else { State::New }));
    let w = hills();
    let p = Planner::of(&w);
    assert_eq!(p.state(&w, Step::Terrain), State::Off);
    assert!(p.left(&w).starts_with(&[Step::Water, Step::Places, Step::Roads, Step::Railways, Step::Buildings, Step::Power, Step::Signs]));
    assert!([Step::Airfields, Step::Castles, Step::Military, Step::Camps, Step::Caves, Step::SeaIce, Step::Snow, Step::Ivy].iter().all(|s| p.state(&w, *s) == State::Off), "not every map wants them");
}

#[test]
fn every_step_goes_by_steps_before_it() {
    for (k, s) in Step::ALL.into_iter().enumerate() {
        assert!(s.goes_by().iter().all(|b| Step::ALL[..k].contains(b)), "{s:?}");
    }
}

#[test]
fn a_change_makes_only_what_goes_by_it_again() {
    let mut w = hills();
    let mut p = Planner::of(&w);
    for s in &Step::ALL[1..] {
        p.step_mut(*s).on = true;
        p.ensure(&mut w, *s, s.name());
    }
    crate::places::put(&mut w, p.places.generator.unwrap(), Some(crate::places::Chosen { places: vec![crate::places::Place { id: 1, name: "Lipno".into(), pos: [900.0, 900.0], size: crate::town::TownSize::Village, ..Default::default() }], ..Default::default() }));
    Step::ALL[1..].iter().for_each(|s| p.done(&w, *s));
    assert!(p.left(&w).is_empty());
    let set = |w: &mut World, id: Option<u64>, f: &dyn Fn(&mut GeneratorKind)| w.generators.iter_mut().filter(|g| Some(g.id) == id).for_each(|g| f(&mut g.kind));
    set(&mut w, p.village_damage.generator, &|k| if let GeneratorKind::Wrecks(g) = k { g.decals_per_km = 99.0 });
    assert_eq!(p.left(&w), [Step::VillageDamage, Step::Bake]);
    p.bakes.trees = true;
    p.done(&w, Step::VillageDamage);
    assert_eq!(p.left(&w), [Step::Bake]);
    p.done(&w, Step::Bake);
    // The strips a run of the lines leaves are no change of their settings.
    set(&mut w, p.power.generator, &|k| if let GeneratorKind::PowerNet(g) = k { g.corridors.push(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]) });
    assert!(p.left(&w).is_empty());
    // The three kinds of damage are generators of their own.
    let ids = [p.town_damage.generator, p.village_damage.generator, p.road_damage.generator];
    assert!(ids.iter().all(|i| i.is_some()) && ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
}

#[test]
fn caves_go_into_the_foot_of_a_hill() {
    let mut w = flat();
    let side = w.base.cols;
    // A long ridge from north to south, with a plain on both sides.
    for (i, h) in w.base.data.iter_mut().enumerate() {
        let x = (i % side) as f32 * 8.0;
        *h = 60.0 + ((400.0 - (x - 2000.0).abs()) * 0.55).clamp(0.0, 90.0);
    }
    w.recompose(None);
    let land = fields::Survey::of(&w, &crate::model_info::ModelDb::new(std::path::PathBuf::new()));
    let mut p = Planner::of(&w);
    p.ensure(&mut w, Step::Biomes, "Biomes");
    let found = digs::sites(&land, &p.digs, &Job::default()).unwrap();
    assert_eq!((found.iter().filter(|d| !d.mine).count(), found.iter().filter(|d| d.mine).count()), (3, 2));
    for d in &found {
        assert!((1550.0..2450.0).contains(&d.line[0][0]) && (d.line[0][0] - 2000.0).abs() > 360.0, "{:?}", d.line[0]);
        let floor = w.height.sample(d.line[0][0], d.line[0][1]);
        assert!(d.line[1..].iter().all(|q| w.height.sample(q[0], q[1]) > floor + 5.5));
    }
    assert_eq!(found, digs::sites(&land, &p.digs, &Job::default()).unwrap());
    let made = put_digs(&mut w, &mut p, &found, |mine, k| format!("{} {k}", if mine { "Adit" } else { "Cave" }));
    assert_eq!(made.len(), 5);
    let layer = w.shape_layers.iter().find(|l| l.name == p.digs.layer).unwrap();
    for g in w.generators.iter().filter(|g| made.contains(&g.id)) {
        let GenTarget::Shape { index, .. } = &g.target else { panic!() };
        assert_eq!(layer.shapes[*index].kind, crate::shapes::ShapeKind::Polyline);
    }
    let Some(GeneratorKind::Biomes(b)) = w.generators.iter().find(|g| Some(g.id) == p.biomes.generator).map(|g| &g.kind) else { panic!() };
    assert_eq!(b.keep_off_areas(&w).len(), 5, "forests keep off the mouths");
    assert_eq!(digs::mouths(&w, &p.digs).len(), 5);
    // Made again they are in the same places and replace those before.
    let land = fields::Survey::of(&w, &crate::model_info::ModelDb::new(std::path::PathBuf::new()));
    assert_eq!(found, digs::sites(&land, &p.digs, &Job::default()).unwrap());
    let again = put_digs(&mut w, &mut p, &found[..2], |_, k| k.to_string());
    assert_eq!(w.generators.iter().filter(|g| matches!(g.kind, GeneratorKind::Underground(_))).count(), 2);
    assert!(again.iter().all(|i| !made.contains(i)));
}

#[test]
fn steps_grow_old_with_their_settings_and_the_steps_before_them() {
    let mut w = hills();
    let mut p = Planner::of(&w);
    for s in &Step::ALL[1..] {
        p.step_mut(*s).on = true;
        assert_eq!(p.ensure(&mut w, *s, s.name()), s.has_generator() && *s != Step::Biomes, "{s:?}");
    }
    assert_eq!(p.generator(Step::Water), p.generator(Step::Biomes));
    // A place, so that there is something to build.
    let places = p.places.generator.unwrap();
    crate::places::put(&mut w, places, Some(crate::places::Chosen { places: vec![crate::places::Place { id: 1, name: "Lipno".into(), pos: [900.0, 900.0], size: crate::town::TownSize::Village, ..Default::default() }], ..Default::default() }));
    for s in &Step::ALL[1..] {
        p.done(&w, *s);
    }
    assert!(Step::ALL[1..].iter().all(|s| p.state(&w, *s) == State::Done));
    assert!(p.left(&w).is_empty());
    // New forests leave the water as it is.
    let biomes = |w: &mut World, f: &dyn Fn(&mut BiomeGen)| w.generators.iter_mut().for_each(|g| if let GeneratorKind::Biomes(b) = &mut g.kind { f(b) });
    biomes(&mut w, &|b| b.forest_cover = 0.4);
    assert_eq!(p.left(&w), [Step::Biomes, Step::SeaIce, Step::Stands, Step::Bake]);
    [Step::Biomes, Step::SeaIce, Step::Stands, Step::Bake].iter().for_each(|s| p.done(&w, *s));
    // New rivers make all that comes after them old.
    biomes(&mut w, &|b| b.river.width = 12.0);
    assert_eq!(p.state(&w, Step::Water), State::Old);
    assert_eq!(p.left(&w), Step::ALL[1..]);
    [Step::Signs, Step::Snow, Step::Ivy, Step::Power, Step::Caves, Step::Airfields, Step::Castles, Step::Military, Step::Camps, Step::SeaIce].iter().for_each(|s| p.step_mut(*s).on = false);
    p.done(&w, Step::Water);
    assert_eq!(p.state(&w, Step::Water), State::Done);
    assert_eq!(p.state(&w, Step::Roads), State::Old);
    // A step that is off is passed over.
    p.roads.on = false;
    assert_eq!(p.left(&w)[..5], [Step::Places, Step::Railways, Step::Buildings, Step::Barriers, Step::Fields]);
    // The generator of a step made by its own button.
    p.ran(&w, places);
    assert_eq!(p.state(&w, Step::Places), State::Done);
    // Deleted by hand it is to be made again.
    w.generators.retain(|g| g.id != places);
    p.adopt(&w);
    assert_eq!(p.state(&w, Step::Places), State::New);
}

#[test]
fn a_plan_takes_the_generators_of_the_map() {
    let mut w = hills();
    w.generators.push(GeneratorInstance::new(5, "Mine".into(), GeneratorKind::Biomes(Default::default()), GenTarget::Map));
    w.generators.push(GeneratorInstance::new(6, "Grove".into(), GeneratorKind::Biomes(Default::default()), GenTarget::Layer("grove".into())));
    let mut p = Planner::of(&w);
    assert_eq!(p.generator(Step::Biomes), Some(5));
    assert!(!p.ensure(&mut w, Step::Water, "Biomes"));
    assert_eq!(w.generators.len(), 2);
}

fn village(at: [f32; 2]) -> crate::places::Standing {
    crate::places::Standing { name: "Lipno".into(), pos: at, radius: 220.0, size: crate::town::TownSize::Village }
}

#[test]
fn fields_lie_round_a_place_off_its_roads_water_and_slopes() {
    let mut w = flat();
    // A hill to the east.
    let side = w.base.cols;
    for (i, h) in w.base.data.iter_mut().enumerate() {
        *h += (((i % side) as f32 * 8.0 - 2400.0) * 0.5).max(0.0);
    }
    w.recompose(None);
    let road = vec![[1200.0, 2000.0], [2000.0, 2050.0], [2900.0, 2000.0]];
    let pond: Vec<[f32; 2]> = vec![[1950.0, 2350.0], [2050.0, 2350.0], [2050.0, 2450.0], [1950.0, 2450.0]];
    let mut land = fields::Survey::of(&w, &crate::model_info::ModelDb::new(std::path::PathBuf::new()));
    land.places = vec![village([2000.0, 2000.0])];
    land.keep_out.roads = vec![road.clone()];
    land.keep_out.areas = vec![pond.clone()];
    land.keep_out.buildings = vec![[1980.0, 2150.0, 0.0, 8.0, 8.0]];
    let f = fields::Farmland { amount: 1.0, ..Default::default() };
    let made = fields::outlines(&land, &f, &Job::default()).unwrap();
    assert!(made.len() >= 4, "{}", made.len());
    let hectares: f32 = made.iter().map(|s| { let p = &s.points; (0..p.len()).map(|k| { let (a, b) = (p[k], p[(k + 1) % p.len()]); a[0] * b[1] - b[0] * a[1] }).sum::<f32>().abs() * 0.5 / 1e4 }).sum();
    assert!((40.0..160.0).contains(&hectares), "{hectares}");
    let inside = |x: f32, z: f32| made.iter().any(|s| point_in_polygon(&s.points, x, z));
    for k in 0..=100 {
        let x = 1200.0 + 16.0 * k as f32;
        let z = if x < 2000.0 { 2000.0 + (x - 1200.0) / 16.0 } else { 2050.0 - (x - 2000.0) / 18.0 };
        assert!(!inside(x, z), "on the road at {x}, {z}");
    }
    for p in [[2000.0, 2400.0], [1955.0, 2355.0], [2045.0, 2445.0], [1980.0, 2150.0], [2000.0, 2030.0]] {
        assert!(!inside(p[0], p[1]), "{p:?}");
    }
    assert!(made.iter().all(|s| s.holes.is_empty() && s.points.iter().all(|p| p[0] < 2450.0)));
    // Next to the sea they end above the beach the biomes paint.
    let mut coast = fields::Survey::of(&w, &crate::model_info::ModelDb::new(std::path::PathBuf::new()));
    (coast.places, coast.sea) = (land.places.clone(), 0.0);
    for (i, h) in coast.height.data.iter_mut().enumerate() {
        *h = ((i % side) as f32 * 8.0 - 1900.0) * 0.03;
    }
    let top = crate::biomes::BeachSettings::default().top();
    assert!(top >= 4.0 && coast.beach == top);
    let dry = fields::outlines(&coast, &f, &Job::default()).unwrap();
    assert!(!dry.is_empty());
    let lowest = dry.iter().flat_map(|s| &s.points).map(|p| coast.height.sample(p[0], p[1])).fold(f32::MAX, f32::min);
    assert!((top..top + 3.0).contains(&lowest), "{lowest}");
    // The same settings give the same fields, and less of them when less is sown.
    assert_eq!(made, fields::outlines(&land, &f, &Job::default()).unwrap());
    assert!(fields::outlines(&land, &fields::Farmland { amount: 0.0, ..f }, &Job::default()).unwrap().is_empty());
}

#[test]
fn the_plan_is_kept_with_the_map_and_older_plans_are_read() {
    let mut w = hills();
    let mut p = Planner::of(&w);
    p.ensure(&mut w, Step::Fields, "Fields");
    put_fields(&mut w, &p, Vec::new());
    assert_eq!(p.farmland.layer, "Fields");
    assert!(w.shape_layers.iter().any(|l| l.name == "Fields"));
    p.done(&w, Step::Fields);
    w.meta.planner = Some(p.clone());
    let text = serde_json::to_string(&w.meta).unwrap();
    assert_eq!(serde_json::from_str::<WorldMeta>(&text).unwrap().planner, Some(p));
    // Without a plan nothing is written, and a plan of another version is read as far as it goes.
    w.meta.planner = None;
    assert!(!serde_json::to_string(&w.meta).unwrap().contains("planner"));
    let other: Planner = serde_json::from_str(r#"{"roads":{"on":true},"railways":{"on":true}}"#).unwrap();
    assert!(other.roads.on && !other.water.on);
}

#[test]
fn a_small_steep_spot_in_a_field_is_ploughed_over_but_not_a_house() {
    let side = 20;
    let field = |with_house: bool| {
        let (mut kept, mut taken) = (vec![7u32; side * side], vec![false; side * side]);
        for c in [8 * side + 8, 8 * side + 9, 9 * side + 8] {
            kept[c] = fields::NOBODY;
            taken[c] = with_house;
        }
        fields::plough_over(&mut kept, &taken, side, 10.0);
        kept.iter().filter(|c| **c == 7).count()
    };
    assert_eq!(field(false), side * side);
    assert_eq!(field(true), side * side - 3);
}

#[test]
fn planner_finds_airfields_and_castles_on_suitable_land() {
    let mut w = flat();
    let side = w.base.cols;
    // Build a gentle hill for the castle while leaving the rest of the 4 km map flat for airfields.
    for j in 0..w.base.rows {
        for i in 0..side {
            let x = i as f32 * 8.0;
            let z = j as f32 * 8.0;
            let r = (x - 1000.0).hypot(z - 1000.0);
            let hill = (-(r * r) / (120.0 * 120.0)).exp() * 28.0;
            w.base.data[j * side + i] = 60.0 + hill;
        }
    }
    w.recompose(None);
    let land = fields::Survey::of(&w, &crate::model_info::ModelDb::new(std::path::PathBuf::new()));
    let mut p = Planner::of(&w);
    p.ensure(&mut w, Step::Biomes, "Biomes");

    let af_cfg = airfields::Airfields { military: 1, civilian: 1, apart: 900.0, ..Default::default() };
    let af_sites = airfields::sites(&land, &af_cfg, &Job::default()).unwrap();
    assert_eq!(af_sites.len(), 2);
    assert!((af_sites[0].pos[0] - af_sites[1].pos[0]).hypot(af_sites[0].pos[1] - af_sites[1].pos[1]) >= 900.0);
    let size_m = w.meta.size_m();
    for s in &af_sites {
        for c in s.outline(95.0, 28.0) {
            assert!(c[0] >= 40.0 && c[0] <= size_m - 40.0 && c[1] >= 40.0 && c[1] <= size_m - 40.0, "airfield corner out of bounds: {c:?} (size_m={size_m})");
        }
    }
    let af_ids = put_airfields(&mut w, &mut p, &af_sites, |k, n| format!("{k:?} {n}"));
    assert_eq!(af_ids.len(), 2);
    assert_eq!(airfields::keep_out_areas(&w, &p.airfield_plan).len(), 2);

    let cs_cfg = castles::Castles { citadels: 1, keeps: 0, ruins: 0, min_prominence: 10.0, ..Default::default() };
    let cs_sites = castles::sites(&land, &cs_cfg, &Job::default()).unwrap();
    assert_eq!(cs_sites.len(), 1);
    assert!(cs_sites[0].prominence >= 10.0);
    assert!((cs_sites[0].pos[0] - 1000.0).hypot(cs_sites[0].pos[1] - 1000.0) < 120.0);
    let cs_ids = put_castles(&mut w, &mut p, &cs_sites, |s, n| format!("{s:?} {n}"));
    assert_eq!(cs_ids.len(), 1);
    assert_eq!(castles::keep_out_areas(&w, &p.castle_plan).len(), 1);

    // Biomes keeps off both layers.
    let Some(GeneratorKind::Biomes(b)) = w.generators.iter().find(|g| Some(g.id) == p.biomes.generator).map(|g| &g.kind) else { panic!() };
    assert!(b.keep_off.contains(&p.airfield_plan.layer));
    assert!(b.keep_off.contains(&p.castle_plan.layer));
}

#[test]
fn long_caves_stay_inside_map_and_never_intersect() {
    let mut w = flat();
    let side = w.base.cols;
    // Tall, broad N-S ridge across the 4096 m map so 400-1500 m passages have room to wind.
    for (i, h) in w.base.data.iter_mut().enumerate() {
        let x = (i % side) as f32 * 8.0;
        *h = 60.0 + ((650.0 - (x - 2048.0).abs()) * 0.5).clamp(0.0, 140.0);
    }
    w.recompose(None);
    let land = fields::Survey::of(&w, &crate::model_info::ModelDb::new(std::path::PathBuf::new()));
    let d = digs::Digs {
        caves: 3,
        mines: 2,
        length: [400.0, 1500.0],
        apart: 350.0,
        seed: 7,
        ..Default::default()
    };
    let found = digs::sites(&land, &d, &Job::default()).unwrap();
    assert!(!found.is_empty(), "expected at least one long cave or adit");
    let size_m = w.meta.size_m();
    let mut max_len = 0.0f32;
    for (i, dig) in found.iter().enumerate() {
        for pt in &dig.line {
            assert!(
                pt[0] >= digs::MAP_MARGIN && pt[0] <= size_m - digs::MAP_MARGIN
                    && pt[1] >= digs::MAP_MARGIN && pt[1] <= size_m - digs::MAP_MARGIN,
                "passage point out of bounds: {pt:?} (margin={}, size_m={size_m})",
                digs::MAP_MARGIN
            );
        }
        let len: f32 = dig.line.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
        max_len = max_len.max(len);
        // No self-intersection between non-adjacent segments.
        for a in 0..dig.line.len().saturating_sub(1) {
            for b in (a + 3)..dig.line.len().saturating_sub(1) {
                let dist = digs::seg_seg_dist(dig.line[a], dig.line[a + 1], dig.line[b], dig.line[b + 1]);
                assert!(dist >= digs::TUNNEL_CLEAR - 1.0, "passage {i} self-approaches: {dist:.2} m");
            }
        }
        // No intersection or close approach with other passages.
        for (j, other) in found.iter().enumerate().skip(i + 1) {
            for sa in dig.line.windows(2) {
                for sb in other.line.windows(2) {
                    let dist = digs::seg_seg_dist(sa[0], sa[1], sb[0], sb[1]);
                    assert!(dist >= digs::TUNNEL_CLEAR - 1.0, "passages {i} and {j} too close: {dist:.2} m");
                }
            }
        }
    }
    assert!(max_len >= 400.0, "expected passages >= 400 m, max was {max_len:.1} m");
}

#[test]
fn moved_sites_survive_when_original_spot_is_blocked() {
    let db = crate::model_info::ModelDb::new(std::path::PathBuf::new());
    let block_square = |c: [f32; 2], r: f32| {
        vec![
            [c[0] - r, c[1] - r],
            [c[0] + r, c[1] - r],
            [c[0] + r, c[1] + r],
            [c[0] - r, c[1] + r],
        ]
    };
    let close = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0;

    // Flat land: airfields, military bases, summer camps.
    let w = flat();
    let land = fields::Survey::of(&w, &db);

    let mut af_cfg = airfields::Airfields { military: 1, civilian: 1, apart: 1000.0, ..Default::default() };
    let af_before = airfields::sites(&land, &af_cfg, &Job::default()).unwrap();
    assert!(!af_before.is_empty());
    let af_orig = af_before[0].orig;
    let af_moved = [2050.0, 2050.0];
    af_cfg.edits.push(SiteEdit { orig: af_orig, moved: Some(af_moved), off: false });
    let mut af_land = fields::Survey::of(&w, &db);
    af_land.keep_out.areas.push(block_square(af_orig, 220.0));
    let af_after = airfields::sites(&af_land, &af_cfg, &Job::default()).unwrap();
    assert!(af_after.iter().any(|s| close(s.pos, af_moved) && !s.off), "airfield lost moved spot: {af_after:?}");

    let mut mil_cfg = military::MilitaryPlan { bases: 1, outposts: 1, complexes: 0, apart: 600.0, ..Default::default() };
    let mil_before = military::sites(&land, &mil_cfg, &Job::default()).unwrap();
    assert!(!mil_before.is_empty());
    let mil_orig = mil_before[0].orig;
    let mil_moved = [1800.0, 2400.0];
    mil_cfg.edits.push(SiteEdit { orig: mil_orig, moved: Some(mil_moved), off: false });
    let mut mil_land = fields::Survey::of(&w, &db);
    mil_land.keep_out.areas.push(block_square(mil_orig, 220.0));
    let mil_after = military::sites(&mil_land, &mil_cfg, &Job::default()).unwrap();
    assert!(mil_after.iter().any(|s| close(s.pos, mil_moved) && !s.off), "military lost moved spot: {mil_after:?}");

    let mut camp_cfg = camps::CampsPlan { count: 2, apart: 500.0, ..Default::default() };
    let camp_before = camps::sites(&land, &camp_cfg, &Job::default()).unwrap();
    assert!(!camp_before.is_empty());
    let camp_orig = camp_before[0].orig;
    let camp_moved = [2600.0, 1700.0];
    camp_cfg.edits.push(SiteEdit { orig: camp_orig, moved: Some(camp_moved), off: false });
    let mut camp_land = fields::Survey::of(&w, &db);
    camp_land.keep_out.areas.push(block_square(camp_orig, 220.0));
    let camp_after = camps::sites(&camp_land, &camp_cfg, &Job::default()).unwrap();
    assert!(camp_after.iter().any(|s| close(s.pos, camp_moved) && !s.off), "camp lost moved spot: {camp_after:?}");

    // Hilly land: castles.
    let mut wh = flat();
    let side = wh.base.cols;
    for (i, h) in wh.base.data.iter_mut().enumerate() {
        let x = (i % side) as f32 * 8.0;
        let z = (i / side) as f32 * 8.0;
        let d1 = (x - 1000.0).hypot(z - 1000.0);
        let d2 = (x - 2800.0).hypot(z - 2800.0);
        *h = 60.0 + (-(d1 * d1) / (120.0 * 120.0)).exp() * 28.0 + (-(d2 * d2) / (120.0 * 120.0)).exp() * 26.0;
    }
    wh.recompose(None);
    let castle_land_before = fields::Survey::of(&wh, &db);
    let mut castle_cfg = castles::Castles { citadels: 1, keeps: 1, ruins: 0, apart: 400.0, ..Default::default() };
    let cs_before = castles::sites(&castle_land_before, &castle_cfg, &Job::default()).unwrap();
    assert!(!cs_before.is_empty());
    let cs_orig = cs_before[0].orig;
    let cs_moved = [2100.0, 2100.0];
    castle_cfg.edits.push(SiteEdit { orig: cs_orig, moved: Some(cs_moved), off: false });
    let mut castle_land_after = fields::Survey::of(&wh, &db);
    castle_land_after.keep_out.areas.push(block_square(cs_orig, 220.0));
    let cs_after = castles::sites(&castle_land_after, &castle_cfg, &Job::default()).unwrap();
    assert!(cs_after.iter().any(|s| close(s.pos, cs_moved) && !s.off), "castle lost moved spot: {cs_after:?}");
}

#[test]
fn sync_moved_generator_updates_places_and_planner_edits() {
    let mut w = hills();
    let mut p = Planner::of(&w);
    p.ensure(&mut w, Step::Places, "Places");
    let places_id = p.places.generator.unwrap();
    let old_town_pos = [900.0, 900.0];
    let put = crate::places::put(
        &mut w,
        places_id,
        Some(crate::places::Chosen {
            places: vec![crate::places::Place {
                id: 1,
                name: "Lipno".into(),
                pos: old_town_pos,
                size: crate::town::TownSize::Village,
                ..Default::default()
            }],
            ..Default::default()
        }),
    );
    let town_id = put.towns[0];
    let new_town_pos = [1500.0, 1600.0];
    w.generators.iter_mut().find(|g| g.id == town_id).unwrap().target = GenTarget::Point(new_town_pos);
    sync_moved_generator(&mut w, town_id, old_town_pos, new_town_pos);

    if let GeneratorKind::Places(pg) = &w.generators.iter().find(|g| g.id == places_id).unwrap().kind {
        assert_eq!(pg.places[0].pos, new_town_pos);
        assert!(pg.places[0].kept);
    } else {
        panic!("expected Places generator");
    }
    // Re-running places::put must keep the Town at the moved spot.
    crate::places::put(&mut w, places_id, None);
    assert_eq!(w.generators.iter().find(|g| g.id == town_id).unwrap().target, GenTarget::Point(new_town_pos));

    // Moving a Military generator updates plan.military_plan.edits.
    let mil_old = [2000.0, 2000.0];
    let mil_new = [2450.0, 2300.0];
    let mil_made = put_military(
        &mut w,
        &mut p,
        &[military::MilitarySite {
            size: crate::military::MilitarySize::Base,
            purpose: crate::military::MilitaryPurpose::Garrison,
            pos: mil_old,
            orig: mil_old,
            radius: 120.0,
            seed: 1,
            off: false,
        }],
        |_, n| format!("Mil {n}"),
    );
    let mil_id = mil_made[0];
    w.meta.planner = Some(p);
    sync_moved_generator(&mut w, mil_id, mil_old, mil_new);
    let edits = &w.meta.planner.as_ref().unwrap().military_plan.edits;
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].moved, Some(mil_new));
    // Moving again updates the same edit entry instead of duplicating.
    let mil_new2 = [2600.0, 2500.0];
    sync_moved_generator(&mut w, mil_id, mil_new, mil_new2);
    let edits = &w.meta.planner.as_ref().unwrap().military_plan.edits;
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].moved, Some(mil_new2));
}
