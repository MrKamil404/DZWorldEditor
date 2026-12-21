//! The concrete dam of a hydro power station, made as models of its own: a gravity dam with an
//! upright face to the water and a sloped one below, a road on its top between low walls, and a
//! spillway where the river goes through, its sill a little over the water and the road on a
//! deck over it. The models are made like the generated bridges (`road_net::structure`), of the
//! game's concrete, with solid parts and a roadway, and go into the `generated_dams` folder of
//! the map, which Build packs into a PBO of its own. They are made again from the dam line and
//! the ground where they are missing (a project moved to another computer), like the water.
//!
//! The game has no dam this size except the pieces of the Kirov dam of Takistan
//! (`dz\structures_takistan\industrial\dam`, measured with a probe of their ODOL files):
//! * blocks of the body 49 m wide (`KirovDam_Front_*`, `KirovDam_Back_*`), up to 47 m high, an
//!   overflow (`KirovDam_Overflow_*`), outlets, a road for the top (`KirovDam_Road*`), penstocks
//!   (`KirovDam_Penstock_*`, straight ones 36.5 m long along z) and houses;
//! * `KirovDam_PowerPlant`, a power house with an interior: more than 20 doors, floors on several
//!   levels and ladders, its box x -8.5..20.6, y -6..17.2, z -13.1..17.2.
//!
//! They come with the game in `nasdara\addons`, apart from the base game like the Sakhal ones.
//!
//! No map of the game on the work drive places them, so how they go together was read from their
//! shapes (side and top pictures of their visual LODs). It is a buttress dam with arches between
//! the buttresses, its face to the water sloping about 0.6 m per metre, its back upright:
//! * `Back_Bottom` (28.9 m high, face from z -14.7 at the bottom, back at z 26.5) carries
//!   `Back_Top` (41.3 m) 16.5 m further down the valley, so their faces run on: 70.3 m in all,
//!   the top at z 25 of the lower block.
//! * The `Front` slabs, turned round, lie on that face: `Front_Bottom` 11.1 m before the lower
//!   block and `Front_Top` 20.85 m over it.
//! * `Road` has its roadway 17.8 m over its origin, put at the top.
//! * `Overflow_Top` (13.2 m wide, 46 m high) is the spillway: a block at the top (z -17.5) and a
//!   chute down the valley to z 13.8.

use crate::dams::DamGen;
use crate::road_net::structure::{self, v_add, v_mul, v_sub, Builder, V};
use crate::road_net::Piece;
use crate::terrain::Heightmap;
use serde::{Deserialize, Serialize};

/// Folder of the map the models go into, packed by Build.
pub const FOLDER: &str = "generated_dams";

/// The power house of the game, with an interior, and the penstocks laid to it.
pub const POWER_PLANT: &str = r"dz\structures_takistan\industrial\dam\kirovdam_powerplant.p3d";
pub const PENSTOCK: &str = r"dz\structures_takistan\industrial\dam\kirovdam_penstock_straight.p3d";
const KIROV: &str = r"dz\structures_takistan\industrial\dam\";
/// Width of a piece of the Kirov dam, along the line.
const KIROV_BAY: f32 = 49.0;
/// Height of the Kirov dam from the bottom of its lowest blocks to the road.
const KIROV_HEIGHT: f32 = 70.26;
/// The pieces of a bay of the Kirov dam: model, metres down the valley from the line, metres
/// over the bottom, turned round, and their height (left out where the ground is over them).
const KIROV_BAY_PIECES: [(&str, f32, f32, bool, f32); 5] = [
    ("kirovdam_back_bottom.p3d", -24.6, 0.0, false, 28.9),
    ("kirovdam_back_top.p3d", -8.1, 28.92, false, 41.3),
    ("kirovdam_front_bottom.p3d", -35.7, 0.0, true, 20.85),
    ("kirovdam_front_top.p3d", -23.5, 20.85, true, 47.3),
    ("kirovdam_road.p3d", 0.0, KIROV_HEIGHT - 17.77, false, 20.7),
];
/// The spillway: its x from the left to the right of its origin, and where it stands.
const KIROV_OVERFLOW: (&str, f32, f32) = ("kirovdam_overflow_top.p3d", -6.13, 7.09);

