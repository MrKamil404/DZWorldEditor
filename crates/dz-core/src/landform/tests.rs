use super::*;

/// A map of 2 km, 256 cells of 8 m, gently rising from the sea in the south.
fn ground() -> Heightmap {
    let mut h = Heightmap::new(256, 256, 8.0, 0.0);
    for j in 0..256 {
        for i in 0..256 {
            h.set(i, j, -5.0 + j as f32 * 0.25);
        }
    }
    h
}

fn gen(steps: Vec<StepKind>) -> LandformGen {
    LandformGen { steps: steps.into_iter().map(Step::new).collect(), sim_side: 128, ..Default::default() }
}

fn inputs<'a>(guides: &'a Guides, climate: &'a Climate) -> Inputs<'a> {
    Inputs { sea: 0.0, area: None, guides, climate, relief: None }
}

fn mountains() -> Vec<StepKind> {
    vec![
        StepKind::Base(BaseStep::default()),
        StepKind::Uplift(UpliftStep { height: 300.0, size: 900.0, ..Default::default() }),
        StepKind::Rivers(RiverStep { time: 60, ..Default::default() }),
    ]
}

#[test]
fn the_same_seed_gives_the_same_land() {
    let (gd, cl) = (Guides::default(), Climate::default());
    let h = ground();
    let g = gen(mountains());
    let a = run(&h, &g, &inputs(&gd, &cl), &Job::default()).unwrap();
    let b = run(&h, &g, &inputs(&gd, &cl), &Job::default()).unwrap();
    assert_eq!(a.data, b.data);
    let c = run(&h, &LandformGen { seed: 2, ..g }, &inputs(&gd, &cl), &Job::default()).unwrap();
    assert_ne!(a.data, c.data);
}

#[test]
fn rivers_cut_valleys_that_all_reach_the_sea_or_the_edge() {
    let (gd, cl) = (Guides::default(), Climate::default());
    let h = ground();
    let mut raised = gen(mountains());
    raised.steps.retain(|s| !matches!(s.kind, StepKind::Rivers(_)));
    let raised = run(&h, &raised, &inputs(&gd, &cl), &Job::default()).unwrap();
    let mut worn = gen(mountains());
    if let StepKind::Rivers(r) = &mut worn.steps[2].kind {
        r.keep_height = false;
        r.uplift = 0.0;
    }
    let worn = run(&h, &worn, &inputs(&gd, &cl), &Job::default()).unwrap();
    let mean = |h: &Heightmap| h.data.iter().sum::<f32>() / h.data.len() as f32;
    assert!(mean(&worn) < mean(&raised), "{} {}", mean(&worn), mean(&raised));
    // Valleys are cut: a good part of the land lies more than 10 m lower than before.
    let cut = worn.data.iter().zip(&raised.data).filter(|(w, r)| **r - **w > 10.0).count();
    assert!(cut > worn.data.len() / 20, "{cut}");
    // On the grid of the valleys no hollow is left: water from every cell gets away.
    let small = crate::analysis::downsample(&worn, 128);
    let d = Drainage::new(&small, 0.0);
    let (cols, rows) = (small.cols, small.rows);
    let stuck = (0..cols * rows).filter(|c| {
        let (i, j) = (c % cols, c / cols);
        d.receiver[*c] == NO_RECEIVER && small.data[*c] >= 0.0 && i > 1 && j > 1 && i + 2 < cols && j + 2 < rows
    }).count();
    assert!(stuck < cols * rows / 500, "{stuck} cells without a way down");
}

#[test]
fn the_streams_of_the_biomes_run_in_the_valley_floors() {
    let (gd, cl) = (Guides::default(), Climate::default());
    let worn = run(&ground(), &gen(mountains()), &inputs(&gd, &cl), &Job::default()).unwrap();
    let found = crate::rivers::find_where(&worn, 0.0, &crate::rivers::CourseFind { min_length: 200.0, ..Default::default() }, |_| true);
    assert!(!found.lines.is_empty());
    // Each point of a stream lies below most of the ground 80 m round it.
    let (mut below, mut all) = (0, 0);
    for l in &found.lines {
        for p in l {
            let here = worn.sample(p[0], p[1]);
            let round: Vec<f32> = (0..8).map(|k| { let a = k as f32 * std::f32::consts::FRAC_PI_4; worn.sample(p[0] + a.cos() * 80.0, p[1] + a.sin() * 80.0) }).collect();
            let higher = round.iter().filter(|v| **v > here).count();
            all += 1;
            if higher >= 5 {
                below += 1;
            }
        }
    }
    assert!(below as f32 > all as f32 * 0.8, "{below} of {all}");
}

