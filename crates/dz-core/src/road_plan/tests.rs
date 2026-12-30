use super::*;
use crate::library::{GenTarget, GeneratorInstance};
use crate::model_info::ModelDb;
use crate::rivers::Course;
use crate::town::TownGen;
use crate::town::TownRegion::Chernarus;
use crate::world::WorldMeta;
use std::collections::HashMap;

/// 6 km of gentle hills with a river across the middle from south to north.
fn land() -> World {
    let mut w = World::new(WorldMeta::new("Roads", 512, 12.0), 20.0);
    let n = w.base.cols;
    for k in 0..w.base.data.len() {
        let (x, z) = ((k % n) as f32 * 12.0, (k / n) as f32 * 12.0);
        w.base.data[k] = 80.0 + 18.0 * (x / 620.0).sin() + 14.0 * (z / 540.0).cos();
    }
    w.recompose(None);
    let points: Vec<[f32; 2]> = (0..=120).map(|k| [3000.0 + 120.0 * (k as f32 / 9.0).sin(), k as f32 * 51.0]).collect();
    let level = points.iter().map(|p| w.height.sample(p[0], p[1])).collect();
    let mut river = GeneratorInstance::new(90, "River".into(), GeneratorKind::Biomes(Box::default()), GenTarget::Map);
    river.courses = vec![Course { half: vec![5.0; points.len()], level, points, ..Default::default() }];
    w.generators.push(river);
    for (k, (p, size)) in PLACES.iter().enumerate() {
        w.generators.push(GeneratorInstance::new(10 + k as u64, format!("Place {k}"), GeneratorKind::Town(Box::new(TownGen::preset(Chernarus, *size))), GenTarget::Point(*p)));
    }
    w
}

const PLACES: [([f32; 2], TownSize); 7] = [
    ([1000.0, 1200.0], TownSize::City),
    ([4900.0, 1500.0], TownSize::SmallTown),
    ([4600.0, 4900.0], TownSize::SmallTown),
    ([1500.0, 3300.0], TownSize::Village),
    ([2100.0, 5100.0], TownSize::Village),
    ([5400.0, 3200.0], TownSize::Village),
    ([700.0, 4500.0], TownSize::Hamlet),
];

fn made(w: &World, g: &RoadsGen) -> (Survey, Plan, build::Made) {
    let s = Survey::of(w, &ModelDb::new("none"), Some(1));
    let p = plan(&s, g, &Job::default()).unwrap();
    let m = build::build(w.lite_land(), &s, &p, g, &ModelDb::new("none"), &[], &Job::default()).unwrap();
    (s, p, m)
}

/// With the generator and its roads on the map.
fn with_roads(g: RoadsGen) -> (World, Vec<Change>) {
    let mut w = land();
    w.generators.push(GeneratorInstance::new(1, "Road network".into(), GeneratorKind::Roads(Box::new(g.clone())), GenTarget::Map));
    let (_, _, m) = made(&w, &g);
    assert!(m.missing.is_empty(), "{:?}", m.missing);
    let put = store::put(&mut w, 1, &g, m);
    (w, put.changes)
}

use crate::edit::Change;

/// The nodes that can be reached from the one nearest `from`.
fn reached(w: &World, from: [f32; 2]) -> std::collections::HashSet<u64> {
    let n = &w.road_net;
    let first = n.nearest_node(from, 170.0).expect("a road at the place");
    let (mut out, mut open) = (std::collections::HashSet::from([first]), vec![first]);
    while let Some(k) = open.pop() {
        for e in n.edges.iter().filter(|e| e.a == k || e.b == k) {
            for m in [e.a, e.b] {
                if out.insert(m) { open.push(m); }
            }
        }
    }
    out
}

