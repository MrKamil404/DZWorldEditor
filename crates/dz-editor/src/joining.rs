//! Joining two classic roads into one: the end pieces between them go, the gap is laid with
//! pieces of their road type (`dayz_road_tool::join`), and the second road becomes part of the
//! first, which keeps its name, its settings and its direction.
use crate::app::{App, Finish};
use crate::i18n::{t, tf};
use dayz_road_tool::join::{self, Join, OpenEnd};
use dayz_road_tool::rails::is_track_family;
use dayz_road_tool::roads::{self, CatalogPart, PlacedPart};
use dz_core::edit::Change;
use dz_core::gen;
use dz_core::library::GenTarget;
use dz_core::world::{RoadRoute, World};

/// How far back pieces may be laid again to make room for the join, in metres.
const BACK: f64 = 75.0;
/// Waypoints of the two roads this near the new stretch give way to its own.
const NEAR: f32 = 12.0;

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The end of a route: of its models, or of its waypoints when it has none.
pub fn end_of(r: &RoadRoute, at_end: bool) -> Option<[f32; 2]> {
    let line = if r.centerline.len() >= 2 { &r.centerline } else { &r.points };
    if at_end { line.last().copied() } else { line.first().copied() }
}

/// Whether the end of `r` nearest to `p` is its last one.
pub fn nearer_end(r: &RoadRoute, p: [f32; 2]) -> bool {
    match (end_of(r, false), end_of(r, true)) {
        (Some(a), Some(b)) => dist(b, p) <= dist(a, p),
        _ => true,
    }
}

/// False for an end that has no end piece because it leaves a crossroad or closes a ring.
pub fn is_free(r: &RoadRoute, at_end: bool, catalog: &[CatalogPart]) -> bool {
    let part = if at_end { r.parts.last() } else { r.parts.first() };
    part.is_none_or(|p| roads::is_cap(p, catalog))
}

/// One of the two roads, seen with the end that is joined as its last.
struct Side {
    id: u64,
    at_end: bool,
    /// Its pieces without the end piece; none for a road that keeps no pieces.
    parts: Vec<PlacedPart>,
    /// Where it can go on from, with 0, 1, 2... pieces taken away.
    ends: Vec<OpenEnd>,
    /// The object of its end piece.
    cap: Option<u32>,
}

fn side(app: &App, r: &RoadRoute, at_end: bool) -> Option<Side> {
    if r.parts.is_empty() {
        let (port, cap) = app.open_end_from_objects(r, at_end)?;
        return Some(Side { id: r.id, at_end, parts: Vec::new(), ends: vec![OpenEnd { port, removed: 0.0 }], cap });
    }
    let catalog = &app.road_catalog;
    let mut parts = if at_end { r.parts.clone() } else { roads::flip(&r.parts) };
    let cap = parts.last().filter(|p| roads::is_cap(p, catalog)).cloned().and_then(|c| { parts.pop(); app.cap_object(r, &c) });
    let ends = join::open_ends(&parts, catalog, BACK);
    (!ends.is_empty()).then_some(Side { id: r.id, at_end, parts, ends, cap })
}

/// Joins route `a` at its end or start to that of route `b`.
pub fn join_routes(app: &mut App, a: usize, a_at_end: bool, b: usize, b_at_end: bool) {
    let Some(w) = app.doc.as_ref().map(|d| &d.world) else { return };
    let (Some(ra), Some(rb)) = (w.routes.get(a), w.routes.get(b)) else { return };
    if a == b { return; }
    let refuse = if is_track_family(&ra.family) || is_track_family(&rb.family) {
        Some(t("Railway tracks cannot be joined this way"))
    } else if ra.family != rb.family {
        Some(tf("Only roads of the same type can be joined; these are {0} and {1}", &[&ra.family, &rb.family]))
    } else if !is_free(ra, a_at_end, &app.road_catalog) || !is_free(rb, b_at_end, &app.road_catalog) {
        Some(t("This end of the road already meets a crossroad or another road"))
    } else {
        None
    };
    if let Some(why) = refuse {
        app.warn(why);
        return;
    }
    let (Some(sa), Some(sb)) = (side(app, ra, a_at_end), side(app, rb, b_at_end)) else {
        app.warn(t("The open end of the road was not found among its models. Use Fit again on it first"));
        return;
    };
    let base = app.route_request(ra.family.clone(), Vec::new(), false, ra.settings.clone());
    let mut lite = w.lite_land();
    let (catalog, db) = (app.road_catalog.clone(), app.db.clone());
    app.spawn(t("Joining roads"), move |job| {
        let found = join::join(&sa.ends, &sb.ends, &base.family, &catalog, &base.settings);
        let built = found.map(|j| -> anyhow::Result<_> {
            if j.parts.is_empty() { return Ok((j, None)); }
            let at = |e: &OpenEnd| [e.port.p[0] as f32, e.port.p[1] as f32];
            let req = gen::RouteRequest { points: vec![at(&sa.ends[j.back.0]), at(&sb.ends[j.back.1])], laid: j.parts.clone(), ..base };
            let road = gen::build_route(&mut lite, &db, &req, &catalog, job)?;
            Ok((j, Some(road)))
        });
        let models: Vec<String> = lite.objects.models.iter().map(|m| m.path.clone()).collect();
        Ok(Box::new(move |app: &mut App| match built {
            Some(Ok((j, road))) => store(app, sa, sb, j, road, models),
            Some(Err(e)) => app.error(format!("{e:#}")),
            None => app.warn(t("The pieces of this road type cannot close the gap between these ends. Move the ends apart, or turn them towards each other")),
        }) as Finish)
    });
}