/// Length of a straight penstock, along its z.
const PENSTOCK_LENGTH: f32 = 36.5;
/// Metres between the points the body is cut at.
const STEP: f32 = 4.0;
/// How far the body goes on past the ends of the line, into the sides of the valley.
const INTO_SIDES: f32 = 6.0;
/// The low walls along the top.
const PARAPET: [f64; 2] = [0.35, 1.1];

/// What stands at the foot of a hydro dam.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerHouse {
    /// Nothing.
    None,
    /// The power house of the game (Takistan), with an interior. Also a kind from a newer
    /// version.
    #[default]
    #[serde(other)]
    Game,
}

impl PowerHouse {
    pub const ALL: [PowerHouse; 2] = [PowerHouse::Game, PowerHouse::None];
    pub fn name(self) -> &'static str {
        match self {
            PowerHouse::None => "None",
            PowerHouse::Game => "Power plant of Takistan",
        }
    }
}

/// What the body of a hydro dam is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DamBody {
    /// The buttress dam of Takistan, of the game's pieces.
    Kirov,
    /// Models of its own, fitted to the valley. Also a kind from a newer version.
    #[default]
    #[serde(other)]
    Generated,
}

impl DamBody {
    pub const ALL: [DamBody; 2] = [DamBody::Generated, DamBody::Kirov];
    pub fn name(self) -> &'static str {
        match self {
            DamBody::Generated => "Generated",
            DamBody::Kirov => "Kirov dam of Takistan",
        }
    }
}

/// The settings of a hydro dam.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HydroDam {
    pub body: DamBody,
    /// Width of the spillway, in metres; 0 for none.
    pub spillway: f32,
    /// Metres the lower face reaches out per metre of height.
    pub batter: f32,
    pub house: PowerHouse,
    /// The model of the power house.
    pub house_model: String,
    /// Penstocks from the dam to the power house.
    pub pipes: bool,
}

impl Default for HydroDam {
    fn default() -> Self {
        Self { body: DamBody::Generated, spillway: 24.0, batter: 0.75, house: PowerHouse::Game, house_model: POWER_PLANT.into(), pipes: true }
    }
}

/// One cut through the dam: the top on the side of the water and the other, the foot of the
/// sloped face and the foot under the water side.
#[derive(Clone, Copy, Debug)]
struct Cut {
    t: f64,
    corners: [V; 4],
}

