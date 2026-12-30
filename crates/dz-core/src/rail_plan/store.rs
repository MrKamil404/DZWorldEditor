//! Commits built railways, stations and line-side details onto the map with full undo support.
use super::build::MadeRail;
use super::RailwaysGen;
use crate::edit::Change;
use crate::library::RemovedObject;
use crate::owned::{clear, own, put_roads, widen, Bank, Moved};
use crate::road_net::RoadStyle;
use crate::terrain::Rect;
use crate::world::{RoadGrading, World};
use std::collections::{HashMap, HashSet};

const CLEAR: f32 = 2.0;

#[derive(Default)]
pub struct Put {
    pub changes: Vec<Change>,
    pub area: Option<Rect>,
}

/// Replaces what generator `id` made previously with `made`.
pub fn put(w: &mut World, id: u64, g: &RailwaysGen, made: MadeRail) -> Put {
    let before = (
        w.generators.clone(),
        w.modifiers.clone(),
        w.routes.clone(),
        w.road_net.clone(),
    );
    let layer = own(w, id)
        .objects
        .first()
        .and_then(|i| w.objects.get(*i))
        .map(|o| o.layer())
        .unwrap_or_else(|| w.target_layer());
    let mut change: Vec<Moved> = Vec::new();
    let mut area = clear(w, id, &mut change);
    let models: Vec<u32> = made.models.iter().map(|m| w.objects.intern(m)).collect();

    let there: HashSet<u64> = w.road_net.edges.iter().map(|e| e.id).collect();
    let mut lines: Vec<(Vec<[f32; 2]>, f32)> = Vec::new();
    let same = w.road_net == made.nets.0;
    if same {
        w.road_net = made.nets.1;
    }
    for r in &made.net {
        let half = RoadStyle::builtin(&r.family).width * 0.5 + CLEAR;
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
    let net_roads: Vec<u64> = w
        .road_net
        .edges
        .iter()
        .filter(|e| !there.contains(&e.id) && !e.part_of.is_some_and(|p| there.contains(&p)))
        .map(|e| e.id)
        .collect();
    lines.extend(
        made.game
            .iter()
            .map(|r| (r.road.centerline.clone(), r.width * 0.5 + CLEAR)),
    );

    let cell = w.height.cell;
    let bank = |width: f32| Bank {
        grading: RoadGrading {
            shoulder: (cell * 1.2).max((12.0 - width - 1.0) * 0.5).max(1.0),
            max_bank: 25.0,
            ..Default::default()
        },
        falloff: 10.0,
    };
    let laid = change.len();
    let routes = put_roads(w, made.game, &models, layer, bank, &mut change, &mut area);

    // Insert station, platform, warehouse, ramp, signal, pole and crossing objects.
    let mut station_objs: Vec<crate::objects::Obj> = Vec::with_capacity(made.objects.len());
    for (path, mut o) in made.objects {
        o.model = w.objects.intern(&path);
        o.set_layer(layer);
        station_objs.push(o);
    }
    let count = station_objs.len();
    let inserted = w.objects.insert_many(station_objs, count);
    let mut own_objs: Vec<u32> = Vec::with_capacity(inserted.len());
    for (i, o) in inserted {
        own_objs.push(i);
        change.push((i, None, Some(o)));
    }

    // Attach station pad modifiers to the generator's first object so `owned::clear` removes them.
    if let Some(&anchor) = own_objs.first() {
        for mut m in made.pad_modifiers {
            m.attached = Some(anchor);
            widen(&mut area, w.modifier_rect(&m));
            w.modifiers.push(m);
        }
    }

    // Clear trees/bushes along tracks and station zones.
    let mut keep: HashSet<u32> = change[laid..].iter().map(|c| c.0).collect();
    keep.extend(w.generators.iter().flat_map(|g| g.objects.iter().copied()));
    keep.extend(w.routes.iter().flat_map(|r| r.objects.iter().copied()));
    let mut kill = plants(w, &lines, &keep);
    for (c, r) in &made.station_zones {
        w.objects.for_each_in(c[0] - r, c[1] - r, c[0] + r, c[1] + r, |i, o| {
            if o.flags & crate::objects::FLAG_LOCKED == 0
                && !keep.contains(&i)
                && (o.x - c[0]).hypot(o.z - c[1]) < *r
                && crate::check::is_plant(w.objects.model_path(o))
            {
                kill.push(i);
            }
        });
    }
    kill.sort_unstable();
    kill.dedup();
    let taken = w.objects.remove_many(&kill);
    let removed: Vec<RemovedObject> = taken
        .iter()
        .map(|(_, o)| RemovedObject::new(w.objects.model_path(o), o))
        .collect();
    let mut fresh: HashSet<u32> = change
        .iter()
        .filter(|c| c.1.is_none() && !keep.contains(&c.0))
        .map(|c| c.0)
        .collect();
    let again: HashSet<u32> = taken
        .iter()
        .map(|(i, _)| *i)
        .filter(|i| fresh.remove(i))
        .collect();
    change.retain(|c| c.1.is_some() || !again.contains(&c.0));
    change.extend(
        taken
            .into_iter()
            .filter(|(i, _)| !again.contains(i))
            .map(|(i, o)| (i, Some(o), None)),
    );

    if let Some(x) = w.generators.iter_mut().find(|x| x.id == id) {
        x.objects = own_objs;
        x.routes = routes;
        x.net_roads = net_roads;
        x.removed = removed;
    }
    if area.is_some() {
        w.recompose(area);
    }
    let beds = w.lay_road_beds();
    widen(&mut area, beds);

    let mut changes = vec![
        Change::Objects(change),
        Change::Generators(before.0),
        Change::Routes(before.2),
    ];
    if w.road_net != before.3 {
        changes.push(Change::RoadNet(before.3));
    }
    if area.is_some() {
        changes.push(Change::Modifiers(before.1));
    }
    Put { changes, area }
}

fn plants(w: &World, lines: &[(Vec<[f32; 2]>, f32)], keep: &HashSet<u32>) -> Vec<u32> {
    let mut known: HashMap<u32, bool> = HashMap::new();
    let mut out: HashSet<u32> = HashSet::new();
    for (line, r) in lines {
        for s in line.windows(2) {
            let (a, b) = (s[0], s[1]);
            w.objects.for_each_in(
                a[0].min(b[0]) - r,
                a[1].min(b[1]) - r,
                a[0].max(b[0]) + r,
                a[1].max(b[1]) + r,
                |i, o| {
                    if o.flags & crate::objects::FLAG_LOCKED == 0
                        && !keep.contains(&i)
                        && crate::footprint::to_segment([o.x, o.z], a, b).0 < *r
                        && *known
                            .entry(o.model)
                            .or_insert_with(|| crate::check::is_plant(w.objects.model_path(o)))
                    {
                        out.insert(i);
                    }
                },
            );
        }
    }
    out.into_iter().collect()
}

/// Total length in kilometres of railway tracks owned by generator `id`.
pub fn lengths(w: &World, id: u64) -> f32 {
    let own = own(w, id);
    let long = |l: &[[f32; 2]]| {
        l.windows(2)
            .map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]))
            .sum::<f32>()
            / 1000.0
    };
    let mut out = 0.0;
    for r in w.routes.iter().filter(|r| own.routes.contains(&r.id)) {
        out += long(&r.centerline);
    }
    for e in w.road_net.edges.iter().filter(|e| own.net_roads.contains(&e.id)) {
        if let (Some(a), Some(b)) = (w.road_net.node(e.a), w.road_net.node(e.b)) {
            out += long(&[a.pos, b.pos]);
        }
    }
    out
}

/// Number of station buildings/halted zones currently owned by generator `id`.
pub fn station_count(w: &World, id: u64) -> usize {
    let own = own(w, id);
    own.objects
        .iter()
        .filter_map(|i| w.objects.get(*i))
        .filter(|o| {
            let p = w.objects.model_path(o).to_ascii_lowercase();
            p.contains("rail_station_")
        })
        .count()
}
