//! Infected zones made from the buildings of the map.
//!
//! What the game does, read from the mission of Chernarus:
//!
//! * The infected spawn in the zones of `env/zombie_territories.xml`. A zone's `name` is the
//!   infected event of `db/events.xml` that fills it (`InfectedVillage`, `InfectedArmy`...),
//!   `dmin`/`dmax` how many stand in it, `r` its radius (50 to 160 m, most 50 to 100). The
//!   file holds a `<territory>` for each kind of zone, each with its own `color`, and
//!   `cfgenvironment.xml` lists it with the `ZombieTest` territory.
//! * Chernarus has 768 zones. Which buildings stand in them:
//!   * `InfectedVillage` (190 zones, 4 to 6 or 8 to 12 infected) and `InfectedVillageTier1`
//!     (85, 3 to 5): houses of villages; Tier1 within about 2 km of the sea, where players
//!     start.
//!   * `InfectedCity` (36, 4 to 6) and `InfectedCityTier1` (90): blocks of flats, tenements,
//!     shops; Tier1 within about 1 km of the sea.
//!   * `InfectedSolitude` (153, 1 to 4): lone houses, farms, sheds and camps in the wild.
//!   * `InfectedArmy` (33, 7 to 10) and `InfectedArmyHard` (16, 8 to 12): military buildings;
//!     the hard ones are the big bases at least 3 km inland.
//!   * `InfectedIndustrial` (65, 4 to 8): factories, workshops, cement works.
//!   * `InfectedMedic` (23), `InfectedPolice` (21) and `InfectedFirefighter` (9), 3 to 5:
//!     health centres and hospitals, police stations, fire stations.
//!   * `InfectedReligious` (35, 1 to 3): churches and chapels. `InfectedPrisoner` (2, 8 to 12):
//!     the prison. `InfectedSpooky` (6, 4 to 8): castles.
//! * Chernarus gives the police, medics and firefighters zones of 50 m, so in a town they spill
//!   over the streets round the station. The editor keeps them to the station and its yard (30 to
//!   45 m), and no zone reaches into the water.
use super::{Layout, Settings, FARM};
use crate::mission::xml::{fmt_num, Element, Node};
use crate::mission::{file_edit, Mission, MissionEdit};
use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
use std::collections::{HashMap, HashSet};

/// What a building is, from the folder of its model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Built {
    Military,
    Medical,
    Police,
    Fire,
    Church,
    Prison,
    Castle,
    /// Factories and workshops.
    Industry,
    /// Blocks of flats, tenements, shops and offices.
    Block,
    House,
    /// Sheds, garages, farms and the rest.
    #[default]
    Other,
}

impl Built {
    pub fn of(path: &str) -> Built {
        let p = path.to_ascii_lowercase().replace('/', "\\");
        let has = |s: &str| p.contains(s);
        if has("\\military\\") {
            Built::Military
        } else if has("\\medical\\") || has("hospital") || has("healthcare") {
            Built::Medical
        } else if has("\\police\\") || has("policestation") {
            Built::Police
        } else if has("firestation") {
            Built::Fire
        } else if has("\\churches\\") || has("church") || has("chapel") {
            Built::Church
        } else if has("\\prison\\") {
            Built::Prison
        } else if has("\\castles\\") || has("castle") {
            Built::Castle
        } else if has("\\industrial\\") && !["\\sheds\\", "\\garages\\", "\\farms\\", "\\dams\\", "illuminanttower"].iter().any(|s| has(s)) {
            Built::Industry
        } else if has("city_stand") {
            // Kiosks stand everywhere.
            Built::Other
        } else if has("\\houseblocks\\") || has("\\tenements\\") || has("\\offices\\") || (has("\\stores\\") && !has("village_")) {
            Built::Block
        } else if has("\\houses\\") || has("\\stores\\") {
            Built::House
        } else {
            Built::Other
        }
    }
}

/// A kind of infected zone the user can pick.
#[derive(Clone, Copy, Debug)]
pub struct InfectedKind {
    /// The event in `events.xml`, the name of the zones.
    pub event: &'static str,
    /// Shown in the editor.
    pub label: &'static str,
    /// What its zones are laid over.
    pub over: &'static str,
}