#[test]
fn outside_the_area_nothing_changes() {
    let (gd, cl) = (Guides::default(), Climate::default());
    let h = ground();
    let square = crate::shapes::MapShape { kind: ShapeKind::Polygon, points: vec![[500.0, 500.0], [1500.0, 500.0], [1500.0, 1500.0], [500.0, 1500.0]], attributes: Vec::new(), holes: Vec::new(), heights: Vec::new(), spline: None };
    let area = PolygonIndex::new(&crate::shapes::ShapeLayer { name: String::new(), visible: true, shapes: vec![square] });
    let mut g = gen(mountains());
    g.edge = 100.0;
    g.steps.push(Step::new(StepKind::Detail(DetailStep::default())));
    let out = run(&h, &g, &Inputs { sea: 0.0, area: Some(&area), guides: &gd, climate: &cl, relief: None }, &Job::default()).unwrap();
    for (i, j) in [(10, 10), (250, 250), (30, 200), (200, 30)] {
        assert_eq!(out.at(i, j), h.at(i, j), "{i} {j}");
    }
    assert!((out.at(128, 128) - h.at(128, 128)).abs() > 1.0);
}

#[test]
fn a_ridge_line_raises_a_range_along_it_and_to_its_heights() {
    let cl = Climate::default();
    let h = ground();
    let line = Guides { lines: vec![(vec![[300.0, 1000.0], [1700.0, 1000.0]], Vec::new())], ..Default::default() };
    let g = gen(vec![StepKind::Uplift(UpliftStep { height: 200.0, size: 400.0, noise: 0.0, inland: 0.0, ..Default::default() })]);
    let out = run(&h, &g, &inputs(&line, &cl), &Job::default()).unwrap();
    let rise = |x: f32, z: f32| out.sample(x, z) - h.sample(x, z);
    assert!(rise(1000.0, 1000.0) > 150.0, "{}", rise(1000.0, 1000.0));
    assert!(rise(1000.0, 1600.0) < 1.0);
    // With heights the crest stands at them.
    let high = Guides { lines: vec![(vec![[300.0, 1000.0], [1700.0, 1000.0]], vec![500.0, 500.0])], ..Default::default() };
    let g = gen(vec![StepKind::Uplift(UpliftStep { height: 0.0, size: 400.0, noise: 0.0, inland: 0.0, ..Default::default() })]);
    let out = run(&h, &g, &inputs(&high, &cl), &Job::default()).unwrap();
    assert!((out.sample(1000.0, 1000.0) - 500.0).abs() < 40.0, "{}", out.sample(1000.0, 1000.0));
}

#[test]
fn a_painted_map_raises_the_ground_where_it_is_painted() {
    let (gd, cl) = (Guides::default(), Climate::default());
    let h = ground();
    let mut g = gen(vec![StepKind::Uplift(UpliftStep { height: 100.0, size: 300.0, noise: 0.0, inland: 0.0, ..Default::default() })]);
    let mut p = UpliftPaint::new(64);
    assert!(p.dab(0.25, 0.5, 0.1, 1.0, 1.0, 0.2));
    g.paint = Some(p);
    let out = run(&h, &g, &inputs(&gd, &cl), &Job::default()).unwrap();
    assert!(out.sample(500.0, 1000.0) - h.sample(500.0, 1000.0) > 60.0);
    assert!((out.sample(1500.0, 1000.0) - h.sample(1500.0, 1000.0)).abs() < 1.0);
}

#[test]
fn valley_floors_are_flatter_than_before() {
    let (gd, cl) = (Guides::default(), Climate::default());
    let h = ground();
    let worn = gen(mountains());
    let mut floored = gen(mountains());
    floored.steps.push(Step::new(StepKind::Floors(FloorStep { min_area: 0.5, width: 60.0, flatness: 1.0 })));
    let a = run(&h, &worn, &inputs(&gd, &cl), &Job::default()).unwrap();
    let b = run(&h, &floored, &inputs(&gd, &cl), &Job::default()).unwrap();
    let flat = |h: &Heightmap| (0..h.data.len()).filter(|c| { let (i, j) = (c % h.cols, c / h.cols); h.slope(i as f32 * h.cell, j as f32 * h.cell) < 3.0 && h.data[*c] > 0.0 }).count();
    assert!(flat(&b) > flat(&a), "{} {}", flat(&b), flat(&a));
}

#[test]
fn rain_on_one_side_wears_it_deeper() {
    let gd = Guides::default();
    let h = ground();
    let g = gen(mountains());
    let even = run(&h, &g, &inputs(&gd, &Climate::default()), &Job::default()).unwrap();
    let wet_west = Climate { rain_shadow: 1.0, wind_from: 270.0, ..Default::default() };
    let shared = run(&h, &g, &inputs(&gd, &wet_west), &Job::default()).unwrap();
    assert_ne!(even.data, shared.data);
}

