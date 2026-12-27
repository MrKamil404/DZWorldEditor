//! Putting the finished roads on the map in place of those the generator made before.
use super::{build::Made, RoadClass, RoadsGen};
use crate::edit::Change;
use crate::library::RemovedObject;
use crate::objects::Obj;
use crate::owned::{clear, own, put_roads, widen, Bank, Moved};
use crate::road_net::RoadStyle;
use crate::terrain::Rect;
use crate::world::{RoadGrading, World};
use std::collections::{HashMap, HashSet};

/// How much ground beside a road of game parts is level, in cells of the terrain: a slope that
/// began nearer would come through the edge of the road.
const SHOULDER: f32 = 1.2;
/// Whole width of the level ground under a road at least, in metres, as for roads drawn by hand.
pub(super) const LEVEL: f32 = 12.0;
/// Metres of level ground beside a road of game parts of this width.
pub(super) fn shoulder(cell: f32, width: f32) -> f32 {
    (cell * SHOULDER).max((LEVEL - width - 1.0) * 0.5).max(1.0)
}

/// How the ground beside a road of game parts is levelled.
pub(super) fn bank(cell: f32, width: f32) -> Bank {
    Bank { grading: RoadGrading { shoulder: shoulder(cell, width), max_bank: 25.0, ..Default::default() }, falloff: 10.0 }
}

/// Metres beside a road nothing may grow.
const CLEAR: f32 = 1.5;

/// What [`put`] changed.
#[derive(Default)]
pub struct Put {
    /// In the order they undo.
    pub changes: Vec<Change>,
    /// The ground that changed its height.
    pub area: Option<Rect>,
}

/// Puts `made` on the map as what generator `id` made. The ground under the generated roads is
/// worked out as well.
pub fn put(w: &mut World, id: u64, g: &RoadsGen, made: Made) -> Put {
    let before = (w.generators.clone(), w.modifiers.clone(), w.routes.clone(), w.road_net.clone());
    let layer = own(w, id).objects.first().and_then(|i| w.objects.get(*i)).map(|o| o.layer()).unwrap_or_else(|| w.target_layer());
    let mut change: Vec<Moved> = Vec::new();
    let mut area = clear(w, id, &mut change);
    let models: Vec<u32> = made.models.iter().map(|m| w.objects.intern(m)).collect();

    // Roads that were there may be cut in two where a new one joins them: both parts stay theirs.
    let there: HashSet<u64> = w.road_net.edges.iter().map(|e| e.id).collect();
    let mut lines: Vec<(Vec<[f32; 2]>, f32)> = Vec::new();
    // What was worked out in the background holds as long as the other roads are as they were.
    let same = w.road_net == made.nets.0;
    let raised: Vec<_> = made.nets.1.nodes.iter().filter(|n| !same && (n.raise != 0.0 || n.held.is_some())).map(|n| (n.pos, n.raise, n.held)).collect();
    if same {
        w.road_net = made.nets.1;
    }
    for r in made.net {
        let half = RoadStyle::builtin(&r.family).width * 0.5 + CLEAR + r.motorway.as_ref().map_or(0.0, |m| (m.strip + RoadStyle::builtin(&r.family).width) * 0.5);
        // What grows on the hill over a tunnel stays.
        let mut from = 0;
        for t in &r.path.tunnels {
            lines.push((r.path.points[from..=t[0]].to_vec(), half));
            from = t[1];
        }
        lines.push((r.path.points[from..].to_vec(), half));
        if !same {
            r.lay(&mut w.road_net, g);
        }
    }
    for (p, by, held) in raised {
        if let Some(n) = w.road_net.nearest_node(p, 0.75).and_then(|n| w.road_net.node_mut(n)) {
            (n.raise, n.held) = (by, held);
        }
    }
    let net_roads: Vec<u64> = w.road_net.edges.iter().filter(|e| !there.contains(&e.id) && !e.part_of.is_some_and(|p| there.contains(&p))).map(|e| e.id).collect();
    lines.extend(made.game.iter().map(|r| (r.road.centerline.clone(), r.width * 0.5 + CLEAR)));
    let laid = change.len();
    let cell = w.height.cell;
    let routes = put_roads(w, made.game, &models, layer, |width| bank(cell, width), &mut change, &mut area);

    // What generators and roads own is theirs to take away.
    let mut keep: HashSet<u32> = change[laid..].iter().map(|c| c.0).collect();
    keep.extend(w.generators.iter().flat_map(|g| g.objects.iter().copied()));
    keep.extend(w.routes.iter().flat_map(|r| r.objects.iter().copied()));
    let taken = w.objects.remove_many(&plants(w, &lines, &keep));
    let removed: Vec<RemovedObject> = taken.iter().map(|(_, o)| RemovedObject::new(w.objects.model_path(o), o)).collect();
    // Back and away again in one run is no change at all.
    let mut fresh: HashSet<u32> = change.iter().filter(|c| c.1.is_none() && !keep.contains(&c.0)).map(|c| c.0).collect();
    let again: HashSet<u32> = taken.iter().map(|(i, _)| *i).filter(|i| fresh.remove(i)).collect();
    change.retain(|c| c.1.is_some() || !again.contains(&c.0));
    change.extend(taken.into_iter().filter(|(i, _)| !again.contains(i)).map(|(i, o)| (i, Some(o), None)));
    if let Some(x) = w.generators.iter_mut().find(|x| x.id == id) {
        (x.routes, x.net_roads, x.removed) = (routes.clone(), net_roads, removed);
    }
    if area.is_some() {
        w.recompose(area);
    }
    let beds = w.lay_road_beds();
    widen(&mut area, beds);
    // The barriers of motorways of game parts stand on the finished ground.
    for k in 0..w.routes.len() {
        if w.routes[k].motorway.is_none() || !routes.contains(&w.routes[k].id) {
            continue;
        }
        let barriers: Vec<Obj> = crate::road_net::motorway::route_barriers(w, &w.routes[k]).into_iter().map(|(path, mut o)| { o.model = w.objects.intern(&path); o.set_layer(layer); o }).collect();
        let count = barriers.len();
        for (i, o) in w.objects.insert_many(barriers, count) {
            w.routes[k].objects.push(i);
            change.push((i, None, Some(o)));
        }
    }
    let mut changes = vec![Change::Objects(change), Change::Generators(before.0), Change::Routes(before.2)];
    if w.road_net != before.3 {
        changes.push(Change::RoadNet(before.3));
    }
    if area.is_some() {
        changes.push(Change::Modifiers(before.1));
    }
    Put { changes, area }
}