/// The kinds of infected zones, as Chernarus has them.
pub const INFECTED: [InfectedKind; 11] = [
    InfectedKind { event: "InfectedCity", label: "Towns", over: "Blocks of flats, tenements and shops; InfectedCityTier1 near the coast." },
    InfectedKind { event: "InfectedVillage", label: "Villages", over: "Houses of villages; InfectedVillageTier1 near the coast." },
    InfectedKind { event: "InfectedSolitude", label: "Lone buildings", over: "Lone houses, farms and sheds in the wild." },
    InfectedKind { event: "InfectedArmy", label: "Military", over: "Military buildings; InfectedArmyHard on big bases inland." },
    InfectedKind { event: "InfectedIndustrial", label: "Industry", over: "Factories and workshops." },
    InfectedKind { event: "InfectedMedic", label: "Medical", over: "Hospitals and health centres." },
    InfectedKind { event: "InfectedPolice", label: "Police", over: "Police stations." },
    InfectedKind { event: "InfectedFirefighter", label: "Firefighters", over: "Fire stations." },
    InfectedKind { event: "InfectedReligious", label: "Churches", over: "Churches and chapels." },
    InfectedKind { event: "InfectedPrisoner", label: "Prison", over: "Prisons." },
    InfectedKind { event: "InfectedSpooky", label: "Castles", over: "Castles." },
];

/// `color` of the territory and `dmin`, `dmax` of the zones of each name, as on Chernarus.
fn style(name: &str) -> (&'static str, (i64, i64)) {
    match name {
        "InfectedVillage" => ("2575065676", (4, 6)),
        "InfectedVillageTier1" => ("2193199729", (3, 5)),
        "InfectedCity" => ("3014176010", (4, 6)),
        "InfectedCityTier1" => ("4287731209", (4, 6)),
        "InfectedSolitude" => ("1910952871", (1, 4)),
        "InfectedArmy" => ("1124502272", (7, 10)),
        "InfectedArmyHard" => ("1124502272", (8, 12)),
        "InfectedIndustrial" => ("3082523903", (4, 8)),
        "InfectedReligious" => ("1291845632", (1, 3)),
        "InfectedPrisoner" => ("1289674462", (8, 12)),
        "InfectedSpooky" => ("1129709567", (4, 8)),
        "InfectedMedic" => ("2387830984", (3, 5)),
        "InfectedPolice" => ("1794965508", (3, 5)),
        "InfectedFirefighter" => ("1790009876", (3, 5)),
        _ => ("2193199729", (3, 5)),
    }
}

/// The variant a zone takes near the coast or on a big base, if the mission has its event.
fn variant(name: &str) -> Option<&'static str> {
    match name {
        "InfectedCity" => Some("InfectedCityTier1"),
        "InfectedVillage" => Some("InfectedVillageTier1"),
        "InfectedArmy" => Some("InfectedArmyHard"),
        _ => None,
    }
}

/// An infected zone.
#[derive(Clone, Debug, PartialEq)]
pub struct InfectedZone {
    /// The event, also the name of the zone.
    pub name: &'static str,
    pub at: [f32; 2],
    pub r: f32,
    /// `dmin` and `dmax`.
    pub d: (i64, i64),
}