#[test]
fn steps_of_a_later_version_are_left_out() {
    let mut v = serde_json::to_value(gen(mountains())).unwrap();
    v["steps"].as_array_mut().unwrap().insert(1, serde_json::json!({"on": true, "kind": {"Glaciers": {"depth": 3.0}}}));
    let g: LandformGen = serde_json::from_value(v).unwrap();
    assert_eq!(g.steps.len(), 3);
    assert!(matches!(g.steps[1].kind, StepKind::Uplift(_)));
}

#[test]
fn a_painted_map_keeps_what_was_painted() {
    let mut g = LandformGen::default();
    let mut p = UpliftPaint::new(UpliftPaint::SIDE);
    p.dab(0.3, 0.6, 0.05, 0.8, 1.0, 0.5);
    g.paint = Some(p.clone());
    let text = serde_json::to_string(&g).unwrap();
    assert!(text.len() < 20_000, "{}", text.len());
    let back: LandformGen = serde_json::from_str(&text).unwrap();
    assert_eq!(back.paint, Some(p));
}

#[test]
fn every_preset_has_steps() {
    for name in PRESETS {
        let p = preset(name).unwrap();
        assert!(p.steps.len() >= 3, "{name}");
    }
    assert_eq!(LandformGen::default().steps, preset(PRESETS[0]).unwrap().steps);
}

#[test]
fn every_biome_has_a_preset_that_suits_it_and_shares_decide_between_them() {
    use crate::biomes::{built_in_biomes, BiomeEntry, BiomeGen};
    let with = |list: &[(&str, f32)]| BiomeGen { biomes: list.iter().map(|(n, share)| BiomeEntry { share: *share, biome: built_in_biomes().iter().find(|b| b.name == *n).unwrap().clone(), ..Default::default() }).collect(), ..Default::default() };
    for b in built_in_biomes() {
        assert!(preset_for(&BiomeGen::only(b.clone())).is_some_and(|p| preset(p).is_some()), "{}", b.name);
    }
    assert_eq!(preset_for(&with(&[("Alpine mountains", 70.0), ("Arctic and volcanic (Sakhal)", 30.0)])), Some("Young mountains"));
    assert_eq!(preset_for(&with(&[("Summer countryside (Livonia)", 30.0), ("Taiga in late autumn", 70.0)])), Some("Old worn hills"));
    // No single land suits mountains and a swamp: each gets its own.
    assert_eq!(preset_for(&with(&[("Alpine mountains", 70.0), ("Swamp", 30.0)])), Some(LAND_OF_BIOMES));
    assert_eq!(preset_for(&with(&[("Alpine mountains", 70.0), ("Swamp", 0.0)])), Some("Young mountains"));
    assert_eq!(preset_for(&with(&[("Swamp", 0.0)])), Some("Rolling lowland"));
    let mut own = with(&[("Swamp", 50.0)]);
    own.biomes[0].biome.name = "Swamp 2".into();
    assert_eq!(preset_for(&own), Some("Rolling lowland"));
    own.biomes[0].biome.name = "My land".into();
    assert_eq!(preset_for(&own), None);
}

#[test]
fn the_picture_is_square_and_shows_the_sea() {
    let p = picture(&ground(), 0.0, 64);
    assert_eq!(p.len(), 64 * 64 * 4);
    // The south edge is under the sea, at the bottom of the picture.
    let px = &p[(63 * 64 + 32) * 4..(63 * 64 + 32) * 4 + 3];
    assert_eq!(px, &[40, 80, 130]);
}


#[test]
fn a_drawn_island_rises_out_of_the_sea() {
    let square = crate::shapes::MapShape { kind: ShapeKind::Polygon, points: vec![[600.0, 600.0], [1400.0, 600.0], [1400.0, 1400.0], [600.0, 1400.0]], attributes: Vec::new(), holes: Vec::new(), heights: Vec::new(), spline: None };
    let layer = crate::shapes::ShapeLayer { name: "Coast".into(), visible: true, shapes: vec![square] };
    let gd = Guides { land: vec![("Coast".into(), Land { polygons: PolygonIndex::new(&layer), lines: Vec::new() })], ..Default::default() };
    let cl = Climate::default();
    let coast = CoastStep { layer: "Coast".into(), ragged: 40.0, ..Default::default() };
    let g = gen(vec![StepKind::Base(BaseStep::default()), StepKind::Coast(coast), StepKind::Uplift(UpliftStep { height: 200.0, size: 600.0, ..Default::default() }), StepKind::Rivers(RiverStep { time: 40, ..Default::default() })]);
    let out = run(&ground(), &g, &inputs(&gd, &cl), &Job::default()).unwrap();
    for j in 0..256 {
        for i in 0..256 {
            let (x, z) = (i as f32 * 8.0, j as f32 * 8.0);
            // Metres outside the square, negative inside.
            let d = (600.0 - x).max(x - 1400.0).max(600.0 - z).max(z - 1400.0);
            let v = out.data[j * 256 + i];
            if d > 200.0 { assert!(v < -5.0, "sea at {x} {z}: {v}"); }
            if d < -200.0 { assert!(v > 1.0, "land at {x} {z}: {v}"); }
        }
    }
    // Without a layer the step changes nothing.
    let none = gen(vec![StepKind::Coast(CoastStep::default())]);
    let h = ground();
    let same = simulate(&h, &none, &inputs(&Guides::default(), &cl), 128, &Job::default()).unwrap();
    assert_eq!(same.before.data, same.after.data);
}

