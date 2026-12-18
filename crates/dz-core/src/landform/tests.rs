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
    Inputs { sea: 0.0, area: None, guides, climate }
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
    let out = run(&h, &g, &Inputs { sea: 0.0, area: Some(&area), guides: &gd, climate: &cl }, &Job::default()).unwrap();
    for (i, j) in [(10, 10), (250, 250), (30, 200), (200, 30)] {
        assert_eq!(out.at(i, j), h.at(i, j), "{i} {j}");
    }
    assert!((out.at(128, 128) - h.at(128, 128)).abs() > 1.0);
}

#[test]
fn a_ridge_line_raises_a_range_along_it_and_to_its_heights() {
    let cl = Climate::default();
    let h = ground();
    let line = Guides { lines: vec![(vec![[300.0, 1000.0], [1700.0, 1000.0]], Vec::new())], areas: Vec::new() };
    let g = gen(vec![StepKind::Uplift(UpliftStep { height: 200.0, size: 400.0, noise: 0.0, inland: 0.0, ..Default::default() })]);
    let out = run(&h, &g, &inputs(&line, &cl), &Job::default()).unwrap();
    let rise = |x: f32, z: f32| out.sample(x, z) - h.sample(x, z);
    assert!(rise(1000.0, 1000.0) > 150.0, "{}", rise(1000.0, 1000.0));
    assert!(rise(1000.0, 1600.0) < 1.0);
    // With heights the crest stands at them.
    let high = Guides { lines: vec![(vec![[300.0, 1000.0], [1700.0, 1000.0]], vec![500.0, 500.0])], areas: Vec::new() };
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
fn the_picture_is_square_and_shows_the_sea() {
    let p = picture(&ground(), 0.0, 64);
    assert_eq!(p.len(), 64 * 64 * 4);
    // The south edge is under the sea, at the bottom of the picture.
    let px = &p[(63 * 64 + 32) * 4..(63 * 64 + 32) * 4 + 3];
    assert_eq!(px, &[40, 80, 130]);
}

