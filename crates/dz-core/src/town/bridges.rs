//! Bridges: where the streets of a place go over a river, so it is built on both of its banks.
//!
//! A street that comes to water looks for the shortest way over it, nearly straight ahead: both
//! ends of the bridge stand on even, dry ground, and the street goes on for a while on the other
//! side. A bridge cuts a street in two: the part before it and the part after are streets of
//! their own, so nothing that stands along streets ever stands on the water. When the streets
//! are laid (see `streets::lay`), the parts and the game's bridge between them become one road
//! again; a generated bridge is a road of the generated roads between two classic ones.
use super::plots::Site;
use super::streets::{along, bearing, length, nearest, Grown, Grower, Street};
use super::{TownBridgeKind, TownGen};
use crate::footprint::Point;
use crate::world::World;
use dayz_road_tool::rails::BridgeKit;
use dayz_road_tool::roads::CatalogPart;
use rand::rngs::StdRng;
use rand::Rng;

/// Metres between two looks at the ground along the way of a bridge.
const LOOK: f32 = 2.0;
/// Metres of straight street before a bridge and after it.
const LEAD: f32 = 16.0;
const LAND: f32 = 24.0;
/// Metres from a bridge to the nearest junction.
pub(super) const CLEAR: f32 = 24.0;
/// The shortest street that is left at the end of a bridge.
const LEAST: f32 = 40.0;

/// Where a street runs over water.
#[derive(Clone, Copy, Debug)]
pub(super) struct Span {
    pub from: Point,
    pub to: Point,
    /// The height of the water under it.
    pub water: f32,
}

/// A bridge between the end of street `a` and the start of street `b`.
#[derive(Clone, Debug)]
pub(super) struct Deck {
    pub a: usize,
    pub b: usize,
    pub span: Span,
    /// Which of the ways over water it is: that of main streets, side streets or lanes.
    pub way: usize,
}

/// How one kind of street gets over water.
#[derive(Clone)]
pub(super) enum Way {
    /// Pieces of a bridge of the game, which come in one length.
    Game(BridgeKit),
    /// A generated bridge of this kind.
    Generated(String),
}

impl Way {
    /// How each kind of street gets over water; `None` for one that stays on its bank.
    pub fn all(g: &TownGen, catalog: &[CatalogPart]) -> [Option<Way>; 3] {
        let s = &g.streets;
        std::array::from_fn(|k| {
            let b = &s.bridges.roads[k];
            if !s.bridges.on || s.bridges.most == 0 {
                return None;
            }
            match b.kind {
                TownBridgeKind::None => None,
                TownBridgeKind::Generated => Some(Way::Generated(b.style.clone())),
                TownBridgeKind::Game => {
                    let name = [&s.main_road, &s.side_road, &s.lane_road][k];
                    let family = super::streets::family(catalog, name)?;
                    BridgeKit::for_road_model(&dayz_road_tool::drive::roads_folder(), family, catalog, &b.model).filter(|k| k.length() > 5.0).map(Way::Game)
                }
            }
        })
    }

    /// How high over the water the road runs at least.
    pub fn clearance(&self) -> f32 {
        match self {
            Way::Game(_) => 1.8,
            Way::Generated(style) => crate::road_net::bridge::kind(style).depth() + 0.6,
        }
    }

    /// The length of a bridge over `gap` metres, when one can be that long.
    fn length(&self, gap: f32, longest: f32) -> Option<f32> {
        let long = match self {
            Way::Game(kit) => {
                let n = (gap / kit.length() as f32).ceil().max(1.0);
                if n as usize > kit.max_pieces {
                    return None;
                }
                n * kit.length() as f32
            }
            Way::Generated(_) => gap.max(8.0),
        };
        (long <= longest.max(8.0) + 0.5).then_some(long)
    }
}

/// A piece of land of the place, by the numbers of its cells.
struct Land {
    id: u32,
    cells: usize,
}