#[test]
fn a_new_step_goes_to_its_usual_place() {
    let steps: Vec<Step> = mountains().into_iter().map(Step::new).collect();
    assert_eq!(place_for(&steps, &StepKind::Coast(CoastStep::default())), 1);
    assert_eq!(place_for(&steps, &StepKind::Detail(DetailStep::default())), 3);
    assert_eq!(place_for(&steps, &StepKind::Base(BaseStep::default())), 1);
}

/// Bumpy ground: hills of 40 m every 160 m on a slope rising from the sea.
fn bumpy() -> Heightmap {
    let mut h = ground();
    for j in 0..256 {
        for i in 0..256 {
            let v = h.data[j * 256 + i] + 20.0 * ((i as f32 * 0.04).sin() * (j as f32 * 0.04).sin() + 1.0);
            h.set(i, j, v);
        }
    }
    h
}

fn fine(step: StepKind, h: &Heightmap) -> Heightmap {
    let (gd, cl) = (Guides::default(), Climate::default());
    run(h, &gen(vec![step]), &inputs(&gd, &cl), &Job::default()).unwrap()
}

#[test]
fn smoothing_only_the_valleys_leaves_the_ridges() {
    let h = bumpy();
    let all = fine(StepKind::Smooth(SmoothStep { amount: 1.0, size: 120.0, only: SmoothWhere::All }), &h);
    let valleys = fine(StepKind::Smooth(SmoothStep { amount: 1.0, size: 120.0, only: SmoothWhere::Valleys }), &h);
    let top = h.data.iter().cloned().fold(f32::MIN, f32::max);
    let peak = h.data.iter().position(|v| *v == top).unwrap();
    assert!(all.data[peak] < top - 5.0, "{} {top}", all.data[peak]);
    assert!(valleys.data[peak] > top - 1.0, "{} {top}", valleys.data[peak]);
}

#[test]
fn the_curve_keeps_the_sea_and_the_top_and_flattens_the_lowland() {
    let h = bumpy();
    let out = fine(StepKind::Curve(CurveStep { amount: 0.6 }), &h);
    let top = |h: &Heightmap| h.data.iter().cloned().fold(f32::MIN, f32::max);
    assert!((top(&out) - top(&h)).abs() < 0.01);
    for (a, b) in h.data.iter().zip(&out.data) {
        if *a <= 0.0 { assert_eq!(a, b); } else { assert!(*b <= *a + 0.001); }
    }
}

#[test]
fn sharpened_crests_rise_and_terraces_and_scree_keep_the_sea() {
    let h = bumpy();
    let sharp = fine(StepKind::Sharpen(SharpenStep { amount: 1.0, size: 200.0 }), &h);
    assert!(sharp.data.iter().zip(&h.data).all(|(s, a)| *s >= *a - 0.001));
    assert!(sharp.data.iter().zip(&h.data).any(|(s, a)| *s > *a + 2.0));
    let stepped = fine(StepKind::Terraces(TerraceStep { step: 10.0, sharpness: 1.0, amount: 1.0 }), &h);
    for (a, b) in h.data.iter().zip(&stepped.data) {
        if *a <= 0.0 { assert_eq!(a, b); }
    }
    let scree = fine(StepKind::Scree(ScreeStep { talus: 3.0, passes: 10 }), &h);
    assert_ne!(scree.data, h.data);
}

#[test]
fn warp_moves_the_ground_the_same_way_for_a_seed() {
    let h = bumpy();
    let a = fine(StepKind::Warp(WarpStep { amount: 100.0, size: 600.0 }), &h);
    let b = fine(StepKind::Warp(WarpStep { amount: 100.0, size: 600.0 }), &h);
    assert_eq!(a.data, b.data);
    assert!(a.data.iter().zip(&h.data).any(|(x, y)| (x - y).abs() > 3.0));
}