/// The models of the dam along `line` with its top at `crest`, the water on the side `toward`
/// gives (1 to the right of the line, -1 to the left), and the spillway `gate` metres along the
/// line with its sill at `sill`.
pub fn pieces(h: &Heightmap, line: &[[f32; 2]], crest: f32, sill: f32, toward: f32, gate: Option<f32>, g: &DamGen, map_id: &str) -> Vec<Piece> {
    let total: f32 = line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
    if total < 1.0 {
        return Vec::new();
    }
    let half = (g.crest_width * 0.5).max(1.5) as f64;
    let batter = g.hydro.batter.clamp(0.2, 2.0) as f64;
    let mut b = Builder::new(map_id, (total + 2.0 * INTO_SIDES) as f64, "concrete").in_folder(map_id, FOLDER);
    let skin = b.skin(structure::material("concrete_old", "concrete"));
    // A cut at `s` metres along the line, its top at `top`.
    let cut = |s: f32, top: f32| -> Cut {
        let (p, right) = crate::dams::point_along(line, s);
        let n = [(right[0] * toward) as f64, (right[1] * toward) as f64];
        let at = |d: f64| [p[0] as f64 + n[0] * d, p[1] as f64 + n[1] * d];
        let ground = |d: f64| { let q = at(d); h.sample(q[0] as f32, q[1] as f32) as f64 };
        let top = top as f64;
        let mut foot = top;
        let mut reach = half;
        for _ in 0..3 {
            let lowest = (0..=8).map(|k| ground(half - (half + reach) * k as f64 / 8.0)).fold(f64::MAX, f64::min);
            foot = (lowest - 1.5).min(top - 1.0);
            reach = half + (crest as f64 - foot) * batter;
        }
        let up = |q: [f64; 2], y: f64| [q[0], y, q[1]];
        Cut { t: (s + INTO_SIDES) as f64, corners: [up(at(half), top), up(at(-half), top), up(at(-reach), foot), up(at(half), foot)] }
    };
    let stations = |from: f32, to: f32| -> Vec<f32> {
        let n = ((to - from) / STEP).ceil().max(1.0) as usize;
        (0..=n).map(|k| from + (to - from) * k as f32 / n as f32).collect()
    };
    let spill = gate.filter(|_| g.hydro.spillway > 0.5).map(|a| {
        let w = g.hydro.spillway.min(total * 0.8);
        (a.clamp(w * 0.5, total - w * 0.5) - w * 0.5, a.clamp(w * 0.5, total - w * 0.5) + w * 0.5)
    });
    let runs: Vec<(f32, f32, bool)> = match spill {
        Some((a, z)) => vec![(-INTO_SIDES, a, false), (a, z, true), (z, total + INTO_SIDES, false)],
        None => vec![(-INTO_SIDES, total + INTO_SIDES, false)],
    };
    let crest_y = crest as f64;
    for (from, to, spillway) in runs {
        let top = if spillway { sill } else { crest };
        let cuts: Vec<Cut> = stations(from, to).into_iter().map(|s| cut(s, top)).collect();
        for pair in cuts.windows(2) {
            let (p, q) = (pair[0], pair[1]);
            let t = (p.t + q.t) * 0.5;
            let mid = v_mul(p.corners.iter().chain(&q.corners).fold([0.0; 3], |a, c| v_add(a, *c)), 0.125);
            let length = (q.t - p.t).abs();
            // Top, face to the water, sloped face, bottom.
            for (i, j) in [(0, 1), (3, 0), (1, 2), (2, 3)] {
                let face = [p.corners[i], q.corners[i], q.corners[j], p.corners[j]];
                let centre = v_mul(face.iter().fold([0.0; 3], |a, c| v_add(a, *c)), 0.25);
                let across = structure::v_len(v_sub(p.corners[j], p.corners[i]));
                b.face(t, skin, &face, &[[p.t, 0.0], [p.t + length, 0.0], [p.t + length, across], [p.t, across]], v_sub(centre, mid), false);
            }
            b.hull(t, [p.corners[0], p.corners[1], p.corners[2], p.corners[3], q.corners[0], q.corners[1], q.corners[2], q.corners[3]]);
            if !spillway {
                b.walk(t, "concrete_ext", [p.corners[0], q.corners[0], q.corners[1], p.corners[1]]);
                // Low walls along both edges of the top.
                for (e, inward) in [(0usize, 1usize), (1, 0)] {
                    let edge = |c: &Cut| v_add(c.corners[e], v_mul(v_sub(c.corners[inward], c.corners[e]), PARAPET[0] * 0.5 / (2.0 * half)));
                    let lift = [0.0, PARAPET[1] * 0.5, 0.0];
                    let corners = b.beam(t, skin, v_add(edge(&p), lift), v_add(edge(&q), lift), PARAPET[0], PARAPET[1], true);
                    b.hull(t, corners);
                }
            }
        }
        // The ends of each stretch: a step down to the spillway, or the end in the hillside.
        for (c, sign) in [(cuts[0], -1.0), (cuts[cuts.len() - 1], 1.0)] {
            let along = v_sub(cut(c.t as f32 - INTO_SIDES + sign as f32, top).corners[0], c.corners[0]);
            let size = structure::v_len(v_sub(c.corners[0], c.corners[2]));
            b.face(c.t, skin, &c.corners, &[[0.0, 0.0], [size, 0.0], [size, size], [0.0, size]], along, false);
        }
        if spillway && cuts.len() >= 2 {
            // The road crosses on a deck, on piers standing on the sill.
            let (first, last) = (cuts[0], cuts[cuts.len() - 1]);
            let middle = |c: &Cut, y: f64| { let m = v_mul(v_add(c.corners[0], c.corners[1]), 0.5); [m[0], y, m[2]] };
            let deck = 1.0;
            let width = 2.0 * half;
            let t = (first.t + last.t) * 0.5;
            let corners = b.beam(t, skin, middle(&first, crest_y - deck * 0.5), middle(&last, crest_y - deck * 0.5), width, deck, false);
            b.hull(t, corners);
            let (a0, a1, b1, b0) = (corners[4], corners[5], corners[6], corners[7]);
            b.walk(t, "concrete_ext", [a0, a1, b1, b0]);
            for side in [-1.0, 1.0] {
                let off = |c: &Cut| v_add(middle(c, crest_y + PARAPET[1] * 0.5), v_mul(v_unit_across(c), side * (half - PARAPET[0] * 0.5)));
                let corners = b.beam(t, skin, off(&first), off(&last), PARAPET[0], PARAPET[1], true);
                b.hull(t, corners);
            }
            let piers = ((last.t - first.t) / 8.0).floor() as usize;
            for k in 1..piers.max(1) {
                let c = cut(first.t as f32 - INTO_SIDES + (last.t - first.t) as f32 * k as f32 / piers.max(1) as f32, sill);
                let corners = b.beam(c.t, skin, middle(&c, sill as f64), middle(&c, crest_y - deck), 1.5, width * 0.8, false);
                b.hull(c.t, corners);
            }
        }
    }
    b.pieces("house", "hide")
}