/// The dry land of a place, told apart where water lies between.
struct Lands {
    from: Point,
    side: usize,
    ids: Vec<u32>,
    list: Vec<Land>,
}

/// Metres between two looks at which land is where.
const GRID: f32 = 12.0;

impl Lands {
    fn read(w: &World, area: &super::Area, site: &Site) -> Self {
        let side = (area.radius * 2.0 / GRID).ceil() as usize + 1;
        let from = [area.centre[0] - area.radius, area.centre[1] - area.radius];
        let mut ids: Vec<u32> = (0..side * side).map(|k| { let p = [from[0] + (k % side) as f32 * GRID, from[1] + (k / side) as f32 * GRID]; if area.contains(p) && site.dry(w, p) { u32::MAX } else { 0 } }).collect();
        let mut list = Vec::new();
        for start in 0..ids.len() {
            if ids[start] != u32::MAX {
                continue;
            }
            let id = list.len() as u32 + 1;
            let (mut open, mut cells) = (vec![start], 0);
            ids[start] = id;
            while let Some(k) = open.pop() {
                cells += 1;
                let (i, j) = (k % side, k / side);
                let next = [(i > 0).then(|| k - 1), (i + 1 < side).then(|| k + 1), (j > 0).then(|| k - side), (j + 1 < side).then(|| k + side)];
                for n in next.into_iter().flatten().filter(|n| ids[*n] == u32::MAX).collect::<Vec<_>>() {
                    ids[n] = id;
                    open.push(n);
                }
            }
            list.push(Land { id, cells });
        }
        list.sort_by_key(|l| std::cmp::Reverse(l.cells));
        Self { from, side, ids, list }
    }

    fn at(&self, p: Point) -> u32 {
        let (i, j) = (((p[0] - self.from[0]) / GRID).round(), ((p[1] - self.from[1]) / GRID).round());
        if i < 0.0 || j < 0.0 || i >= self.side as f32 || j >= self.side as f32 { 0 } else { self.ids[j as usize * self.side + i as usize] }
    }
}