#[test]
fn every_place_is_joined_and_the_river_is_crossed_on_bridges() {
    let (w, _) = with_roads(RoadsGen::default());
    let all = reached(&w, PLACES[0].0);
    assert_eq!(all.len(), w.road_net.nodes.len(), "one network");
    for (p, _) in PLACES {
        let n = w.road_net.nearest_node(p, 170.0).unwrap_or_else(|| panic!("no road to {p:?}"));
        assert!(all.contains(&n));
    }
    let water = crate::gen::InlandWater::of(&w, &ModelDb::new("none"));
    let lay = crate::road_net::layout(&w.road_net, &HashMap::new());
    let mut bridges = 0;
    for s in &lay.edges {
        let e = w.road_net.edge(s.edge).unwrap();
        bridges += usize::from(e.bridge.is_some());
        if e.bridge.is_none() {
            assert!(s.centre().iter().all(|p| !water.contains(p[0], p[1])), "a road in the river");
        }
    }
    assert!(bridges > 0);
    let g = w.generators.iter().find(|g| g.id == 1).unwrap();
    assert_eq!(g.net_roads.len(), w.road_net.edges.len());
}

#[test]
fn roads_keep_to_their_grade_and_curves() {
    let g = RoadsGen::default();
    let (w, _) = with_roads(g.clone());
    for r in w.road_net.whole_roads() {
        for part in &r.on_ground {
            // On the ground as it is shaped under the road, over the length of a truck.
            let long: f32 = part.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
            let mut t = 0.0;
            while t + 24.0 < long {
                let [a, b] = [t, t + 24.0].map(|t| crate::gen::point_along(part, t));
                let climb = (w.height.sample(a[0], a[1]) - w.height.sample(b[0], b[1])).abs() / 24.0;
                assert!(climb < 0.2, "{} climbs {climb} at {a:?}", r.family);
                t += 24.0;
            }
        }
    }
}

#[test]
fn the_same_settings_give_the_same_roads_and_undo_leaves_nothing() {
    let g = RoadsGen::default();
    let (mut w, changes) = with_roads(g.clone());
    let net = w.road_net.clone();
    let shape = |n: &crate::road_net::RoadNet| n.nodes.iter().map(|n| n.pos).collect::<Vec<_>>();
    let before = w.height.clone();
    let (s, p, m) = made(&w, &g);
    // It does not see its own roads.
    assert!(s.roads.is_empty() && s.net.is_empty());
    assert_eq!(p, plan(&Survey::of(&land(), &ModelDb::new("none"), None), &g, &Job::default()).unwrap());
    store::put(&mut w, 1, &g, m);
    assert_eq!(shape(&w.road_net), shape(&net));
    assert!(w.height.data.iter().zip(&before.data).all(|(a, b)| (a - b).abs() < 1e-3));
    // The changes hold what there was before.
    let nets: Vec<_> = changes.iter().filter_map(|c| if let Change::RoadNet(n) = c { Some(n.is_empty()) } else { None }).collect();
    assert_eq!(nets, vec![true]);
    let mut change = Vec::new();
    crate::owned::clear(&mut w, 1, &mut change);
    assert!(w.road_net.is_empty() && w.routes.is_empty());
}

#[test]
fn a_road_in_a_circle_is_noticed() {
    let ring: Vec<[f64; 2]> = (0..=20).map(|k| k as f64 * 0.33).map(|a| [100.0 * a.sin(), 100.0 - 100.0 * a.cos()]).collect();
    let line = |tail: [f64; 2]| [vec![[-300.0, 0.0]], ring.clone(), vec![tail]].concat();
    assert!(build::crosses_itself(&line([200.0, -60.0])));
    assert!(!build::crosses_itself(&ring[..12]));
}

#[test]
fn a_road_left_out_does_not_move_the_others() {
    let mut g = RoadsGen::default();
    let s = Survey::of(&land(), &ModelDb::new("none"), None);
    let all = plan(&s, &g, &Job::default()).unwrap();
    let k = all.roads.iter().position(|r| r.class == RoadClass::Local).unwrap();
    g.edit(&all.roads[k].line, |e| e.off = true);
    g.edit(&all.roads[0].line, |e| e.class = Some(RoadClass::Local));
    let now = plan(&s, &g, &Job::default()).unwrap();
    assert!(now.roads[k].off && now.roads[0].class == RoadClass::Local);
    assert!(all.roads.iter().zip(&now.roads).all(|(a, b)| a.line == b.line && a.ends == b.ends));
    // Set back, nothing is kept.
    g.edit(&all.roads[k].line, |e| e.off = false);
    g.edit(&all.roads[0].line, |e| e.class = None);
    assert!(g.edits.is_empty());
    // A road drawn by hand comes after the others.
    g.added.push(AddedRoad { from: PLACES[3].0, to: PLACES[6].0, class: RoadClass::Field });
    let more = plan(&s, &g, &Job::default()).unwrap();
    assert_eq!(&more.roads[..all.roads.len()], &all.roads[..]);
}