/// The infected zones the settings ask for.
pub fn plan(l: &Layout, s: &Settings) -> Vec<InfectedZone> {
    let wanted = |e: &str| s.infected.iter().any(|n| n == e);
    if !INFECTED.iter().any(|k| wanted(k.event)) {
        return Vec::new();
    }
    let size = l.cols as f32 * l.cell;
    let has_sea = l.sea_dist.iter().any(|d| *d == 0.0);
    // Where players start: near the coast, or near the edge of a map without sea.
    let coast = |p: [f32; 2], within: f32| match l.cell_of(p) {
        Some(c) if has_sea => l.sea_dist[c] > 0.0 && l.sea_dist[c] <= within,
        Some(_) => p[0].min(p[1]).min(size - p[0]).min(size - p[1]) <= within + 500.0,
        None => false,
    };
    let of = |b: Built| -> Vec<[f32; 2]> { l.buildings.iter().filter(|(_, k)| *k == b).map(|(p, _)| *p).collect() };
    let blocks = of(Built::Block);
    let near_blocks = Grid::new(&blocks, 150.0);
    let mut town: Vec<[f32; 2]> = blocks.clone();
    let mut village: Vec<[f32; 2]> = Vec::new();
    let mut lone: Vec<[f32; 2]> = Vec::new();
    let mut lone_houses: Vec<[f32; 2]> = Vec::new();
    for (p, b) in &l.buildings {
        let houses = l.cell_of(*p).map(|c| l.houses[c]).unwrap_or(0);
        match b {
            // A house among blocks of flats is part of the town.
            Built::House if near_blocks.count(*p, 150.0) >= 3 => town.push(*p),
            Built::House if houses >= FARM => village.push(*p),
            Built::House | Built::Other if houses < FARM => {
                lone.push(*p);
                if *b == Built::House {
                    lone_houses.push(*p);
                }
            }
            _ => {}
        }
    }
    let lone_houses_near = Grid::new(&lone_houses, 100.0);
    let scale = |d: (i64, i64)| {
        let f = s.infected_density.max(0.0);
        let lo = (d.0 as f32 * f).round() as i64;
        (lo, ((d.1 as f32 * f).round() as i64).max(lo))
    };
    let mut rng = StdRng::seed_from_u64(s.seed.wrapping_mul(31_337).wrapping_add(7));
    let mut out = Vec::new();
    // (event, buildings, reach, least and most radius, fewest buildings in a zone)
    let kinds: [(&'static str, Vec<[f32; 2]>, f32, f32, f32, usize); 11] = [
        ("InfectedCity", town, 100.0, 50.0, 100.0, 4),
        ("InfectedVillage", village, 110.0, 50.0, 120.0, 3),
        ("InfectedSolitude", lone, 60.0, 50.0, 80.0, 1),
        ("InfectedArmy", of(Built::Military), 140.0, 50.0, 160.0, 3),
        ("InfectedIndustrial", of(Built::Industry), 100.0, 50.0, 100.0, 4),
        ("InfectedMedic", of(Built::Medical), 30.0, 30.0, 45.0, 1),
        ("InfectedPolice", of(Built::Police), 30.0, 30.0, 45.0, 1),
        ("InfectedFirefighter", of(Built::Fire), 30.0, 30.0, 45.0, 1),
        ("InfectedReligious", of(Built::Church), 40.0, 50.0, 70.0, 1),
        ("InfectedPrisoner", of(Built::Prison), 80.0, 70.0, 100.0, 1),
        ("InfectedSpooky", of(Built::Castle), 110.0, 80.0, 120.0, 1),
    ];
    for (event, points, reach, rmin, rmax, fewest) in kinds {
        if !wanted(event) {
            continue;
        }
        for (at, r, members) in clusters(&points, reach, rmin, rmax, &mut rng) {
            // Not into the sea or a pond: a harbour or a house on the shore gets a smaller zone.
            let r = (l.dry_reach(at, r, false) / 5.0).floor() * 5.0;
            if r < 25.0 {
                continue;
            }
            // A lone guardhouse, workshop or shed is no base, factory or farm.
            if members < fewest {
                continue;
            }
            // A lone house, or a farm of sheds, but not one shed.
            if event == "InfectedSolitude" && members < 2 && lone_houses_near.count(at, r) == 0 {
                continue;
            }
            let name = match event {
                "InfectedCity" if coast(at, 1500.0) => "InfectedCityTier1",
                "InfectedVillage" if coast(at, 2000.0) => "InfectedVillageTier1",
                "InfectedArmy" if members >= 8 && !coast(at, 3000.0) => "InfectedArmyHard",
                _ => event,
            };
            let mut d = style(name).1;
            // Bigger villages hold more, as on Chernarus.
            if event == "InfectedVillage" && members >= 10 {
                d = if name == "InfectedVillage" { (8, 12) } else { (4, 8) };
            }
            out.push(InfectedZone { name, at, r, d: scale(d) });
        }
    }
    out
}

/// Points on a grid, for counting those near a place.
struct Grid {
    size: f32,
    cells: HashMap<(i64, i64), Vec<[f32; 2]>>,
}

impl Grid {
    fn new(points: &[[f32; 2]], size: f32) -> Grid {
        let mut cells: HashMap<(i64, i64), Vec<[f32; 2]>> = HashMap::new();
        for p in points {
            cells.entry(((p[0] / size) as i64, (p[1] / size) as i64)).or_default().push(*p);
        }
        Grid { size, cells }
    }
    fn near(&self, p: [f32; 2], r: f32) -> impl Iterator<Item = &[f32; 2]> {
        let (i, j) = ((p[0] / self.size) as i64, (p[1] / self.size) as i64);
        let k = (r / self.size).ceil() as i64;
        (-k..=k).flat_map(move |dj| (-k..=k).map(move |di| (i + di, j + dj))).filter_map(|c| self.cells.get(&c)).flatten().filter(move |q| (q[0] - p[0]).hypot(q[1] - p[1]) <= r)
    }
    fn count(&self, p: [f32; 2], r: f32) -> usize {
        self.near(p, r).count()
    }
}

/// Zones over groups of points: from a point not yet in a zone, the points within `reach`,
/// a zone round their middle that takes them all in (`rmin` to `rmax`, in steps of 5 m).
/// Gives the middle, the radius and how many points are in it.
fn clusters(points: &[[f32; 2]], reach: f32, rmin: f32, rmax: f32, rng: &mut StdRng) -> Vec<([f32; 2], f32, usize)> {
    let grid = Grid::new(points, reach.max(10.0));
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.shuffle(rng);
    let mut covered: HashSet<(i64, i64)> = HashSet::new();
    let key = |p: &[f32; 2]| ((p[0] * 10.0) as i64, (p[1] * 10.0) as i64);
    let mut out = Vec::new();
    for i in order {
        let p = points[i];
        if covered.contains(&key(&p)) {
            continue;
        }
        let members: Vec<[f32; 2]> = grid.near(p, reach).copied().collect();
        let n = members.len() as f32;
        let at = [members.iter().map(|q| q[0]).sum::<f32>() / n, members.iter().map(|q| q[1]).sum::<f32>() / n];
        let far = members.iter().map(|q| (q[0] - at[0]).hypot(q[1] - at[1])).fold(0.0f32, f32::max);
        let r = ((far + 15.0).clamp(rmin, rmax) / 5.0).round() * 5.0;
        let inside: Vec<[f32; 2]> = grid.near(at, r).copied().collect();
        for q in &inside {
            covered.insert(key(q));
        }
        covered.insert(key(&p));
        out.push((at, r, inside.len().max(1)));
    }
    out
}

/// Kinds the settings ask for whose event `db/events.xml` does not have.
pub fn missing(m: &Mission, s: &Settings) -> Vec<&'static str> {
    let have: HashSet<String> = crate::mission::ce::event_names(m).into_iter().map(|n| n.to_ascii_lowercase()).collect();
    INFECTED.iter().filter(|k| s.infected.iter().any(|e| e == k.event) && !have.contains(&k.event.to_ascii_lowercase())).map(|k| k.event).collect()
}