impl Grower<'_> {
    /// Whether a spot on street `i` is too near a bridge for a junction.
    pub fn by_bridge(&self, i: usize, t: f32) -> bool {
        self.decks.iter().any(|d| d.a == i && t > self.streets[i].length() - CLEAR || d.b == i && t < CLEAR)
    }

    /// Whether a new bridge from `a` to `b` leaves room to those there are and to those of `more`.
    fn apart_from_bridges(&self, a: Point, b: Point, more: &[Span]) -> bool {
        let mid = |a: Point, b: Point| [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        let m = mid(a, b);
        self.decks.iter().map(|d| &d.span).chain(&self.old_bridges).chain(more).all(|s| { let o = mid(s.from, s.to); (o[0] - m[0]).hypot(o[1] - m[1]) >= self.g.streets.bridges.apart })
    }

    /// The way over the water ahead for a street of kind `way` that came to its end at the last
    /// of `points`: the point it leaves its line at, and the bridge. The street may turn a little
    /// to get over at a better place.
    pub(super) fn over_water(&self, points: &[Point], heading: f32, way: usize, spans: &[Span], from: usize) -> Option<(usize, Span)> {
        let kind = self.ways[way].as_ref()?;
        if self.decks.len() + spans.len() >= self.g.streets.bridges.most as usize {
            return None;
        }
        let mut best: Option<(f32, usize, Span)> = None;
        for back in 0..3 {
            let Some(k) = (points.len() - 1).checked_sub(back).filter(|k| *k >= from) else { break };
            let first = k == 0;
            let dir = if first { heading } else { bearing([points[k][0] - points[k - 1][0], points[k][1] - points[k - 1][1]]) };
            // Straight out of a junction there is no room to turn.
            for by in if first { &[0.0f32][..] } else { &[0.0, 8.0, -8.0, 16.0, -16.0, 24.0, -24.0, 32.0, -32.0, 40.0, -40.0] } {
                let Some(s) = self.crossing(points[k], dir + by.to_radians(), 48.0, if first { CLEAR + 8.0 } else { LEAD }, kind, &[]) else { continue };
                if !self.apart_from_bridges(s.from, s.to, spans) {
                    continue;
                }
                let cost = (s.to[0] - s.from[0]).hypot(s.to[1] - s.from[1]) + by.abs() * 0.4 + back as f32 * 4.0;
                if best.is_none_or(|b| cost < b.0) {
                    best = Some((cost, k, s));
                }
            }
        }
        best.map(|(_, k, s)| (k, s))
    }

    /// A bridge straight ahead from `p` over the first water within `ahead` metres, at least
    /// `lead` metres off. `skip` are the streets it starts from.
    fn crossing(&self, p: Point, heading: f32, ahead: f32, lead: f32, way: &Way, skip: &[usize]) -> Option<Span> {
        let u = [heading.sin(), heading.cos()];
        let at = |d: f32| [p[0] + u[0] * d, p[1] + u[1] * d];
        let longest = self.g.streets.bridges.longest;
        let steep = self.g.streets.max_grade.max(1.0) * 1.3 / 100.0;
        let height = |d: f32| { let q = at(d); self.w.height.sample(q[0], q[1]) };
        let wet = |d: f32| self.site.water_level(self.w, at(d));
        let mut first = 0.0;
        while wet(first).is_none() {
            first += LOOK;
            if first > ahead {
                return None;
            }
        }
        // The other bank: an island too small for a street is bridged with the rest.
        let (mut last, mut d, mut water) = (first, first, f32::MIN);
        while d - last <= 16.0 {
            if let Some(l) = wet(d) {
                (last, water) = (d, water.max(l));
            }
            if last - first > longest {
                return None;
            }
            d += LOOK;
        }
        // The bridge begins where the ground is even and free, not down on the bank.
        let open = |d: f32| self.site.open(self.w, at(d), 3.0);
        let even = |d: f32, out: f32| (height(d + out * 6.0) - height(d)).abs() <= steep * 6.0;
        let (mut from, mut to) = (first - LOOK, last + LOOK);
        while !(open(from) && even(from, -1.0)) {
            from -= LOOK;
            if first - from > 32.0 || from < lead {
                return None;
            }
        }
        while !(open(to) && even(to, 1.0)) {
            to += LOOK;
            if to - last > 32.0 {
                return None;
            }
        }
        let long = way.length(to - from, longest)?;
        let rest = long - (to - from);
        let mut free = 0.0;
        // Up to its first end the way is as open as that of any street.
        while free < from - rest {
            if !self.site.open(self.w, at(free), 4.0) {
                return None;
            }
            free += 4.0;
        }
        let near = |d: f32, room: f32| self.near(at(d), skip).is_some_and(|n| n.1 < room);
        [0.5f32, 0.0, 1.0, 0.25, 0.75].into_iter().map(|share| (from - rest * share, to + rest * (1.0 - share))).find(|(a, b)| {
            let lands = (0..=(LAND / 4.0) as usize).all(|k| { let d = b + k as f32 * 4.0; self.site.open(self.w, at(d), 4.0) && !near(d, self.apart * 0.62) });
            *a >= lead && lands && open(*a) && self.area.contains(at(b + LAND))
                && (height(*a) - height(0.0)).abs() <= steep * a && (height(b + LAND) - height(*b)).abs() <= steep * LAND
                && (height(*a) - height(*b)).abs() <= (steep / 1.3 * long).min(3.5)
                && (0..=(long / 8.0) as usize).all(|k| !near(a + k as f32 * 8.0, 20.0))
        }).map(|(a, b)| Span { from: at(a), to: at(b), water })
    }

    /// Adds a grown street of a kind of road with its bridges: the part before each bridge and
    /// the part after are streets of their own. Gives their numbers.
    pub(super) fn add(&mut self, grown: Grown, level: u8, family: &str, from: Option<usize>, way: usize) -> Vec<usize> {
        let mut parts: Vec<Vec<Point>> = vec![Vec::new()];
        let mut spans: Vec<Span> = Vec::new();
        for (k, p) in grown.points.iter().enumerate() {
            let before = k.checked_sub(1).map(|j| grown.points[j]);
            // A line that was turned round has its bridges the other way.
            if let Some(s) = before.and_then(|q| grown.spans.iter().find(|s| s.from == q && s.to == *p || s.to == q && s.from == *p)) {
                spans.push(Span { from: before.unwrap(), to: *p, water: s.water });
                parts.push(Vec::new());
            }
            parts.last_mut().unwrap().push(*p);
        }
        // A bridge to a stub of a street is no use.
        while grown.joined.is_none() && !spans.is_empty() && length(parts.last().unwrap()) < LEAST {
            parts.pop();
            spans.pop();
        }
        while from.is_none() && !spans.is_empty() && length(&parts[0]) < LEAST {
            parts.remove(0);
            spans.remove(0);
        }
        // The part nearest the middle comes first: of a new main street it is the main one.
        let n = parts.len();
        let first = if from.is_some() { 0 } else { (0..n).min_by(|a, b| { let d = |k: usize| nearest(&parts[k], self.area.centre).0; d(*a).total_cmp(&d(*b)) }).unwrap_or(0) };
        let base = self.streets.len();
        let order: Vec<usize> = std::iter::once(first).chain((0..n).filter(|k| *k != first)).collect();
        let number = |k: usize| base + order.iter().position(|o| *o == k).unwrap();
        for &k in &order {
            self.streets.push(Street { points: parts[k].clone(), level, family: family.to_string(), half: 0.0, there: false, from: from.filter(|_| k == 0), to: grown.joined.filter(|_| k + 1 == n) });
        }
        for (k, span) in spans.into_iter().enumerate() {
            self.decks.push(Deck { a: number(k), b: number(k + 1), span, way });
        }
        (base..self.streets.len()).collect()
    }

    /// Leads roads over the water to parts of the place that no street has reached. Gives the
    /// new streets.
    pub(super) fn cross_over(&mut self, rng: &mut StdRng) -> Vec<usize> {
        let mut made = Vec::new();
        let Some(kind) = (0..3).find(|k| self.ways[*k].is_some()) else { return made };
        let way = self.ways[kind].clone().unwrap();
        let most = self.g.streets.bridges.most as usize;
        let lands = Lands::read(self.w, self.area, self.site);
        let all: usize = lands.list.iter().map(|l| l.cells).sum();
        for land in &lands.list {
            // Small corners stay as they are.
            if self.decks.len() >= most || land.cells * 25 < all || (land.cells as f32) * GRID * GRID < 8000.0 {
                break;
            }
            let reached = self.streets.iter().any(|s| (0..=(s.length() / 8.0) as usize).any(|k| lands.at(along(&s.points, k as f32 * 8.0).0) == land.id));
            if reached {
                continue;
            }
            let mut spots: Vec<(f32, usize, f32, f32, Span)> = Vec::new();
            for i in 0..self.streets.len() {
                let (line, total) = (self.streets[i].points.clone(), self.streets[i].length());
                let met = self.meetings(i);
                let mut t = 30.0;
                while t < total - 30.0 {
                    let (at, d) = along(&line, t);
                    if self.area.contains(at) && !self.by_bridge(i, t) && !met.iter().any(|(_, j, _)| (j - t).abs() < 26.0) {
                        for side in [1.0f32, -1.0] {
                            for slant in [0.0f32, 12.0, -12.0, 24.0, -24.0] {
                                let aim = bearing(d) + std::f32::consts::FRAC_PI_2 * side + slant.to_radians();
                                let Some(s) = self.crossing(at, aim, self.area.radius * 1.4, CLEAR + 8.0, &way, &[i]) else { continue };
                                let over = [s.to[0] + aim.sin() * LAND, s.to[1] + aim.cos() * LAND];
                                if lands.at(over) != land.id || !self.apart_from_bridges(s.from, s.to, &[]) {
                                    continue;
                                }
                                let far = (s.from[0] - at[0]).hypot(s.from[1] - at[1]);
                                let cost = far * 0.35 + (s.to[0] - s.from[0]).hypot(s.to[1] - s.from[1]) * 1.5 + slant.abs() * 0.4 + self.streets[i].level as f32 * 20.0;
                                spots.push((cost, i, t, aim, s));
                            }
                        }
                    }
                    t += 14.0;
                }
            }
            spots.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, i, t, aim, span) in spots.into_iter().take(12) {
                let u = [aim.sin(), aim.cos()];
                let start = along(&self.streets[i].points, t).0;
                let gate = [span.from[0] - u[0] * LEAD, span.from[1] - u[1] * LEAD];
                // Up to the bridge it follows the land, and stands straight before it.
                let mut points = vec![start];
                if (gate[0] - start[0]).hypot(gate[1] - start[1]) > 25.0 {
                    points = self.grow(start, aim, self.area.radius * 2.0, 0.0, &[i], Some(gate), None, rng).points;
                    let last = points[points.len() - 1];
                    if (last[0] - gate[0]).hypot(last[1] - gate[1]) > 16.0 {
                        continue;
                    }
                    while points.len() > 1 && (points[points.len() - 1][0] - gate[0]).hypot(points[points.len() - 1][1] - gate[1]) < 14.0 {
                        points.pop();
                    }
                    points.push(gate);
                }
                let land = [span.to[0] + u[0] * LAND, span.to[1] + u[1] * LAND];
                points.extend([span.from, span.to]);
                let s = &self.g.streets;
                let on = self.grow(land, aim, if kind == 0 { self.area.radius * 1.2 } else { s.length * rng.gen_range(0.6..1.0) }, s.curves * 0.8, &[], None, None, rng);
                if length(&on.points) < LEAST {
                    continue;
                }
                points.extend(on.points);
                let family = [&s.main_road, &s.side_road, &s.lane_road][kind].clone();
                made.extend(self.add(Grown { points, spans: vec![span], joined: on.joined }, kind as u8, &family, Some(i), kind));
                break;
            }
        }
        made
    }

    /// Where a street that was just led over a bridge goes on: straight ahead on the other bank.
    pub(super) fn ashore(span: &Span) -> (Point, f32) {
        let heading = bearing([span.to[0] - span.from[0], span.to[1] - span.from[1]]);
        ([span.to[0] + heading.sin() * LEAD, span.to[1] + heading.cos() * LEAD], heading)
    }
}