#[test]
fn new_roads_use_the_roads_there_are() {
    let mut w = land();
    // A road from the city to the first town, by way of a bridge.
    let ids: Vec<u64> = (0..=20).map(|k| w.road_net.add_node([1000.0 + 195.0 * k as f32, 1200.0 + 15.0 * k as f32])).collect();
    for p in ids.windows(2) {
        w.road_net.connect(p[0], p[1], "asf2");
    }
    // Nearer to the middle of that road than to any place.
    w.generators.push(GeneratorInstance::new(30, "Farm".into(), GeneratorKind::Town(Box::new(TownGen::preset(Chernarus, TownSize::Hamlet))), GenTarget::Point([2200.0, 2300.0])));
    let g = RoadsGen { exits: 0, ..Default::default() };
    w.generators.push(GeneratorInstance::new(1, "Road network".into(), GeneratorKind::Roads(Box::new(g.clone())), GenTarget::Map));
    let old = w.road_net.edges.len();
    let (_, p, m) = made(&w, &g);
    assert!(p.roads.iter().any(|r| r.ends.iter().any(|e| matches!(e, End::Standing(_)))), "roads join it");
    store::put(&mut w, 1, &g, m);
    // Taking the network away leaves the road that was there whole.
    let mut change = Vec::new();
    crate::owned::clear(&mut w, 1, &mut change);
    assert!(w.road_net.edges.len() >= old && w.road_net.whole_roads().len() == 1);
}

/// The ends of generated bridges and tunnels, and whether they are tunnels.
fn built(w: &World) -> Vec<([[f32; 2]; 2], bool)> {
    let at = |n: u64| w.road_net.node(n).unwrap().pos;
    w.road_net.edges.iter().filter(|e| e.bridge.is_some() || e.tunnel.is_some()).map(|e| ([at(e.a), at(e.b)], e.tunnel.is_some())).collect()
}

/// The map with roads of game parts, or `None` without the game's files.
fn of_parts(mut w: World, change: impl FnOnce(&mut RoadsGen)) -> Option<World> {
    let catalog = crate::gen::vanilla_road_catalog(std::path::Path::new("P:/"));
    if catalog.is_empty() {
        return None;
    }
    let mut g = RoadsGen { exits: 0, ..Default::default() };
    RoadClass::ALL.iter().for_each(|c| g.kind_mut(*c).game_parts = true);
    change(&mut g);
    w.generators.push(GeneratorInstance::new(1, "Road network".into(), GeneratorKind::Roads(Box::new(g.clone())), GenTarget::Map));
    let db = ModelDb::new("P:/");
    let s = Survey::of(&w, &db, Some(1));
    let p = plan(&s, &g, &Job::default()).unwrap();
    let m = build::build(w.lite_land(), &s, &p, &g, &db, &catalog, &Job::default()).unwrap();
    assert!(m.missing.is_empty() && !m.game.is_empty(), "{:?}", m.missing);
    store::put(&mut w, 1, &g, m);
    assert!(w.routes.iter().all(|r| !r.objects.is_empty()));
    // Roads that meet do so at one height.
    let ends: Vec<[f32; 3]> = w.routes.iter().flat_map(|r| [r.profile[0], *r.profile.last().unwrap()]).collect();
    for r in &w.routes {
        for e in &ends {
            let near = r.profile.iter().map(|q| ((q[0] - e[0]).hypot(q[1] - e[1]), q[2])).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            assert!(near.0 > 3.0 || (near.1 - e[2]).abs() < 0.6, "{} apart at {e:?}", (near.1 - e[2]).abs());
        }
    }
    Some(w)
}