/// The plants that stand on `lines`, each with how far from its middle nothing may grow.
fn plants(w: &World, lines: &[(Vec<[f32; 2]>, f32)], keep: &HashSet<u32>) -> Vec<u32> {
    let mut known: HashMap<u32, bool> = HashMap::new();
    let mut out: HashSet<u32> = HashSet::new();
    for (line, r) in lines {
        for s in line.windows(2) {
            let (a, b) = (s[0], s[1]);
            w.objects.for_each_in(a[0].min(b[0]) - r, a[1].min(b[1]) - r, a[0].max(b[0]) + r, a[1].max(b[1]) + r, |i, o| {
                if o.flags & crate::objects::FLAG_LOCKED == 0 && !keep.contains(&i) && crate::footprint::to_segment([o.x, o.z], a, b).0 < *r && *known.entry(o.model).or_insert_with(|| crate::check::is_plant(w.objects.model_path(o))) {
                    out.insert(i);
                }
            });
        }
    }
    let mut out: Vec<u32> = out.into_iter().collect();
    out.sort_unstable();
    out
}

/// Kilometres of roads of each class that generator `id` has on the map.
pub fn lengths(w: &World, g: &RoadsGen, id: u64) -> [f32; 4] {
    let own = own(w, id);
    let mut out = [0.0; 4];
    let long = |l: &[[f32; 2]]| l.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f32>() / 1000.0;
    let class = |family: &str| RoadClass::ROADS.into_iter().find(|c| g.kind(*c).family == family);
    for r in w.routes.iter().filter(|r| own.routes.contains(&r.id)) {
        let of = if r.motorway.is_some() { Some(RoadClass::Motorway) } else { class(&r.family) };
        if let Some(c) = of { out[c as usize] += long(&r.centerline); }
    }
    for e in w.road_net.edges.iter().filter(|e| own.net_roads.contains(&e.id)) {
        let (Some(a), Some(b), Some(c)) = (w.road_net.node(e.a), w.road_net.node(e.b), class(&e.family).or(e.motorway.as_ref().map(|_| RoadClass::Motorway))) else { continue };
        // A motorway counts once for its two carriageways.
        let (c, share) = if e.motorway.is_some() { (RoadClass::Motorway, 0.5) } else { (c, 1.0) };
        out[c as usize] += long(&[a.pos, b.pos]) * share;
    }
    out
}
