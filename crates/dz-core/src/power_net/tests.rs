use super::*;
use crate::world::WorldMeta;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

fn place(name: &str, pos: P, size: TownSize) -> Standing {
    Standing { name: name.into(), pos, radius: crate::places::radius(size), size }
}

/// Hills with a lake in the middle and three towns round it, on a map of 8 km.
fn land() -> Survey {
    let mut w = World::new(WorldMeta::new("power", 1024, 8.0), 60.0);
    let side = w.base.cols;
    for (i, h) in w.base.data.iter_mut().enumerate() {
        let (x, z) = ((i % side) as f32 * 8.0, (i / side) as f32 * 8.0);
        *h = 60.0 + 14.0 * (x / 700.0).sin() * (z / 900.0).cos();
        if (x - 4000.0).hypot(z - 4000.0) < 700.0 { *h = -10.0; }
    }
    w.recompose(None);
    let house = w.objects.intern(r"dz\structures\residential\houses\house_1w01.p3d");
    let mut rng = StdRng::seed_from_u64(3);
    let places = vec![place("A", [1500.0, 4000.0], TownSize::City), place("B", [6500.0, 4200.0], TownSize::SmallTown), place("C", [4100.0, 6800.0], TownSize::SmallTown), place("D", [2500.0, 1500.0], TownSize::Village)];
    for p in &places {
        for _ in 0..60 {
            let (x, z) = (p.pos[0] + rng.gen_range(-0.7..0.7) * p.radius, p.pos[1] + rng.gen_range(-0.7..0.7) * p.radius);
            w.objects.insert(Obj { x, z, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: house, flags: 0 });
        }
    }
    Survey { land: w, places, roads: vec![vec![[1500.0, 4000.0], [4100.0, 6800.0]]], water: InlandWater::of(&World::new(WorldMeta::new("w", 32, 8.0), 60.0), &ModelDb::new("nowhere")) }
}

fn run(style: PowerStyle) -> (Survey, Network, PowerNetGen) {
    let g = PowerNetGen { style, ..Default::default() };
    let mut s = land();
    let n = build(&mut s, &ModelDb::new("nowhere"), &AssetIndex::default(), &g, &Job::default()).unwrap();
    (s, n, g)
}

#[test]
fn lines_join_the_towns_with_spans_of_the_game() {
    for style in [PowerStyle::Chernarus, PowerStyle::Livonia] {
        let (s, n, g) = run(style);
        let kit = style.kit();
        assert!(n.left_out.is_empty(), "{style:?}: {:?}", n.left_out);
        // Two between the three towns, one from the edge.
        assert_eq!(n.lines.len(), 3, "{style:?}");
        for l in &n.lines {
            assert!(l.len() >= 2);
            for p in l {
                assert!(s.land.height.sample(p[0], p[1]) > 1.0, "no tower stands in the lake");
                assert!((p[0] - 4000.0).hypot(p[1] - 4000.0) > 690.0);
            }
        }
        if style == PowerStyle::Chernarus {
            for w in n.lines.iter().flat_map(|l| l.windows(2)) {
                assert!((apart(w[0], w[1]) - kit.span).abs() < 0.1);
            }
            for w in n.lines.iter().flat_map(|l| l.windows(3)) {
                let way = |a: P, b: P| (b[0] - a[0]).atan2(b[1] - a[1]).to_degrees();
                let d = (way(w[1], w[2]) - way(w[0], w[1]) + 540.0).rem_euclid(360.0) - 180.0;
                assert!(d.abs() < 10.1 && (d.abs() < 0.1 || d.abs() > 9.9), "{d}");
            }
        }
        let count = |name: &str| n.objects.iter().filter(|o| s.land.objects.model_path(o).contains(name)).count();
        assert!(n.stations >= 3 && count("power_station.p3d") == n.stations);
        // Every line ends at a station at both ends, but the one from the edge.
        assert_eq!(count("transformerstation_big"), n.lines.len() * 2 - 1);
        assert_eq!(count("wall_gate_feng_big"), n.stations);
        assert!(!n.corridors.is_empty() && n.corridors.iter().all(|c| c.len() == 4));
        let again = run(style).1;
        assert_eq!(again.objects.len(), n.objects.len());
        assert_eq!(again.lines, n.lines, "the same settings give the same lines");
        let _ = g;
    }
}

#[test]
fn a_map_without_towns_uses_its_biggest_places() {
    let mut s = land();
    s.places.retain(|p| p.size == TownSize::Village);
    let n = build(&mut s, &ModelDb::new("nowhere"), &AssetIndex::default(), &PowerNetGen::default(), &Job::default()).unwrap();
    assert_eq!((n.lines.len(), n.stations), (1, 1), "one line from the edge");
    s.places.clear();
    assert!(build(&mut s, &ModelDb::new("nowhere"), &AssetIndex::default(), &PowerNetGen::default(), &Job::default()).unwrap().objects.is_empty());
}
