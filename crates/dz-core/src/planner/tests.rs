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
    assert!(Step::ALL.iter().all(|s| p.state(&flat(), *s) == State::New));
    let w = hills();
    let p = Planner::of(&w);
    assert_eq!(p.state(&w, Step::Terrain), State::Off);
    assert_eq!(p.left(&w), Step::ALL[1..]);
}

#[test]
fn steps_grow_old_with_their_settings_and_the_steps_before_them() {
    let mut w = hills();
    let mut p = Planner::of(&w);
    for s in &Step::ALL[1..] {
        assert_eq!(p.ensure(&mut w, *s, s.name()), !matches!(s, Step::Buildings | Step::Biomes), "{s:?}");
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
    assert_eq!(p.left(&w), [Step::Biomes]);
    p.done(&w, Step::Biomes);
    // New rivers make all that comes after them old.
    biomes(&mut w, &|b| b.river.width = 12.0);
    assert_eq!(p.state(&w, Step::Water), State::Old);
    assert_eq!(p.left(&w), Step::ALL[1..]);
    p.done(&w, Step::Water);
    assert_eq!(p.state(&w, Step::Water), State::Done);
    assert_eq!(p.state(&w, Step::Roads), State::Old);
    // A step that is off is passed over.
    p.roads.on = false;
    assert_eq!(p.left(&w), [Step::Places, Step::Buildings, Step::Fields, Step::Biomes]);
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