/// The unit vector across the dam at a cut, from its sloped side to the water.
fn v_unit_across(c: &Cut) -> V {
    structure::v_unit(v_sub(c.corners[0], c.corners[1]))
}

/// Writes the models into the folder of the generated water under `root` and places them; with
/// no `root` the models are only placed.
pub fn place(w: &mut crate::world::World, root: Option<&std::path::Path>, pieces: Vec<Piece>) -> anyhow::Result<Vec<crate::objects::Obj>> {
    let map_id = w.meta.map_id.clone();
    let dir = root.map(|r| r.join(&map_id).join(FOLDER));
    if let Some(d) = &dir {
        std::fs::create_dir_all(d)?;
    }
    let mut out = Vec::new();
    for p in pieces {
        let name = write_piece(dir.as_deref(), &p)?;
        let model = w.objects.intern(&format!("{}\\{FOLDER}\\{name}", map_id.to_ascii_lowercase()));
        out.push(crate::objects::Obj { x: p.origin[0], z: p.origin[1], elevation: p.height.unwrap_or(0.0), yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: crate::objects::FLAG_ABSOLUTE });
    }
    Ok(out)
}

/// Writes the model of a piece and its materials into `dir`; its name, from what it holds.
fn write_piece(dir: Option<&std::path::Path>, p: &Piece) -> anyhow::Result<String> {
    let bytes = p.model.write();
    let name = format!("dam_{:016x}.p3d", crate::road_net::fnv(&bytes));
    if let Some(d) = dir {
        std::fs::create_dir_all(d)?;
        for (path, text) in &p.materials {
            let file = d.join(path.rsplit('\\').next().unwrap_or(path).to_ascii_lowercase());
            if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
                crate::fsutil::atomic_write(&file, text.as_bytes())?;
            }
        }
        let file = d.join(&name);
        if !file.is_file() {
            crate::fsutil::atomic_write(&file, &bytes)?;
        }
    }
    Ok(name)
}

/// Whether a model is one of the generated dams.
pub fn is_generated_dam(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.contains(&format!("\\{FOLDER}\\")) || p.contains(&format!("/{FOLDER}/"))
}

fn config_cpp(map_id: &str) -> String {
    format!("class CfgPatches {{\n    class {map_id}_{FOLDER} {{\n        units[] = {{}};\n        weapons[] = {{}};\n        requiredVersion = 0.1;\n        requiredAddons[] = {{\"DZ_Data\"}};\n    }};\n}};\n")
}

