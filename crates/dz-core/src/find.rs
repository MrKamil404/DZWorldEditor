//! Finding objects of the map by what they are and where they stand: the model, the layer, who
//! placed them, the ground under them and how they are turned and sized.
//!
//! The pieces of roads are never found, as they move and go only with their road, and neither is
//! what the tools may not change (hidden or locked layers, layers of others in team work).
use crate::analysis::{Conditions, TerrainMaps};
use crate::model_info::ModelDb;
use crate::noise::Perlin;
use crate::objects::{Obj, ObjectStore};
use crate::world::World;
use rayon::prelude::*;
use std::collections::HashSet;

/// Who put an object on the map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlacedBy {
    #[default]
    Anyone,
    /// Placed by hand or imported.
    Hand,
    Generator,
}

/// What the objects looked for are like. Whatever is left empty fits every object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectQuery {
    /// Words of the model path; see [`TextFilter`].
    pub text: String,
    pub layer: Option<u16>,
    pub placed_by: PlacedBy,
    /// The ground at the origin of the object.
    pub ground: Conditions,
    /// Metres between the ground and the bottom of the object; below 0 it is sunk in.
    pub over_ground: Option<[f32; 2]>,
    pub scale: Option<[f32; 2]>,
    /// How far the object leans from upright, in degrees.
    pub tilt: Option<[f32; 2]>,
}

impl ObjectQuery {
    /// Fits every object.
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.layer.is_none() && self.placed_by == PlacedBy::Anyone && self.ground.is_empty() && self.over_ground.is_none() && self.scale.is_none() && self.tilt.is_none()
    }
}

/// Text to look for, as typed: every word must be there, a word after a minus must not, and a
/// comma stands between alternatives. `wreck -boat, barrel` finds wrecks other than boats, and
/// barrels.
pub struct TextFilter(Vec<(Vec<String>, Vec<String>)>);

impl TextFilter {
    pub fn new(text: &str) -> Self {
        let text = text.to_lowercase().replace('/', "\\");
        Self(text.split(',').filter_map(|part| {
            let (without, with): (Vec<&str>, Vec<&str>) = part.split_whitespace().partition(|w| w.starts_with('-'));
            let without: Vec<String> = without.iter().map(|w| w[1..].to_string()).filter(|w| !w.is_empty()).collect();
            (!with.is_empty() || !without.is_empty()).then(|| (with.iter().map(|w| w.to_string()).collect(), without))
        }).collect())
    }
    pub fn fits(&self, text: &str) -> bool {
        if self.0.is_empty() {
            return true;
        }
        let text = text.to_lowercase();
        self.0.iter().any(|(with, without)| with.iter().all(|w| text.contains(w)) && !without.iter().any(|w| text.contains(w)))
    }
}

/// How far an object leans from upright, in degrees.
pub fn tilt(o: &Obj) -> f32 {
    (o.pitch.to_radians().cos() * o.roll.to_radians().cos()).clamp(-1.0, 1.0).acos().to_degrees()
}