/// Turns a route round, so that its start becomes its end.
fn turn(r: &mut RoadRoute) {
    r.points.reverse();
    r.centerline.reverse();
    r.profile.reverse();
    r.parts = roads::flip(&r.parts);
}

fn nearest(line: impl Iterator<Item = [f32; 2]>, p: [f32; 2]) -> usize {
    line.enumerate().min_by(|a, b| dist(a.1, p).total_cmp(&dist(b.1, p))).map_or(0, |(i, _)| i)
}

/// Makes `a`, whose last end is joined, go on along `link` and then `b`, which begins at the
/// join. `from` and `to` are the two ends of the link.
fn merge(a: &mut RoadRoute, mut b: RoadRoute, from: [f32; 2], to: [f32; 2], link: gen::RoadResult, ground: impl Fn([f32; 2]) -> f32) {
    // Designed heights lead the whole road or none of it; the other stretches keep the ground
    // they have.
    let designed = [&a.profile, &link.profile, &b.profile].iter().any(|p| !p.is_empty());
    let heights = |own: &[[f32; 3]], line: &[[f32; 2]]| -> Vec<[f32; 3]> {
        if !designed { return Vec::new(); }
        if own.is_empty() { line.iter().map(|p| [p[0], p[1], ground(*p)]).collect() } else { own.to_vec() }
    };
    let (mut pa, pl, mut pb) = (heights(&a.profile, &a.centerline), heights(&link.profile, &link.centerline), heights(&b.profile, &b.centerline));
    pa.truncate(nearest(pa.iter().map(|p| [p[0], p[1]]), from) + 1);
    pb.drain(..nearest(pb.iter().map(|p| [p[0], p[1]]), to).min(pb.len()));
    a.profile = pa.into_iter().chain(pl).chain(pb).collect();
    a.profile.dedup_by(|x, y| dist([x[0], x[1]], [y[0], y[1]]) < 0.5);

    a.centerline.truncate(nearest(a.centerline.iter().copied(), from) + 1);
    b.centerline.drain(..nearest(b.centerline.iter().copied(), to).min(b.centerline.len()));
    a.centerline.extend(link.centerline.iter().copied().chain(b.centerline));
    // Where a piece laps over the one before it the line would step back a little.
    a.centerline.dedup_by(|x, y| dist(*x, *y) < 0.5);

    // The waypoints by the gap give way to one in its middle, or to both ends of a long one.
    let gap = if link.centerline.len() >= 2 { link.centerline } else { vec![from, to] };
    let far = |p: &[f32; 2]| gen::nearest_along(&gap, *p).is_none_or(|n| n.0 > NEAR) && dist(*p, from).min(dist(*p, to)) > NEAR;
    let length: f32 = gap.windows(2).map(|s| dist(s[0], s[1])).sum();
    let between = if length > 80.0 { vec![from, gen::point_along(&gap, length * 0.5), to] } else { vec![gen::point_along(&gap, length * 0.5)] };
    let first = a.points.first().copied();
    let last = b.points.last().copied();
    let keep_a = a.points.iter().skip(1).copied().filter(far);
    let keep_b = b.points.iter().rev().skip(1).rev().copied().filter(far);
    a.points = first.into_iter().chain(keep_a).chain(between).chain(keep_b).chain(last).collect();
    a.decks.extend(link.decks);
    a.decks.extend(b.decks);
}

