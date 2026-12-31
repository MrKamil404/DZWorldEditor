use super::*;
use crate::model_info::ModelDb;
use crate::places::Standing;
use crate::terrain::Heightmap;
use crate::town::TownSize;

fn flat_survey(island: bool) -> RailSurvey {
    let cols = 128;
    let cell = 25.0; // 3200 m × 3200 m
    let mut data = vec![10.0f32; cols * cols];
    if island {
        let mid = cols as f32 * 0.5;
        for z in 0..cols {
            for x in 0..cols {
                let d = ((x as f32 - mid).hypot(z as f32 - mid)) / (cols as f32 * 0.5);
                if d > 0.72 {
                    data[z * cols + x] = -5.0;
                }
            }
        }
    }
    let mut height = Heightmap::new(cols, cols, cell, 10.0);
    height.data = data;
    let all_stops = vec![
        Standing { name: "Alpha".into(), pos: [800.0, 1600.0], radius: 320.0, size: TownSize::City },
        Standing { name: "Beta".into(), pos: [2400.0, 1600.0], radius: 220.0, size: TownSize::SmallTown },
        Standing { name: "Gamma".into(), pos: [1600.0, 900.0], radius: 160.0, size: TownSize::Village },
        Standing { name: "Delta".into(), pos: [1600.0, 2350.0], radius: 100.0, size: TownSize::Hamlet },
    ];
    RailSurvey {
        height,
        sea: 0.0,
        all_stops,
        roads: Vec::new(),
        rails: Vec::new(),
        motorways: Vec::new(),
        net: RoadNet::default(),
        water: crate::gen::InlandWater::default(),
        buildings: Vec::new(),
        area: Vec::new(),
        connect_outside: true,
    }
}

#[test]
fn matches_place_by_type_and_custom_list() {
    let mut g = RailwaysGen::default();
    assert!(g.matches_place("Alpha", TownSize::City));
    assert!(g.matches_place("Beta", TownSize::SmallTown));
    assert!(!g.matches_place("Gamma", TownSize::Village));
    assert!(!g.matches_place("Delta", TownSize::Hamlet));

    g.villages = true;
    assert!(g.matches_place("Gamma", TownSize::Village));

    g.stop_mode = RailStopMode::CustomList;
    g.selected_places = vec!["gamma".into(), "delta".into()];
    assert!(!g.matches_place("Alpha", TownSize::City));
    assert!(g.matches_place("Gamma", TownSize::Village));
    assert!(g.matches_place("Delta", TownSize::Hamlet));
}

#[test]
fn lays_out_tracks_and_reaches_map_edges() {
    let s = flat_survey(false);
    let g = RailwaysGen {
        cities: true,
        towns: true,
        villages: true,
        hamlets: false,
        to_edges: true,
        exits: 2,
        ..Default::default()
    };
    let p = plan(&s, &g, &Job::default()).unwrap();
    assert!(!p.lines.is_empty());
    assert!(p.cut_off.is_empty(), "cut_off: {:?}", p.cut_off);
    assert_eq!(p.edge_count, 2, "expected 2 reachable map-edge exits");
    assert_eq!(p.stations.len(), 3, "Alpha, Beta, Gamma should get stations");
}

#[test]
fn island_map_skips_unreachable_edges_without_failing() {
    let s = flat_survey(true);
    let g = RailwaysGen {
        cities: true,
        towns: true,
        to_edges: true,
        exits: 2,
        ..Default::default()
    };
    let p = plan(&s, &g, &Job::default()).unwrap();
    assert_eq!(p.edge_count, 0, "island map has no dry map edge");
    assert!(!p.lines.is_empty(), "settlements should still connect");
    assert_eq!(p.stations.len(), 2);
}

#[test]
fn stations_scale_by_settlement_size() {
    let s = flat_survey(false);
    let db = ModelDb::new(std::env::temp_dir());
    let g = RailwaysGen {
        cities: true,
        towns: true,
        villages: true,
        hamlets: true,
        ..Default::default()
    };
    let tracks = vec![stations::GroundTrack {
        points: vec![[200.0, 1600.0], [3000.0, 1600.0]],
    }];
    let sp = vec![
        StationPlan { name: "Alpha".into(), pos: [800.0, 1600.0], center: [800.0, 1600.0], radius: 320.0, size: TownSize::City, stop_index: 0 },
        StationPlan { name: "Beta".into(), pos: [1500.0, 1600.0], center: [1500.0, 1600.0], radius: 220.0, size: TownSize::SmallTown, stop_index: 1 },
        StationPlan { name: "Gamma".into(), pos: [2150.0, 1600.0], center: [2150.0, 1600.0], radius: 160.0, size: TownSize::Village, stop_index: 2 },
        StationPlan { name: "Delta".into(), pos: [2650.0, 1600.0], center: [2650.0, 1600.0], radius: 100.0, size: TownSize::Hamlet, stop_index: 3 },
    ];
    let out = stations::build_stations(&s, &db, &g, &sp, &tracks, false);
    assert!(out.objects.iter().any(|(m, _)| m == &g.stations.models.station_big), "city needs big station");
    let small_count = out.objects.iter().filter(|(m, _)| m == &g.stations.models.station_small).count();
    assert_eq!(small_count, 2, "town and village should get small station");
    let warehouse_count = out.objects.iter().filter(|(m, _)| m == &g.stations.models.warehouse).count();
    assert_eq!(warehouse_count, 3, "city gets 2 warehouses, small town gets 1");
    assert_eq!(out.sidings.len(), 1, "city should get a freight siding");
    assert_eq!(out.station_zones.len(), 4);
}