/// The objects that fit the query, inside one of the outlines `areas` when there are any.
/// `maps` hold what the conditions on the ground need.
pub fn find(w: &World, q: &ObjectQuery, areas: Option<&[Vec<[f32; 2]>]>, db: &ModelDb, maps: &TerrainMaps) -> Vec<u32> {
    let text = TextFilter::new(&q.text);
    let models: Vec<bool> = w.objects.models.iter().map(|m| text.fits(&m.path)).collect();
    // The bottom of each model, read only when it is asked for.
    let infos: Vec<_> = if q.over_ground.is_some() { w.objects.models.par_iter().zip(&models).map(|(m, fits)| if *fits { db.get(&m.path) } else { Default::default() }).collect() } else { Vec::new() };
    let roads: HashSet<u32> = w.routes.iter().flat_map(|r| r.objects.iter().copied()).collect();
    let made: HashSet<u32> = if q.placed_by == PlacedBy::Anyone { HashSet::new() } else { w.generators.iter().flat_map(|g| g.objects.iter().copied()).collect() };
    let boxes: Option<Vec<[f32; 4]>> = areas.map(|a| a.iter().map(|ring| ring.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])).collect());
    let inside = |x: f32, z: f32| match (areas, &boxes) {
        (Some(a), Some(b)) => a.iter().zip(b).any(|(ring, b)| x >= b[0] && z >= b[1] && x <= b[2] && z <= b[3] && crate::shapes::point_in_polygon(ring, x, z)),
        _ => true,
    };
    let within = |r: &Option<[f32; 2]>, v: &dyn Fn() -> f32| r.is_none_or(|r| { let v = v(); v >= r[0] && v <= r[1] });
    let noise = Perlin::new(0);
    let fits = |id: u32, o: &Obj| {
        models[o.model as usize]
            && q.layer.is_none_or(|l| l == o.layer())
            && w.object_interactive(o)
            && !roads.contains(&id)
            && match q.placed_by { PlacedBy::Anyone => true, PlacedBy::Hand => !made.contains(&id), PlacedBy::Generator => made.contains(&id) }
            && within(&q.scale, &|| o.scale)
            && within(&q.tilt, &|| tilt(o))
            && inside(o.x, o.z)
            && within(&q.over_ground, &|| {
                let info = &infos[o.model as usize];
                ObjectStore::origin_y(o, &w.height) + crate::model_info::shown_lift(o, info, &w.height) + info.bottom() * o.scale - w.height.sample(o.x, o.z)
            })
            && q.ground.test(&w.height, maps, &noise, o.x, o.z)
    };
    match &boxes {
        Some(bs) if bs.is_empty() => Vec::new(),
        Some(bs) => {
            let union = bs.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |u, b| [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2]), u[3].max(b[3])]);
            let mut in_box: Vec<(u32, Obj)> = Vec::new();
            w.objects.for_each_in(union[0], union[1], union[2], union[3], |id, o| in_box.push((id, *o)));
            in_box.into_par_iter().filter(|(id, o)| fits(*id, o)).map(|(id, _)| id).collect()
        }
        None => {
            let all: Vec<(u32, &Obj)> = w.objects.iter().collect();
            all.into_par_iter().filter(|(id, o)| fits(*id, o)).map(|(id, _)| id).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{Landmarks, Needs};
    use crate::world::WorldMeta;

    fn put(w: &mut World, model: &str, x: f32, z: f32) -> u32 {
        let model = w.objects.intern(model);
        w.objects.insert(Obj { x, z, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 })
    }
    fn look(w: &World, q: ObjectQuery) -> Vec<u32> {
        find(w, &q, None, &ModelDb::new("missing"), &TerrainMaps::default())
    }

    #[test]
    fn words_alternatives_and_exceptions() {
        let f = TextFilter::new("Wreck -boat, barrel");
        assert!(f.fits(r"dz\structures\wrecks\wreck_uaz.p3d") && f.fits("Barrel_Green.p3d"));
        assert!(!f.fits("wreck_boat1.p3d") && !f.fits("house.p3d"));
        assert!(TextFilter::new("  , ").fits("anything"));
        // A word to leave out on its own takes everything else.
        assert!(TextFilter::new("-house").fits("tree") && !TextFilter::new("-house").fits("house_1"));
        // A minus still being typed leaves nothing out.
        assert!(TextFilter::new("tree -").fits("tree"));
        assert!(TextFilter::new("plants/tree").fits(r"dz\plants\tree\t_x.p3d"));
    }

    #[test]
    fn conditions_are_combined() {
        let mut w = World::new(WorldMeta::new("t", 64, 10.0), 0.0);
        for j in 0..64 { for i in 0..64 { w.base.set(i, j, i as f32 * 10.0); } }
        w.recompose(None);
        let (low, high, rock) = (put(&mut w, "a\\t_spruce.p3d", 100.0, 100.0), put(&mut w, "a\\t_spruce.p3d", 500.0, 100.0), put(&mut w, "a\\rock.p3d", 500.0, 200.0));
        assert_eq!(look(&w, ObjectQuery::default()), vec![low, high, rock]);
        let ground = Conditions { height: Some([400.0, 900.0]), ..Default::default() };
        assert_eq!(look(&w, ObjectQuery { ground: ground.clone(), ..Default::default() }), vec![high, rock]);
        assert_eq!(look(&w, ObjectQuery { text: "spruce".into(), ground, ..Default::default() }), vec![high]);
        let square = vec![vec![[450.0, 150.0], [550.0, 150.0], [550.0, 250.0], [450.0, 250.0]]];
        assert_eq!(find(&w, &ObjectQuery::default(), Some(&square), &ModelDb::new("missing"), &TerrainMaps::default()), vec![rock]);
        assert!(find(&w, &ObjectQuery::default(), Some(&[]), &ModelDb::new("missing"), &TerrainMaps::default()).is_empty());
    }

    #[test]
    fn objects_near_a_road_are_found() {
        let mut w = World::new(WorldMeta::new("t", 64, 4.0), 5.0);
        let (near, _far) = (put(&mut w, "tree.p3d", 100.0, 103.0), put(&mut w, "tree.p3d", 100.0, 150.0));
        let marks = Landmarks { roads: vec![vec![[0.0, 100.0], [250.0, 100.0]]], ..Default::default() };
        let maps = TerrainMaps::new(&w, &marks, Needs { roads: true, ..Default::default() }, 20.0);
        let q = ObjectQuery { ground: Conditions { road_dist: Some([0.0, 6.0]), ..Default::default() }, ..Default::default() };
        assert_eq!(find(&w, &q, None, &ModelDb::new("missing"), &maps), vec![near]);
    }

    #[test]
    fn size_lean_height_layer_and_maker() {
        let mut w = World::new(WorldMeta::new("t", 64, 10.0), 50.0);
        let ids: Vec<u32> = (0..4).map(|i| put(&mut w, "crate.p3d", 100.0 + i as f32 * 20.0, 100.0)).collect();
        let edit = |w: &mut World, id: u32, f: &dyn Fn(&mut Obj)| { let mut o = *w.objects.get(id).unwrap(); f(&mut o); w.objects.update(id, o); };
        edit(&mut w, ids[0], &|o| o.scale = 2.0);
        edit(&mut w, ids[1], &|o| o.pitch = 30.0);
        edit(&mut w, ids[2], &|o| o.elevation = 3.0);
        assert_eq!(look(&w, ObjectQuery { scale: Some([1.5, 3.0]), ..Default::default() }), vec![ids[0]]);
        assert_eq!(look(&w, ObjectQuery { tilt: Some([20.0, 90.0]), ..Default::default() }), vec![ids[1]]);
        assert_eq!(look(&w, ObjectQuery { over_ground: Some([0.5, 100.0]), ..Default::default() }), vec![ids[2]]);
        w.generators.push(crate::library::GeneratorInstance { id: 1, name: String::new(), kind: crate::library::GeneratorKind::Forest(Default::default()), target: crate::library::GenTarget::Map, objects: vec![ids[3]], modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None });
        assert_eq!(look(&w, ObjectQuery { placed_by: PlacedBy::Generator, ..Default::default() }), vec![ids[3]]);
        assert_eq!(look(&w, ObjectQuery { placed_by: PlacedBy::Hand, ..Default::default() }), ids[..3].to_vec());
        // What tools may not touch is not found.
        w.object_layers[0].editable = false;
        assert!(look(&w, ObjectQuery::default()).is_empty());
    }
}