/// The `ZombieTest` territory of `cfgenvironment.xml` that makes the game read the zones, as
/// the game's missions have it.
const ENV: &str = r#"<territory type="Herd" name="ZombieTest" behavior="DZdomesticGroupBeh">
			<file usable="zombie_territories" />
			<agent type="Male">
				<spawn configName="ZombieMale3_NewAI" />
				<item name="countMin" val="0" />
				<item name="countMax" val="0" />
			</agent>
			<agent type="Female">
				<spawn configName="ZombieFemale3_NewAI" />
				<item name="countMin" val="0" />
				<item name="countMax" val="0" />
			</agent>
			<item name="herdsCount" val="0" />
		</territory>"#;

/// Writes the zones into the infected territory file of the mission, a territory for each
/// name. With `replace` the zones of the kinds written go first. Zones whose event the
/// mission does not have are left out; a variant it does not have becomes its plain kind.
pub fn apply(m: &mut Mission, zones: &[InfectedZone], replace: bool, edits: &mut Vec<MissionEdit>) {
    let have: HashSet<String> = crate::mission::ce::event_names(m).into_iter().map(|n| n.to_ascii_lowercase()).collect();
    let has = |n: &str| have.contains(&n.to_ascii_lowercase());
    let mut by: Vec<(&'static str, Vec<&InfectedZone>)> = Vec::new();
    for z in zones {
        let name = if has(z.name) {
            z.name
        } else {
            match INFECTED.iter().find(|k| variant(k.event) == Some(z.name)) {
                Some(k) if has(k.event) => k.event,
                _ => continue,
            }
        };
        match by.iter_mut().find(|(n, _)| *n == name) {
            Some((_, v)) => v.push(z),
            None => by.push((name, vec![z])),
        }
    }
    if by.is_empty() {
        return;
    }
    // The kinds written, with their variants, are cleared.
    let cleared: HashSet<&str> = by.iter().flat_map(|(n, _)| {
        let base = INFECTED.iter().find(|k| k.event == *n || variant(k.event) == Some(n)).map(|k| k.event).unwrap_or(n);
        [Some(base), variant(base)]
    }).flatten().collect();
    let file = m.territory_files().into_iter().find(|f| f.to_ascii_lowercase().contains("zombie")).unwrap_or_else(|| m.key("env/zombie_territories.xml").unwrap_or_else(|| "env/zombie_territories.xml".into()));
    let stem = file.rsplit(['/', '\\']).next().unwrap_or(&file).trim_end_matches(".xml").to_string();
    let env = m.key("cfgenvironment.xml").unwrap_or_else(|| "cfgenvironment.xml".into());
    edits.push(file_edit(m, &env.clone(), |m| {
        let d = m.ensure_xml(&env, "env");
        let t = d.root.ensure_child("territories");
        super::register(t, &stem, Some(&ENV.replace("zombie_territories", &stem)));
    }));
    edits.push(file_edit(m, &file.clone(), |m| {
        let d = m.ensure_xml(&file, "territory-type");
        // The colour each kind has in the mission.
        let mut colors: HashMap<String, String> = HashMap::new();
        for t in d.root.children_named("territory") {
            if let Some(c) = t.attr("color") {
                for z in t.children_named("zone") {
                    if let Some(n) = z.attr("name") {
                        colors.entry(n.to_string()).or_insert_with(|| c.to_string());
                    }
                }
            }
        }
        if replace {
            for t in d.root.children.iter_mut() {
                if let Node::Element(t) = t {
                    if t.name == "territory" {
                        t.retain_elements(|z| z.name != "zone" || !z.attr("name").is_some_and(|n| cleared.contains(n)));
                    }
                }
            }
            d.root.retain_elements(|t| t.name != "territory" || t.elements().next().is_some());
        }
        for (name, list) in &by {
            let color = colors.get(*name).cloned().unwrap_or_else(|| style(name).0.to_string());
            let mut t = Element::new("territory").with_attr("color", color);
            for z in list {
                t.push(
                    Element::new("zone")
                        .with_attr("name", *name)
                        .with_attr("smin", "0")
                        .with_attr("smax", "0")
                        .with_attr("dmin", z.d.0.to_string())
                        .with_attr("dmax", z.d.1.to_string())
                        .with_attr("x", super::coord(z.at[0]))
                        .with_attr("z", super::coord(z.at[1]))
                        .with_attr("r", fmt_num(z.r as f64)),
                );
            }
            d.root.push(t);
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buildings_are_told_apart_by_their_folder() {
        assert_eq!(Built::of(r"DZ\structures\military\airfield\proxy\mil_aircraftshelter.p3d"), Built::Military);
        assert_eq!(Built::of(r"dz\structures\residential\medical\village_healthcare.p3d"), Built::Medical);
        assert_eq!(Built::of(r"dz\structures\residential\police\village_policestation.p3d"), Built::Police);
        assert_eq!(Built::of(r"dz\structures\residential\houses\city_firestation.p3d"), Built::Fire);
        assert_eq!(Built::of(r"dz\structures\specific\churches\chapel.p3d"), Built::Church);
        assert_eq!(Built::of(r"dz\structures\specific\prison\prison_main.p3d"), Built::Prison);
        assert_eq!(Built::of(r"dz\structures\specific\castles\castle_donjon.p3d"), Built::Castle);
        assert_eq!(Built::of(r"dz\structures\industrial\cementworks\cementworks_mixer.p3d"), Built::Industry);
        assert_eq!(Built::of(r"dz\structures\industrial\sheds\shed_open_small.p3d"), Built::Other);
        assert_eq!(Built::of(r"dz\structures\residential\tenements\tenement_small.p3d"), Built::Block);
        assert_eq!(Built::of(r"dz\structures\residential\houses\house_1w01.p3d"), Built::House);
    }

    /// The map of [`super::super::tests`] (sea below z = 500) with a coast town of blocks, a village inland, a
    /// military base far from the sea, a church and a lone farm.
    fn with_buildings() -> Layout {
        let mut l = super::super::tests::layout();
        let mut b = Vec::new();
        let mut put = |x: f32, z: f32, k: Built, n: usize| {
            for i in 0..n {
                b.push(([x + (i % 4) as f32 * 15.0, z + (i / 4) as f32 * 15.0], k));
            }
        };
        put(1500.0, 700.0, Built::Block, 12);
        put(2000.0, 3000.0, Built::House, 16);
        put(2050.0, 3050.0, Built::Church, 1);
        put(3200.0, 3700.0, Built::Military, 12);
        put(500.0, 3000.0, Built::Other, 3);
        put(3500.0, 1200.0, Built::Other, 1);
        for (p, k) in &b {
            if *k != Built::Other {
                let c = l.cell_of(*p).unwrap();
                l.houses[c] = l.houses[c].max(6);
            }
        }
        l.buildings = b;
        l
    }

    #[test]
    fn infected_go_where_the_buildings_are() {
        let l = with_buildings();
        let s = Settings::default();
        let zones = plan(&l, &s);
        let names = |n: &str| zones.iter().filter(|z| z.name == n).collect::<Vec<_>>();
        let near = |z: &InfectedZone, x: f32, y: f32| (z.at[0] - x).hypot(z.at[1] - y) < 150.0;
        // The town is on the coast: Tier1.
        assert!(!names("InfectedCityTier1").is_empty() && names("InfectedCityTier1").iter().all(|z| near(z, 1520.0, 720.0)), "{zones:?}");
        assert!(names("InfectedCity").is_empty());
        assert!(!names("InfectedVillage").is_empty() && names("InfectedVillage").iter().all(|z| near(z, 2020.0, 3020.0)));
        assert_eq!(names("InfectedReligious").len(), 1);
        assert!(!names("InfectedArmyHard").is_empty(), "a big base inland: {zones:?}");
        assert_eq!(names("InfectedSolitude").len(), 1, "the farm, not the lone shed: {zones:?}");
        assert!(zones.iter().all(|z| (25.0..=160.0).contains(&z.r) && z.d.0 <= z.d.1));
        assert!(zones.iter().all(|z| l.dry_reach(z.at, z.r, false) >= z.r), "no zone reaches into the water: {zones:?}");
        // More infected in each zone, not more zones.
        let more = plan(&l, &Settings { infected_density: 2.0, ..Default::default() });
        assert_eq!(more.len(), zones.len());
        assert!(more.iter().zip(&zones).all(|(a, b)| a.d.1 >= b.d.1));
    }

    #[test]
    fn zones_go_into_the_territory_file() {
        let l = with_buildings();
        let zones = plan(&l, &Settings::default());
        let mut m = crate::mission::templates::new_mission(&crate::world::WorldMeta::new("T", 256, 16.0));
        let events = m.ce_files("events")[0].clone();
        let d = m.xml_mut(&events).unwrap();
        for e in ["InfectedCity", "InfectedVillage", "InfectedArmy", "InfectedArmyHard", "InfectedSolitude", "InfectedReligious"] {
            d.root.push(Element::new("event").with_attr("name", e));
        }
        m.put("env/zombie_territories.xml", crate::mission::FileData::Xml(crate::mission::xml::parse_str(r#"<territory-type><territory color="1"><zone name="InfectedCity" smin="0" smax="0" dmin="1" dmax="2" x="9" z="9" r="50"/><zone name="InfectedNBC" smin="0" smax="0" dmin="1" dmax="2" x="9" z="9" r="50"/></territory></territory-type>"#).unwrap()));
        let mut edits = Vec::new();
        apply(&mut m, &zones, true, &mut edits);
        assert_eq!(edits.len(), 2);
        let t = m.xml("env/zombie_territories.xml").unwrap();
        let all: Vec<(String, String)> = t.root.children_named("territory").flat_map(|t| t.children_named("zone").map(move |z| (z.attr("name").unwrap().to_string(), t.attr("color").unwrap_or("").to_string()))).collect();
        // The old town zone is replaced, the NBC zone stays; the mission has no Tier1, so the
        // coast town is a plain town, in the colour the mission gives towns.
        assert!(all.iter().any(|(n, _)| n == "InfectedNBC"));
        assert!(!all.iter().any(|(n, _)| n == "InfectedCityTier1"));
        let towns: Vec<&(String, String)> = all.iter().filter(|(n, _)| n == "InfectedCity").collect();
        assert!(!towns.is_empty() && towns.iter().all(|(_, c)| c == "1"));
        assert!(towns.len() == zones.iter().filter(|z| z.name.starts_with("InfectedCity")).count());
        let env = m.xml("cfgenvironment.xml").unwrap();
        assert!(env.root.child("territories").unwrap().children_named("territory").any(|t| t.attr("name") == Some("ZombieTest")));
        // Twice: nothing doubles.
        apply(&mut m, &zones, true, &mut Vec::new());
        let again = m.xml("env/zombie_territories.xml").unwrap().root.children_named("territory").flat_map(|t| t.children_named("zone")).count();
        assert_eq!(again, all.len());
        assert_eq!(m.xml("cfgenvironment.xml").unwrap().root.child("territories").unwrap().children_named("territory").filter(|t| t.attr("name") == Some("ZombieTest")).count(), 1);
    }
}
