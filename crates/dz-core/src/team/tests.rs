use super::*;
use crate::mission::read_file;
use crate::satmod::SatKind;
use crate::terrain::RgbImage;
use crate::world::WorldMeta;
use std::sync::Arc;

fn world() -> World {
    let mut w = World::new(WorldMeta::new("Team", 128, 8.0), 10.0);
    let m = w.objects.intern("dz\\a.p3d");
    for i in 0..4 {
        w.objects.insert(Obj { x: 100.0 + i as f32 * 50.0, z: 100.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
    }
    w
}
fn header() -> PatchHeader {
    PatchHeader { format: FORMAT, base: 1, result: 2, author: "Ania".into(), time: "2026-11-13_18-00-00".into(), map_id: "Team".into(), summary: Summary::default() }
}
fn id_at(w: &World, x: f32) -> u32 {
    w.objects.iter().find(|(_, o)| o.x == x).unwrap().0
}
/// Sends `theirs` as a patch through bytes and merges it into `mine`.
fn merge_into(base: &World, theirs: &World, mine: &mut World, choices: &HashMap<ConflictKey, Choice>) -> Merged {
    let p = Patch::from_bytes(&diff(base, None, theirs, None, header()).unwrap().to_bytes().unwrap()).unwrap();
    merge(base, &p, mine, Dirs::default(), choices).unwrap()
}
fn sat_tile(rgba: [u8; 4]) -> HashMap<crate::satmod::Key, crate::satmod::Tile> {
    HashMap::from([((0u16, 0u16), Arc::new(rgba.repeat(SAT_TILE * SAT_TILE)))])
}
fn mission(files: &[(&str, &str)]) -> Mission {
    let mut m = Mission { name: "dayzOffline.team".into(), ..Default::default() };
    for (rel, text) in files {
        m.put(rel, read_file(rel, text.as_bytes()));
    }
    m
}
fn file(w: &World, rel: &str) -> String {
    String::from_utf8(w.mission.as_ref().unwrap().file(rel).unwrap().bytes().unwrap()).unwrap()
}

#[test]
fn work_on_different_things_is_all_kept() {
    let base = world();
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    // Ania sculpts in the west, turns an object and adds one.
    ania.base.set(3, 3, 25.0);
    let a = id_at(&ania, 100.0);
    let mut o = *ania.objects.get(a).unwrap();
    o.yaw = 45.0;
    ania.objects.update(a, o);
    let m = ania.objects.intern("dz\\new.p3d");
    ania.objects.insert(Obj { x: 600.0, model: m, ..o });
    // Bartek paints, removes an object and moves the one Ania turned.
    bartek.base.set(100, 100, 3.0);
    bartek.mask.data[5] = 2;
    let gone = id_at(&bartek, 200.0);
    bartek.objects.remove(gone);
    let b = id_at(&bartek, 100.0);
    let mut o = *bartek.objects.get(b).unwrap();
    o.x = 120.0;
    bartek.objects.update(b, o);
    let r = merge_into(&base, &ania, &mut bartek, &HashMap::new());
    assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
    assert_eq!((bartek.base.at(3, 3), bartek.base.at(100, 100)), (25.0, 3.0));
    assert_eq!(bartek.mask.data[5], 2);
    assert_eq!(bartek.objects.len(), 4);
    let moved = bartek.objects.get(b).unwrap();
    assert_eq!((moved.x, moved.yaw), (120.0, 45.0), "a move and a turn of one object both stay");
    assert!(bartek.objects.iter().any(|(_, o)| bartek.objects.model_path(o) == "dz\\new.p3d"));
}

#[test]
fn both_sculpting_the_same_place_adds_up_unless_chosen() {
    let base = world();
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    ania.base.set(10, 10, 15.0);
    bartek.base.set(10, 10, 12.0);
    let mut mine = bartek.clone();
    let r = merge_into(&base, &ania, &mut mine, &HashMap::new());
    assert_eq!(r.conflicts.len(), 1);
    assert_eq!(r.conflicts[0].kind, ConflictKind::Terrain);
    assert_eq!(mine.base.at(10, 10), 17.0, "+5 and +2 on 10");
    let key = r.conflicts[0].key;
    let mut mine = bartek.clone();
    merge_into(&base, &ania, &mut mine, &HashMap::from([(key, Choice::Theirs)]));
    assert_eq!(mine.base.at(10, 10), 15.0);
}

#[test]
fn the_same_object_changed_twice_is_a_conflict() {
    let base = world();
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    let id = id_at(&base, 150.0);
    let mut o = *base.objects.get(id).unwrap();
    o.x = 160.0;
    ania.objects.update(id, o);
    o.x = 170.0;
    bartek.objects.update(id, o);
    let mut mine = bartek.clone();
    let r = merge_into(&base, &ania, &mut mine, &HashMap::new());
    assert_eq!(r.conflicts.len(), 1);
    assert_eq!(mine.objects.get(id).unwrap().x, 170.0);
    let mut mine = bartek.clone();
    merge_into(&base, &ania, &mut mine, &HashMap::from([(r.conflicts[0].key, Choice::Theirs)]));
    assert_eq!(mine.objects.get(id).unwrap().x, 160.0);
}

#[test]
fn layers_are_matched_by_name() {
    let base = world();
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    bartek.add_object_layer("Roads");
    let rocks = ania.add_object_layer("Rocks");
    let id = id_at(&ania, 100.0);
    let mut o = *ania.objects.get(id).unwrap();
    o.set_layer(rocks);
    ania.objects.update(id, o);
    merge_into(&base, &ania, &mut bartek, &HashMap::new());
    let o = bartek.objects.get(id).unwrap();
    assert_eq!(bartek.object_layers[o.layer() as usize].name, "Rocks");
    assert_eq!(bartek.object_layers.len(), 3);
}

#[test]
fn newer_generators_travel_in_a_list_older_versions_skip() {
    use crate::library::{GenTarget, GeneratorInstance, GeneratorKind};
    let base = world();
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    for (id, kind) in [(7001, GeneratorKind::Fields(Default::default())), (7002, GeneratorKind::BendLine(Default::default())), (7003, GeneratorKind::Biomes(Default::default()))] {
        ania.generators.push(GeneratorInstance { id, name: format!("g{id}"), kind, target: GenTarget::Map, objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
    }
    let p = Patch::from_bytes(&diff(&base, None, &ania, None, header()).unwrap().to_bytes().unwrap()).unwrap();
    // 0.6.1 reads `generators`, and fails on the patch if a kind it does not know is there.
    let sent = |list: &str| p.body.lists[list].set.iter().map(id_of).collect::<Vec<_>>();
    assert_eq!((sent("generators"), sent(NEWER_GENERATORS)), (vec![7001], vec![7002, 7003]));
    merge(&base, &p, &mut bartek, Dirs::default(), &HashMap::new()).unwrap();
    assert_eq!(bartek.generators.iter().map(|g| g.id).collect::<Vec<_>>(), vec![7001, 7002, 7003]);
    // Taken away again, it goes from the other copy too.
    let mut without = ania.clone();
    without.generators.retain(|g| g.id != 7002);
    merge_into(&ania, &without, &mut bartek, &HashMap::new());
    assert_eq!(bartek.generators.iter().map(|g| g.id).collect::<Vec<_>>(), vec![7001, 7003]);
}

#[test]
fn roads_follow_their_objects() {
    let base = world();
    let mut ania = base.clone();
    let mut bartek = base.clone();
    // Bartek has more objects, so the same object has another id in his copy.
    let m = bartek.objects.intern("dz\\x.p3d");
    for i in 0..10 {
        bartek.objects.insert(Obj { x: 900.0, z: i as f32, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
    }
    let am = ania.objects.intern("dz\\x.p3d");
    let road = ania.objects.insert(Obj { x: 700.0, z: 700.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: am, flags: 0 });
    ania.routes.push(crate::world::RoadRoute { motorway: None, name: "r".into(), family: "asf2".into(), points: vec![[700.0, 700.0]], centerline: vec![], objects: vec![road], id: 77, grading: Default::default(), profile: Vec::new(), decks: vec![], terrain_route: true, settings: Default::default(), grade: false, grade_width: 9.0, grade_falloff: 12.0, modifier: None, parts: Vec::new(), fitted: Vec::new(), method: Default::default() });
    merge_into(&base, &ania, &mut bartek, &HashMap::new());
    assert_eq!(bartek.routes.len(), 1);
    assert_eq!(bartek.objects.get(bartek.routes[0].objects[0]).unwrap().x, 700.0);
}

#[test]
fn deleting_what_the_other_changed_is_asked() {
    let base = world();
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    let id = id_at(&base, 250.0);
    ania.objects.remove(id);
    let mut o = *bartek.objects.get(id).unwrap();
    o.scale = 2.0;
    bartek.objects.update(id, o);
    let mut mine = bartek.clone();
    let r = merge_into(&base, &ania, &mut mine, &HashMap::new());
    assert_eq!(r.conflicts[0].kind, ConflictKind::DeletedThere);
    assert!(mine.objects.get(id).is_some(), "by default what you changed stays");
}

#[test]
fn mask_modifiers_of_both_stay_over_the_merged_painting() {
    let base = world();
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    // Ania paints, Bartek lays a modifier over another place.
    ania.mask.data[0] = 3;
    let id = bartek.mask_mods.add(crate::maskmod::MaskKind::Paint, "forest".into());
    let mut tile = vec![crate::maskmod::NONE; crate::maskmod::TILE * crate::maskmod::TILE];
    tile[crate::maskmod::TILE * 2 + 2] = 5;
    bartek.mask_replace_tiles(id, HashMap::from([((0u16, 0u16), Arc::new(tile))]));
    let w = bartek.mask.width;
    assert_eq!(bartek.mask.data[2 * w + 2], 5);
    let mut mine = bartek.clone();
    let r = merge_into(&base, &ania, &mut mine, &HashMap::new());
    assert!(r.conflicts.is_empty());
    assert_eq!((mine.mask.data[0], mine.mask.data[2 * w + 2]), (3, 5));
    // And the other way: the modifier travels to Ania and is laid over her painting.
    let mut mine = ania.clone();
    merge_into(&base, &bartek, &mut mine, &HashMap::new());
    assert_eq!((mine.mask.data[0], mine.mask.data[2 * w + 2]), (3, 5));
    assert_eq!(mine.mask_mods.modifiers.len(), 1);
    // Hiding the modifier brings back the painting under it.
    mine.mask_set_enabled(id, false);
    assert_eq!(mine.mask.data[2 * w + 2], base.mask.data[2 * w + 2]);
}

#[test]
fn satellite_pixels_and_modifiers_are_merged() {
    let mut base = world();
    base.satellite = Some(RgbImage::new(300, 300, [10, 20, 30]));
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    // Ania paints the image in the corner far from (0, 0); Bartek bakes a modifier at (0, 0).
    let s = ania.satellite.as_mut().unwrap();
    let i = (299 * 300 + 299) * 3;
    s.data[i..i + 3].copy_from_slice(&[200, 0, 0]);
    let id = bartek.sat.add(SatKind::Bake, "bake".into());
    bartek.sat_add_tiles(id, sat_tile([0, 255, 0, 255]));
    let mut mine = bartek.clone();
    let r = merge_into(&base, &ania, &mut mine, &HashMap::new());
    assert!(r.conflicts.is_empty());
    let s = mine.satellite.as_ref().unwrap();
    assert_eq!((&s.data[i..i + 3], &s.data[0..3]), (&[200u8, 0, 0][..], &[0u8, 255, 0][..]));
    // The modifier travels to Ania with the pixels under it.
    let mut mine = ania.clone();
    merge_into(&base, &bartek, &mut mine, &HashMap::new());
    assert_eq!(&mine.satellite.as_ref().unwrap().data[0..3], &[0, 255, 0]);
    mine.sat_remove(id);
    assert_eq!(&mine.satellite.as_ref().unwrap().data[0..3], &[10, 20, 30]);
    assert_eq!(&mine.satellite.as_ref().unwrap().data[i..i + 3], &[200, 0, 0]);
}

#[test]
fn the_same_satellite_pixels_painted_twice_are_asked() {
    let mut base = world();
    base.satellite = Some(RgbImage::new(64, 64, [0, 0, 0]));
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    ania.satellite.as_mut().unwrap().data[0] = 100;
    bartek.satellite.as_mut().unwrap().data[0] = 50;
    let mut mine = bartek.clone();
    let r = merge_into(&base, &ania, &mut mine, &HashMap::new());
    assert_eq!(r.conflicts[0].kind, ConflictKind::Satellite);
    assert_eq!(mine.satellite.as_ref().unwrap().data[0], 50);
    let mut mine = bartek.clone();
    merge_into(&base, &ania, &mut mine, &HashMap::from([(r.conflicts[0].key, Choice::Theirs)]));
    assert_eq!(mine.satellite.as_ref().unwrap().data[0], 100);
}

#[test]
fn mission_files_merge_line_by_line() {
    let mut base = world();
    base.mission = Some(Box::new(mission(&[("init.c", "void main()\n{\n\tint a = 1;\n\tint b = 2;\n}\n")])));
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    ania.mission = Some(Box::new(mission(&[("init.c", "void main()\n{\n\tint a = 10;\n\tint b = 2;\n}\n"), ("custom/new.c", "x\n")])));
    bartek.mission = Some(Box::new(mission(&[("init.c", "void main()\n{\n\tint a = 1;\n\tint b = 20;\n}\n")])));
    let mut mine = bartek.clone();
    let r = merge_into(&base, &ania, &mut mine, &HashMap::new());
    assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
    assert_eq!(file(&mine, "init.c"), "void main()\n{\n\tint a = 10;\n\tint b = 20;\n}\n");
    assert_eq!(file(&mine, "custom/new.c"), "x\n");
    // The same line changed by both is asked, file by file.
    ania.mission = Some(Box::new(mission(&[("init.c", "void main()\n{\n\tint a = 1;\n\tint b = 30;\n}\n")])));
    let mut mine = bartek.clone();
    let r = merge_into(&base, &ania, &mut mine, &HashMap::new());
    assert_eq!(r.conflicts[0].kind, ConflictKind::Lines);
    assert!(file(&mine, "init.c").contains("b = 20"));
    let mut mine = bartek.clone();
    merge_into(&base, &ania, &mut mine, &HashMap::from([(r.conflicts[0].key, Choice::Theirs)]));
    assert!(file(&mine, "init.c").contains("b = 30"));
}

#[test]
fn map_settings_merge_setting_by_setting() {
    let base = world();
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    ania.meta.name = "New name".into();
    ania.meta.config.description = "Ania".into();
    bartek.meta.sea_level = 4.0;
    bartek.meta.config.description = "Bartek".into();
    let mut mine = bartek.clone();
    let r = merge_into(&base, &ania, &mut mine, &HashMap::new());
    assert_eq!((mine.meta.name.as_str(), mine.meta.sea_level), ("New name", 4.0));
    assert_eq!(r.conflicts.len(), 1);
    assert_eq!(r.conflicts[0].what, "config.description");
    assert_eq!(mine.meta.config.description, "Bartek");
}

#[test]
fn lists_of_models_left_out_merge_model_by_model() {
    let mut base = world();
    base.meta.snow_skip = vec![r"dz\a.p3d".into(), r"dz\b.p3d".into()];
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    // Ania puts c on the snow list, takes a off and starts the bake list.
    ania.meta.snow_skip = vec![r"dz\b.p3d".into(), r"dz\c.p3d".into()];
    ania.meta.bake_skip = vec![r"\wrecks\".into()];
    // Bartek puts d on the snow list and the same c, written otherwise.
    bartek.meta.snow_skip.push(r"dz\d.p3d".into());
    bartek.meta.snow_skip.push(r"DZ\C.p3d".into());
    let mut mine = bartek.clone();
    let r = merge_into(&base, &ania, &mut mine, &HashMap::new());
    assert!(r.conflicts.is_empty(), "{:?}", r.conflicts.iter().map(|c| &c.what).collect::<Vec<_>>());
    assert_eq!(mine.meta.snow_skip, [r"dz\b.p3d", r"dz\d.p3d", r"DZ\C.p3d"]);
    assert_eq!(mine.meta.bake_skip, [r"\wrecks\"]);
    // All taken off by the other: the list is empty again.
    let mut emptied = base.clone();
    emptied.meta.snow_skip.clear();
    let mut mine = base.clone();
    merge_into(&base, &emptied, &mut mine, &HashMap::new());
    assert!(mine.meta.snow_skip.is_empty());
}

#[test]
fn modifiers_get_ids_others_do_not_make() {
    let base = world();
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    let a = ania.sat.add(SatKind::Bake, "a".into());
    let b = bartek.sat.add(SatKind::Bake, "b".into());
    assert_ne!(a, b);
    assert_ne!(ania.new_modifier_id(), bartek.new_modifier_id());
}

#[test]
fn a_day_of_two_people_through_the_team_folder() {
    let d = tempfile::tempdir().unwrap();
    let folder = d.path().join("team");
    std::fs::create_dir_all(&folder).unwrap();
    let (pa, pb) = (d.path().join("ania"), d.path().join("bartek"));
    let mut start_world = world();
    start_world.satellite = Some(RgbImage::new(200, 200, [1, 2, 3]));
    start_world.mission = Some(Box::new(mission(&[("init.c", "a\nb\nc\n")])));
    project::save(&start_world, &pa, SaveParts::ALL).unwrap();
    project::save_mission(&mut start_world, &pa).unwrap();
    start(&pa, &start_world, &folder.to_string_lossy()).unwrap();
    // Bartek gets a full copy; the satellite image is not sent twice and the team folder comes along.
    let full = send_full(&pa, "Team", "2026-11-13_08-00-00").unwrap();
    let base_id = TeamState::load(&pa).base;
    assert!(!version_dir(&full, base_id).join(SATELLITE).exists());
    take_full(&full, &pb).unwrap();
    assert_eq!(TeamState::load(&pb).folder, folder.display().to_string());
    assert!(version_dir(&pb, base_id).join(SATELLITE).is_file());
    let mut ania = project::load(&pa).unwrap();
    let mut bartek = project::load(&pb).unwrap();
    // The day.
    ania.base.set(5, 5, 30.0);
    ania.satellite.as_mut().unwrap().data[0] = 99;
    ania.mission.as_mut().unwrap().put("init.c", read_file("init.c", b"A\nb\nc\n"));
    bartek.base.set(90, 90, 1.0);
    bartek.mission.as_mut().unwrap().put("init.c", read_file("init.c", b"a\nb\nC\n"));
    let id = id_at(&bartek, 100.0);
    bartek.objects.remove(id);
    let sid = bartek.sat.add(SatKind::Bake, "bake".into());
    bartek.sat_add_tiles(sid, sat_tile([0, 0, 255, 255]));
    for (w, p) in [(&mut ania, &pa), (&mut bartek, &pb)] {
        project::save(w, p, SaveParts::ALL).unwrap();
        project::save_mission(w, p).unwrap();
    }
    // Evening: Ania sends, Bartek merges and sends back, Ania takes it.
    send(&pa, &ania, "Ania", "2026-11-13_18-00-00").unwrap();
    let list = incoming(&pb, "Team");
    assert_eq!(list.len(), 1);
    let (p, merged) = prepare(&pb, &list[0].0).unwrap();
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    finish(&pb, p, &HashMap::new(), "2026-11-13_18-10-00").unwrap();
    assert!(incoming(&pb, "Team").is_empty());
    let bartek = project::load(&pb).unwrap();
    assert_eq!((bartek.base.at(5, 5), bartek.base.at(90, 90), bartek.objects.len()), (30.0, 1.0, 3));
    assert_eq!(file(&bartek, "init.c"), "A\nb\nC\n");
    let s = &bartek.satellite.as_ref().unwrap().data;
    assert_eq!((s[0], s[1], s[2]), (0, 0, 255), "Bartek's modifier lies over Ania's painting");
    send(&pb, &bartek, "Bartek", "2026-11-13_18-20-00").unwrap();
    let list = incoming(&pa, "Team");
    assert_eq!(list.len(), 1, "Ania's own patch is not offered back to her");
    let (p, merged) = prepare(&pa, &list[0].0).unwrap();
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    finish(&pa, p, &HashMap::new(), "2026-11-13_18-30-00").unwrap();
    let mut ania = project::load(&pa).unwrap();
    assert_eq!(ania.base.data, bartek.base.data);
    assert_eq!(ania.satellite.as_ref().unwrap().data, bartek.satellite.as_ref().unwrap().data);
    assert_eq!(file(&ania, "init.c"), "A\nb\nC\n");
    assert_eq!(ania.objects.len(), 3);
    // Hiding the modifier in Ania's copy shows her painting under it.
    ania.sat_set_enabled(sid, false);
    assert_eq!(ania.satellite.as_ref().unwrap().data[0], 99);
    // Both now count from the same version, so tomorrow starts clean.
    let ania = project::load(&pa).unwrap();
    let base = TeamState::load(&pa).base;
    assert_eq!(base, TeamState::load(&pb).base);
    let empty = diff(&load_version(&pa, base).unwrap(), Some(&version_dir(&pa, base)), &ania, None, header()).unwrap();
    assert!(empty.header.summary.is_empty(), "{:?}", empty.header.summary);
}

/// A copy worked on by `name`, with team work on.
fn as_person(w: &World, name: &str) -> World {
    let mut w = w.clone();
    w.team_me = name.into();
    w.note_authors();
    w
}
#[test]
fn changes_of_what_others_made_are_found() {
    use crate::edit::Change;
    use crate::world::{ModMode, ModShape, TerrainModifier};
    let mut w = World::new(crate::world::WorldMeta::new("Team", 64, 4.0), 10.0);
    w.team_me = "Ania".into();
    w.note_authors();
    let m = TerrainModifier { id: 7, name: "Hill".into(), enabled: true, x: 100.0, z: 100.0, yaw: 0.0, shape: ModShape::Circle { radius: 20.0 }, mode: ModMode::Offset, target: None, amount: 2.0, falloff: 10.0, attached: None, follow: false };
    w.modifiers.push(m.clone());
    w.set_author(7, "Bartek");
    let before = w.modifiers.clone();
    // Ania moves Bartek's hill: found, as a change of his.
    w.modifiers[0].x += 5.0;
    let f = super::foreign_in(&Change::Modifiers(before.clone()), &w);
    assert_eq!(f, vec![super::Foreign { key: "id:7".into(), owner: "Bartek".into(), name: "Hill".into(), removed: false }]);
    // Deleted, inside a group.
    w.modifiers.clear();
    let f = super::foreign_in(&Change::Group(vec![Change::Modifiers(before.clone())]), &w);
    assert!(f.len() == 1 && f[0].removed);
    // Her own, or without team work: nothing.
    w.set_author(7, "Ania");
    assert!(super::foreign_in(&Change::Modifiers(before.clone()), &w).is_empty());
    w.set_author(7, "Bartek");
    w.team_me.clear();
    assert!(super::foreign_in(&Change::Modifiers(before), &w).is_empty());
}

fn header_by(author: &str) -> PatchHeader {
    PatchHeader { author: author.into(), ..header() }
}
fn merge_from(base: &World, theirs: &World, author: &str, mine: &mut World, choices: &HashMap<ConflictKey, Choice>) -> Merged {
    let p = Patch::from_bytes(&diff(base, None, theirs, None, header_by(author)).unwrap().to_bytes().unwrap()).unwrap();
    merge(base, &p, mine, Dirs::default(), choices).unwrap()
}

#[test]
fn layers_of_others_are_left_alone_unless_unlocked() {
    let mut w = as_person(&world(), "Bartek");
    let mine = w.add_object_layer("Bartek's");
    w.team_me = "Ania".into();
    let hers = w.add_object_layer("Ania's");
    w.team_me = "Bartek".into();
    assert_eq!((w.object_layers[mine as usize].owner.as_str(), w.object_layers[hers as usize].owner.as_str()), ("Bartek", "Ania"));
    let id = id_at(&w, 100.0);
    let mut o = *w.objects.get(id).unwrap();
    o.set_layer(hers);
    w.objects.update(id, o);
    assert!(!w.object_interactive(&o) && !w.layer_interactive(hers) && w.layer_foreign(hers));
    assert!(w.layer_interactive(mine) && w.layer_interactive(0), "layers of no one stay open");
    w.team_unlocked.insert("Ania's".into());
    assert!(w.object_interactive(&o));
    // Without team work every layer is open.
    w.team_unlocked.clear();
    w.team_me.clear();
    assert!(w.object_interactive(&o));
}

#[test]
fn the_owner_of_a_layer_wins_conflicts_by_default() {
    let mut base = as_person(&world(), "Ania");
    let layer = base.add_object_layer("Ania's forest");
    let id = id_at(&base, 150.0);
    let mut o = *base.objects.get(id).unwrap();
    o.set_layer(layer);
    base.objects.update(id, o);
    let (mut ania, mut bartek) = (base.clone(), as_person(&base, "Bartek"));
    let (mut a, mut b) = (o, o);
    a.x = 160.0;
    b.x = 170.0;
    ania.objects.update(id, a);
    bartek.objects.update(id, b);
    // Bartek merges Ania's changes: her layer, her version stays unless he chooses.
    let mut mine = bartek.clone();
    let r = merge_from(&base, &ania, "Ania", &mut mine, &HashMap::new());
    assert_eq!((r.conflicts[0].default, mine.objects.get(id).unwrap().x), (Choice::Theirs, 160.0));
    // Ania merges Bartek's changes: still her layer, so hers stays.
    let mut mine = ania.clone();
    let r = merge_from(&base, &bartek, "Bartek", &mut mine, &HashMap::new());
    assert_eq!((r.conflicts[0].default, mine.objects.get(id).unwrap().x), (Choice::Mine, 160.0));
}

#[test]
fn owners_and_authors_travel_with_the_changes() {
    let base = as_person(&world(), "Ania");
    let mut ania = base.clone();
    let mut bartek = as_person(&base, "Bartek");
    // An empty layer of Ania and a modifier she makes.
    ania.add_object_layer("Ania's villages");
    let mid = ania.new_modifier_id();
    ania.modifiers.push(crate::world::TerrainModifier { id: mid, name: "pad".into(), enabled: true, x: 400.0, z: 400.0, yaw: 0.0, shape: crate::world::ModShape::Circle { radius: 16.0 }, mode: crate::world::ModMode::Offset, target: None, amount: 3.0, falloff: 8.0, attached: None, follow: false });
    ania.note_authors();
    assert_eq!(ania.author(mid), "Ania");
    merge_from(&base, &ania, "Ania", &mut bartek, &HashMap::new());
    let l = bartek.object_layers.iter().find(|l| l.name == "Ania's villages").unwrap();
    assert_eq!(l.owner, "Ania");
    assert_eq!(bartek.author(mid), "Ania", "Bartek does not become the author of what he got");
    bartek.note_authors();
    assert_eq!(bartek.author(mid), "Ania");
    // Both change the modifier: Ania made it, so hers stays by default in Bartek's copy.
    let shared = bartek.clone();
    let (mut a2, mut b2) = (as_person(&shared, "Ania"), shared.clone());
    a2.modifiers[0].amount = 5.0;
    b2.modifiers[0].amount = 7.0;
    let r = merge_from(&shared, &a2, "Ania", &mut b2, &HashMap::new());
    assert_eq!((r.conflicts[0].default, b2.modifiers[0].amount), (Choice::Theirs, 5.0));
}

#[test]
fn what_was_there_when_team_work_started_has_no_author() {
    let mut w = world();
    let mid = w.new_modifier_id();
    w.modifiers.push(crate::world::TerrainModifier { id: mid, name: "old".into(), enabled: true, x: 0.0, z: 0.0, yaw: 0.0, shape: crate::world::ModShape::Circle { radius: 1.0 }, mode: crate::world::ModMode::Offset, target: None, amount: 1.0, falloff: 1.0, attached: None, follow: false });
    let w = as_person(&w, "Ania");
    assert_eq!(w.author(mid), "");
    let d = tempfile::tempdir().unwrap();
    project::save(&w, d.path(), SaveParts::ALL).unwrap();
    assert_eq!(project::load(d.path()).unwrap().authors, w.authors);
}

#[test]
fn clone_strokes_of_both_in_one_modifier_are_kept() {
    let mut base = world();
    base.satellite = Some(RgbImage::new(512, 512, [10, 10, 10]));
    let id = base.sat.add(SatKind::Clone, "clone".into());
    let base = as_person(&base, "Ania");
    let (mut ania, mut bartek) = (base.clone(), as_person(&base, "Bartek"));
    // Strokes in different corners of one modifier.
    ania.sat_add_tiles(id, HashMap::from([((0u16, 0u16), Arc::new([200u8, 0, 0, 255].repeat(SAT_TILE * SAT_TILE)))]));
    bartek.sat_add_tiles(id, HashMap::from([((3u16, 3u16), Arc::new([0u8, 0, 200, 255].repeat(SAT_TILE * SAT_TILE)))]));
    let mut mine = bartek.clone();
    let r = merge_from(&base, &ania, "Ania", &mut mine, &HashMap::new());
    assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
    let s = &mine.satellite.as_ref().unwrap().data;
    let last = (511 * 512 + 511) * 3;
    assert_eq!((&s[0..3], &s[last..last + 3]), (&[200u8, 0, 0][..], &[0u8, 0, 200][..]));
    assert_eq!(mine.sat.modifiers[0].tiles.len(), 2);
}

#[test]
fn modifiers_of_the_mask_carry_their_author() {
    let base = as_person(&world(), "Ania");
    let mut ania = base.clone();
    let id = ania.mask_mods.add(crate::maskmod::MaskKind::Paint, "fields".into());
    let mut tile = vec![crate::maskmod::NONE; crate::maskmod::TILE * crate::maskmod::TILE];
    tile[0] = 4;
    ania.mask_replace_tiles(id, HashMap::from([((0u16, 0u16), Arc::new(tile.clone()))]));
    ania.note_authors();
    assert_eq!(ania.mask_mod_author(id), "Ania");
    let mut bartek = as_person(&base, "Bartek");
    merge_from(&base, &ania, "Ania", &mut bartek, &HashMap::new());
    bartek.note_authors();
    assert_eq!(bartek.mask_mod_author(id), "Ania");
    // Both paint the same tile of it: Ania made it, so hers is suggested in Bartek's copy.
    let shared = bartek.clone();
    let (mut a2, mut b2) = (as_person(&shared, "Ania"), shared.clone());
    tile[0] = 6;
    a2.mask_replace_tiles(id, HashMap::from([((0u16, 0u16), Arc::new(tile.clone()))]));
    tile[0] = 7;
    b2.mask_replace_tiles(id, HashMap::from([((0u16, 0u16), Arc::new(tile.clone()))]));
    let r = merge_from(&shared, &a2, "Ania", &mut b2, &HashMap::new());
    assert_eq!(r.conflicts.len(), 1);
    assert_eq!((r.conflicts[0].key, r.conflicts[0].default), (ConflictKey::ModTile("mask_modifiers", id as u64, 0, 0), Choice::Theirs));
    assert_eq!(b2.mask.data[0], 6);
}

#[test]
fn giving_things_to_someone_else_travels_and_undoes() {
    let mut start = world();
    let mid = start.new_modifier_id();
    start.modifiers.push(crate::world::TerrainModifier { id: mid, name: "pad".into(), enabled: true, x: 400.0, z: 400.0, yaw: 0.0, shape: crate::world::ModShape::Circle { radius: 16.0 }, mode: crate::world::ModMode::Offset, target: None, amount: 3.0, falloff: 8.0, attached: None, follow: false });
    let sid = start.mask_mods.add(crate::maskmod::MaskKind::Paint, "fields".into());
    let base = as_person(&start, "Ania");
    let mut ania = base.clone();
    // Only the authors change.
    let key = crate::world::MASK_MOD_AUTHOR | sid as u64;
    let before = ania.set_author(mid, "Bartek");
    ania.set_author(key, "Bartek");
    let mut bartek = as_person(&base, "Bartek");
    // Bartek meanwhile edits the modifier: the new author does not clash with that.
    bartek.modifiers[0].amount = 9.0;
    let r = merge_from(&base, &ania, "Ania", &mut bartek, &HashMap::new());
    assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
    assert_eq!((bartek.author(mid), bartek.mask_mod_author(sid), bartek.modifiers[0].amount), ("Bartek", "Bartek", 9.0));
    assert!(r.taken.other.contains(&"authors".to_string()));
    // Undo puts the authors back.
    let mut h = crate::edit::History::default();
    h.push("give", crate::edit::Change::Authors(before));
    h.undo(&mut ania);
    assert_eq!(ania.author(mid), "");
}

#[test]
fn order_patches_follows_dependencies_even_with_skewed_clocks() {
    let make = |base: u64, result: u64, time: &str| {
        (
            PathBuf::from(format!("{result}.dzpatch")),
            PatchHeader { format: FORMAT, base, result, author: format!("u{result}"), time: time.into(), map_id: "Team".into(), summary: Summary::default() },
        )
    };
    // Patch 2 depends on patch 1, even though its clock is earlier.
    // Patch 3 is independent of patch 1 and oldest, so it goes first.
    // Patch 99 starts from an unknown version and cannot be merged yet.
    let list = vec![
        make(1, 2, "2026-11-13_17-00-00"),
        make(10, 1, "2026-11-13_18-00-00"),
        make(10, 3, "2026-11-13_16-00-00"),
        make(777, 99, "2026-11-13_15-00-00"),
    ];
    let ordered = order_patches(list, |id| id == 10);
    let ready: Vec<u64> = ordered.ready.iter().map(|(_, h)| h.result).collect();
    let missing: Vec<u64> = ordered.missing_base.iter().map(|(_, h)| h.result).collect();
    assert_eq!(ready, vec![3, 1, 2]);
    assert_eq!(missing, vec![99]);
}

#[test]
fn batch_merge_handles_many_parallel_patches_and_single_backup() {
    let d = tempfile::tempdir().unwrap();
    let folder = d.path().join("team");
    std::fs::create_dir_all(&folder).unwrap();
    let p_main = d.path().join("main");
    let mut start_world = world();
    start_world.satellite = Some(RgbImage::new(200, 200, [10, 20, 30]));
    project::save(&start_world, &p_main, SaveParts::ALL).unwrap();
    start(&p_main, &start_world, &folder.to_string_lossy()).unwrap();
    let full = send_full(&p_main, "Team", "2026-11-13_08-00-00").unwrap();

    // 6 teammates work from the same base (more than the old KEEP_VERSIONS = 4 limit)
    // and each edits a distinct terrain cell and satellite pixel.
    for i in 0..6usize {
        let p = d.path().join(format!("p{i}"));
        take_full(&full, &p).unwrap();
        let mut w = project::load(&p).unwrap();
        w.base.set(5 + i * 10, 5, 20.0 + i as f32);
        w.satellite.as_mut().unwrap().data[i * 3] = 100 + i as u8;
        project::save(&w, &p, SaveParts::ALL).unwrap();
        send(&p, &w, &format!("User{i}"), &format!("2026-11-13_18-0{i}-00")).unwrap();
    }

    // Main copy merges all 6 patches in one batch.
    let inc = incoming_ordered(&p_main, "Team");
    assert_eq!(inc.ready.len(), 6);
    assert!(inc.missing_base.is_empty());
    let files: Vec<PathBuf> = inc.ready.into_iter().map(|(f, _)| f).collect();
    let mut batch = MergeBatch::start(&p_main, files).unwrap();
    assert!(matches!(batch.advance().unwrap(), BatchStep::Done));
    let res = batch.commit("2026-11-13_19-00-00").unwrap();
    assert_eq!(res.patches.len(), 6);
    assert_eq!(res.conflicts_decided, 0);
    assert!(incoming_ordered(&p_main, "Team").ready.is_empty());

    let merged = project::load(&p_main).unwrap();
    let sat = &merged.satellite.as_ref().unwrap().data;
    for i in 0..6usize {
        assert_eq!(merged.base.at(5 + i * 10, 5), 20.0 + i as f32);
        assert_eq!(sat[i * 3], 100 + i as u8);
    }
    // Exactly one backup was created for the entire batch.
    let backups: Vec<_> = std::fs::read_dir(p_main.join(TEAM_DIR).join("before-merge")).unwrap().flatten().collect();
    assert_eq!(backups.len(), 1);
}

#[test]
fn batch_merge_chains_pauses_on_conflicts_and_cancel_leaves_disk_untouched() {
    let d = tempfile::tempdir().unwrap();
    let folder = d.path().join("team");
    std::fs::create_dir_all(&folder).unwrap();
    let (pa, pb, pc) = (d.path().join("ania"), d.path().join("bartek"), d.path().join("celina"));
    let start_world = world();
    project::save(&start_world, &pa, SaveParts::ALL).unwrap();
    start(&pa, &start_world, &folder.to_string_lossy()).unwrap();
    let full = send_full(&pa, "Team", "2026-11-13_08-00-00").unwrap();
    take_full(&full, &pb).unwrap();
    take_full(&full, &pc).unwrap();

    // Ania edits cell (5, 5) and sends P1 (V0 -> V1).
    let mut ania = project::load(&pa).unwrap();
    ania.base.set(5, 5, 25.0);
    project::save(&ania, &pa, SaveParts::ALL).unwrap();
    send(&pa, &ania, "Ania", "2026-11-13_18-00-00").unwrap();

    // Bartek merges P1, then moves object at x=100 to x=150 and sends P2 (V1 -> V2) with an earlier clock!
    let list_b = incoming_ordered(&pb, "Team");
    assert_eq!(list_b.ready.len(), 1);
    let (prep, _) = prepare(&pb, &list_b.ready[0].0).unwrap();
    finish(&pb, prep, &HashMap::new(), "2026-11-13_18-05-00").unwrap();
    let mut bartek = project::load(&pb).unwrap();
    let oid = id_at(&bartek, 100.0);
    let mut obj = *bartek.objects.get(oid).unwrap();
    obj.x = 150.0;
    bartek.objects.update(oid, obj);
    project::save(&bartek, &pb, SaveParts::ALL).unwrap();
    send(&pb, &bartek, "Bartek", "2026-11-13_17-30-00").unwrap();

    // Celina moves the same object to x=120 -> will clash with Bartek's P2.
    let mut celina = project::load(&pc).unwrap();
    let oid_c = id_at(&celina, 100.0);
    let mut obj_c = *celina.objects.get(oid_c).unwrap();
    obj_c.x = 120.0;
    celina.objects.update(oid_c, obj_c);
    project::save(&celina, &pc, SaveParts::ALL).unwrap();

    // Celina's incoming_ordered puts Ania's P1 before Bartek's P2 despite Bartek's earlier clock.
    let inc = incoming_ordered(&pc, "Team");
    assert_eq!(inc.ready.len(), 2);
    assert_eq!(inc.ready[0].1.author, "Ania");
    assert_eq!(inc.ready[1].1.author, "Bartek");
    let p1_result = inc.ready[0].1.result;
    let files: Vec<PathBuf> = inc.ready.into_iter().map(|(f, _)| f).collect();

    // Cancelling on the conflict leaves Celina's project and `.team/versions/` on disk unchanged.
    let mut batch = MergeBatch::start(&pc, files.clone()).unwrap();
    let BatchStep::Conflicts(c) = batch.advance().unwrap() else { panic!("expected conflict on Bartek's patch") };
    assert_eq!((c.index, c.total, c.header.author.as_str()), (1, 2, "Bartek"));
    assert_eq!(c.merged.conflicts.len(), 1);
    batch.cancel();
    assert!(!has_version(&pc, p1_result), "cancelled batch must not publish intermediate versions");
    let still = project::load(&pc).unwrap();
    assert_eq!(still.base.at(5, 5), 10.0);
    assert_eq!(still.objects.get(id_at(&still, 120.0)).unwrap().x, 120.0);

    // Now resolve the conflict taking Bartek's version and commit.
    let mut batch = MergeBatch::start(&pc, files).unwrap();
    let BatchStep::Conflicts(c) = batch.advance().unwrap() else { panic!("expected conflict") };
    let mut choices = HashMap::new();
    choices.insert(c.merged.conflicts[0].key, Choice::Theirs);
    batch.resolve(&choices).unwrap();
    assert!(matches!(batch.advance().unwrap(), BatchStep::Done));
    let res = batch.commit("2026-11-13_19-00-00").unwrap();
    assert_eq!((res.patches.len(), res.conflicts_decided), (2, 1));

    let final_c = project::load(&pc).unwrap();
    assert_eq!(final_c.base.at(5, 5), 25.0);
    assert_eq!(final_c.objects.get(id_at(&final_c, 150.0)).unwrap().x, 150.0);
    assert!(incoming_ordered(&pc, "Team").ready.is_empty());
}

#[test]
fn inspect_diff_reports_changed_tiles_and_objects() {
    let dir = tempfile::tempdir().unwrap();
    let (pa, pb, folder) = (dir.path().join("a"), dir.path().join("b"), dir.path().join("shared"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut start_world = world();
    // Place two known objects so one can be moved and one removed.
    let m = start_world.objects.intern("dz\\structures\\house.p3d");
    start_world.objects.insert(Obj { x: 100.0, z: 200.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
    start_world.objects.insert(Obj { x: 300.0, z: 400.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
    project::save(&start_world, &pa, SaveParts::ALL).unwrap();
    start(&pa, &start_world, &folder.to_string_lossy()).unwrap();
    let full = send_full(&pa, "Team", "2026-11-14_08-00-00").unwrap();
    take_full(&full, &pb).unwrap();

    // Ania edits height, mask, moves one object, deletes one, and adds a new one.
    let mut ania = project::load(&pa).unwrap();
    ania.base.set(5, 5, 30.0);
    let mw = ania.mask.width;
    ania.mask.data[2 * mw + 2] = 1;
    let move_id = ania.objects.iter().find(|(_, o)| o.x == 100.0 && o.z == 200.0).unwrap().0;
    let mut moved = *ania.objects.get(move_id).unwrap();
    moved.x = 125.0;
    ania.objects.update(move_id, moved);
    let del_id = ania.objects.iter().find(|(_, o)| o.x == 300.0 && o.z == 400.0).unwrap().0;
    ania.objects.remove(del_id);
    let m2 = ania.objects.intern("dz\\structures\\shed.p3d");
    ania.objects.insert(Obj { x: 500.0, z: 600.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m2, flags: 0 });
    project::save(&ania, &pa, SaveParts::ALL).unwrap();
    let (patch_file, _) = send(&pa, &ania, "Ania", "2026-11-14_09-00-00").unwrap();

    // Bartek inspects Ania's patch against his current world.
    let bartek = project::load(&pb).unwrap();
    let diff = inspect_diff(&patch_file, &bartek).unwrap();
    assert!(!diff.is_empty());
    assert_eq!(diff.author, "Ania");
    assert_eq!(diff.height_tiles.len(), 1);
    assert_eq!(diff.mask_tiles.len(), 1);
    assert_eq!(diff.objects_added, vec![[500.0, 600.0]]);
    assert_eq!(diff.objects_changed, vec![[125.0, 200.0]]);
    assert_eq!(diff.objects_removed, vec![[300.0, 400.0]]);
    let b = diff.bounds.expect("bounds");
    assert!(b[0] <= 125.0 && b[2] >= 500.0 && b[1] <= 200.0 && b[3] >= 600.0, "{b:?}");
}

#[test]
fn pictures_of_road_markings_go_with_the_patch() {
    let mut base = world();
    let a = base.road_net.add_node([100.0, 100.0]);
    let b = base.road_net.add_node([160.0, 100.0]);
    base.road_net.connect(a, b, "asf2");
    // Ania paints a picture of her own on the road; Bartek has not got it.
    let mut ania = base.clone();
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("logo.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([250, 250, 250, 255])).save(&file).unwrap();
    let kind = crate::pictures::import(&mut ania.pictures, &file).unwrap();
    ania.road_net.edges[0].marks.push(crate::road_net::RoadMark { kind: kind.clone(), along: 30.0, across: 0.0, angle: 0.0, width: 2.0, length: 2.0 });
    let mut bartek = base.clone();
    let r = merge_into(&base, &ania, &mut bartek, &HashMap::new());
    assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
    assert_eq!(bartek.road_net.edges[0].marks[0].kind, kind);
    let name = crate::pictures::name_in(&kind).unwrap();
    assert_eq!(bartek.pictures.get(name), ania.pictures.get(name));
    // Sent again from a base that has it, it is not carried a second time.
    let p = diff(&ania, None, &ania, None, header()).unwrap();
    assert!(p.body.pictures.is_empty());
}

/// A map with a generated road of two parts from 100 to 500 m, and one apart from it.
fn with_roads() -> World {
    let mut w = world();
    let n: Vec<u64> = [100.0, 300.0, 500.0].iter().map(|x| w.road_net.add_node([*x, 100.0])).collect();
    w.road_net.connect(n[0], n[1], "asf2");
    w.road_net.connect(n[1], n[2], "asf2");
    let (a, b) = (w.road_net.add_node([100.0, 800.0]), w.road_net.add_node([500.0, 800.0]));
    w.road_net.connect(a, b, "grav");
    w
}
fn copies(base: &World) -> (World, World) {
    let (mut ania, mut bartek) = (base.clone(), base.clone());
    ania.set_team_me("Ania".into());
    bartek.set_team_me("Bartek".into());
    ania.note_authors();
    bartek.note_authors();
    (ania, bartek)
}
/// Joins a side road to road `edge` at `at`.
fn side_road(w: &mut World, edge: u64, at: [f32; 2], to: [f32; 2]) -> u64 {
    let n = w.road_net.split_edge(edge, at).unwrap();
    let end = w.road_net.add_node(to);
    w.road_net.connect(n, end, "mud").unwrap();
    n
}
fn sound(net: &crate::road_net::RoadNet) {
    let ids: HashSet<u64> = net.nodes.iter().map(|n| n.id).chain(net.edges.iter().map(|e| e.id)).collect();
    assert_eq!(ids.len(), net.nodes.len() + net.edges.len(), "ids are all different");
    assert!(net.edges.iter().all(|e| net.node(e.a).is_some() && net.node(e.b).is_some() && e.a != e.b));
}

#[test]
fn generated_roads_of_both_are_kept() {
    let base = with_roads();
    let (mut ania, mut bartek) = copies(&base);
    for (w, z) in [(&mut ania, 300.0), (&mut bartek, 500.0)] {
        let (a, b) = (w.road_net.add_node([100.0, z]), w.road_net.add_node([400.0, z]));
        w.road_net.connect(a, b, "asf1");
        w.note_authors();
    }
    // One changes the type of a road, the other paints on it.
    let road = base.road_net.edges[0].id;
    ania.road_net.edges[0].family = "asf3".into();
    let arrow = crate::road_net::RoadMark { kind: "arrow_straight".into(), along: 30.0, across: 0.0, angle: 0.0, width: 2.0, length: 2.0 };
    bartek.road_net.edges[0].marks.push(arrow.clone());
    let r = merge_into(&base, &ania, &mut bartek, &HashMap::new());
    assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
    sound(&bartek.road_net);
    assert_eq!(bartek.road_net.edges.len(), 5);
    let e = bartek.road_net.edge(road).unwrap();
    assert_eq!((e.family.as_str(), e.marks.as_slice()), ("asf3", &[arrow][..]));
    let of = |z: f32| bartek.road_net.edges.iter().find(|e| bartek.road_net.node(e.a).unwrap().pos[1] == z).map(|e| bartek.net_road_author(e.id)).unwrap();
    assert_eq!((of(300.0), of(500.0), of(800.0)), ("Ania", "Bartek", ""));
    // What comes back to Ania makes both the same, with nothing more to send.
    let shared = ania.clone();
    merge_into(&shared, &bartek, &mut ania, &HashMap::new());
    assert_eq!(roads::plain(&ania.road_net), roads::plain(&bartek.road_net));
    assert!(diff(&bartek, None, &ania, None, header()).unwrap().body.parts.is_empty());
}

#[test]
fn both_can_join_a_side_road_to_one_generated_road() {
    let base = with_roads();
    let road = base.road_net.edges[0].id;
    for (x, y) in [(150.0, 220.0), (220.0, 150.0)] {
        let (mut ania, mut bartek) = copies(&base);
        let a = side_road(&mut ania, road, [x, 100.0], [x, 200.0]);
        let b = side_road(&mut bartek, road, [y, 100.0], [y, 20.0]);
        let r = merge_into(&base, &ania, &mut bartek, &HashMap::new());
        assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
        sound(&bartek.road_net);
        assert_eq!((bartek.road_net.degree(a), bartek.road_net.degree(b)), (3, 3));
        // The road still runs through, one part after another, with nothing laid twice.
        let mut along: Vec<[f32; 2]> = bartek.road_net.edges.iter().filter(|e| e.family == "asf2").map(|e| [bartek.road_net.node(e.a).unwrap().pos[0], bartek.road_net.node(e.b).unwrap().pos[0]]).collect();
        along.sort_by(|p, q| p[0].total_cmp(&q[0]));
        assert_eq!(along, [[100.0, 150.0], [150.0, 220.0], [220.0, 300.0], [300.0, 500.0]]);
        let shared = ania.clone();
        merge_into(&shared, &bartek, &mut ania, &HashMap::new());
        assert_eq!(roads::plain(&ania.road_net), roads::plain(&bartek.road_net));
    }
}

#[test]
fn a_generated_road_changed_by_both_is_one_question() {
    let base = with_roads();
    let (mut ania, mut bartek) = copies(&base);
    ania.road_net.edges[..2].iter_mut().for_each(|e| e.family = "asf3".into());
    bartek.road_net.edges[..2].iter_mut().for_each(|e| e.family = "city".into());
    let mut mine = bartek.clone();
    let r = merge_into(&base, &ania, &mut mine, &HashMap::new());
    assert_eq!(r.conflicts.len(), 1, "{:?}", r.conflicts);
    assert!(mine.road_net.edges[..2].iter().all(|e| e.family == "city"));
    let mut mine = bartek.clone();
    merge_into(&base, &ania, &mut mine, &HashMap::from([(r.conflicts[0].key, Choice::Theirs)]));
    assert!(mine.road_net.edges[..2].iter().all(|e| e.family == "asf3"));
    // Deleted by one, changed by the other: all of it stays or goes.
    let mut gone = base.clone();
    let parts: Vec<u64> = base.road_net.edges[..2].iter().map(|e| e.id).collect();
    parts.iter().for_each(|e| gone.road_net.remove_edge(*e));
    let mut changed = base.clone();
    changed.road_net.edges[0].family = "city".into();
    for (theirs, mine, kind) in [(&gone, &changed, ConflictKind::DeletedThere), (&changed, &gone, ConflictKind::DeletedHere)] {
        let r = merge_into(&base, theirs, &mut mine.clone(), &HashMap::new());
        assert_eq!(r.conflicts.iter().map(|c| c.kind).collect::<Vec<_>>(), [kind]);
        for pick in [Choice::Mine, Choice::Theirs] {
            let mut m = mine.clone();
            merge_into(&base, theirs, &mut m, &HashMap::from([(r.conflicts[0].key, pick)]));
            let stays = (pick == Choice::Mine) == (kind == ConflictKind::DeletedThere);
            assert_eq!(m.road_net.edges.len(), if stays { 3 } else { 1 });
            sound(&m.road_net);
        }
    }
}

#[test]
fn a_side_road_stays_when_the_other_person_deletes_its_road() {
    let base = with_roads();
    let (mut ania, mut bartek) = copies(&base);
    let road = base.road_net.edges[2].id;
    ania.road_net.remove_edge(road);
    let n = side_road(&mut bartek, road, [300.0, 800.0], [300.0, 900.0]);
    let r = merge_into(&base, &ania, &mut bartek.clone(), &HashMap::new());
    assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
    merge_into(&base, &ania, &mut bartek, &HashMap::new());
    sound(&bartek.road_net);
    assert_eq!((bartek.road_net.degree(n), bartek.road_net.edges.len()), (1, 3));
}

#[test]
fn generated_roads_of_others_are_known() {
    let mut base = with_roads();
    base.set_team_me("Ania".into());
    base.note_authors();
    let (a, b) = (base.road_net.add_node([700.0, 100.0]), base.road_net.add_node([700.0, 500.0]));
    let road = base.road_net.connect(a, b, "asf1").unwrap();
    base.note_authors();
    let mut w = base.clone();
    w.set_team_me("Bartek".into());
    // Joining a side road to it changes nothing of hers, and both halves stay hers.
    side_road(&mut w, road, [700.0, 300.0], [800.0, 300.0]);
    w.note_authors();
    assert_eq!(foreign_in(&crate::edit::Change::RoadNet(base.road_net.clone()), &w), []);
    let mut who: Vec<&str> = w.road_net.edges[3..].iter().map(|e| w.net_road_author(e.id)).collect();
    who.sort();
    assert_eq!(who, ["Ania", "Ania", "Bartek"]);
    let before = w.road_net.clone();
    w.road_net.remove_edge(road);
    let f = foreign_in(&crate::edit::Change::RoadNet(before), &w);
    assert_eq!(f.iter().map(|f| (f.owner.as_str(), f.removed)).collect::<Vec<_>>(), [("Ania", true)]);
}