#[test]
fn roads_of_game_parts_cross_on_generated_bridges() {
    let Some(w) = of_parts(land(), |_| ()) else { return };
    let over = built(&w);
    assert!(!over.is_empty() && over.len() == w.road_net.edges.len(), "nothing else is generated");
    assert!(w.routes.iter().all(|r| r.decks.is_empty()));
    // The parts go right up to both ends of a bridge, at its height.
    for (ends, _) in over {
        for p in ends {
            let near = w.routes.iter().flat_map(|r| [r.profile[0], *r.profile.last().unwrap()]).map(|q| ((q[0] - p[0]).hypot(q[1] - p[1]), q[2])).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            assert!(near.0 < 0.6, "a gap of {} m at {p:?}", near.0);
            let ground = w.height.sample(p[0], p[1]);
            assert!((near.1 - ground).abs() < 0.35, "a step of {} m at {p:?}", near.1 - ground);
        }
    }
    // Taken away with the network.
    let mut w = w;
    crate::owned::clear(&mut w, 1, &mut Vec::new());
    assert!(w.road_net.is_empty() && w.routes.is_empty());
}

#[test]
fn roads_of_game_parts_can_keep_to_the_bridges_of_the_game() {
    let Some(w) = of_parts(land(), |g| (g.game_bridges, g.main.tunnel) = (true, 0.0)) else { return };
    assert!(w.road_net.is_empty());
    assert!(w.routes.iter().any(|r| !r.decks.is_empty()), "over the river");
}

/// Two towns with a steep ridge between them from one edge of the map to the other.
fn ridge() -> World {
    let mut w = World::new(WorldMeta::new("Ridge", 256, 10.0), 20.0);
    let n = w.base.cols;
    for k in 0..w.base.data.len() {
        let x = ((k % n) as f32 * 10.0 - 1280.0).abs();
        w.base.data[k] = 60.0 + (70.0 - (x - 50.0).max(0.0) * 0.9).clamp(0.0, 70.0);
    }
    w.recompose(None);
    for (k, x) in [500.0, 2060.0].into_iter().enumerate() {
        w.generators.push(GeneratorInstance::new(10 + k as u64, format!("Town {k}"), GeneratorKind::Town(Box::new(TownGen::preset(Chernarus, TownSize::SmallTown))), GenTarget::Point([x, 1280.0])));
    }
    w
}

#[test]
fn a_main_road_goes_through_a_steep_ridge() {
    let mut w = ridge();
    let g = RoadsGen { exits: 0, ..Default::default() };
    w.generators.push(GeneratorInstance::new(1, "Road network".into(), GeneratorKind::Roads(Box::new(g.clone())), GenTarget::Map));
    let (_, p, m) = made(&w, &g);
    assert_eq!(p.roads.iter().map(|r| r.tunnels.len()).sum::<usize>(), 1);
    assert!(m.missing.is_empty(), "{:?}", m.missing);
    // A tree on the hill over it stays, one on the road does not.
    let tree = w.objects.intern(r"dz\plants\tree\t_piceaabies_3s.p3d");
    let object = |p: [f32; 2]| crate::objects::Obj { model: tree, x: p[0], z: p[1], elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, flags: 0 };
    let line = &m.net[0].path;
    let [a, b] = line.tunnels[0].map(|k| line.points[k]);
    let on_hill = w.objects.insert(object([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]));
    let on_road = w.objects.insert(object(line.points[line.tunnels[0][0] / 2]));
    let top = w.height.sample(1280.0, 1280.0);
    store::put(&mut w, 1, &g, m);
    assert!(built(&w).iter().any(|b| b.1));
    assert!(w.objects.get(on_hill).is_some() && w.objects.get(on_road).is_none());
    assert_eq!(w.height.sample(1280.0, 1280.0), top, "the hill over it stays");
    // Without tunnels it is still joined, some other way.
    let mut none = g.clone();
    none.main.tunnel = 0.0;
    let (_, p, _) = made(&w, &none);
    assert!(p.roads.iter().all(|r| r.tunnels.is_empty()));
}

#[test]
fn roads_of_game_parts_go_through_generated_tunnels() {
    let Some(w) = of_parts(ridge(), |_| ()) else { return };
    let over = built(&w);
    assert!(over.iter().any(|b| b.1), "{over:?}");
    assert_eq!(w.routes.len(), over.len() + 1);
}

