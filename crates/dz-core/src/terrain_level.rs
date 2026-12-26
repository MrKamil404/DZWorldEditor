//! Raising or lowering the whole map.
//!
//! The metres go into the sculpted heights themselves, not into a terrain modifier. Whatever
//! keeps a height of its own over the sea goes along, or roads would cut into the raised ground
//! at their old height and ponds would stay below it: terrain modifiers, objects at a fixed
//! height, shapes with heights, the designed lines of roads, the levels of water and the places
//! of the mission. The sea itself stays where it is.

use crate::edit::Change;
use crate::mission::places::{self, PlaceKind};
use crate::objects::{Obj, FLAG_ABSOLUTE};
use crate::world::{ModShape, TerrainModifier, World};

fn shift_modifier(m: &mut TerrainModifier, by: f32) {
    if let Some(t) = &mut m.target {
        *t += by;
    }
    match &mut m.shape {
        ModShape::Line { heights, channel, .. } => {
            heights.iter_mut().for_each(|h| *h += by);
            if let Some(c) = channel {
                c.level.iter_mut().for_each(|h| *h += by);
            }
        }
        ModShape::Pond { areas, .. } => areas.iter_mut().for_each(|a| a.level += by),
        ModShape::Circle { .. } | ModShape::Rect { .. } | ModShape::Stamp { .. } => {}
    }
}