#[test]
fn a_drawn_line_is_a_coast_with_the_land_on_one_side() {
    // A bent line from the south edge to the north, stopping short of both edges.
    let line = vec![[1000.0, 200.0], [1200.0, 900.0], [900.0, 1300.0], [1000.0, 1800.0]];
    let gd = Guides { land: vec![("Coast".into(), Land { polygons: PolygonIndex::default(), lines: vec![line] })], ..Default::default() };
    let cl = Climate::default();
    let mut h = ground();
    h.data.iter_mut().for_each(|v| *v = 20.0);
    for right in [false, true] {
        let coast = CoastStep { layer: "Coast".into(), ragged: 0.0, land_right: right, ..Default::default() };
        let out = run(&h, &gen(vec![StepKind::Coast(coast)]), &inputs(&gd, &cl), &Job::default()).unwrap();
        // Drawn northwards, its left is the west.
        let at = |x: f32, z: f32| out.data[(z / 8.0) as usize * 256 + (x / 8.0) as usize];
        for z in [40.0, 1000.0, 2000.0] {
            let (west, east) = (at(300.0, z), at(1800.0, z));
            if right {
                assert!(west < -5.0 && east > 1.0, "{z}: {west} {east}");
            } else {
                assert!(west > 1.0 && east < -5.0, "{z}: {west} {east}");
            }
        }
    }
}

#[test]
fn map_edges_have_no_cliff_or_trench_from_frozen_outlets() {
    let (gd, cl) = (Guides::default(), Climate::default());
    // Flat inland map (no sea) large enough that rivers run the coarse k=4 and k=2 levels too.
    let h = Heightmap::new(384, 384, 16.0, 40.0);
    for name in ["Young mountains", "Old worn hills", "Rolling lowland"] {
        let mut g = preset(name).unwrap();
        g.sim_side = 384;
        // Skip full-res droplet detail so the test stays fast; the coarse/fine edge bug is in rivers/slopes/floors.
        g.steps.retain(|s| !matches!(s.kind, StepKind::Detail(_)));
        let out = run(&h, &g, &inputs(&gd, &cl), &Job::default()).unwrap();
        let (cols, rows) = (out.cols, out.rows);
        let (mut max_edge, mut sum_edge, mut cnt_edge, mut max_edge_trench) = (0.0f32, 0.0f32, 0usize, 0.0f32);
        for j in 2..rows - 2 {
            for (e, n1, n2) in [(0, 1, 2), (cols - 1, cols - 2, cols - 3)] {
                let (he, h1, h2) = (out.at(e, j), out.at(n1, j), out.at(n2, j));
                let jump = (he - h1).abs();
                max_edge = max_edge.max(jump);
                sum_edge += jump;
                cnt_edge += 1;
                max_edge_trench = max_edge_trench.max(he.min(h2) - h1);
            }
        }
        for i in 2..cols - 2 {
            for (e, n1, n2) in [(0, 1, 2), (rows - 1, rows - 2, rows - 3)] {
                let (he, h1, h2) = (out.at(i, e), out.at(i, n1), out.at(i, n2));
                let jump = (he - h1).abs();
                max_edge = max_edge.max(jump);
                sum_edge += jump;
                cnt_edge += 1;
                max_edge_trench = max_edge_trench.max(he.min(h2) - h1);
            }
        }
        let (mut max_inner, mut sum_inner, mut cnt_inner, mut max_inner_trench) = (0.0f32, 0.0f32, 0usize, 0.0f32);
        for j in 16..rows - 16 {
            for i in 16..cols - 16 {
                let c = out.at(i, j);
                for n in [out.at(i + 1, j), out.at(i, j + 1)] {
                    let jump = (c - n).abs();
                    max_inner = max_inner.max(jump);
                    sum_inner += jump;
                    cnt_inner += 1;
                }
                max_inner_trench = max_inner_trench
                    .max(out.at(i - 1, j).min(out.at(i + 1, j)) - c)
                    .max(out.at(i, j - 1).min(out.at(i, j + 1)) - c);
            }
        }
        let mean_edge = sum_edge / cnt_edge as f32;
        let mean_inner = sum_inner / cnt_inner as f32;
        assert!(
            max_edge <= max_inner * 1.15 + 1.0,
            "{name}: edge step ({max_edge:.1} m) far steeper than interior ({max_inner:.1} m)"
        );
        assert!(
            mean_edge <= mean_inner * 1.35 + 0.5,
            "{name}: mean edge step ({mean_edge:.2} m) far steeper than interior ({mean_inner:.2} m)"
        );
        assert!(
            max_edge_trench <= max_inner_trench * 1.15 + 1.0,
            "{name}: trench along map edge ({max_edge_trench:.1} m) deeper than interior valleys ({max_inner_trench:.1} m)"
        );
    }
}