/// How far the ground rises over a level deck at height `deck`; less than nothing where all of
/// it lies lower.
pub(super) fn ground_over(ground: &crate::terrain::Heightmap, span: &Span, half: f32, deck: f32) -> f32 {
    let (dx, dz) = (span.to[0] - span.from[0], span.to[1] - span.from[1]);
    let long = dx.hypot(dz).max(0.1);
    let (steps, wide) = ((long / 1.5).ceil() as i32, half.ceil() as i32);
    let mut over = f32::MIN;
    for k in 0..=steps {
        let t = k as f32 / steps as f32;
        for s in -wide..=wide {
            let s = (s as f32).clamp(-half, half) / long;
            let h = ground.sample(span.from[0] + dx * t - dz * s, span.from[1] + dz * t + dx * s);
            over = over.max(h - deck);
        }
    }
    over
}

/// The ground a bridge takes up, for keeping houses and trees off it.
pub(super) fn ground(span: &Span, half: f32) -> crate::footprint::Footprint {
    let (dx, dz) = (span.to[0] - span.from[0], span.to[1] - span.from[1]);
    crate::footprint::Footprint::new([(span.from[0] + span.to[0]) * 0.5, (span.from[1] + span.to[1]) * 0.5], dx.atan2(dz).to_degrees(), [half + 1.0, dx.hypot(dz) * 0.5])
}