/// Moves the whole terrain up by `by` metres, or down when it is below 0, with everything that
/// has a height of its own. Hands back the step to undo; `None` when there is nothing to do or
/// the ground belongs to a map of the game.
pub fn shift(w: &mut World, by: f32) -> Option<Change> {
    if by == 0.0 || !by.is_finite() || w.meta.game_map.is_some() {
        return None;
    }
    // The heights first and the objects after the modifiers: a modifier that follows its object
    // takes the height from it again when the step is undone or done again.
    let mut steps = vec![Change::WholeHeight(w.base.data.clone())];
    w.base.data.iter_mut().for_each(|h| *h += by);

    if !w.modifiers.is_empty() {
        steps.push(Change::Modifiers(w.modifiers.clone()));
        w.modifiers.iter_mut().for_each(|m| shift_modifier(m, by));
    }

    let has_heights = |s: &crate::shapes::MapShape| !s.heights.is_empty() || s.spline.as_ref().is_some_and(|s| !s.heights.is_empty());
    if w.shape_layers.iter().flat_map(|l| &l.shapes).any(has_heights) {
        steps.push(Change::Shapes(w.shape_layers.clone()));
        for s in w.shape_layers.iter_mut().flat_map(|l| &mut l.shapes) {
            s.heights.iter_mut().for_each(|h| *h += by);
            if let Some(sp) = &mut s.spline {
                sp.heights.iter_mut().for_each(|h| *h += by);
            }
        }
    }

    if w.routes.iter().any(|r| !r.profile.is_empty() || r.decks.iter().any(|d| !d.free)) {
        steps.push(Change::Routes(w.routes.clone()));
        for r in &mut w.routes {
            r.profile.iter_mut().for_each(|p| p[2] += by);
            r.decks.iter_mut().filter(|d| !d.free).for_each(|d| d.height += by);
        }
    }

    let before = w.generators.clone();
    let mut changed = false;
    for g in &mut w.generators {
        match &mut g.kind {
            crate::library::GeneratorKind::Pond(p) if p.fixed => {
                p.level += by;
                changed = true;
            }
            crate::library::GeneratorKind::Dam(d) if d.fixed => {
                d.crest += by;
                changed = true;
            }
            _ => {}
        }
        for c in &mut g.courses {
            c.level.iter_mut().for_each(|h| *h += by);
            changed = true;
        }
        for o in g.removed.iter_mut().filter(|o| o.flags & FLAG_ABSOLUTE != 0) {
            o.elevation += by;
            changed = true;
        }
    }
    if changed {
        steps.push(Change::Generators(before));
    }

    if !w.ground_parts.is_empty() {
        steps.push(Change::GroundParts(w.ground_parts.clone()));
        w.ground_parts.iter_mut().for_each(|p| p.origin[1] += by as f64);
    }

    let fixed: Vec<(u32, Obj)> = w.objects.iter().filter(|(_, o)| o.flags & FLAG_ABSOLUTE != 0).map(|(id, o)| (id, *o)).collect();
    let mut moved = Vec::with_capacity(fixed.len());
    for (id, o) in fixed {
        let up = Obj { elevation: o.elevation + by, ..o };
        w.objects.update(id, up);
        moved.push((id, Some(o), Some(up)));
    }
    if !moved.is_empty() {
        steps.push(Change::Objects(moved));
    }

    if let Some(m) = w.mission.as_deref_mut() {
        const KINDS: [PlaceKind; 5] = [PlaceKind::EventSpawn, PlaceKind::PlayerSpawn, PlaceKind::EffectArea, PlaceKind::Trigger, PlaceKind::Breadcrumb];
        let mut edits = Vec::new();
        for p in places::collect(m, &KINDS) {
            // 0 stands for no height given: the game puts it on the ground.
            if let Some(y) = p.y.filter(|y| *y != 0.0) {
                edits.extend(places::move_to(m, &p.at, p.x, p.z, Some(y + by)));
            }
        }
        if !edits.is_empty() {
            // The last one is undone first.
            edits.reverse();
            steps.push(Change::Mission(edits));
        }
    }

    w.recompose(None);
    w.lay_road_beds();
    Some(Change::Group(steps))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::History;
    use crate::world::{ModMode, PondArea, WorldMeta};

    fn object(elevation: f32, flags: u32) -> Obj {
        Obj { x: 300.0, z: 300.0, elevation, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags }
    }

    fn modifier(id: u64, shape: ModShape, target: Option<f32>) -> TerrainModifier {
        TerrainModifier { id, name: "m".into(), enabled: true, x: 120.0, z: 120.0, yaw: 0.0, shape, mode: ModMode::Flatten, target, amount: 0.0, falloff: 8.0, attached: None, follow: false }
    }

    /// A hilly map with a levelled pad, a pond, a graded strip and objects of both kinds.
    fn map() -> (World, u32, u32) {
        let mut w = World::new(WorldMeta::new("t", 64, 8.0), 10.0);
        for j in 0..64 {
            for i in 0..64 {
                w.base.set(i, j, 20.0 + (i as f32 * 0.4).sin() * 5.0);
            }
        }
        w.modifiers.push(modifier(1, ModShape::Circle { radius: 30.0 }, Some(25.0)));
        let area = PondArea { points: vec![[300.0, 100.0], [380.0, 100.0], [380.0, 180.0], [300.0, 180.0]], level: 16.0, depth: None, blend: None, bank: None };
        w.modifiers.push(modifier(2, ModShape::Pond { areas: vec![area], depth: 3.0, blend: 8.0, bank: 12.0 }, None));
        w.modifiers.push(modifier(3, ModShape::Line { points: vec![[100.0, 400.0], [400.0, 400.0]], heights: vec![18.0, 22.0], half_width: 5.0, gaps: Vec::new(), bank: None, channel: None }, None));
        let on_ground = w.objects.insert(object(1.0, 0));
        let fixed = w.objects.insert(object(30.0, FLAG_ABSOLUTE));
        // Levels the ground to where its object stands.
        w.modifiers.push(TerrainModifier { x: 300.0, z: 300.0, attached: Some(fixed), follow: true, ..modifier(4, ModShape::Circle { radius: 12.0 }, Some(30.0)) });
        w.recompose(None);
        (w, on_ground, fixed)
    }

    fn close(a: &[f32], b: &[f32], by: f32) {
        for (k, (a, b)) in a.iter().zip(b).enumerate() {
            assert!((a + by - b).abs() < 0.01, "vertex {k}: {a} and {b}");
        }
    }

    #[test]
    fn the_whole_map_moves_with_what_has_a_height_of_its_own() {
        for by in [40.0f32, -12.5] {
            let (mut w, on_ground, fixed) = map();
            let (heights, modifiers) = (w.height.data.clone(), w.modifiers.clone());
            let step = shift(&mut w, by).unwrap();
            close(&heights, &w.height.data, by);
            assert_eq!(w.objects.get(on_ground).unwrap().elevation, 1.0, "on the ground, it goes with it");
            assert_eq!(w.objects.get(fixed).unwrap().elevation, 30.0 + by);
            assert_eq!(w.meta.sea_level, WorldMeta::new("t", 64, 8.0).sea_level, "the sea stays");

            let mut h = History::default();
            h.push("level", step);
            let raised = w.height.data.clone();
            for _ in 0..2 {
                h.undo(&mut w).unwrap();
                close(&heights, &w.height.data, 0.0);
                assert_eq!(w.modifiers, modifiers);
                assert_eq!(w.objects.get(fixed).unwrap().elevation, 30.0);
                h.redo(&mut w).unwrap();
                close(&raised, &w.height.data, 0.0);
                assert_eq!(w.objects.get(fixed).unwrap().elevation, 30.0 + by);
            }
        }
    }

    #[test]
    fn heights_in_the_mission_go_along() {
        let (mut w, ..) = map();
        let mut m = crate::mission::templates::new_mission(&w.meta);
        places::add_json(&mut m, "cfgundergroundtriggers.json", "Triggers", places::trigger(50.0, 12.0, 60.0, [4.0; 3]));
        places::add_json(&mut m, "cfgundergroundtriggers.json", "Triggers", places::trigger(90.0, 0.0, 60.0, [4.0; 3]));
        w.mission = Some(Box::new(m));
        let heights = |w: &World| places::collect(w.mission.as_ref().unwrap(), &[PlaceKind::Trigger]).iter().map(|p| p.y.unwrap()).collect::<Vec<_>>();
        let step = shift(&mut w, 7.0).unwrap();
        assert_eq!(heights(&w), [19.0, 0.0], "0 stands for the ground");
        let mut h = History::default();
        h.push("level", step);
        h.undo(&mut w).unwrap();
        assert_eq!(heights(&w), [12.0, 0.0]);
    }

    #[test]
    fn nothing_to_do_makes_no_step() {
        let (mut w, ..) = map();
        assert!(shift(&mut w, 0.0).is_none() && shift(&mut w, f32::NAN).is_none());
    }
}