#[test]
fn keep_lakes_leaves_the_large_deep_hollows_and_fills_the_rest() {
    // A slope with a large bowl 20 m deep and a small one 6 m deep.
    let mut h = ground();
    for j in 0..256 {
        for i in 0..256 {
            let (x, z) = (i as f32 * 8.0, j as f32 * 8.0);
            let bowl = |c: [f32; 2], r: f32, d: f32| { let k = ((x - c[0]).hypot(z - c[1]) / r).min(1.0); d * (1.0 - k * k) };
            let v = h.data[j * 256 + i] - bowl([1000.0, 1200.0], 150.0, 20.0) - bowl([600.0, 1600.0], 30.0, 6.0);
            h.set(i, j, v);
        }
    }
    let filled = crate::analysis::drained_to(&h, 0.0, None);
    let r = RiverStep { keep_lakes: true, lake_ha: 2.0, lake_depth: 3.0, ..Default::default() };
    let kept = kept_hollows(&h, &filled, &r);
    let at = |x: f32, z: f32| kept[(z / 8.0) as usize * 256 + (x / 8.0) as usize];
    assert!(at(1000.0, 1200.0), "the large bowl stays for a lake");
    assert!(!at(600.0, 1600.0), "the small one is filled");
    assert!(!at(1000.0, 400.0), "the slope is no hollow");
    // Without it, nothing is kept and older projects keep their land.
    assert!(!RiverStep::default().keep_lakes);
}