#[test]
fn serde_roundtrip_and_defaults() {
    let empty: RailwaysGen = serde_json::from_str("{}").unwrap();
    assert_eq!(empty, RailwaysGen::default());
    let mut g = RailwaysGen::default();
    g.stop_mode = RailStopMode::CustomList;
    g.selected_places = vec!["Cherno".into()];
    g.to_edges = false;
    g.stations.city_platform_m = 130.0;
    let json = serde_json::to_string(&g).unwrap();
    let back: RailwaysGen = serde_json::from_str(&json).unwrap();
    assert_eq!(back, g);
}

#[test]
fn two_landmasses_both_get_railways_and_stations() {
    let cols = 128;
    let cell = 25.0; // 3200 m × 3200 m
    let mut data = vec![10.0f32; cols * cols];
    for z in 0..cols {
        let zm = z as f32 * cell;
        if (1100.0..=2100.0).contains(&zm) {
            for x in 0..cols {
                data[z * cols + x] = -10.0;
            }
        }
    }
    let mut height = Heightmap::new(cols, cols, cell, 10.0);
    height.data = data;
    let s = RailSurvey {
        height,
        sea: 0.0,
        all_stops: vec![
            // Smaller island settlements listed first to mimic the user's bug scenario.
            Standing { name: "IsleA".into(), pos: [800.0, 550.0], radius: 180.0, size: TownSize::SmallTown },
            Standing { name: "IsleB".into(), pos: [2300.0, 550.0], radius: 180.0, size: TownSize::SmallTown },
            // Mainland settlements separated by a 1000 m strait.
            Standing { name: "MainA".into(), pos: [700.0, 2650.0], radius: 280.0, size: TownSize::City },
            Standing { name: "MainB".into(), pos: [2500.0, 2650.0], radius: 220.0, size: TownSize::SmallTown },
        ],
        roads: Vec::new(),
        rails: Vec::new(),
        motorways: Vec::new(),
        net: RoadNet::default(),
        water: crate::gen::InlandWater::default(),
        buildings: Vec::new(),
        area: Vec::new(),
        connect_outside: true,
    };
    let g = RailwaysGen {
        cities: true,
        towns: true,
        to_edges: false,
        bridge: 250.0,
        ..Default::default()
    };
    let p = plan(&s, &g, &Job::default()).unwrap();
    assert!(p.cut_off.is_empty(), "expected no cut-off settlements, got {:?}", p.cut_off);
    assert_eq!(p.stations.len(), 4, "all 4 settlements should get stations");
    let has_north = p.lines.iter().any(|l| l.line.iter().any(|pt| pt[1] < 1000.0));
    let has_south = p.lines.iter().any(|l| l.line.iter().any(|pt| pt[1] > 2200.0));
    assert!(has_north && has_south, "both island and mainland must get rail lines");
}

#[test]
fn railway_crossing_motorway_gets_viaduct_span() {
    let mut w = World::new(crate::world::WorldMeta::new("rail_mw", 256, 8.0), 10.0);
    let mut path = crate::road_net::route::Path::along(vec![[400.0, 1000.0], [1600.0, 1000.0]]);
    let motorways = vec![vec![[1000.0, 200.0], [1000.0, 1800.0]]];
    let g = RailwaysGen::default();
    build::enforce_rail_structures(&w, &mut path, &g, &motorways);
    assert!(!path.bridges.is_empty(), "expected viaduct bridge span over motorway");
    let mut net = RoadNet::default();
    let line = build::NetRail {
        path,
        grade: None,
        family: g.family.clone(),
        rail: g.rail.clone(),
    };
    line.lay(&mut net, &g);
    let bridge_edges: Vec<_> = net.edges.iter().filter(|e| e.bridge.is_some()).collect();
    assert!(!bridge_edges.is_empty(), "expected RoadNet bridge edges over motorway");
    let _ = &mut w;
}
