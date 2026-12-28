use super::*;
use crate::edit::History;
use crate::world::WorldMeta;

/// Five kilometres of hills with a sea in the west.
fn land() -> World {
    let mut w = World::new(WorldMeta::new("Places", 320, 16.0), 0.0);
    let n = crate::noise::Perlin::new(7);
    for j in 0..320 {
        for i in 0..320 {
            let (x, z) = (i as f32 * 16.0, j as f32 * 16.0);
            let hills = n.fbm(x / 1400.0, z / 1400.0, 4, 0.5, 2.0);
            w.base.data[j * 320 + i] = (x - 700.0) * 0.03 + hills * 90.0;
        }
    }
    w.recompose(None);
    w
}

fn settings() -> PlacesGen {
    PlacesGen { cities: 1, towns: 1, villages: 4, hamlets: 3, ..Default::default() }
}

fn chosen(w: &World, g: &PlacesGen, id: Option<u64>) -> Chosen {
    choose(&Survey::of(w, id), g, &Job::default()).unwrap()
}

/// The generator on the map with places chosen, as the editor leaves it.
fn added(w: &mut World, mut g: PlacesGen) {
    let c = chosen(w, &g, None);
    g.take(c);
    w.generators.push(GeneratorInstance::new(1, "Settlement network".into(), GeneratorKind::Places(Box::new(g)), GenTarget::Map));
}

fn network(w: &mut World) -> &mut PlacesGen {
    match w.generators.iter_mut().find(|g| g.id == 1).map(|g| &mut g.kind) {
        Some(GeneratorKind::Places(g)) => g,
        _ => panic!("the network is gone"),
    }
}

fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[test]
fn places_lie_on_dry_level_ground_apart_from_each_other() {
    let w = land();
    let g = settings();
    let c = chosen(&w, &g, None);
    assert_eq!(c.missing, 0);
    assert_eq!(c.places.len(), 9);
    for size in TownSize::ALL {
        assert_eq!(c.places.iter().filter(|p| p.size == size).count() as u32, g.count(size), "{size:?}");
    }
    for (k, p) in c.places.iter().enumerate() {
        let r = radius(p.size);
        assert!(w.height.sample(p.pos[0], p.pos[1]) > 2.0, "{} lies in the sea", p.name);
        assert!(p.pos.iter().all(|v| *v >= r + g.border && *v <= 320.0 * 16.0 - r - g.border), "{} lies over the edge of the map", p.name);
        // Over most of it the ground rises less than the limit.
        let (mut fit, mut all) = (0, 0);
        for a in -4..=4 {
            for b in -4..=4 {
                let at = [p.pos[0] + a as f32 * r / 5.0, p.pos[1] + b as f32 * r / 5.0];
                let h = |x: f32, z: f32| w.height.sample(at[0] + x, at[1] + z);
                let slope = ((h(20.0, 0.0) - h(-20.0, 0.0)) / 40.0).hypot((h(0.0, 20.0) - h(0.0, -20.0)) / 40.0);
                all += 1;
                fit += i32::from(h(0.0, 0.0) > 0.0 && slope < (g.max_slope + 1.0).to_radians().tan());
            }
        }
        assert!(fit * 100 >= all * 50, "{}: {fit} of {all} spots can be built on", p.name);
        for q in &c.places[k + 1..] {
            assert!(apart(p.pos, q.pos) > r + radius(q.size) + g.apart, "{} and {} are too close", p.name, q.name);
        }
    }
}

#[test]
fn the_same_seed_gives_the_same_places_and_another_one_does_not() {
    let w = land();
    let of = |g: &PlacesGen| chosen(&w, g, None).places.into_iter().map(|p| (p.name, p.pos, p.size)).collect::<Vec<_>>();
    let g = settings();
    assert_eq!(of(&g), of(&g));
    assert_ne!(of(&g), of(&PlacesGen { seed: 2, ..g.clone() }));
    // Another region gives other names to the same spots.
    let there = of(&PlacesGen { region: TownRegion::Livonia, ..g.clone() });
    let here = of(&g);
    assert!(here.iter().zip(&there).all(|(a, b)| a.1 == b.1 && a.0 != b.0));
}

#[test]
fn places_changed_by_hand_and_those_there_before_stay() {
    let mut w = land();
    w.keypoints.push(KeyPoint { name: "Settlement_Old".into(), kind: "NameVillage".into(), x: 2600.0, z: 2600.0, text: "Old".into(), ..Default::default() });
    let mut g = settings();
    g.places = chosen(&w, &g, None).places;
    assert!(g.places.iter().all(|p| apart(p.pos, [2600.0, 2600.0]) > radius(p.size) + radius(TownSize::Village) + g.apart));
    g.places[2].kept = true;
    g.places[2].name = "Mine".into();
    g.places[3].off = true;
    let (mine, off) = (g.places[2].clone(), g.places[3].clone());
    g.seed = 9;
    let again = chosen(&w, &g, None).places;
    assert!(again.contains(&mine) && again.contains(&off));
    assert_eq!(again.len(), 9);
    assert!(again.iter().filter(|p| p.id != off.id).all(|p| apart(p.pos, off.pos) > radius(p.size) + radius(off.size)));
}