/// A map of 4 km with the sea in the south and a Biomes generator of these biomes.
fn world_of(names: &[&str]) -> World {
    use crate::biomes::{built_in_biomes, BiomeEntry, BiomeGen};
    use crate::library::{GenTarget, GeneratorInstance, GeneratorKind};
    let mut w = World::new(crate::world::WorldMeta::new("t", 256, 16.0), 20.0);
    for j in 0..20 {
        for i in 0..w.base.cols {
            w.base.set(i, j, -10.0 + j as f32 * 1.5);
        }
    }
    w.recompose(None);
    let biomes = names.iter().map(|n| BiomeEntry { biome: built_in_biomes().iter().find(|b| b.name == *n).unwrap().clone(), ..Default::default() }).collect();
    let g = BiomeGen { biomes, region_m: 2000.0, ..Default::default() };
    w.generators.push(GeneratorInstance { id: 3, name: "Biomes".into(), kind: GeneratorKind::Biomes(Box::new(g)), target: GenTarget::Map, objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
    w
}

fn biomes_of(w: &World) -> crate::biomes::BiomeGen {
    match &w.generators[0].kind {
        crate::library::GeneratorKind::Biomes(b) => (**b).clone(),
        _ => unreachable!(),
    }
}

/// Runs the preset of the biomes and gives the land, the regions kept and the layout after.
fn shaped(w: &World) -> (Heightmap, crate::biomes::map::RegionMap, crate::biomes::map::BiomeMap) {
    let g = LandformGen { sim_side: 256, ..preset(LAND_OF_BIOMES).unwrap() };
    let job = Job::default();
    let (relief, regions) = ReliefSource::of(w, &g).unwrap().work_out(w.lite_land(), &w.base, &job).unwrap();
    let (guides, climate) = (Guides::default(), g.climate_in(w));
    let h = run(&w.base, &g, &Inputs { sea: 0.0, area: None, guides: &guides, climate: &climate, relief: Some(&relief) }, &job).unwrap();
    let mut after = w.lite_land();
    (after.base, after.height) = (h.clone(), h.clone());
    let b = crate::biomes::BiomeGen { regions: Some(regions.clone()), ..biomes_of(w) };
    let map = crate::biomes::map::BiomeMap::build(&after, &b, &Default::default(), None, &[], &job).unwrap();
    (h, regions, map)
}

#[test]
fn each_biome_shapes_its_own_land_and_the_change_between_them_is_no_wall() {
    let w = world_of(&["Alpine mountains", "Swamp"]);
    let (h, regions, map) = shaped(&w);
    assert!(h.data.iter().all(|v| v.is_finite()));
    let (mut slopes, mut heights) = ([Vec::new(), Vec::new()], [Vec::new(), Vec::new()]);
    for j in (30..250).step_by(2) {
        for i in (6..250).step_by(2) {
            let (x, z) = (i as f32 * 16.0, j as f32 * 16.0);
            let b = map.at(x, z).unwrap();
            slopes[b].push(h.slope(x, z));
            heights[b].push(h.sample(x, z));
        }
    }
    let middle = |v: &mut Vec<f32>| { v.sort_by(f32::total_cmp); v[v.len() / 2] };
    let ([alps, swamp], [high, low]) = (slopes.each_mut().map(middle), heights.each_mut().map(middle));
    // A small map, half of it within the change from one to the other.
    assert!(alps > 9.0 && alps < 40.0 && swamp < 5.0 && alps > swamp * 2.5, "slopes {alps} and {swamp}");
    assert!(high > low + 60.0, "heights {high} and {low}");
    // Rock too steep to stand has slid down, at the borders too.
    let steep = (0..h.data.len()).filter(|c| h.slope((c % h.cols) as f32 * 16.0, (c / h.cols) as f32 * 16.0) > 60.0).count();
    assert!(steep * 500 < h.data.len(), "{steep} walls");
    // The mountains stay under the biome they were made for: laid out from the new heights
    // alone the regions would move.
    let first = crate::biomes::map::BiomeMap::build(&w, &crate::biomes::BiomeGen { regions: Some(regions), ..biomes_of(&w) }, &Default::default(), None, &[], &Job::default()).unwrap();
    let (mut same, mut all) = (0, 0);
    for j in (30..250).step_by(3) {
        for i in (0..256).step_by(3) {
            all += 1;
            same += (first.at(i as f32 * 16.0, j as f32 * 16.0) == map.at(i as f32 * 16.0, j as f32 * 16.0)) as usize;
        }
    }
    assert!(same * 100 > all * 80, "{same} of {all}");
}

#[test]
fn kept_regions_are_written_with_the_project_and_go_stale_with_the_biomes() {
    let w = world_of(&["Alpine mountains", "Swamp"]);
    let g = LandformGen { by_biome: true, ..Default::default() };
    let (_, regions) = ReliefSource::of(&w, &g).unwrap().work_out(w.lite_land(), &w.base, &Job::default()).unwrap();
    let mut b = biomes_of(&w);
    b.regions = Some(regions);
    let back: crate::biomes::BiomeGen = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
    assert_eq!(back, b);
    let size = w.meta.size_m();
    assert!(back.regions.as_ref().unwrap().fits(&back, size));
    b.biomes[0].share = 5.0;
    assert!(!b.regions.as_ref().unwrap().fits(&b, size));
}

#[test]
fn land_by_biome_is_off_in_older_projects_and_their_biomes_still_know_their_land() {
    let mut old = serde_json::to_value(LandformGen { by_biome: true, ..Default::default() }).unwrap();
    old.as_object_mut().unwrap().remove("by_biome");
    old.as_object_mut().unwrap().remove("relief_blend_m");
    let g: LandformGen = serde_json::from_value(old).unwrap();
    assert!(!g.by_biome && g.relief_blend_m == RELIEF_BLEND);
    assert!(ReliefSource::of(&world_of(&["Swamp"]), &g).is_none());
    let mut b = crate::biomes::built_in_biomes().iter().find(|b| b.name == "Swamp").unwrap().clone();
    let land = b.relief();
    b.relief = None;
    assert_eq!(b.relief(), land);
    b.name = "Swamp 2".into();
    assert_eq!(b.relief(), land);
    // Every built-in biome has a land of its own.
    assert!(crate::biomes::built_in_biomes().iter().all(|b| b.relief.is_some()));
}

#[test]
fn dunes_lie_on_flat_desert_with_their_steep_side_away_from_the_wind() {
    let flat = Heightmap::new(256, 256, 8.0, 50.0);
    let w = world_of(&["Desert and steppe (Takistan)"]);
    let g = LandformGen { by_biome: true, ..Default::default() };
    let (relief, _) = ReliefSource::of(&w, &g).unwrap().work_out(w.lite_land(), &w.base, &Job::default()).unwrap();
    let (guides, climate) = (Guides::default(), Climate { wind_from: 270.0, ..Default::default() });
    let mut h = flat.clone();
    relief::sand_and_bogs(&mut h, &flat, 0.0, &relief, &Inputs { sea: 0.0, area: None, guides: &guides, climate: &climate, relief: Some(&relief) }, 4);
    let (low, high) = h.min_max();
    assert!(low >= 50.0 && high > 53.0 && high < 60.0, "{low} to {high}");
    // The wind blows east: the ground climbs slowly that way and falls fast.
    let (mut up, mut down) = (0.0f32, 0.0f32);
    for j in 0..256 {
        for i in 1..256 {
            let d = h.at(i, j) - h.at(i - 1, j);
            (up, down) = (up.max(d), down.max(-d));
        }
    }
    assert!(down > up * 2.0, "up {up}, down {down}");
}

#[test]
fn the_rise_inland_falls_all_the_way_to_the_sea() {
    // A slow band behind a fast one: the way out goes through both without a pit.
    let (cols, rows) = (64, 64);
    let from: Vec<bool> = (0..cols * rows).map(|c| c / cols == 0).collect();
    let pace: Vec<f32> = (0..cols * rows).map(|c| if c / cols < 32 { 1.5 } else { 0.1 }).collect();
    let up = relief::rise_inland(&from, &pace, cols, rows, 10.0);
    for j in 8..60 {
        assert!(up[j * cols + 30] >= up[(j - 1) * cols + 30] - 0.01, "row {j}");
    }
}

#[test]
fn flat_ground_gives_no_cross_of_biomes_or_ridges_whatever_the_seed() {
    use crate::library::GeneratorKind;
    // How much more of `v` lies on the diagonals of the map than between them.
    let cross = |v: &[f32], n: usize| {
        let (mut on, mut off) = ((0.0, 0.0f32), (0.0, 0.0f32));
        for (c, v) in v.iter().enumerate() {
            let (x, z) = ((c % n) as f32 / n as f32 - 0.5, (c / n) as f32 / n as f32 - 0.5);
            let (r, t) = (x.hypot(z), x.abs().min(z.abs()) / x.hypot(z).max(1e-3));
            if r > 0.2 && r < 0.47 {
                if t > 0.6 { on = (on.0 + v, on.1 + 1.0) } else if t < 0.3 { off = (off.0 + v, off.1 + 1.0) }
            }
        }
        on.0 / on.1 - off.0 / off.1
    };
    for (coast, seeds) in [(false, 8u32), (true, 8)] {
        let (mut regions, mut land) = (0.0, 0.0);
        for seed in 1..=seeds {
            let mut w = world_of(&["Alpine mountains", "Swamp"]);
            if !coast {
                w.base = Heightmap::new(256, 256, 16.0, 20.0);
                w.recompose(None);
            }
            let GeneratorKind::Biomes(b) = &mut w.generators[0].kind else { unreachable!() };
            (b.seed, b.region_m) = (seed, 1200.0);
            let b = biomes_of(&w);
            let map = crate::biomes::map::BiomeMap::build(&w, &b, &Default::default(), None, &[], &Job::default()).unwrap();
            let ids: Vec<f32> = (0..128 * 128).map(|c| (map.at((c % 128) as f32 * 32.0 + 16.0, (c / 128) as f32 * 32.0 + 16.0) == Some(0)) as u8 as f32).collect();
            regions += cross(&ids, 128) / seeds as f32;
            if !coast {
                let g = LandformGen { sim_side: 128, seed: seed as u64, ..preset(LAND_OF_BIOMES).unwrap() };
                let (relief, _) = ReliefSource::of(&w, &g).unwrap().work_out(w.lite_land(), &w.base, &Job::default()).unwrap();
                let (guides, climate) = (Guides::default(), Climate::default());
                let h = run(&w.base, &g, &Inputs { sea: 0.0, area: None, guides: &guides, climate: &climate, relief: Some(&relief) }, &Job::default()).unwrap();
                let top = h.min_max().1;
                land += cross(&h.data.iter().map(|v| v / top).collect::<Vec<_>>(), h.cols) / seeds as f32;
            }
        }
        assert!(regions.abs() < 0.2, "regions {regions}, coast {coast}");
        assert!(land.abs() < 0.12, "land {land}");
    }
}

#[test]
fn the_biomes_generator_and_the_terrain_lay_out_the_same_regions_whichever_runs_first() {
    use crate::library::{GenTarget, GeneratorInstance, GeneratorKind};
    let mut w = world_of(&["Alpine mountains", "Swamp", "Summer countryside (Livonia)"]);
    let alone = biomes_of(&w);
    let mut b = alone.clone();
    agree_with_terrain(&w, 3, &mut b);
    assert_eq!(b, alone, "without a terrain generator nothing changes");
    let g = LandformGen { by_biome: true, ..Default::default() };
    w.generators.push(GeneratorInstance { id: 4, name: "Terrain".into(), kind: GeneratorKind::Landform(Box::new(g.clone())), target: GenTarget::Map, objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
    agree_with_terrain(&w, 3, &mut b);
    let map = |b: &crate::biomes::BiomeGen| crate::biomes::map::BiomeMap::build(&w, b, &Default::default(), None, &[], &Job::default()).unwrap().keep_regions(b, w.meta.size_m());
    let (_, regions) = ReliefSource::of(&w, &g).unwrap().work_out(w.lite_land(), &w.base, &Job::default()).unwrap();
    // The key tells the settings apart, the regions themselves are the same.
    let mut own = serde_json::to_value(map(&b)).unwrap();
    let mut made = serde_json::to_value(&regions).unwrap();
    own.as_object_mut().unwrap().remove("key");
    made.as_object_mut().unwrap().remove("key");
    assert_eq!(own, made);
    // Once kept they stay as they are.
    let kept = crate::biomes::BiomeGen { regions: Some(regions), ..alone };
    let mut same = kept.clone();
    agree_with_terrain(&w, 3, &mut same);
    assert_eq!(same, kept);
}