/// Makes `P:\<map_id>\generated_dams\` match the dams in `w`: makes the models it uses again
/// where they are missing, removes those it no longer uses (but not those another project of the
/// map uses, see [`crate::fsutil::prune_shared`]) and writes `config.cpp`.
pub fn sync_folder(w: &crate::world::World, root: &std::path::Path) -> anyhow::Result<()> {
    let dir = root.join(&w.meta.map_id).join(FOLDER);
    let used: std::collections::HashSet<String> = w.objects.iter().map(|(_, o)| w.objects.model_path(o)).filter(|p| is_generated_dam(p)).filter_map(|p| p.rsplit(['\\', '/']).next().map(|n| n.to_ascii_lowercase())).collect();
    if used.is_empty() && !dir.is_dir() {
        return Ok(());
    }
    if used.iter().any(|n| !dir.join(n).is_file()) {
        for g in &w.generators {
            let crate::library::GeneratorKind::Dam(d) = &g.kind else { continue };
            if d.kind != crate::dams::DamKind::Hydro || g.objects.is_empty() {
                continue;
            }
            let Some(line) = g.target.shapes(w, crate::shapes::ShapeKind::Polyline).into_iter().next() else { continue };
            let line = crate::gen::prepare_line(&line.points, &d.line);
            let rivers: Vec<crate::rivers::Course> = w.generators.iter().filter(|o| o.id != g.id).flat_map(|o| o.courses.iter().cloned()).collect();
            let Ok(pieces) = crate::dams::hydro_pieces(&w.base, &line, d, &rivers, &w.meta.map_id) else { continue };
            for p in &pieces {
                let bytes = p.model.write();
                if used.contains(&format!("dam_{:016x}.p3d", crate::road_net::fnv(&bytes))) {
                    write_piece(Some(&dir), p)?;
                }
            }
        }
    }
    if !crate::fsutil::prune_shared(&dir, &w.meta.project_id, &used, |n| n.ends_with(".p3d"))? {
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(());
    }
    crate::fsutil::atomic_write(&dir.join("config.cpp"), config_cpp(&w.meta.map_id).as_bytes())?;
    Ok(())
}

/// The Kirov dam of Takistan along `line`, its road at `crest`, the water on the side `toward`
/// gives, and its spillway `gate` metres along the line: bays of 49 m out from the spillway to
/// past both ends, each with the blocks, the slabs of the face and the road. Blocks the ground
/// covers are left out.
pub fn kirov(w: &mut crate::world::World, line: &[[f32; 2]], crest: f32, toward: f32, gate: f32) -> Vec<crate::objects::Obj> {
    let total: f32 = line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
    let bottom = crest - KIROV_HEIGHT;
    let gate = gate.clamp(0.0, total);
    let half = KIROV_BAY * 0.5;
    let mut centres: Vec<f32> = Vec::new();
    let mut c = gate + KIROV_OVERFLOW.2 + half;
    while c - half < total {
        centres.push(c);
        c += KIROV_BAY;
    }
    let mut c = gate + KIROV_OVERFLOW.1 - half;
    while c + half > 0.0 {
        centres.push(c);
        c -= KIROV_BAY;
    }
    let mut out = Vec::new();
    let mut put = |w: &mut crate::world::World, along: f32, model: &str, down_by: f32, over: f32, round: bool| {
        let (p, right) = crate::dams::point_along(line, along);
        let down = [-right[0] * toward, -right[1] * toward];
        let at = [p[0] + down[0] * down_by, p[1] + down[1] * down_by];
        let yaw = down[0].atan2(down[1]).to_degrees() + if round { 180.0 } else { 0.0 };
        let model = w.objects.intern(&format!("{KIROV}{model}"));
        out.push(crate::objects::Obj { x: at[0], z: at[1], elevation: bottom + over, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: crate::objects::FLAG_ABSOLUTE });
    };
    for along in centres {
        for (model, down_by, over, round, height) in KIROV_BAY_PIECES {
            // Left out when the ground over its whole width is above its top.
            let (_, right) = crate::dams::point_along(line, along);
            let down = [-right[0] * toward, -right[1] * toward];
            let under = (-2..=2).map(|k| {
                let (q, _) = crate::dams::point_along(line, along + k as f32 * KIROV_BAY / 5.0);
                w.base.sample(q[0] + down[0] * down_by, q[1] + down[1] * down_by)
            }).fold(f32::MAX, f32::min);
            if under > bottom + over + height {
                continue;
            }
            put(w, along, model, down_by, over, round);
        }
    }
    put(w, gate, KIROV_OVERFLOW.0, 17.5, KIROV_HEIGHT - 46.43, false);
    out
}