/// What a motorway of the network has to be, whatever it is made of.
fn check_motorway(w: &World, p: &Plan) {
    let fast = w.motorways();
    assert!(!fast.is_empty());
    assert!(!p.crossings.is_empty() && p.crossings.iter().any(|c| c.interchange), "{:?}", p.crossings);
    let lay = crate::road_net::layout(&w.road_net, &HashMap::new());
    let crosses = |a: &[[f32; 2]], b: &[[f32; 2]]| {
        let side = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        let mut out = Vec::new();
        for s in a.windows(2) {
            for t in b.windows(2) {
                if side(s[0], s[1], t[0]) * side(s[0], s[1], t[1]) < 0.0 && side(t[0], t[1], s[0]) * side(t[0], t[1], s[1]) < 0.0 {
                    out.push([(t[0][0] + t[1][0]) * 0.5, (t[0][1] + t[1][1]) * 0.5]);
                }
            }
        }
        out
    };
    // Other roads go over it on bridges only, high enough.
    let mut over = 0;
    for s in &lay.edges {
        let e = w.road_net.edge(s.edge).unwrap();
        if e.motorway.is_some() { continue; }
        let line = s.centre();
        let ends = [line[0], line[line.len() - 1]].map(|p| w.height.sample(p[0], p[1]));
        for u in &fast {
            for q in crosses(&u.line, &line) {
                // A slip road ends on it.
                if e.family == "asf3" && [line[0], line[line.len() - 1]].iter().any(|p| (p[0] - q[0]).hypot(p[1] - q[1]) < 15.0) { continue; }
                assert!(e.bridge.is_some(), "{} {:?} across the motorway at {q:?}", e.family, [line[0], line[line.len() - 1]]);
                let t = crate::gen::nearest_along(&line, q).unwrap().1 / line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f32>();
                let free = ends[0] + (ends[1] - ends[0]) * t - 1.2 - w.height.sample(q[0], q[1]);
                assert!((4.8..9.5).contains(&free), "{free} m free at {q:?}");
                over += 1;
            }
        }
    }
    assert_eq!(over, p.crossings.len() * 2);
    for r in w.routes.iter().filter(|r| r.motorway.is_none()) {
        assert!(fast.iter().all(|u| crosses(&u.line, &r.centerline).is_empty()), "{} crosses it", r.name);
    }
}

#[test]
fn a_motorway_is_crossed_on_viaducts_and_joined_at_interchanges() {
    let mut g = RoadsGen { exits: 1, ..Default::default() };
    g.motorway.on = true;
    let mut w = land();
    w.generators.push(GeneratorInstance::new(1, "Road network".into(), GeneratorKind::Roads(Box::new(g.clone())), GenTarget::Map));
    let (_, p, m) = made(&w, &g);
    assert!(m.missing.is_empty(), "{:?}", m.missing);
    assert!(m.metres[0] > 4000.0, "{:?}", m.metres);
    let raised = m.nets.1.nodes.iter().filter(|n| n.raise > 3.0).count();
    assert!(raised >= p.crossings.len() * 2);
    // A road drawn meanwhile: all is laid again in the network as it is now.
    let mut other = w.clone();
    let ids = [[200.0, 5900.0], [260.0, 5960.0]].map(|p| other.road_net.add_node(p));
    other.road_net.connect(ids[0], ids[1], "mud");
    let again = build::build(w.lite_land(), &Survey::of(&w, &ModelDb::new("none"), Some(1)), &p, &g, &ModelDb::new("none"), &[], &Job::default()).unwrap();
    store::put(&mut w, 1, &g, m);
    store::put(&mut other, 1, &g, again);
    for w in [&w, &other] {
        check_motorway(w, &p);
        let long = store::lengths(w, &g, 1);
        assert!(long[0] > 4.0, "{long:?}");
        // All is one network, the motorway with it.
        let all = reached(w, PLACES[0].0);
        assert!(w.road_net.edges.iter().filter(|e| e.motorway.is_some()).all(|e| all.contains(&e.a)));
    }
    // It keeps out of the places.
    for u in w.motorways() {
        assert!(PLACES.iter().all(|(p, _)| crate::gen::nearest_along(&u.line, *p).unwrap().0 > 100.0));
    }
    let mut w = w;
    crate::owned::clear(&mut w, 1, &mut Vec::new());
    assert!(w.road_net.is_empty());
}