/// The object of piece `part` of a route, which stands where the piece was laid.
fn piece_object(w: &World, r: &RoadRoute, part: &PlacedPart) -> Option<u32> {
    let file = |p: &str| p.rsplit(['\\', '/']).next().unwrap_or(p).to_ascii_lowercase();
    let name = file(&part.model);
    let off = |id: &u32| w.objects.get(*id).map_or(f64::MAX, |o| (o.x as f64 - part.position[0]).hypot(o.z as f64 - part.position[1]));
    r.objects.iter().copied().filter(|id| off(id) < 0.5 && w.objects.get(*id).is_some_and(|o| file(w.objects.model_path(o)) == name)).min_by(|a, b| off(a).total_cmp(&off(b)))
}

fn store(app: &mut App, sa: Side, sb: Side, j: Join, road: Option<gen::RoadResult>, models: Vec<String>) {
    let Some(doc) = &mut app.doc else { return };
    let w = &mut doc.world;
    let (Some(ia), Some(ib)) = (w.routes.iter().position(|r| r.id == sa.id), w.routes.iter().position(|r| r.id == sb.id)) else { return };
    let (routes_before, mods_before, gens_before) = (w.routes.clone(), w.modifiers.clone(), w.generators.clone());
    let (mut a, mut b) = (w.routes[ia].clone(), w.routes[ib].clone());
    let layer = a.objects.first().and_then(|id| w.objects.get(*id)).map(|o| o.layer()).unwrap_or_else(|| w.target_layer());

    // The end pieces go, and the pieces that are laid again.
    let mut change = Vec::new();
    for (s, r, back) in [(&sa, &mut a, j.back.0), (&sb, &mut b, j.back.1)] {
        let gone: Vec<u32> = s.cap.into_iter().chain(s.parts[s.parts.len() - back..].iter().filter_map(|p| piece_object(w, r, p))).collect();
        for id in &gone {
            if let Some(o) = w.objects.remove(*id) { change.push((*id, Some(o), None)); }
        }
        r.objects.retain(|id| !gone.contains(id));
    }
    let port = |s: &Side, k: usize| { let p = s.ends[k].port.p; [p[0] as f32, p[1] as f32] };
    let (from, to) = (port(&sa, j.back.0), port(&sb, j.back.1));
    let mut link = road.unwrap_or_else(|| gen::RoadResult { objects: Vec::new(), centerline: Vec::new(), decks: Vec::new(), profile: Vec::new(), parts: Vec::new() });
    let map: Vec<u32> = models.iter().map(|m| w.objects.intern(m)).collect();
    for mut o in std::mem::take(&mut link.objects) {
        o.model = map[o.model as usize];
        o.set_layer(layer);
        let id = w.objects.insert(o);
        change.push((id, None, Some(o)));
        a.objects.push(id);
    }
    a.objects.append(&mut b.objects);

    if !sa.at_end { turn(&mut a); }
    if sb.at_end { turn(&mut b); }
    let parts = if sa.parts.is_empty() || sb.parts.is_empty() {
        Vec::new()
    } else {
        // The far ends keep their end pieces: only those at the join were taken.
        let rest = |s: &Side, back: usize| s.parts[..s.parts.len() - back].to_vec();
        rest(&sa, j.back.0).into_iter().chain(j.parts).chain(roads::flip(&rest(&sb, j.back.1))).collect()
    };
    let height = &w.height;
    let (b_id, b_modifier) = (b.id, b.modifier);
    a.grade |= b.grade;
    merge(&mut a, b, from, to, link, |p| height.sample(p[0], p[1]));
    a.parts = parts;
    if !sa.at_end { turn(&mut a); }
    a.fitted = a.points.clone();

    // One modifier levels the ground under the whole road.
    let mut area = None;
    if a.modifier.is_none() {
        a.modifier = b_modifier;
    } else if let Some(k) = b_modifier.and_then(|id| w.modifiers.iter().position(|m| m.id == id)) {
        area = w.modifier_rect(&w.modifiers[k]);
        w.modifiers.remove(k);
    }
    let a_id = a.id;
    w.routes[ia] = a;
    w.routes.remove(ib);
    let index = if ib < ia { ia - 1 } else { ia };
    // Generators along the second road go on along the whole one.
    let mut followed = false;
    for g in w.generators.iter_mut().filter(|g| g.target == GenTarget::Route(b_id)) {
        g.target = GenTarget::Route(a_id);
        followed = true;
    }
    let label = t("Join roads");
    let mut steps = 3;
    doc.history.push(label.clone(), Change::Objects(change));
    doc.history.push(label.clone(), Change::Routes(routes_before));
    if followed {
        doc.history.push(label.clone(), Change::Generators(gens_before));
        steps += 1;
    }
    doc.dirty.objects = true;
    if let Some(r) = area {
        doc.world.recompose(Some(r));
        app.height_changed(r);
    }
    app.sync_route_and_crossings(index);
    let doc = app.doc.as_mut().unwrap();
    doc.history.push(label.clone(), Change::Modifiers(mods_before));
    doc.history.group_last(steps, label);
    app.line.selected_route = Some(index);
    app.line.selected_point = None;
    app.line.join_armed = false;
    app.live.shown = None;
    // Pieces taken from either road for changing them are read again.
    app.road_parts = crate::road_draw::PartsDraw { next: app.road_parts.next.take(), left: app.road_parts.left, ..Default::default() };
    app.selection.retain(|id| app.doc.as_ref().is_some_and(|d| d.world.objects.get(*id).is_some()));
    app.selection_rev += 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(points: Vec<[f32; 2]>) -> RoadRoute {
        let mut r: RoadRoute = serde_json::from_value(serde_json::json!({
            "name": "r", "family": "asf2", "points": points, "centerline": points, "objects": [],
            "terrain_route": false, "settings": dayz_road_tool::document::RoutingSettings::default(),
        })).unwrap();
        r.fitted = r.points.clone();
        r
    }
    fn link(line: Vec<[f32; 2]>) -> gen::RoadResult {
        gen::RoadResult { objects: Vec::new(), centerline: line, decks: Vec::new(), profile: Vec::new(), parts: Vec::new() }
    }

    #[test]
    fn two_lines_become_one_without_waypoints_crowding_at_the_gap() {
        let mut a = route(vec![[0.0, 0.0], [0.0, 50.0], [0.0, 100.0]]);
        let b = route(vec![[0.0, 110.0], [0.0, 160.0], [0.0, 210.0]]);
        merge(&mut a, b, [0.0, 100.0], [0.0, 110.0], link(vec![[0.0, 100.0], [0.0, 110.0]]), |_| 0.0);
        assert_eq!(a.points, vec![[0.0, 0.0], [0.0, 50.0], [0.0, 105.0], [0.0, 160.0], [0.0, 210.0]]);
        assert_eq!(a.centerline.first(), Some(&[0.0, 0.0]));
        assert_eq!(a.centerline.last(), Some(&[0.0, 210.0]));
        assert!(a.centerline.windows(2).all(|s| s[1][1] > s[0][1]), "{:?}", a.centerline);
        assert!(a.profile.is_empty());
    }

    #[test]
    fn a_designed_height_of_one_road_covers_the_whole() {
        let mut a = route(vec![[0.0, 0.0], [0.0, 100.0]]);
        a.profile = vec![[0.0, 0.0, 5.0], [0.0, 100.0, 7.0]];
        let b = route(vec![[0.0, 110.0], [0.0, 210.0]]);
        merge(&mut a, b, [0.0, 100.0], [0.0, 110.0], link(vec![[0.0, 100.0], [0.0, 110.0]]), |_| 9.0);
        assert_eq!(a.profile, vec![[0.0, 0.0, 5.0], [0.0, 100.0, 7.0], [0.0, 110.0, 9.0], [0.0, 210.0, 9.0]]);
    }

    #[test]
    fn a_route_turned_twice_is_as_it_was() {
        let mut r = route(vec![[0.0, 0.0], [3.0, 50.0], [0.0, 100.0]]);
        r.parts = vec![PlacedPart { model: "a".into(), reverse: false, position: [0.0, 0.0], rotation: 0.0 }, PlacedPart { model: "b".into(), reverse: true, position: [0.0, 6.0], rotation: 10.0 }];
        let before = serde_json::to_string(&r).unwrap();
        turn(&mut r);
        assert_eq!(r.parts[0].model, "b");
        turn(&mut r);
        assert_eq!(serde_json::to_string(&r).unwrap(), before);
    }
}