/// The power house at the foot of the dam beside the spillway, where the ground under it is
/// flattest and lowest, and two penstocks from the foot of the dam to it.
pub fn power_house(w: &mut crate::world::World, line: &[[f32; 2]], crest: f32, toward: f32, gate: f32, g: &DamGen) -> Vec<crate::objects::Obj> {
    let kirov = g.hydro.body == DamBody::Kirov;
    if g.hydro.house == PowerHouse::None || g.hydro.house_model.trim().is_empty() {
        return Vec::new();
    }
    let total: f32 = line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
    let gap = if g.hydro.pipes { PENSTOCK_LENGTH } else { 8.0 };
    let h = &w.base;
    // Where the house would stand `along` the line, its centre, the ground under its corners
    // and the direction down the valley.
    let spot = |along: f32| {
        let (p, right) = crate::dams::point_along(line, along);
        let down = [-right[0] * toward, -right[1] * toward];
        // The Kirov dam stands upright on the side down the valley.
        let toe = if kirov { 4.0 } else { g.crest_width * 0.5 + (crest - h.sample(p[0], p[1])).max(0.0) * g.hydro.batter };
        let out = toe + gap + 15.0;
        let at = [p[0] + down[0] * out, p[1] + down[1] * out];
        let corners: Vec<f32> = [(-14.0f32, -14.0f32), (-14.0, 14.0), (14.0, -14.0), (14.0, 14.0), (0.0, 0.0)].iter().map(|(a, b)| h.sample(at[0] + down[0] * a + right[0] * b, at[1] + down[1] * a + right[1] * b)).collect();
        (p, right, down, toe, at, corners)
    };
    let clear = if kirov { 7.0 + 16.0 } else { g.hydro.spillway * 0.5 + 16.0 };
    let best = (0..=24)
        .flat_map(|k| [gate + clear + k as f32 * 2.0, gate - clear - k as f32 * 2.0])
        .filter(|a| (0.0..=total).contains(a))
        .map(|a| {
            let c = spot(a).5;
            let (lo, hi) = c.iter().fold((f32::MAX, f32::MIN), |(l, u), v| (l.min(*v), u.max(*v)));
            (a, (hi - lo) + 0.5 * (lo - crest + 30.0).max(0.0))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(a, _)| a)
        .unwrap_or(gate);
    let (p, right, down, toe, at, corners) = spot(best);
    let floor = corners.iter().copied().fold(f32::MAX, f32::min);
    let yaw = down[0].atan2(down[1]).to_degrees();
    let mut out = Vec::new();
    let house = w.objects.intern(g.hydro.house_model.trim());
    out.push(crate::objects::Obj { x: at[0], z: at[1], elevation: floor, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: house, flags: crate::objects::FLAG_ABSOLUTE });
    if g.hydro.pipes {
        let pipe = w.objects.intern(PENSTOCK);
        for k in [-1.0f32, 1.0] {
            let m = [p[0] + down[0] * (toe + gap * 0.5) + right[0] * k * 4.0, p[1] + down[1] * (toe + gap * 0.5) + right[1] * k * 4.0];
            out.push(crate::objects::Obj { x: m[0], z: m[1], elevation: 0.0, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: pipe, flags: 0 });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dams::DamKind;
    use forest_core::mlod::{LOD_GEOMETRY, LOD_ROADWAY};

    /// A valley running north (z), its floor at 55 m where the dam stands, the sides rising 1 m
    /// per 4 m.
    fn valley() -> Heightmap {
        let mut h = Heightmap::new(200, 200, 2.0, 0.0);
        for j in 0..200 {
            for i in 0..200 {
                let (x, z) = (i as f32 * 2.0, j as f32 * 2.0);
                h.set(i, j, 50.0 + z / 20.0 + (x - 200.0).abs() / 4.0);
            }
        }
        h
    }

    #[test]
    fn a_hydro_dam_has_a_body_a_spillway_a_road_and_a_power_house() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        let dir = tempfile::tempdir().unwrap();
        let line = [[140.0, 100.0], [260.0, 100.0]];
        let g = DamGen { kind: DamKind::Hydro, ..Default::default() };
        let made = crate::dams::run(&mut w, Some(dir.path()), &line, &g, &g.shore, true, &[]).unwrap();
        assert!(made.modifier.is_none(), "concrete, not earth");
        let path = |o: &crate::objects::Obj| w.objects.models[o.model as usize].path.clone();
        let body: Vec<_> = made.objects.iter().filter(|o| path(o).contains("\\dam_")).collect();
        assert!(body.len() >= 4, "{}", body.len());
        let folder = dir.path().join("damtest").join(FOLDER);
        let mut top = f32::MIN;
        let mut walked = 0;
        for o in &body {
            let name = path(o).rsplit('\\').next().unwrap().to_string();
            let model = forest_core::mlod::Model::read(&std::fs::read(folder.join(&name)).unwrap()).expect("valid MLOD");
            let geo = model.lod(LOD_GEOMETRY).unwrap();
            assert!(!geo.faces.is_empty() && geo.property("autocenter").as_deref() == Some("0"));
            walked += model.lod(LOD_ROADWAY).map_or(0, |l| l.faces.len());
            let (_, hi) = model.lod(1.0).unwrap().bounds().unwrap();
            top = top.max(o.elevation + hi[1]);
        }
        assert!(walked > 0, "the road on the top can be walked on");
        // The low walls stand on the top of the dam, at the height of the lower end of the line.
        assert!((top - (70.0 + PARAPET[1] as f32)).abs() < 0.05, "{top}");
        assert!(folder.join("s_concrete_old.rvmat").is_file());
        // The power house and two penstocks stand below the dam, to the south.
        let house: Vec<_> = made.objects.iter().filter(|o| path(o) == POWER_PLANT).collect();
        assert_eq!(house.len(), 1);
        assert!(house[0].z < 100.0 - 20.0, "{}", house[0].z);
        // Beside the spillway in the middle of the valley, not up its side.
        assert!((house[0].x - 200.0).abs() < 50.0 && (house[0].x - 200.0).abs() > 20.0, "{}", house[0].x);
        assert_eq!(made.objects.iter().filter(|o| path(o) == PENSTOCK).count(), 2);
        // Without a power house only the dam is made.
        let mut bare = g.clone();
        bare.hydro.house = PowerHouse::None;
        let made = crate::dams::run(&mut w, Some(dir.path()), &line, &bare, &bare.shore, true, &[]).unwrap();
        assert!(!made.objects.iter().any(|o| { let p = w.objects.models[o.model as usize].path.clone(); p == POWER_PLANT || p == PENSTOCK }));
    }

    #[test]
    fn the_spillway_is_lower_than_the_top_and_the_road_crosses_it_on_a_deck() {
        let h = valley();
        let line = [[140.0, 100.0], [260.0, 100.0]];
        let g = DamGen { kind: DamKind::Hydro, ..Default::default() };
        // The water to the north, the left of the line: the sloped face is to the south.
        let with = pieces(&h, &line, 70.0, 68.8, -1.0, Some(60.0), &g, "damtest");
        let without = pieces(&h, &line, 70.0, 68.8, -1.0, None, &DamGen { kind: DamKind::Hydro, hydro: HydroDam { spillway: 0.0, ..Default::default() }, ..Default::default() }, "damtest");
        // The roadway over the middle of the valley: on the deck, at the top, in both.
        let road_at = |pcs: &[Piece], x: f32| -> Vec<f32> {
            pcs.iter().flat_map(|p| {
                let o = [p.origin[0], p.height.unwrap(), p.origin[1]];
                p.model.lod(LOD_ROADWAY).map(|l| l.points.iter().map(|(q, _)| [q[0] + o[0], q[1] + o[1], q[2] + o[2]]).filter(|q| (q[0] - x).abs() < 13.0).map(|q| q[1]).collect::<Vec<_>>()).unwrap_or_default()
            }).collect()
        };
        assert!(road_at(&with, 200.0).iter().all(|y| (y - 70.0).abs() < 0.01), "{:?}", road_at(&with, 200.0));
        assert!(!road_at(&without, 200.0).is_empty());
        // The sill of the spillway is under the top: the body there reaches only to it.
        let solid_top_at = |pcs: &[Piece], x: f32| -> f32 {
            pcs.iter().flat_map(|p| {
                let o = [p.origin[0], p.height.unwrap(), p.origin[1]];
                p.model.lod(1.0).unwrap().points.iter().map(move |(q, _)| [q[0] + o[0], q[1] + o[1], q[2] + o[2]]).filter(|q| (q[0] - x).abs() < 2.1 && q[2] < 100.0 - 2.0).map(|q| q[1]).collect::<Vec<_>>()
            }).fold(f32::MIN, f32::max)
        };
        assert!((solid_top_at(&with, 192.0) - 68.8).abs() < 0.01, "{}", solid_top_at(&with, 192.0));
        // Without a spillway the top and its low walls run on there.
        assert!((solid_top_at(&without, 192.0) - 70.0 - PARAPET[1] as f32).abs() < 0.01, "{}", solid_top_at(&without, 192.0));
    }

    #[test]
    fn missing_dam_models_are_made_again_and_unused_ones_go() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        w.meta.project_id = "p".into();
        let line = vec![[140.0, 100.0], [260.0, 100.0]];
        w.shape_layers = vec![crate::shapes::ShapeLayer { name: "S".into(), visible: true, shapes: vec![crate::shapes::MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: crate::shapes::ShapeKind::Polyline, points: line.clone(), attributes: Vec::new() }] }];
        let dir = tempfile::tempdir().unwrap();
        let g = DamGen { kind: DamKind::Hydro, ..Default::default() };
        let made = crate::dams::run(&mut w, Some(dir.path()), &line, &g, &g.shore, true, &[]).unwrap();
        let ids: Vec<u32> = made.objects.iter().map(|o| w.objects.insert(*o)).collect();
        w.generators.push(crate::library::GeneratorInstance { id: 1, name: "Dam".into(), kind: crate::library::GeneratorKind::Dam(g), target: crate::library::GenTarget::Shape { layer: "S".into(), index: 0 }, objects: ids.clone(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new() });
        let folder = dir.path().join("damtest").join(FOLDER);
        let models = || -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(&folder).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".p3d")).collect()).unwrap_or_default();
            v.sort();
            v
        };
        sync_folder(&w, dir.path()).unwrap();
        let all = models();
        assert!(all.len() >= 4 && folder.join("config.cpp").is_file());
        // A project moved to another computer: the models are made again from the line.
        std::fs::remove_dir_all(&folder).unwrap();
        sync_folder(&w, dir.path()).unwrap();
        assert_eq!(models(), all);
        // Without the dam the folder goes.
        for id in ids {
            w.objects.remove(id);
        }
        w.generators.clear();
        sync_folder(&w, dir.path()).unwrap();
        assert!(!folder.exists());
    }

    #[test]
    fn the_kirov_dam_is_laid_in_bays_out_from_its_spillway() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        let line = [[140.0, 100.0], [260.0, 100.0]];
        // Water to the north, the left of the line; the spillway 60 m along, at x 200.
        let made = kirov(&mut w, &line, 70.0, -1.0, 60.0);
        let path = |o: &crate::objects::Obj| w.objects.models[o.model as usize].path.to_ascii_lowercase();
        let overflow: Vec<_> = made.iter().filter(|o| path(o).ends_with("kirovdam_overflow_top.p3d")).collect();
        assert_eq!(overflow.len(), 1);
        // Its block at the top on the line, the chute down the valley (south, -z).
        assert!((overflow[0].x - 200.0).abs() < 0.01 && (overflow[0].z - (100.0 - 17.5)).abs() < 0.01, "{:?}", overflow[0]);
        assert!((overflow[0].elevation + 46.43 - 70.0).abs() < 0.01);
        assert!((overflow[0].yaw.abs() - 180.0).abs() < 0.01, "+z faces down the valley: {}", overflow[0].yaw);
        // Roads on the line at the height of the top, one per bay, side by side with the spillway.
        let mut roads: Vec<f32> = made.iter().filter(|o| path(o).ends_with("kirovdam_road.p3d")).inspect(|o| assert!((o.elevation + 17.77 - 70.0).abs() < 0.01 && (o.z - 100.0).abs() < 0.01)).map(|o| o.x).collect();
        roads.sort_by(f32::total_cmp);
        assert_eq!(roads.len(), 4, "{roads:?}");
        assert!((roads[1] - (200.0 - 6.13 - 24.5)).abs() < 0.01 && (roads[2] - (200.0 + 7.09 + 24.5)).abs() < 0.01, "{roads:?}");
        // The lower blocks stand only where the valley is deep enough to show them.
        let low = made.iter().filter(|o| path(o).ends_with("kirovdam_back_bottom.p3d")).count();
        assert!(low < roads.len(), "{low}");
    }

    #[test]
    fn an_unknown_power_house_opens_as_the_game_one() {
        let h: HydroDam = serde_json::from_str(r#"{"house":"Castle","body":"Marble","spillway":10.0}"#).unwrap();
        assert_eq!((h.house, h.body, h.spillway), (PowerHouse::Game, DamBody::Generated, 10.0));
    }
}