#[test]
fn a_motorway_of_game_parts_has_generated_viaducts_and_slip_roads() {
    let Some(w) = of_parts(land(), |g| g.motorway.on = true) else { return };
    let g = super::gen_of(&w, 1).unwrap().clone();
    let p = plan(&Survey::of(&w, &ModelDb::new("P:/"), Some(1)), &g, &Job::default()).unwrap();
    check_motorway(&w, &p);
    let fast: Vec<_> = w.routes.iter().filter(|r| r.motorway.is_some()).collect();
    assert!(!fast.is_empty());
    let barrier = |i: &u32| w.objects.get(*i).is_some_and(|o| w.objects.model_path(o).contains("crashbarrier"));
    assert!(fast.iter().all(|r| r.objects.iter().any(barrier)));
}

#[test]
fn a_network_crosses_a_motorway_drawn_by_hand() {
    use crate::road_net::{motorway::Make, route::{NewRoad, Path}};
    let mut w = land();
    let road = NewRoad { family: "asf1", bridge: Default::default(), tunnel: Default::default(), grade: Some(Default::default()), motorway: None, rail: None };
    w.road_net.lay_motorway(&HashMap::new(), Path::along(vec![[100.0, 2500.0], [2200.0, 2500.0], [4000.0, 2400.0], [6000.0, 2400.0]]), &road, &Make::default()).unwrap();
    w.lay_road_beds();
    let g = RoadsGen { exits: 0, ..Default::default() };
    w.generators.push(GeneratorInstance::new(1, "Road network".into(), GeneratorKind::Roads(Box::new(g.clone())), GenTarget::Map));
    let own = w.road_net.clone();
    let (s, p, m) = made(&w, &g);
    assert_eq!((s.motorways.len(), s.roads.len()), (1, 0));
    assert!(m.missing.is_empty(), "{:?}", m.missing);
    store::put(&mut w, 1, &g, m);
    check_motorway(&w, &p);
    crate::owned::clear(&mut w, 1, &mut Vec::new());
    assert!(w.road_net.edges.len() >= own.edges.len() && w.road_net.edges.iter().all(|e| e.motorway.is_some()));
}

#[test]
fn two_landmasses_both_get_road_networks() {
    let mut w = World::new(WorldMeta::new("Islands", 512, 12.0), 20.0);
    let n = w.base.cols;
    for k in 0..w.base.data.len() {
        let z = (k / n) as f32 * 12.0;
        w.base.data[k] = if (1900.0..=3200.0).contains(&z) { 0.0 } else { 55.0 };
    }
    w.recompose(None);
    let places = [
        // Island stops first to ensure disconnected mainland is still built.
        ([1500.0, 950.0], TownSize::SmallTown),
        ([4200.0, 950.0], TownSize::SmallTown),
        // Mainland stops across a 1300 m sea strait.
        ([1200.0, 4600.0], TownSize::City),
        ([3200.0, 4500.0], TownSize::SmallTown),
        ([4900.0, 4800.0], TownSize::SmallTown),
    ];
    for (k, (p, size)) in places.iter().enumerate() {
        w.generators.push(GeneratorInstance::new(10 + k as u64, format!("P{k}"), GeneratorKind::Town(Box::new(TownGen::preset(Chernarus, *size))), GenTarget::Point(*p)));
    }
    let g = RoadsGen { exits: 0, ..Default::default() };
    w.generators.push(GeneratorInstance::new(1, "Road network".into(), GeneratorKind::Roads(Box::new(g.clone())), GenTarget::Map));
    let s = Survey::of(&w, &ModelDb::new("none"), Some(1));
    let p = plan(&s, &g, &Job::default()).unwrap();
    assert!(p.cut_off.is_empty(), "expected no cut-off towns, got {:?}", p.cut_off);
    let has_north = p.roads.iter().any(|r| r.line.iter().any(|pt| pt[1] < 1800.0));
    let has_south = p.roads.iter().any(|r| r.line.iter().any(|pt| pt[1] > 3300.0));
    assert!(has_north && has_south, "both island and mainland must get roads");
}