#[test]
fn each_place_becomes_a_generator_and_a_key_point_and_goes_with_them() {
    let mut w = land();
    added(&mut w, settings());
    let empty = (w.generators.clone(), w.keypoints.clone());
    let first = put(&mut w, 1, None);
    assert_eq!((w.generators.len(), w.keypoints.len(), first.towns.len(), first.empty.len()), (10, 9, 9, 9));
    let places = network(&mut w).places.clone();
    for p in &places {
        let t = w.generators.iter().find(|g| Some(g.id) == p.town).expect("no generator for the place");
        assert_eq!((&t.name, &t.target), (&p.name, &GenTarget::Point(p.pos)));
        assert!(matches!(&t.kind, GeneratorKind::Town(t) if t.size == p.size && t.radius == radius(p.size)), "{:?} is built with another size", p.size);
        let k = w.keypoints.iter().find(|k| k.text == p.name).expect("no key point for the place");
        assert_eq!(([k.x, k.z], k.kind.as_str()), (p.pos, key_kind(p.size)));
        assert!(k.name.is_ascii());
    }
    // The biggest is built first.
    assert_eq!(places.iter().find(|p| p.town == first.towns.first().copied()).unwrap().size, TownSize::City);
    // Running again on the same list changes nothing.
    let (gens, points) = (w.generators.clone(), w.keypoints.clone());
    put(&mut w, 1, None);
    assert_eq!(w.keypoints, points);
    assert_eq!(w.generators.iter().map(|g| (g.id, &g.name)).collect::<Vec<_>>(), gens.iter().map(|g| (g.id, &g.name)).collect::<Vec<_>>());
    // A place moved and renamed keeps its generator; one left out and one deleted lose theirs.
    let before = (w.generators.len(), w.keypoints.clone());
    let g = network(&mut w);
    (g.places[0].pos, g.places[0].name) = ([2000.0, 2100.0], "Moved".into());
    g.places[4].off = true;
    let gone = g.places[5].id;
    g.remove(gone);
    let moved = g.places[0].town;
    let step = put(&mut w, 1, None);
    assert_eq!((w.generators.len(), w.keypoints.len()), (before.0 - 2, before.1.len() - 2));
    let t = w.generators.iter().find(|g| Some(g.id) == moved).unwrap();
    assert_eq!((t.name.as_str(), &t.target), ("Moved", &GenTarget::Point([2000.0, 2100.0])));
    assert!(w.keypoints.iter().any(|k| k.text == "Moved" && k.x == 2000.0));
    assert!(network(&mut w).gone.is_empty());
    // Each run is one step to undo.
    let mut h = History::default();
    h.push("Places", Change::Group(step.changes));
    h.undo(&mut w);
    assert_eq!((w.generators.len(), &w.keypoints), (before.0, &before.1));
    h.push("Places", Change::Group(first.changes));
    h.undo(&mut w);
    assert_eq!((w.generators.len(), w.keypoints.len()), (empty.0.len(), empty.1.len()));
}

#[test]
fn a_place_that_moves_takes_what_it_built_with_it() {
    let mut w = land();
    added(&mut w, settings());
    put(&mut w, 1, None);
    let p = network(&mut w).places[1].clone();
    let model = w.objects.intern("a.p3d");
    let built = w.objects.insert(crate::objects::Obj { model, x: p.pos[0], z: p.pos[1], elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, flags: 0 });
    w.generators.iter_mut().find(|g| Some(g.id) == p.town).unwrap().objects = vec![built];
    // Unmoved, it is not built again.
    let same = put(&mut w, 1, None);
    assert!(!same.empty.contains(&p.town.unwrap()) && w.objects.get(built).is_some());
    network(&mut w).places[1].pos[0] += 60.0;
    let moved = put(&mut w, 1, None);
    assert!(moved.empty.contains(&p.town.unwrap()) && w.objects.get(built).is_none());
    let mut h = History::default();
    h.push("Places", Change::Group(moved.changes));
    h.undo(&mut w);
    assert!(w.objects.get(built).is_some());
    assert_eq!(w.generators.iter().find(|g| Some(g.id) == p.town).unwrap().objects, vec![built]);
}

#[test]
fn fewer_places_hand_their_generators_on_and_the_rest_wait_to_go() {
    let mut w = land();
    added(&mut w, settings());
    put(&mut w, 1, None);
    let towns: Vec<u64> = network(&mut w).places.iter().filter_map(|p| p.town).collect();
    let mut g = network(&mut w).clone();
    (g.villages, g.seed) = (2, 5);
    let c = chosen(&w, &g, Some(1));
    assert_eq!((c.places.len(), c.gone.len()), (7, 2));
    assert!(c.places.iter().chain(&c.gone).all(|p| p.town.is_some_and(|t| towns.contains(&t))));
    // More of them again take back what still stands.
    (g.places, g.gone, g.villages) = (c.places, c.gone, 4);
    let c = chosen(&w, &g, Some(1));
    assert_eq!((c.places.len(), c.gone.len()), (9, 0));
}

#[test]
fn names_do_not_repeat_and_fit_the_files_of_the_game() {
    let mut rng = StdRng::seed_from_u64(3);
    for region in TownRegion::ALL {
        let mut names = names::Names::new(region, ["Zarechye".to_string(), "Podgórze".to_string()]);
        let made: Vec<String> = (0..400).map(|k| names.next(TownSize::ALL[k % 4], &mut rng)).collect();
        let mut all: Vec<String> = made.iter().map(|n| n.to_lowercase()).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 400);
        assert!(made.iter().all(|n| !names::plain(n).is_empty() && names::plain(n).is_ascii() && n != "Zarechye" && n != "Podgórze"));
    }
    assert_eq!(names::plain("Stara Żółć 2"), "StaraZolc2");
}

#[test]
fn how_many_places_there_are_goes_by_the_land() {
    let mut w = World::new(WorldMeta::new("Big", 1024, 15.0), 30.0);
    let big = PlacesGen::for_world(&w, TownRegion::Chernarus);
    assert!((30..=50).contains(&big.villages) && (6..=12).contains(&big.towns) && (1..=3).contains(&big.cities), "{big:?}");
    w.meta.sea_level = 50.0;
    assert_eq!(PlacesGen::for_world(&w, TownRegion::Chernarus).cities, 0);
}
