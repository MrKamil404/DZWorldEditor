//! Character walk / playtest controller: capsule physics, ODOL Geometry & RoadWay collisions,
//! building doors (hinged and sliding), obstacle climbing/vaulting (1.1 / 1.5 / 1.9 m),
//! crouching, crawling, swimming, ladders, and 1PP/3PP camera collision.
//!
//! Pure core logic with no GUI dependencies; `dz-editor` drives it per frame and renders the
//! animated character and moving door leaves from its state.

use crate::model_info::{ModelDb, ModelInfo};
use crate::objects::{is_decal_model, is_water_model, Obj, ObjectStore, GRID_CELL};
use crate::world::World;
use forest_core::mlod;
use forest_core::odol::{self, AnimKind};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

pub type Vec3 = [f32; 3];

/// Live ocean surface state matching `SEA_WGSL::seaLevel` in `dz-editor` (`sea + tide + waves * surge`).
#[derive(Clone, Copy, Debug)]
pub struct SeaState {
    pub enabled: bool,
    pub sea: f32,
    pub tide: f32,
    pub waves: f32,
    pub time: f32,
}

impl SeaState {
    pub fn from_world(world: &World) -> Self {
        Self {
            enabled: world.meta.config.has_ocean,
            sea: world.meta.sea_level,
            tide: 0.0,
            waves: 0.0,
            time: 0.0,
        }
    }

    /// Exact ocean surface elevation at `(x, z)` matching the editor's GPU water shader.
    #[inline]
    pub fn level_at(&self, x: f32, z: f32) -> Option<f32> {
        if !self.enabled {
            return None;
        }
        let surge = (self.time * 0.70 - (x * 0.0314 + z * 0.0236)).sin() * 0.75
            + (self.time * 0.43 + (-x * 0.011 + z * 0.017) + 1.3).sin() * 0.25;
        Some(self.sea + self.tide + self.waves * surge)
    }
}

/// Character stance on foot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stance {
    Erect,
    Crouch,
    Prone,
}

/// Obstacle climb / vault height tier matching DayZ `DayZPlayerImplementJumpClimb.c`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClimbKind {
    /// Climb onto an obstacle `< 1.1 m`.
    LowOn,
    /// Vault over a thin obstacle `< 1.1 m`.
    LowOver,
    /// Climb onto an obstacle `1.1..1.7 m`.
    MidOn,
    /// Climb over a thin obstacle `1.1..1.7 m`.
    MidOver,
    /// Mantle onto an obstacle `1.7..2.35 m`.
    HighOn,
    /// Climb over a high fence/wall `1.7..2.35 m`.
    HighOver,
}

impl ClimbKind {
    pub fn duration(self) -> f32 {
        match self {
            Self::LowOn | Self::LowOver => 0.72,
            Self::MidOn | Self::MidOver => 1.05,
            Self::HighOn | Self::HighOver => 1.45,
        }
    }
}

/// Active locomotion / traversal state.
#[derive(Clone, Debug)]
pub enum WalkAction {
    /// Walking, running, sprinting, crouching, crawling, or wading on ground/floors.
    Locomotion,
    /// Jumping or falling through the air.
    Airborne { air_time: f32, jumped: bool },
    /// Short landing recovery after touching down.
    Landing { timer: f32, heavy: bool },
    /// Climbing onto or vaulting over an obstacle.
    Climb {
        kind: ClimbKind,
        time: f32,
        duration: f32,
        start: Vec3,
        grab: Vec3,
        end: Vec3,
        yaw: f32,
    },
    /// Swimming at the water surface (ocean or pond/river).
    Swim { surface_y: f32 },
    /// Climbing a building ladder.
    Ladder {
        obj_id: u32,
        ladder_idx: usize,
        bottom: Vec3,
        top: Vec3,
        facing_yaw: f32,
        /// Progress `0.0` (bottom) .. `1.0` (top).
        t: f32,
        /// Current vertical climb velocity (`-1..1`) for animation selection.
        move_dir: f32,
    },
}

/// High-level animation clip requested for the character mesh this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnimId {
    IdleErc,
    WalkErcF,
    WalkErcB,
    WalkErcFL,
    WalkErcFR,
    WalkErcBL,
    WalkErcBR,
    RunErcF,
    RunErcB,
    RunErcFL,
    RunErcFR,
    RunErcBL,
    RunErcBR,
    SprintErcF,
    SprintErcFL,
    SprintErcFR,
    IdleCro,
    WalkCroF,
    WalkCroB,
    WalkCroFL,
    WalkCroFR,
    WalkCroBL,
    WalkCroBR,
    RunCroF,
    IdlePne,
    WalkPneF,
    WalkPneB,
    WalkPneL,
    WalkPneR,
    JumpIn,
    Fall,
    LandLight,
    LandHeavy,
    Climb110,
    Vault110,
    Vault110Out,
    Climb150,
    Vault150,
    Vault150Out,
    Climb190,
    Vault190,
    Vault190Out,
    SwimIdle,
    SwimRun,
    SwimSprint,
    WaterIdle,
    WaterWalkF,
    WaterWalkB,
    LadderIdle,
    LadderUp,
    LadderDown,
    DoorOpenErc,
    DoorOpenCro,
}

impl AnimId {
    /// Relative path under `P:\` for the DayZ `.anm` file.
    pub fn rel_path(self) -> &'static str {
        match self {
            Self::IdleErc => "DZ/anims/anm/player/moves/unarmed/p_erc_idle.anm",
            Self::WalkErcF => "DZ/anims/anm/player/moves/unarmed/p_erc_walkF.anm",
            Self::WalkErcB => "DZ/anims/anm/player/moves/unarmed/p_erc_walkB.anm",
            Self::WalkErcFL => "DZ/anims/anm/player/moves/unarmed/p_erc_walkFL.anm",
            Self::WalkErcFR => "DZ/anims/anm/player/moves/unarmed/p_erc_walkFR.anm",
            Self::WalkErcBL => "DZ/anims/anm/player/moves/unarmed/p_erc_walkBL.anm",
            Self::WalkErcBR => "DZ/anims/anm/player/moves/unarmed/p_erc_walkBR.anm",
            Self::RunErcF => "DZ/anims/anm/player/moves/unarmed/p_erc_runF.anm",
            Self::RunErcB => "DZ/anims/anm/player/moves/unarmed/p_erc_runB.anm",
            Self::RunErcFL => "DZ/anims/anm/player/moves/unarmed/p_erc_runFL.anm",
            Self::RunErcFR => "DZ/anims/anm/player/moves/unarmed/p_erc_runFR.anm",
            Self::RunErcBL => "DZ/anims/anm/player/moves/unarmed/p_erc_runBL.anm",
            Self::RunErcBR => "DZ/anims/anm/player/moves/unarmed/p_erc_runBR.anm",
            Self::SprintErcF => "DZ/anims/anm/player/moves/unarmed/p_erc_sprintF.anm",
            Self::SprintErcFL => "DZ/anims/anm/player/moves/unarmed/p_erc_sprintFL.anm",
            Self::SprintErcFR => "DZ/anims/anm/player/moves/unarmed/p_erc_sprintFR.anm",
            Self::IdleCro => "DZ/anims/anm/player/moves/unarmed/p_cro_idle.anm",
            Self::WalkCroF => "DZ/anims/anm/player/moves/unarmed/p_cro_walkF.anm",
            Self::WalkCroB => "DZ/anims/anm/player/moves/unarmed/p_cro_walkB.anm",
            Self::WalkCroFL => "DZ/anims/anm/player/moves/unarmed/p_cro_walkFL.anm",
            Self::WalkCroFR => "DZ/anims/anm/player/moves/unarmed/p_cro_walkFR.anm",
            Self::WalkCroBL => "DZ/anims/anm/player/moves/unarmed/p_cro_walkBL.anm",
            Self::WalkCroBR => "DZ/anims/anm/player/moves/unarmed/p_cro_walkBR.anm",
            Self::RunCroF => "DZ/anims/anm/player/moves/unarmed/p_cro_runF.anm",
            Self::IdlePne => "DZ/anims/anm/player/moves/unarmed/p_pne_idle.anm",
            Self::WalkPneF => "DZ/anims/anm/player/moves/unarmed/p_pne_walkF.anm",
            Self::WalkPneB => "DZ/anims/anm/player/moves/unarmed/p_pne_walkB.anm",
            Self::WalkPneL => "DZ/anims/anm/player/moves/unarmed/p_pne_walkL.anm",
            Self::WalkPneR => "DZ/anims/anm/player/moves/unarmed/p_pne_walkR.anm",
            Self::JumpIn => "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_jumpF_R_50_in.anm",
            Self::Fall => "DZ/anims/anm/player/moves/unarmed/falling/p_fall.anm",
            Self::LandLight => "DZ/anims/anm/player/moves/unarmed/falling/p_land_light.anm",
            Self::LandHeavy => "DZ/anims/anm/player/moves/unarmed/falling/p_land_heavy.anm",
            Self::Climb110 => "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_110.anm",
            Self::Vault110 => "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_jump_110_over_in.anm",
            Self::Vault110Out => "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_jump_110_over_out.anm",
            Self::Climb150 => "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_150.anm",
            Self::Vault150 => "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_150_over_in.anm",
            Self::Vault150Out => "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_150_over_out.anm",
            Self::Climb190 => "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_190.anm",
            Self::Vault190 => "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_190_over_in.anm",
            Self::Vault190Out => "DZ/anims/anm/player/moves/unarmed/jump/p_erc_run_climb_190_over_out.anm",
            Self::SwimIdle => "DZ/anims/anm/player/moves/unarmed/p_swim_idle.anm",
            Self::SwimRun => "DZ/anims/anm/player/moves/unarmed/p_swim_run.anm",
            Self::SwimSprint => "DZ/anims/anm/player/moves/unarmed/p_swim_sprint.anm",
            Self::WaterIdle => "DZ/anims/anm/player/moves/unarmed/water/p_erc_water_idle.anm",
            Self::WaterWalkF => "DZ/anims/anm/player/moves/unarmed/water/p_erc_walkF_waterLow.anm",
            Self::WaterWalkB => "DZ/anims/anm/player/moves/unarmed/water/p_erc_walkB_waterLow.anm",
            Self::LadderIdle => "DZ/anims/anm/player/moves/ladder/p_ladder_idle.anm",
            Self::LadderUp => "DZ/anims/anm/player/moves/ladder/p_ladder_up.anm",
            Self::LadderDown => "DZ/anims/anm/player/moves/ladder/p_ladder_down.anm",
            Self::DoorOpenErc => "DZ/anims/anm/player/actions/environment/p_erc_door_open.anm",
            Self::DoorOpenCro => "DZ/anims/anm/player/actions/environment/p_cro_door_open.anm",
        }
    }

    pub fn looping(self) -> bool {
        !matches!(
            self,
            Self::JumpIn
                | Self::LandLight
                | Self::LandHeavy
                | Self::Climb110
                | Self::Vault110
                | Self::Vault110Out
                | Self::Climb150
                | Self::Vault150
                | Self::Vault150Out
                | Self::Climb190
                | Self::Vault190
                | Self::Vault190Out
                | Self::DoorOpenErc
                | Self::DoorOpenCro
        )
    }
}

/// Interactive prompt shown to the user when looking at or standing next to a door or ladder.
#[derive(Clone, Debug, PartialEq)]
pub enum InteractPrompt {
    Door {
        obj_id: u32,
        door_idx: usize,
        is_open: bool,
        world_pos: Vec3,
    },
    Ladder {
        obj_id: u32,
        ladder_idx: usize,
        at_top: bool,
        world_pos: Vec3,
    },
}

/// Per-frame player input passed from the UI into [`WalkController::step`].
#[derive(Clone, Copy, Debug, Default)]
pub struct WalkInput {
    /// `-1.0` (backward) .. `+1.0` (forward).
    pub forward: f32,
    /// `-1.0` (left) .. `+1.0` (right).
    pub right: f32,
    pub sprint: bool,
    pub walk: bool,
    pub jump_pressed: bool,
    pub crouch_pressed: bool,
    pub prone_pressed: bool,
    pub interact_pressed: bool,
    /// Mouse look delta `(dx, dy)` in radians.
    pub look_delta: [f32; 2],
}

/// Motion kind of a building door compiled into ODOL.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DoorKind {
    Rotation { angle0: f32, angle1: f32 },
    Translation { offset0: f32, offset1: f32 },
}

/// One animated door/gate leaf of a building model (in model coordinates, `center` already added).
#[derive(Clone, Debug)]
pub struct DoorDef {
    pub name: String,
    /// Animation source name (shared by twin door leaves so they open together).
    pub source: String,
    /// Named selection in Visual & Geometry LODs (e.g. `doors1`).
    pub bone: String,
    pub kind: DoorKind,
    pub axis_pos: Vec3,
    pub axis_dir: Vec3,
    /// Interaction / handle point in model space (from Memory LOD `doorsN_action` or leaf centre).
    pub action_pos: Vec3,
    /// Collision triangles of this door leaf from Geometry LOD (`1e13`), in model space.
    pub geom_tris: Vec<[Vec3; 3]>,
    pub aabb: (Vec3, Vec3),
}

/// One ladder climb volume parsed from a building's Memory LOD (`1e15`).
#[derive(Clone, Debug)]
pub struct LadderDef {
    pub bottom: Vec3,
    pub top: Vec3,
    /// Outward normal (the side the player stands on when climbing).
    pub outward: Vec3,
}

/// Cached collision, door, and ladder geometry for one P3D model (in model coordinates).
#[derive(Clone, Debug, Default)]
pub struct ModelCollision {
    /// True when the model has no physical collision (grass, bushes, roads, decals).
    pub passthrough: bool,
    /// True when this model is a water plane (pond/river) that supports swimming.
    pub water: bool,
    pub center: Vec3,
    /// Solid collision triangles from Geometry LOD (`1e13`), excluding door leaves.
    pub solid_tris: Vec<[Vec3; 3]>,
    pub solid_aabb: (Vec3, Vec3),
    /// Walkable floor / stair / ramp triangles from RoadWay LOD (`3e15`).
    pub roadway_tris: Vec<[Vec3; 3]>,
    pub roadway_aabb: (Vec3, Vec3),
    /// Water surface triangles (from visual LOD of water models).
    pub water_tris: Vec<[Vec3; 3]>,
    pub water_aabb: (Vec3, Vec3),
    pub doors: Vec<DoorDef>,
    pub ladders: Vec<LadderDef>,
}

/// Runtime open/close animation state of one door leaf on a placed building instance.
#[derive(Clone, Copy, Debug)]
pub struct DoorState {
    /// Current normalized phase `0.0` (closed) .. `1.0` (open).
    pub phase: f32,
    /// Target phase (`0.0` or `1.0`).
    pub target: f32,
}

impl DoorState {
    pub fn is_open(self) -> bool {
        self.target > 0.5
    }
}

/// Computes the local model-space `(axes_3x3_columns, translation)` transform of a door leaf
/// at normalized phase `0.0..=1.0`. Shared by collision physics and GPU rendering.
pub fn door_local_transform(door: &DoorDef, phase: f32) -> ([[f32; 3]; 3], Vec3) {
    let p = phase.clamp(0.0, 1.0);
    match door.kind {
        DoorKind::Rotation { angle0, angle1 } => {
            let angle = angle0 + (angle1 - angle0) * p;
            let axis = norm3(door.axis_dir);
            let rot = rot_axis_angle(axis, angle);
            // Rotate around `axis_pos`: p' = rot * (p - pivot) + pivot
            let rp = apply_mat3(&rot, door.axis_pos);
            let t = [
                door.axis_pos[0] - rp[0],
                door.axis_pos[1] - rp[1],
                door.axis_pos[2] - rp[2],
            ];
            (rot, t)
        }
        DoorKind::Translation { offset0, offset1 } => {
            let dist = offset0 + (offset1 - offset0) * p;
            let dir = norm3(door.axis_dir);
            (
                [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                [dir[0] * dist, dir[1] * dist, dir[2] * dist],
            )
        }
    }
}

/// Lazily loads and caches [`ModelCollision`] entries per model path.
#[derive(Default)]
pub struct CollisionCache {
    entries: HashMap<String, Arc<ModelCollision>>,
}

impl CollisionCache {
    pub fn get(&mut self, path: &str, db: &ModelDb) -> Arc<ModelCollision> {
        let key = ObjectStore::normalize_path(path);
        if let Some(hit) = self.entries.get(&key) {
            return Arc::clone(hit);
        }
        let info = db.get(path);
        let built = Arc::new(load_model_collision(&db.file(path), &key, &info));
        self.entries.insert(key, Arc::clone(&built));
        built
    }

    pub fn peek(&self, path: &str) -> Option<&Arc<ModelCollision>> {
        self.entries.get(&ObjectStore::normalize_path(path))
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

fn is_passthrough_model(norm_path: &str, info: &ModelInfo) -> bool {
    if is_decal_model(norm_path, info) {
        return true;
    }
    norm_path.contains("\\roads\\parts\\")
        || norm_path.contains("\\clutter\\")
        || norm_path.contains("\\plants\\bush\\")
        || norm_path.contains("\\plants_bliss\\bush\\")
        || norm_path.contains("\\plants_sakhal\\bush\\")
        || norm_path.contains("\\plants\\clutter\\")
        || norm_path.contains("\\bush\\b_")
}

fn load_model_collision(file: &Path, norm_path: &str, info: &ModelInfo) -> ModelCollision {
    if is_water_model(norm_path) {
        // Read visual LOD 0 triangles as walkable/swimmable water surface (ODOL or MLOD).
        let mut water_tris = Vec::new();
        if let Ok(bytes) = std::fs::read(file) {
            if bytes.starts_with(b"ODOL") {
                let center = odol::bounding_center(&bytes).unwrap_or([0.0; 3]);
                if let Ok(res) = odol::resolutions(&bytes) {
                    if let Some(first) = res.iter().position(|r| *r < 1000.0) {
                        if let Ok(lods) = odol::read(&bytes, |i, _| i == first) {
                            if let Some(lod) = lods.first() {
                                extract_lod_tris(lod, center, None, &mut water_tris);
                            }
                        }
                    }
                }
            } else if bytes.starts_with(b"MLOD") {
                if let Ok(model) = mlod::Model::read(&bytes) {
                    if let Some(vis) = model.visual() {
                        extract_mlod_tris(vis, None, &mut water_tris);
                    }
                }
            }
        }
        let water_aabb = tris_aabb(&water_tris);
        return ModelCollision {
            passthrough: true,
            water: true,
            water_tris,
            water_aabb,
            ..Default::default()
        };
    }
    if is_passthrough_model(norm_path, info) {
        return ModelCollision { passthrough: true, ..Default::default() };
    }
    let Ok(bytes) = std::fs::read(file) else {
        return ModelCollision::default();
    };
    if bytes.starts_with(b"MLOD") {
        return load_mlod_collision(file, &bytes);
    }
    if !bytes.starts_with(b"ODOL") {
        return ModelCollision::default();
    }
    let center = odol::bounding_center(&bytes).unwrap_or([0.0; 3]);
    let anims = odol::read_animations(&bytes).unwrap_or_default();
    let lods = odol::read(&bytes, |_, r| {
        r == odol::GEOMETRY || r == odol::ROADWAY || r == odol::MEMORY
    })
    .unwrap_or_default();

    let geom_lod = lods.iter().find(|l| l.resolution == odol::GEOMETRY);
    let road_lod = lods.iter().find(|l| l.resolution == odol::ROADWAY);
    let mem_lod = lods.iter().find(|l| l.resolution == odol::MEMORY);

    // 1. Collect doors from compiled ODOL animations.
    let mut doors = Vec::new();
    let mut all_door_geom_faces = HashSet::new();
    for a in &anims.animations {
        if a.bone.is_empty() {
            continue;
        }
        let nl = a.name.to_ascii_lowercase();
        let bl = a.bone.to_ascii_lowercase();
        let sl = a.source.to_ascii_lowercase();
        let looks_like_door = nl.contains("door")
            || bl.contains("door")
            || sl.contains("door")
            || nl.contains("gate")
            || bl.contains("gate")
            || nl.contains("hatch")
            || bl.contains("hatch");
        if !looks_like_door {
            continue;
        }
        let kind = match a.kind {
            AnimKind::Rotation { angle0, angle1 } if (angle1 - angle0).abs() > 0.05 => {
                DoorKind::Rotation { angle0, angle1 }
            }
            AnimKind::Translation { offset0, offset1 } if (offset1 - offset0).abs() > 0.05 => {
                DoorKind::Translation { offset0, offset1 }
            }
            _ => continue,
        };
        let mut geom_tris = Vec::new();
        if let Some(gl) = geom_lod {
            let face_ids = gl.faces_of(&a.bone);
            let set: HashSet<usize> = face_ids.iter().map(|&f| f as usize).collect();
            all_door_geom_faces.extend(set.iter().copied());
            extract_lod_tris(gl, center, Some(&|fi| set.contains(&fi)), &mut geom_tris);
        }
        let aabb = tris_aabb(&geom_tris);
        let axis_pos = add3(a.axis_pos, center);
        let axis_dir = norm3(a.axis_dir);
        let action_pos = mem_lod
            .and_then(|ml| {
                ml.point(&format!("{}_action", a.bone))
                    .or_else(|| ml.point(&format!("{}_action", a.source)))
                    .or_else(|| ml.point(&format!("{}_action", a.name)))
            })
            .map(|p| add3(p, center))
            .unwrap_or_else(|| {
                if !geom_tris.is_empty() {
                    [
                        (aabb.0[0] + aabb.1[0]) * 0.5,
                        (aabb.0[1] + aabb.1[1]) * 0.5,
                        (aabb.0[2] + aabb.1[2]) * 0.5,
                    ]
                } else {
                    axis_pos
                }
            });
        doors.push(DoorDef {
            name: a.name.clone(),
            source: a.source.clone(),
            bone: a.bone.clone(),
            kind,
            axis_pos,
            axis_dir,
            action_pos,
            geom_tris,
            aabb,
        });
    }

    // 2. Solid collision triangles from Geometry LOD (excluding door leaves).
    let mut solid_tris = Vec::new();
    if let Some(gl) = geom_lod {
        extract_lod_tris(
            gl,
            center,
            Some(&|fi| !all_door_geom_faces.contains(&fi)),
            &mut solid_tris,
        );
    }

    // 3. Walkable floors/stairs from RoadWay LOD.
    let mut roadway_tris = Vec::new();
    if let Some(rl) = road_lod {
        extract_lod_tris(rl, center, None, &mut roadway_tris);
    }

    // 4. Ladders from Memory LOD (`ladder{i}_con_start` / `ladder{i}_con_end` or `ladder{i}_start` / `end`).
    let mut ladders = Vec::new();
    if let Some(ml) = mem_lod {
        for i in 1..=8 {
            let start = ml
                .point(&format!("ladder{i}_con_start"))
                .or_else(|| ml.point(&format!("ladder{i}_start")))
                .or_else(|| ml.point(&format!("ladder_{i}_start")));
            let end = ml
                .point(&format!("ladder{i}_con_end"))
                .or_else(|| ml.point(&format!("ladder{i}_end")))
                .or_else(|| ml.point(&format!("ladder_{i}_end")));
            if let (Some(a), Some(b)) = (start, end) {
                let a = add3(a, center);
                let b = add3(b, center);
                let (bottom, top) = if a[1] <= b[1] { (a, b) } else { (b, a) };
                if top[1] - bottom[1] >= 0.8 {
                    let outward = ml
                        .point(&format!("ladder{i}_con_dir"))
                        .or_else(|| ml.point(&format!("ladder{i}_dir")))
                        .map(|d| {
                            let d = add3(d, center);
                            norm_xz([d[0] - bottom[0], 0.0, d[2] - bottom[2]])
                        })
                        .unwrap_or([0.0, 0.0, 1.0]);
                    ladders.push(LadderDef { bottom, top, outward });
                }
            }
        }
    }

    let solid_aabb = tris_aabb(&solid_tris);
    let roadway_aabb = tris_aabb(&roadway_tris);
    ModelCollision {
        passthrough: false,
        water: false,
        center,
        solid_tris,
        solid_aabb,
        roadway_tris,
        roadway_aabb,
        water_tris: Vec::new(),
        water_aabb: ([0.0; 3], [0.0; 3]),
        doors,
        ladders,
    }
}

/// Loads collision geometry, roadway, ladders, and doors (from sibling `model.cfg` or Memory LOD
/// conventions) for an unbinarized MLOD `.p3d` model.
fn load_mlod_collision(file: &Path, bytes: &[u8]) -> ModelCollision {
    let Ok(model) = mlod::Model::read(bytes) else {
        return ModelCollision::default();
    };
    let geom_lod = model.lod(mlod::LOD_GEOMETRY);
    let road_lod = model.lod(mlod::LOD_ROADWAY);
    let mem_lod = model.lod(mlod::LOD_MEMORY);
    let vis_lod = model.visual();

    let mut doors = Vec::new();
    let mut all_door_geom_faces = HashSet::new();
    let mut seen_bones: HashSet<String> = HashSet::new();

    // 1. Parse door animations from sibling `model.cfg` (walk up to 3 parent folders).
    let cfg_doors = parse_mlod_model_cfg_doors(file);
    for cd in cfg_doors {
        let mut geom_tris = Vec::new();
        if let Some(gl) = geom_lod {
            let set = mlod_selection_faces(gl, &cd.bone);
            all_door_geom_faces.extend(set.iter().copied());
            extract_mlod_tris(gl, Some(&|fi| set.contains(&fi)), &mut geom_tris);
        }
        let aabb = tris_aabb(&geom_tris);
        let (axis_pos, axis_dir) = resolve_mlod_axis(mem_lod, &cd.axis, &cd.begin, &cd.end, &cd.bone, aabb);
        let action_pos = resolve_mlod_point(mem_lod, &format!("{}_action", cd.bone))
            .or_else(|| resolve_mlod_point(mem_lod, &format!("{}_action", cd.source)))
            .or_else(|| resolve_mlod_point(mem_lod, &format!("{}_action", cd.name)))
            .unwrap_or_else(|| {
                if !geom_tris.is_empty() {
                    [
                        (aabb.0[0] + aabb.1[0]) * 0.5,
                        (aabb.0[1] + aabb.1[1]) * 0.5,
                        (aabb.0[2] + aabb.1[2]) * 0.5,
                    ]
                } else {
                    axis_pos
                }
            });
        seen_bones.insert(cd.bone.to_ascii_lowercase());
        doors.push(DoorDef {
            name: cd.name,
            source: cd.source,
            bone: cd.bone,
            kind: cd.kind,
            axis_pos,
            axis_dir,
            action_pos,
            geom_tris,
            aabb,
        });
    }

    // 2. Fallback when no `model.cfg` is found: auto-detect `doors*` / `gate*` / `hatch*`
    // selections paired with `<sel>_axis` in Memory LOD.
    if doors.is_empty() {
        let mut cand_bones = Vec::new();
        for lod_opt in [geom_lod, vis_lod] {
            if let Some(l) = lod_opt {
                for (name, _) in l.selections() {
                    let nl = name.to_ascii_lowercase();
                    if nl.starts_with("proxy:")
                        || nl.ends_with("_axis")
                        || nl.ends_with("_action")
                        || seen_bones.contains(&nl)
                    {
                        continue;
                    }
                    if nl.contains("door") || nl.contains("gate") || nl.contains("hatch") {
                        seen_bones.insert(nl);
                        cand_bones.push(name.to_string());
                    }
                }
            }
        }
        for bone in cand_bones {
            let axis_name = format!("{bone}_axis");
            let axis_pts = mem_lod.map(|ml| mlod_selection_points(ml, &axis_name)).unwrap_or_default();
            if axis_pts.len() < 2 {
                continue;
            }
            let axis_pos = axis_pts[0];
            let axis_dir = norm3(sub3(axis_pts[1], axis_pts[0]));
            let mut geom_tris = Vec::new();
            if let Some(gl) = geom_lod {
                let set = mlod_selection_faces(gl, &bone);
                all_door_geom_faces.extend(set.iter().copied());
                extract_mlod_tris(gl, Some(&|fi| set.contains(&fi)), &mut geom_tris);
            }
            let aabb = tris_aabb(&geom_tris);
            let action_pos = resolve_mlod_point(mem_lod, &format!("{bone}_action")).unwrap_or_else(|| {
                if !geom_tris.is_empty() {
                    [
                        (aabb.0[0] + aabb.1[0]) * 0.5,
                        (aabb.0[1] + aabb.1[1]) * 0.5,
                        (aabb.0[2] + aabb.1[2]) * 0.5,
                    ]
                } else {
                    axis_pos
                }
            });
            doors.push(DoorDef {
                name: bone.clone(),
                source: bone.clone(),
                bone,
                kind: DoorKind::Rotation { angle0: 0.0, angle1: -std::f32::consts::FRAC_PI_2 },
                axis_pos,
                axis_dir,
                action_pos,
                geom_tris,
                aabb,
            });
        }
    }

    // 3. Solid collision triangles from Geometry LOD (excluding door leaves).
    let mut solid_tris = Vec::new();
    if let Some(gl) = geom_lod {
        extract_mlod_tris(gl, Some(&|fi| !all_door_geom_faces.contains(&fi)), &mut solid_tris);
    }

    // 4. Walkable floors/stairs from RoadWay LOD.
    let mut roadway_tris = Vec::new();
    if let Some(rl) = road_lod {
        extract_mlod_tris(rl, None, &mut roadway_tris);
    }

    // 5. Ladders from Memory LOD.
    let mut ladders = Vec::new();
    if let Some(ml) = mem_lod {
        for i in 1..=8 {
            let start = resolve_mlod_point(Some(ml), &format!("ladder{i}_con_start"))
                .or_else(|| resolve_mlod_point(Some(ml), &format!("ladder{i}_start")))
                .or_else(|| resolve_mlod_point(Some(ml), &format!("ladder_{i}_start")));
            let end = resolve_mlod_point(Some(ml), &format!("ladder{i}_con_end"))
                .or_else(|| resolve_mlod_point(Some(ml), &format!("ladder{i}_end")))
                .or_else(|| resolve_mlod_point(Some(ml), &format!("ladder_{i}_end")));
            if let (Some(a), Some(b)) = (start, end) {
                let (bottom, top) = if a[1] <= b[1] { (a, b) } else { (b, a) };
                if top[1] - bottom[1] >= 0.8 {
                    let outward = resolve_mlod_point(Some(ml), &format!("ladder{i}_con_dir"))
                        .or_else(|| resolve_mlod_point(Some(ml), &format!("ladder{i}_dir")))
                        .map(|d| norm_xz([d[0] - bottom[0], 0.0, d[2] - bottom[2]]))
                        .unwrap_or([0.0, 0.0, 1.0]);
                    ladders.push(LadderDef { bottom, top, outward });
                }
            }
        }
    }

    let solid_aabb = tris_aabb(&solid_tris);
    let roadway_aabb = tris_aabb(&roadway_tris);
    ModelCollision {
        passthrough: false,
        water: false,
        center: [0.0; 3],
        solid_tris,
        solid_aabb,
        roadway_tris,
        roadway_aabb,
        water_tris: Vec::new(),
        water_aabb: ([0.0; 3], [0.0; 3]),
        doors,
        ladders,
    }
}

struct CfgDoorAnim {
    name: String,
    source: String,
    bone: String,
    axis: String,
    begin: String,
    end: String,
    kind: DoorKind,
}

fn parse_cfg_angle(val: &str) -> Option<f32> {
    let s = val.trim().trim_matches('"').trim();
    if let Some(rest) = s.strip_prefix("rad ").or_else(|| s.strip_prefix("RAD ")) {
        return rest.trim().parse::<f32>().ok().map(f32::to_radians);
    }
    if let Some(rest) = s.strip_prefix("-rad ").or_else(|| s.strip_prefix("-RAD ")) {
        return rest.trim().parse::<f32>().ok().map(|d| -d.to_radians());
    }
    s.parse::<f32>().ok()
}

/// Parses `CfgModels -> <model_stem> -> Animations` from the nearest `model.cfg` (up to 3 dirs up).
fn parse_mlod_model_cfg_doors(p3d_path: &Path) -> Vec<CfgDoorAnim> {
    let Some(stem) = p3d_path.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let mut cfg_text = None;
    let mut dir = p3d_path.parent();
    for _ in 0..4 {
        let Some(d) = dir else { break };
        let cand = d.join("model.cfg");
        if let Ok(text) = std::fs::read_to_string(&cand) {
            cfg_text = Some(text);
            break;
        }
        dir = d.parent();
    }
    let Some(text) = cfg_text else { return Vec::new() };
    let root = crate::surfaces::parse(&text);
    let Some(cfg_models) = root.class("CfgModels") else {
        return Vec::new();
    };
    let Some(model_cls) = cfg_models.class(stem) else {
        return Vec::new();
    };
    // Collect animations across base classes (base first, derived overrides).
    let mut chain = Vec::new();
    let mut cur = Some(model_cls);
    let mut guard = 0;
    while let Some(c) = cur {
        chain.push(c);
        guard += 1;
        if guard > 16 {
            break;
        }
        cur = c.parent.as_deref().and_then(|bn| cfg_models.class(bn));
    }
    chain.reverse();

    let mut by_name: HashMap<String, CfgDoorAnim> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for cls in chain {
        let Some(anims) = cls.class("Animations") else {
            continue;
        };
        for a in &anims.classes {
            let get = |k: &str| a.text(k).unwrap_or("").trim().trim_matches('"').to_string();
            let ty = get("type").to_ascii_lowercase();
            let bone = get("selection");
            if bone.is_empty() {
                continue;
            }
            let source = {
                let s = get("source");
                if s.is_empty() { a.name.clone() } else { s }
            };
            let nl = a.name.to_ascii_lowercase();
            let bl = bone.to_ascii_lowercase();
            let sl = source.to_ascii_lowercase();
            if !(nl.contains("door") || bl.contains("door") || sl.contains("door")
                || nl.contains("gate") || bl.contains("gate")
                || nl.contains("hatch") || bl.contains("hatch"))
            {
                continue;
            }
            let kind = if ty.starts_with("rotation") {
                let a0 = parse_cfg_angle(&get("angle0")).unwrap_or(0.0);
                let a1 = parse_cfg_angle(&get("angle1")).unwrap_or(-std::f32::consts::FRAC_PI_2);
                if (a1 - a0).abs() <= 0.05 {
                    continue;
                }
                DoorKind::Rotation { angle0: a0, angle1: a1 }
            } else if ty.starts_with("translation") {
                let o0 = get("offset0").parse::<f32>().unwrap_or(0.0);
                let o1 = get("offset1").parse::<f32>().unwrap_or(1.0);
                if (o1 - o0).abs() <= 0.05 {
                    continue;
                }
                DoorKind::Translation { offset0: o0, offset1: o1 }
            } else {
                continue;
            };
            let key = a.name.to_ascii_lowercase();
            if !by_name.contains_key(&key) {
                order.push(key.clone());
            }
            by_name.insert(
                key,
                CfgDoorAnim {
                    name: a.name.clone(),
                    source,
                    bone,
                    axis: get("axis"),
                    begin: get("begin"),
                    end: get("end"),
                    kind,
                },
            );
        }
    }
    order.into_iter().filter_map(|k| by_name.remove(&k)).collect()
}

fn mlod_selection_faces(lod: &mlod::Lod, name: &str) -> HashSet<usize> {
    let nv = lod.points.len();
    let mut set = HashSet::new();
    for (n, data) in lod.selections() {
        if n.eq_ignore_ascii_case(name) {
            for (fi, &w) in data[nv..].iter().enumerate() {
                if w != 0 {
                    set.insert(fi);
                }
            }
        }
    }
    set
}

fn mlod_selection_points(lod: &mlod::Lod, name: &str) -> Vec<Vec3> {
    let nv = lod.points.len();
    let mut pts = Vec::new();
    for (n, data) in lod.selections() {
        if n.eq_ignore_ascii_case(name) {
            for (pi, &w) in data[..nv].iter().enumerate() {
                if w != 0 {
                    pts.push(lod.points[pi].0);
                }
            }
        }
    }
    pts
}

fn resolve_mlod_point(mem_lod: Option<&mlod::Lod>, name: &str) -> Option<Vec3> {
    let pts = mlod_selection_points(mem_lod?, name);
    if pts.is_empty() {
        return None;
    }
    let n = pts.len() as f32;
    Some(pts.iter().fold([0.0; 3], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n]))
}

fn resolve_mlod_axis(
    mem_lod: Option<&mlod::Lod>,
    axis: &str,
    begin: &str,
    end: &str,
    bone: &str,
    aabb: (Vec3, Vec3),
) -> (Vec3, Vec3) {
    if !begin.is_empty() && !end.is_empty() {
        if let (Some(p0), Some(p1)) = (resolve_mlod_point(mem_lod, begin), resolve_mlod_point(mem_lod, end)) {
            return (p0, norm3(sub3(p1, p0)));
        }
    }
    let axis_name = if !axis.is_empty() { axis.to_string() } else { format!("{bone}_axis") };
    if let Some(ml) = mem_lod {
        let pts = mlod_selection_points(ml, &axis_name);
        if pts.len() >= 2 {
            return (pts[0], norm3(sub3(pts[1], pts[0])));
        }
        if pts.len() == 1 {
            return (pts[0], [0.0, 1.0, 0.0]);
        }
    }
    ([aabb.0[0], aabb.0[1], aabb.0[2]], [0.0, 1.0, 0.0])
}

fn extract_mlod_tris(
    lod: &mlod::Lod,
    keep: Option<&dyn Fn(usize) -> bool>,
    out: &mut Vec<[Vec3; 3]>,
) {
    let nv = lod.points.len();
    let mut proxy_faces = vec![false; lod.faces.len()];
    for (name, data) in lod.selections() {
        if name.len() >= 6 && name[..6].eq_ignore_ascii_case("proxy:") {
            for (fi, &w) in data[nv..].iter().enumerate() {
                if w != 0 {
                    proxy_faces[fi] = true;
                }
            }
        }
    }
    for (fi, face) in lod.faces.iter().enumerate() {
        if proxy_faces[fi] || keep.is_some_and(|f| !f(fi)) {
            continue;
        }
        let corners = face.corners();
        if corners.len() < 3 {
            continue;
        }
        let p0 = lod.points[corners[0].point as usize].0;
        for k in 1..corners.len() - 1 {
            let p1 = lod.points[corners[k].point as usize].0;
            let p2 = lod.points[corners[k + 1].point as usize].0;
            let n = cross3(sub3(p1, p0), sub3(p2, p0));
            if dot3(n, n) > 1e-8 {
                out.push([p0, p1, p2]);
            }
        }
    }
}

fn extract_lod_tris(
    lod: &odol::Lod,
    center: Vec3,
    keep: Option<&dyn Fn(usize) -> bool>,
    out: &mut Vec<[Vec3; 3]>,
) {
    for (fi, face) in lod.faces.iter().enumerate() {
        if face.len() < 3 || lod.proxy_faces.get(fi).copied().unwrap_or(false) {
            continue;
        }
        if keep.is_some_and(|f| !f(fi)) {
            continue;
        }
        let v = |idx: u16| -> Option<Vec3> {
            let p = *lod.vertices.get(idx as usize)?;
            Some([p[0] + center[0], p[1] + center[1], p[2] + center[2]])
        };
        let Some(p0) = v(face[0]) else { continue };
        for k in 1..face.len() - 1 {
            let (Some(p1), Some(p2)) = (v(face[k]), v(face[k + 1])) else { continue };
            let e1 = sub3(p1, p0);
            let e2 = sub3(p2, p0);
            let n = cross3(e1, e2);
            if dot3(n, n) > 1e-8 {
                out.push([p0, p1, p2]);
            }
        }
    }
}

fn tris_aabb(tris: &[[Vec3; 3]]) -> (Vec3, Vec3) {
    if tris.is_empty() {
        return ([0.0; 3], [0.0; 3]);
    }
    let mut mn = [f32::MAX; 3];
    let mut mx = [f32::MIN; 3];
    for t in tris {
        for p in t {
            for k in 0..3 {
                mn[k] = mn[k].min(p[k]);
                mx[k] = mx[k].max(p[k]);
            }
        }
    }
    (mn, mx)
}

/// World-space placement of a nearby object collected for physics & door checks.
struct NearObj {
    id: u32,
    axes: [[f32; 3]; 3],
    at: Vec3,
    coll: Arc<ModelCollision>,
}

/// Main character physics & interaction controller.
pub struct WalkController {
    /// Feet position in world coordinates (metres, Y up).
    pub pos: Vec3,
    pub vel: Vec3,
    /// Character body heading in radians (clockwise from +Z, matching `Camera::yaw`).
    pub yaw: f32,
    /// Camera look yaw in radians.
    pub cam_yaw: f32,
    /// Camera look pitch in radians.
    pub cam_pitch: f32,
    /// `true` = 1PP (eye view), `false` = 3PP (over-the-shoulder).
    pub first_person: bool,
    pub stance: Stance,
    pub action: WalkAction,
    pub grounded: bool,
    /// Water depth at character feet (0.0 when dry).
    pub water_depth: f32,
    /// Current door states keyed by `(object_id, door_index)`.
    pub doors: HashMap<(u32, usize), DoorState>,
    /// Prompt currently in reach of the player.
    pub prompt: Option<InteractPrompt>,
    /// Primary animation state for rendering the character.
    pub anim_id: AnimId,
    pub anim_time: f32,
    pub anim_speed: f32,
    /// Upper-body door-open overlay animation timer (`0.0` when inactive).
    pub door_anim_time: Option<f32>,
    /// Smoothed horizontal movement vector in character local space `(right, forward)` for animation selection.
    local_move: [f32; 2],
    /// Current horizontal speed (m/s).
    pub horiz_speed: f32,
    /// Last spawn position for quick reset.
    pub spawn_pos: Vec3,
    /// Smoothed DayZ 3PP camera parameters (distance, MS Y/Z offset, LS Y offset, shoulder offset, base Y).
    cam_dist: f32,
    cam_ms_y: f32,
    cam_ms_z: f32,
    cam_ls_y: f32,
    cam_shoulder: f32,
    cam_base_y: f32,
    /// True while sprinting forward on foot (used to match `DayZPlayerCamera3rdPersonErcSpr`).
    sprinting: bool,
}

impl WalkController {
    /// Capsule collision radius in metres.
    pub const RADIUS: f32 = 0.32;
    /// Maximum step height the character automatically walks up (curbs, sidewalks, stairs).
    pub const STEP_UP: f32 = 0.45;
    /// Maximum drop height the character stays snapped to while walking downstairs / off curbs.
    pub const STEP_DOWN: f32 = 0.42;

    pub fn spawn(pos: Vec3, yaw: f32, first_person: bool) -> Self {
        Self {
            pos,
            vel: [0.0; 3],
            yaw,
            cam_yaw: yaw,
            cam_pitch: -0.04,
            first_person,
            stance: Stance::Erect,
            action: WalkAction::Locomotion,
            grounded: true,
            water_depth: 0.0,
            doors: HashMap::new(),
            prompt: None,
            anim_id: AnimId::IdleErc,
            anim_time: 0.0,
            anim_speed: 1.0,
            door_anim_time: None,
            local_move: [0.0; 2],
            horiz_speed: 0.0,
            spawn_pos: pos,
            cam_dist: 1.6,
            cam_ms_y: 1.4,
            cam_ms_z: 0.0,
            cam_ls_y: 0.3,
            cam_shoulder: 0.3,
            cam_base_y: pos[1],
            sprinting: false,
        }
    }

    pub fn capsule_height(&self) -> f32 {
        match self.stance {
            Stance::Erect => 1.75,
            Stance::Crouch => 1.15,
            Stance::Prone => 0.48,
        }
    }

    pub fn eye_height(&self) -> f32 {
        match &self.action {
            WalkAction::Swim { .. } => 1.48,
            _ => match self.stance {
                Stance::Erect => 1.62,
                Stance::Crouch => 1.05,
                Stance::Prone => 0.36,
            },
        }
    }

    /// Returns all currently non-closed doors for a given building object id (`door_idx -> phase`).
    pub fn open_doors_for(&self, obj_id: u32) -> Vec<(usize, f32)> {
        self.doors
            .iter()
            .filter_map(|(&(oid, di), st)| (oid == obj_id && (st.phase > 1e-4 || st.target > 0.5)).then_some((di, st.phase)))
            .collect()
    }

    /// True if building `obj_id` currently has any door open or animating.
    pub fn has_active_doors(&self, obj_id: u32) -> bool {
        self.doors
            .iter()
            .any(|(&(oid, _), st)| oid == obj_id && (st.phase > 1e-4 || st.target > 0.5))
    }

    /// Advances physics, doors, climbing, swimming, ladders, and animation state by `dt` seconds.
    pub fn step(
        &mut self,
        dt: f32,
        input: WalkInput,
        world: &World,
        sea: SeaState,
        db: &ModelDb,
        cache: &mut CollisionCache,
        hidden: &HashSet<u32>,
    ) {
        let dt = dt.clamp(1.0 / 240.0, 0.05);

        // 1. Update look angles (DayZ uses ±85° vertical pitch limit in both 1PP and 3PP).
        self.cam_yaw += input.look_delta[0];
        let pitch_limit = 85.0_f32.to_radians();
        self.cam_pitch = (self.cam_pitch - input.look_delta[1]).clamp(-pitch_limit, pitch_limit);

        // 2. Advance all animating doors smoothly (`~0.75 s` full swing).
        const DOOR_SPEED: f32 = 1.35;
        for st in self.doors.values_mut() {
            if (st.phase - st.target).abs() > 1e-4 {
                let dir = (st.target - st.phase).signum();
                st.phase = (st.phase + dir * DOOR_SPEED * dt).clamp(0.0, 1.0);
                if (dir > 0.0 && st.phase >= st.target) || (dir < 0.0 && st.phase <= st.target) {
                    st.phase = st.target;
                }
            }
        }
        // Advance upper-body door-open overlay timer.
        if let Some(t) = &mut self.door_anim_time {
            *t += dt;
            if *t > 0.65 {
                self.door_anim_time = None;
            }
        }

        // 3. Gather nearby collidable objects around the character.
        let near = gather_near_objects(self.pos, 26.0, world, db, cache, hidden);

        // 4. Refresh interactive prompt (doors & ladders) and handle `F` interact.
        self.prompt = self.find_prompt(&near);
        if input.interact_pressed {
            self.handle_interact(&near);
        }

        // 5. Handle active traversal state machine.
        let next_action = match self.action.clone() {
            WalkAction::Climb { kind, mut time, duration, start, grab, end, yaw } => {
                time += dt;
                self.yaw = yaw;
                let u = (time / duration).clamp(0.0, 1.0);
                // Smooth two-phase arc: start -> grab (first 45%), grab -> end (remaining 55%).
                let p = if u < 0.45 {
                    let s = smoothstep(u / 0.45);
                    lerp3(start, grab, s)
                } else {
                    let s = smoothstep((u - 0.45) / 0.55);
                    let mut p = lerp3(grab, end, s);
                    // Slight upward vault clearance over thin fences.
                    if matches!(kind, ClimbKind::LowOver | ClimbKind::MidOver | ClimbKind::HighOver) {
                        p[1] += (s * std::f32::consts::PI).sin() * 0.16;
                    }
                    p
                };
                self.pos = p;
                self.vel = [0.0; 3];
                self.grounded = true;
                self.horiz_speed = 0.0;
                if u >= 1.0 {
                    // Gently settle onto exact floor at end point.
                    if let Some(fy) = self.floor_height_at(self.pos[0], self.pos[2], self.pos[1] + 0.5, world, &near) {
                        self.pos[1] = fy;
                    }
                    Some(WalkAction::Locomotion)
                } else {
                    Some(WalkAction::Climb { kind, time, duration, start, grab, end, yaw })
                }
            }
            WalkAction::Ladder { obj_id, ladder_idx, bottom, top, facing_yaw, mut t, .. } => {
                self.yaw = facing_yaw;
                self.stance = Stance::Erect;
                let height = (top[1] - bottom[1]).max(0.5);
                let speed = if input.sprint { 2.4 } else { 1.45 };
                let move_dir = input.forward.clamp(-1.0, 1.0);
                t += (move_dir * speed * dt) / height;
                self.vel = [0.0; 3];
                self.grounded = false;
                if input.jump_pressed {
                    // Dismount off the ladder backward.
                    let (sy, cy) = facing_yaw.sin_cos();
                    self.pos = [self.pos[0] - sy * 0.45, self.pos[1], self.pos[2] - cy * 0.45];
                    Some(WalkAction::Airborne { air_time: 0.0, jumped: false })
                } else if t >= 1.02 {
                    // Step onto roof/platform at top.
                    let (sy, cy) = facing_yaw.sin_cos();
                    self.pos = [top[0] + sy * 0.55, top[1], top[2] + cy * 0.55];
                    if let Some(fy) = self.floor_height_at(self.pos[0], self.pos[2], self.pos[1] + 0.6, world, &near) {
                        self.pos[1] = fy;
                    }
                    self.grounded = true;
                    Some(WalkAction::Locomotion)
                } else if t <= -0.02 {
                    // Step off at bottom.
                    self.pos = bottom;
                    self.grounded = true;
                    Some(WalkAction::Locomotion)
                } else {
                    let t_clamped = t.clamp(0.0, 1.0);
                    let mut p = lerp3(bottom, top, t_clamped);
                    // Keep player slightly in front of ladder rungs.
                    let (sy, cy) = facing_yaw.sin_cos();
                    p[0] -= sy * 0.30;
                    p[2] -= cy * 0.30;
                    self.pos = p;
                    Some(WalkAction::Ladder { obj_id, ladder_idx, bottom, top, facing_yaw, t: t_clamped, move_dir })
                }
            }
            WalkAction::Swim { .. } => {
                self.stance = Stance::Erect;
                self.grounded = false;
                let (fwd, right) = yaw_basis(self.cam_yaw);
                let wish = normalize_or_zero([
                    fwd[0] * input.forward + right[0] * input.right,
                    0.0,
                    fwd[2] * input.forward + right[2] * input.right,
                ]);
                let speed = if input.sprint { 2.4 } else if input.walk { 1.1 } else { 1.65 };
                let target_vx = wish[0] * speed;
                let target_vz = wish[2] * speed;
                let accel = 6.0 * dt;
                self.vel[0] += (target_vx - self.vel[0]) * accel.min(1.0);
                self.vel[2] += (target_vz - self.vel[2]) * accel.min(1.0);
                self.vel[1] = 0.0;
                if dot3(wish, wish) > 0.01 {
                    let target_yaw = wish[0].atan2(wish[2]);
                    self.yaw = lerp_angle(self.yaw, target_yaw, (8.0 * dt).min(1.0));
                } else if self.first_person {
                    self.yaw = self.cam_yaw;
                }
                self.pos[0] += self.vel[0] * dt;
                self.pos[2] += self.vel[2] * dt;
                self.resolve_horizontal_collisions(&near);
                // Re-evaluate water surface & ground under swimmer (live ocean tide + waves + ponds).
                let w_surf = water_surface_at(self.pos[0], self.pos[2], sea, &near);
                let floor_y = self.floor_height_at(self.pos[0], self.pos[2], self.pos[1] + 1.5, world, &near).unwrap_or(-1000.0);
                if let Some(wy) = w_surf {
                    let depth = (wy - floor_y).max(0.0);
                    self.water_depth = depth;
                    // Keep chest/shoulders in water and head cleanly above the live wave surface.
                    self.pos[1] = (wy - 1.24).max(floor_y);
                    self.horiz_speed = self.vel[0].hypot(self.vel[2]);
                    if depth < 1.05 {
                        self.pos[1] = floor_y;
                        self.grounded = true;
                        Some(WalkAction::Locomotion)
                    } else {
                        Some(WalkAction::Swim { surface_y: wy })
                    }
                } else {
                    self.water_depth = 0.0;
                    self.grounded = true;
                    Some(WalkAction::Locomotion)
                }
            }
            WalkAction::Landing { mut timer, heavy } => {
                timer -= dt;
                // Keep subtle friction during landing recovery.
                let damp = (-10.0 * dt).exp();
                self.vel[0] *= damp;
                self.vel[2] *= damp;
                self.pos[0] += self.vel[0] * dt;
                self.pos[2] += self.vel[2] * dt;
                self.resolve_horizontal_collisions(&near);
                if let Some(fy) = self.floor_height_at(self.pos[0], self.pos[2], self.pos[1] + 0.5, world, &near) {
                    self.pos[1] = fy;
                }
                self.horiz_speed = self.vel[0].hypot(self.vel[2]);
                if timer <= 0.0 {
                    Some(WalkAction::Locomotion)
                } else {
                    Some(WalkAction::Landing { timer, heavy })
                }
            }
            WalkAction::Locomotion | WalkAction::Airborne { .. } => {
                self.step_ground_and_air(dt, input, world, sea, &near)
            }
        };

        if let Some(act) = next_action {
            self.action = act;
        }

        // 6. Keep character inside map bounds.
        let max_x = ((world.height.cols.saturating_sub(1)) as f32 * world.height.cell - 1.0).max(1.0);
        let max_z = ((world.height.rows.saturating_sub(1)) as f32 * world.height.cell - 1.0).max(1.0);
        self.pos[0] = self.pos[0].clamp(1.0, max_x);
        self.pos[2] = self.pos[2].clamp(1.0, max_z);

        // 7. Smooth DayZ 3PP camera parameters for stance / sprint / climb transitions.
        self.update_camera_smoothing(dt);

        // 8. Pick animation clip & advance animation clock.
        self.update_animation(dt);
    }

    /// Smoothly tracks DayZ `DayZPlayerCamera3rdPerson*` target parameters (`distance`,
    /// `m_CameraOffsetMS`, `m_CameraOffsetLS`, `m_fShoulderWidth`) and vertical step smoothing.
    fn update_camera_smoothing(&mut self, dt: f32) {
        let (t_dist, t_ms_y, t_ms_z, t_ls_y, t_shoulder) = match &self.action {
            WalkAction::Climb { .. } => (1.0, 1.30, -0.60, 0.30, 0.30),
            WalkAction::Swim { .. } => (1.80, 1.35, 0.0, 0.30, 0.25),
            _ => match self.stance {
                Stance::Erect => {
                    if self.sprinting && self.horiz_speed > 4.6 {
                        // DayZPlayerCamera3rdPersonErcSpr
                        (2.0, 1.30, 0.0, 0.30, 0.15)
                    } else {
                        // DayZPlayerCamera3rdPersonErc
                        (1.6, 1.40, 0.0, 0.30, 0.30)
                    }
                }
                Stance::Crouch => {
                    // DayZPlayerCamera3rdPersonCrouch: MS.y = 0.7 + movement(0..0.4)
                    let move_h = ((self.horiz_speed / 2.6).clamp(0.0, 1.0)) * 0.40;
                    (1.4, 0.70 + move_h, 0.10, 0.30, 0.30)
                }
                Stance::Prone => {
                    // DayZPlayerCamera3rdPersonProne
                    (1.0, 0.40, 0.0, 0.20, 0.50)
                }
            },
        };
        let k = 1.0 - (-8.0 * dt).exp();
        self.cam_dist += (t_dist - self.cam_dist) * k;
        self.cam_ms_y += (t_ms_y - self.cam_ms_y) * k;
        self.cam_ms_z += (t_ms_z - self.cam_ms_z) * k;
        self.cam_ls_y += (t_ls_y - self.cam_ls_y) * k;
        self.cam_shoulder += (t_shoulder - self.cam_shoulder) * k;

        // Smooth small vertical step-ups (curbs/stairs) without lagging during falls/jumps.
        let dy = self.pos[1] - self.cam_base_y;
        if self.grounded && dy.abs() <= 0.60 {
            let ky = 1.0 - (-18.0 * dt).exp();
            self.cam_base_y += dy * ky;
        } else {
            self.cam_base_y = self.pos[1];
        }
    }

    fn step_ground_and_air(
        &mut self,
        dt: f32,
        input: WalkInput,
        world: &World,
        sea: SeaState,
        near: &[NearObj],
    ) -> Option<WalkAction> {
        // Stance toggles (only when grounded).
        if self.grounded {
            if input.crouch_pressed {
                let want = if self.stance == Stance::Crouch { Stance::Erect } else { Stance::Crouch };
                if want != Stance::Erect || self.has_headroom(1.75, near) {
                    self.stance = want;
                }
            }
            if input.prone_pressed {
                let want = if self.stance == Stance::Prone { Stance::Erect } else { Stance::Prone };
                if want != Stance::Erect || self.has_headroom(1.75, near) {
                    self.stance = want;
                }
            }
        }

        // Check jump / climb trigger when grounded.
        if input.jump_pressed && self.grounded {
            if self.stance == Stance::Prone {
                if self.has_headroom(1.75, near) {
                    self.stance = Stance::Erect;
                }
                return Some(WalkAction::Locomotion);
            }
            if let Some(climb) = self.detect_climb(world, near) {
                self.stance = Stance::Erect;
                return Some(climb);
            }
            // Normal jump (vertical boost matching DayZ + crisp step feel).
            self.stance = Stance::Erect;
            self.grounded = false;
            self.vel[1] = 3.6;
            return Some(WalkAction::Airborne { air_time: 0.0, jumped: true });
        }

        // Movement basis from camera yaw.
        let (fwd, right) = yaw_basis(self.cam_yaw);
        let wish = normalize_or_zero([
            fwd[0] * input.forward + right[0] * input.right,
            0.0,
            fwd[2] * input.forward + right[2] * input.right,
        ]);
        let moving = dot3(wish, wish) > 0.01;

        self.sprinting = input.sprint && input.forward > 0.25 && self.stance == Stance::Erect && self.water_depth <= 0.45;
        let max_speed = if self.water_depth > 0.45 {
            if input.walk { 1.0 } else { 1.65 }
        } else {
            match self.stance {
                Stance::Erect => {
                    if input.sprint && input.forward > 0.25 {
                        6.2
                    } else if input.walk {
                        1.55
                    } else {
                        4.1
                    }
                }
                Stance::Crouch => {
                    if input.sprint && input.forward > 0.25 {
                        2.9
                    } else if input.walk {
                        1.1
                    } else {
                        2.1
                    }
                }
                Stance::Prone => {
                    if input.sprint { 1.15 } else { 0.78 }
                }
            }
        };

        let accel = if self.grounded { 14.0 } else { 3.5 };
        let target_vx = wish[0] * max_speed;
        let target_vz = wish[2] * max_speed;
        self.vel[0] += (target_vx - self.vel[0]) * (accel * dt).min(1.0);
        self.vel[2] += (target_vz - self.vel[2]) * (accel * dt).min(1.0);

        // Character facing yaw: in 1PP always follows camera; in 3PP smoothly faces movement / camera.
        if self.first_person {
            self.yaw = self.cam_yaw;
        } else if moving {
            let desired = if input.sprint && input.forward > 0.25 {
                wish[0].atan2(wish[2])
            } else {
                self.cam_yaw
            };
            self.yaw = lerp_angle(self.yaw, desired, (10.0 * dt).min(1.0));
        }

        // Record local movement components relative to body yaw for directional animations.
        let (bf, br) = yaw_basis(self.yaw);
        let lf = self.vel[0] * bf[0] + self.vel[2] * bf[2];
        let lr = self.vel[0] * br[0] + self.vel[2] * br[2];
        self.local_move = [
            self.local_move[0] + (lr - self.local_move[0]) * (12.0 * dt).min(1.0),
            self.local_move[1] + (lf - self.local_move[1]) * (12.0 * dt).min(1.0),
        ];
        self.horiz_speed = self.vel[0].hypot(self.vel[2]);

        // Horizontal integration + collision resolution (sub-stepped if moving fast).
        let step_dist = (self.horiz_speed * dt).max(0.0);
        let sub_steps = ((step_dist / 0.18).ceil() as usize).clamp(1, 4);
        let sub_dt = dt / sub_steps as f32;
        for _ in 0..sub_steps {
            self.pos[0] += self.vel[0] * sub_dt;
            self.pos[2] += self.vel[2] * sub_dt;
            self.resolve_horizontal_collisions(near);
        }

        // Vertical integration & ground/RoadWay snap.
        const GRAVITY: f32 = 9.81;

        let floor = self.floor_height_at(self.pos[0], self.pos[2], self.pos[1] + Self::STEP_UP, world, near);

        if self.grounded {
            if let Some(fy) = floor {
                let dy = fy - self.pos[1];
                if dy >= -Self::STEP_DOWN && dy <= Self::STEP_UP {
                    self.pos[1] = fy;
                    self.vel[1] = 0.0;
                } else if dy < -Self::STEP_DOWN {
                    self.grounded = false;
                    self.vel[1] = -0.5;
                    return Some(WalkAction::Airborne { air_time: 0.0, jumped: false });
                }
            } else {
                self.grounded = false;
                return Some(WalkAction::Airborne { air_time: 0.0, jumped: false });
            }
        } else {
            self.vel[1] = (self.vel[1] - GRAVITY * dt).max(-35.0);
            let prev_y = self.pos[1];
            self.pos[1] += self.vel[1] * dt;
            // Ceiling bump check when rising.
            if self.vel[1] > 0.0 && !self.has_headroom(self.capsule_height(), near) {
                self.pos[1] = prev_y;
                self.vel[1] = 0.0;
            }
            if let Some(fy) = self.floor_height_at(self.pos[0], self.pos[2], prev_y + 0.3, world, near) {
                if self.pos[1] <= fy && self.vel[1] <= 0.0 {
                    let impact = -self.vel[1];
                    self.pos[1] = fy;
                    self.vel[1] = 0.0;
                    self.grounded = true;
                    if impact > 5.5 {
                        return Some(WalkAction::Landing {
                            timer: if impact > 9.0 { 0.48 } else { 0.24 },
                            heavy: impact > 9.0,
                        });
                    }
                    return Some(WalkAction::Locomotion);
                }
            }
        }

        // Check water depth & transition into swimming when deep enough.
        if let Some(wy) = water_surface_at(self.pos[0], self.pos[2], sea, near) {
            let depth = (wy - self.pos[1]).max(0.0);
            self.water_depth = depth;
            if depth >= 1.24 {
                self.stance = Stance::Erect;
                self.grounded = false;
                self.pos[1] = wy - 1.24;
                self.vel[1] = 0.0;
                return Some(WalkAction::Swim { surface_y: wy });
            }
        } else {
            self.water_depth = 0.0;
        }

        if let WalkAction::Airborne { air_time, jumped } = self.action {
            Some(WalkAction::Airborne { air_time: air_time + dt, jumped })
        } else {
            Some(WalkAction::Locomotion)
        }
    }

    /// Detects a climbable/vaultable obstacle directly ahead of the player (DayZ 1.1 / 1.5 / 1.9 m tiers).
    fn detect_climb(&self, world: &World, near: &[NearObj]) -> Option<WalkAction> {
        let dir_yaw = if self.horiz_speed > 0.5 { self.yaw } else { self.cam_yaw };
        let (fwd, right) = yaw_basis(dir_yaw);
        let max_reach = if self.horiz_speed > 0.8 { 1.85 } else { 1.25 };

        // Probe obstacle hit ahead across a dense vertical + lateral fan so thin rail/plank
        // fences and flush approaches never slip between rays.
        let mut front_d: Option<f32> = None;
        let mut hits: Vec<(f32, f32)> = Vec::new(); // (probe_y, t)
        for &probe_y in &[0.45f32, 0.65, 0.85, 1.05, 1.25, 1.45, 1.65, 1.85, 2.05] {
            for &lat in &[0.0f32, -0.16, 0.16] {
                let ro = [
                    self.pos[0] + right[0] * lat,
                    self.pos[1] + probe_y,
                    self.pos[2] + right[2] * lat,
                ];
                if let Some(t) = self.raycast_solids(ro, fwd, max_reach, near) {
                    if t >= 0.05 {
                        front_d = Some(front_d.map_or(t, |best| best.min(t)));
                        hits.push((probe_y, t));
                    }
                }
            }
        }
        let front_d = front_d?;
        let highest_hit_y = hits
            .iter()
            .filter(|&&(_, t)| t <= front_d + 0.45)
            .map(|&(py, _)| py)
            .fold(0.0f32, f32::max);

        // Probe downward onto the top of the obstacle starting just 2 cm past its front face so
        // thin fences (0.04–0.15 m thick) are caught reliably.
        let mut best_top: Option<(f32, f32)> = None; // (dist_from_player, top_y)
        for extra in [0.02f32, 0.06, 0.12, 0.20, 0.32, 0.48] {
            let d = front_d + extra;
            let px = self.pos[0] + fwd[0] * d;
            let pz = self.pos[2] + fwd[2] * d;
            if let Some(ty) = self.top_surface_at(px, pz, self.pos[1] + 2.55, self.pos[1] + 0.45, near) {
                let h = ty - self.pos[1];
                if (0.45..=2.35).contains(&h) && best_top.is_none_or(|b| ty > b.1) {
                    best_top = Some((d, ty));
                }
            }
        }
        // Fallback for paper-thin / vertical-plane fences that have no flat top cap in Geometry LOD:
        // verify the space above `highest_hit_y` is open and derive the top from the forward fan.
        let (top_d, top_y) = match best_top {
            Some(v) => v,
            None => {
                if !(0.45..=2.15).contains(&highest_hit_y) {
                    return None;
                }
                let over_y = self.pos[1] + highest_hit_y + 0.24;
                if self.raycast_solids([self.pos[0], over_y, self.pos[2]], fwd, front_d + 0.60, near).is_some() {
                    return None;
                }
                (front_d + 0.06, self.pos[1] + (highest_hit_y + 0.08).clamp(0.50, 2.35))
            }
        };
        let climb_h = top_y - self.pos[1];

        // Check if there is room above the obstacle top to pass over / stand on it.
        let grab = [
            self.pos[0] + fwd[0] * top_d.max(front_d + 0.06),
            top_y,
            self.pos[2] + fwd[2] * top_d.max(front_d + 0.06),
        ];
        if !self.point_has_clearance([grab[0], grab[1] + 0.25, grab[2]], 0.95, near) {
            return None;
        }

        // Check what lies beyond the obstacle (`top_d + 0.85 m`):
        // - If the ground drops significantly (> 0.35 m below `top_y`), vault OVER it (`*Over`).
        // - Otherwise, climb ONTO it (`*On`).
        let far_d = top_d + 0.85;
        let far_x = self.pos[0] + fwd[0] * far_d;
        let far_z = self.pos[2] + fwd[2] * far_d;
        let far_floor = self.floor_height_at(far_x, far_z, top_y + 0.4, world, near).unwrap_or(self.pos[1]);
        let is_over = (top_y - far_floor) > 0.35 && self.point_has_clearance([far_x, far_floor + 0.2, far_z], 1.4, near);

        let kind = match (climb_h, is_over) {
            (h, false) if h < 1.1 => ClimbKind::LowOn,
            (h, true) if h < 1.1 => ClimbKind::LowOver,
            (h, false) if h < 1.7 => ClimbKind::MidOn,
            (h, true) if h < 1.7 => ClimbKind::MidOver,
            (_, false) => ClimbKind::HighOn,
            (_, true) => ClimbKind::HighOver,
        };
        let end = if is_over {
            [far_x, far_floor, far_z]
        } else {
            let on_d = top_d + 0.42;
            let ox = self.pos[0] + fwd[0] * on_d;
            let oz = self.pos[2] + fwd[2] * on_d;
            let oy = self.floor_height_at(ox, oz, top_y + 0.35, world, near).unwrap_or(top_y);
            if !self.point_has_clearance([ox, oy + 0.1, oz], 1.5, near) {
                return None;
            }
            [ox, oy, oz]
        };

        Some(WalkAction::Climb {
            kind,
            time: 0.0,
            duration: kind.duration(),
            start: self.pos,
            grab,
            end,
            yaw: dir_yaw,
        })
    }

    fn find_prompt(&self, near: &[NearObj]) -> Option<InteractPrompt> {
        if matches!(self.action, WalkAction::Climb { .. } | WalkAction::Swim { .. }) {
            return None;
        }
        let eye = [self.pos[0], self.pos[1] + self.eye_height(), self.pos[2]];
        let look = look_dir(self.cam_yaw, self.cam_pitch);

        // 1. Check doors within reach (prefer doors the player is aiming at).
        let mut best_score = f32::MAX;
        let mut best: Option<InteractPrompt> = None;
        for obj in near {
            for (di, door) in obj.coll.doors.iter().enumerate() {
                let phase = self.doors.get(&(obj.id, di)).map_or(0.0, |s| s.phase);
                let (d_axes, d_t) = door_local_transform(door, phase);
                let local_p = add3(apply_mat3(&d_axes, door.action_pos), d_t);
                let wp = xform_point(&obj.axes, obj.at, local_p);
                let to = sub3(wp, eye);
                let dist = len3(to);
                if dist > 2.75 {
                    continue;
                }
                let align = dot3(mul3(to, 1.0 / dist.max(1e-4)), look);
                if align < 0.25 && dist > 1.35 {
                    continue;
                }
                let score = dist - align * 1.4;
                if score < best_score {
                    best_score = score;
                    let is_open = self.doors.get(&(obj.id, di)).is_some_and(|s| s.is_open());
                    best = Some(InteractPrompt::Door { obj_id: obj.id, door_idx: di, is_open, world_pos: wp });
                }
            }
            for (li, lad) in obj.coll.ladders.iter().enumerate() {
                let bot = xform_point(&obj.axes, obj.at, lad.bottom);
                let top = xform_point(&obj.axes, obj.at, lad.top);
                for (at_top, wp) in [(false, bot), (true, top)] {
                    let d = len3(sub3(wp, self.pos));
                    if d < 1.85 {
                        let score = d - 0.5;
                        if score < best_score {
                            best_score = score;
                            best = Some(InteractPrompt::Ladder { obj_id: obj.id, ladder_idx: li, at_top, world_pos: wp });
                        }
                    }
                }
            }
        }
        best
    }

    fn handle_interact(&mut self, near: &[NearObj]) {
        // Dismount ladder if currently climbing one.
        if let WalkAction::Ladder { bottom, top, t, .. } = self.action {
            self.pos = if t > 0.5 { top } else { bottom };
            self.grounded = true;
            self.action = WalkAction::Locomotion;
            return;
        }
        let Some(prompt) = self.prompt.clone() else { return };
        match prompt {
            InteractPrompt::Door { obj_id, door_idx, is_open, .. } => {
                let target = if is_open { 0.0 } else { 1.0 };
                // Toggle this door AND any twin leaf sharing the same animation source on this building.
                let source = near
                    .iter()
                    .find(|o| o.id == obj_id)
                    .and_then(|o| o.coll.doors.get(door_idx))
                    .map(|d| d.source.clone());
                if let (Some(obj), Some(src)) = (near.iter().find(|o| o.id == obj_id), source) {
                    for (di, d) in obj.coll.doors.iter().enumerate() {
                        if di == door_idx || (!src.is_empty() && d.source.eq_ignore_ascii_case(&src)) {
                            let st = self.doors.entry((obj_id, di)).or_insert(DoorState { phase: 0.0, target: 0.0 });
                            st.target = target;
                        }
                    }
                } else {
                    let st = self.doors.entry((obj_id, door_idx)).or_insert(DoorState { phase: 0.0, target: 0.0 });
                    st.target = target;
                }
                self.door_anim_time = Some(0.0);
            }
            InteractPrompt::Ladder { obj_id, ladder_idx, at_top, .. } => {
                if let Some(obj) = near.iter().find(|o| o.id == obj_id) {
                    if let Some(lad) = obj.coll.ladders.get(ladder_idx) {
                        let bottom = xform_point(&obj.axes, obj.at, lad.bottom);
                        let top = xform_point(&obj.axes, obj.at, lad.top);
                        let out = norm_xz(apply_mat3(&obj.axes, lad.outward));
                        let facing_yaw = (-out[0]).atan2(-out[2]);
                        let t = if at_top { 0.92 } else { 0.04 };
                        self.action = WalkAction::Ladder {
                            obj_id,
                            ladder_idx,
                            bottom,
                            top,
                            facing_yaw,
                            t,
                            move_dir: 0.0,
                        };
                    }
                }
            }
        }
    }

    /// Teleports the character to the world point (terrain, floor, roof, or in front of a wall)
    /// directly under the current camera aim ray. Returns `true` if a valid target was hit.
    pub fn teleport_to_aim(
        &mut self,
        world: &World,
        db: &ModelDb,
        cache: &mut CollisionCache,
        hidden: &HashSet<u32>,
        head_world: Option<Vec3>,
    ) -> bool {
        let (eye, yaw, pitch) = self.camera_pose(world, db, cache, hidden, head_world);
        let dir = look_dir(yaw, pitch);
        const MAX_DIST: f32 = 500.0;
        let min_t = if self.first_person { 0.4 } else { (self.cam_dist + 0.35).max(1.2) };

        // 1. Ray-march terrain along `(eye, dir)` up to MAX_DIST, skipping terrain holes.
        let mut best_t: Option<f32> = None;
        let mut hit_normal = [0.0f32, 1.0, 0.0];
        let mut t = min_t;
        let mut prev_t = min_t;
        let mut prev_above = true;
        while t <= MAX_DIST {
            let step = (0.5 + t * 0.015).min(6.0);
            let px = eye[0] + dir[0] * t;
            let py = eye[1] + dir[1] * t;
            let pz = eye[2] + dir[2] * t;
            let max_m = ((world.height.cols.saturating_sub(1)) as f32 * world.height.cell).max(1.0);
            if px < 0.0 || pz < 0.0 || px > max_m || pz > max_m {
                break;
            }
            if !world.is_hole(px, pz) {
                let gy = world.height.sample(px, pz);
                let above = py >= gy;
                if !above && prev_above {
                    // Refine intersection with 8 binary-search steps.
                    let (mut lo, mut hi) = (prev_t, t);
                    for _ in 0..8 {
                        let mid = (lo + hi) * 0.5;
                        let mx = eye[0] + dir[0] * mid;
                        let my = eye[1] + dir[1] * mid;
                        let mz = eye[2] + dir[2] * mid;
                        if my >= world.height.sample(mx, mz) {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    best_t = Some(hi);
                    break;
                }
                prev_above = above;
            }
            prev_t = t;
            t += step;
        }

        // 2. Raycast objects along the grid cells crossed by the ray segment up to `best_t`.
        let limit = best_t.unwrap_or(MAX_DIST);
        let end_p = add3(eye, mul3(dir, limit));
        let gx0 = ((eye[0].min(end_p[0]) - 35.0) / GRID_CELL).floor() as i32;
        let gx1 = ((eye[0].max(end_p[0]) + 35.0) / GRID_CELL).floor() as i32;
        let gz0 = ((eye[2].min(end_p[2]) - 35.0) / GRID_CELL).floor() as i32;
        let gz1 = ((eye[2].max(end_p[2]) + 35.0) / GRID_CELL).floor() as i32;

        // Collect unique grid cells within 40 m of the ray segment (avoids scanning huge AABBs).
        let ray_dx = end_p[0] - eye[0];
        let ray_dz = end_p[2] - eye[2];
        let ray_l2 = (ray_dx * ray_dx + ray_dz * ray_dz).max(1e-4);
        for gz in gz0..=gz1 {
            for gx in gx0..=gx1 {
                let cx = (gx as f32 + 0.5) * GRID_CELL;
                let cz = (gz as f32 + 0.5) * GRID_CELL;
                let proj = (((cx - eye[0]) * ray_dx + (cz - eye[2]) * ray_dz) / ray_l2).clamp(0.0, 1.0);
                let near_x = eye[0] + ray_dx * proj;
                let near_z = eye[2] + ray_dz * proj;
                if (cx - near_x).hypot(cz - near_z) > GRID_CELL * 0.8 + 35.0 {
                    continue;
                }
                for &id in world.objects.cell((gx, gz)) {
                    let Some(o) = world.objects.get(id) else { continue };
                    if !world.object_visible(o) || hidden.contains(&id) {
                        continue;
                    }
                    let path = world.objects.model_path(o);
                    let info = db.get(path);
                    let reach = if info.known {
                        (info.max[0] - info.min[0])
                            .hypot(info.max[2] - info.min[2])
                            .max(info.max[1] - info.min[1])
                            * 0.55
                            * o.scale
                            + 3.0
                    } else {
                        15.0
                    };
                    // Quick ray-sphere distance test in XZ + Y.
                    let y0 = ObjectStore::origin_y(o, &world.height);
                    let oc = [o.x - eye[0], y0 - eye[1], o.z - eye[2]];
                    let along = dot3(oc, dir);
                    let cur_lim = best_t.unwrap_or(MAX_DIST);
                    if along < -reach || along > cur_lim + reach {
                        continue;
                    }
                    let perp = sub3(oc, mul3(dir, along.max(0.0)));
                    if dot3(perp, perp) > reach * reach * 2.5 {
                        continue;
                    }
                    let coll = cache.get(path, db);
                    if coll.passthrough {
                        continue;
                    }
                    let (axes, at) = obj_world_transform(o, &info, world);
                    for tri in coll.solid_tris.iter().chain(&coll.roadway_tris) {
                        let a = xform_point(&axes, at, tri[0]);
                        let b = xform_point(&axes, at, tri[1]);
                        let c = xform_point(&axes, at, tri[2]);
                        let lim = best_t.unwrap_or(MAX_DIST);
                        if let Some(hit_t) = ray_tri(eye, dir, a, b, c, lim) {
                            if hit_t >= min_t {
                                best_t = Some(hit_t);
                                let mut n = norm3(cross3(sub3(b, a), sub3(c, a)));
                                if dot3(n, dir) > 0.0 {
                                    n = mul3(n, -1.0);
                                }
                                hit_normal = n;
                            }
                        }
                    }
                }
            }
        }

        let Some(hit_t) = best_t else { return false };
        let mut target = add3(eye, mul3(dir, hit_t));
        // If aiming at a vertical wall, step slightly back from the wall face so the player lands outside it.
        if hit_normal[1] < 0.55 {
            let back = norm_xz([hit_normal[0], 0.0, hit_normal[2]]);
            target[0] += back[0] * (Self::RADIUS + 0.20);
            target[2] += back[2] * (Self::RADIUS + 0.20);
        }
        let max_x = ((world.height.cols.saturating_sub(1)) as f32 * world.height.cell - 1.0).max(1.0);
        let max_z = ((world.height.rows.saturating_sub(1)) as f32 * world.height.cell - 1.0).max(1.0);
        target[0] = target[0].clamp(1.0, max_x);
        target[2] = target[2].clamp(1.0, max_z);

        let near = gather_near_objects(target, 16.0, world, db, cache, hidden);
        if let Some(fy) = self.floor_height_at(target[0], target[2], target[1] + 0.65, world, &near) {
            target[1] = fy;
        }
        self.pos = target;
        self.vel = [0.0; 3];
        self.horiz_speed = 0.0;
        self.local_move = [0.0; 2];
        self.grounded = true;
        self.action = WalkAction::Locomotion;
        self.cam_base_y = target[1];
        true
    }

    /// Computes camera `(eye_pos, yaw, pitch)` matching DayZ's `DayZPlayerCamera1stPerson`
    /// and `DayZPlayerCamera3rdPerson*` (with optional live `Head` bone world position for 1PP).
    pub fn camera_pose(
        &self,
        world: &World,
        db: &ModelDb,
        cache: &mut CollisionCache,
        hidden: &HashSet<u32>,
        head_world: Option<Vec3>,
    ) -> (Vec3, f32, f32) {
        let look = look_dir(self.cam_yaw, self.cam_pitch);
        let (fwd_xz, right) = yaw_basis(self.cam_yaw);
        let cam_up = norm3(cross3(look, right));

        if self.first_person {
            // DayZPlayerCamera1stPerson: Head bone + local offset (0.04 up, 0.04 forward).
            let base = head_world.unwrap_or([self.pos[0], self.cam_base_y + self.eye_height(), self.pos[2]]);
            let eye = [
                base[0] + fwd_xz[0] * 0.04,
                base[1] + 0.04,
                base[2] + fwd_xz[2] * 0.04,
            ];
            return (eye, self.cam_yaw, self.cam_pitch);
        }

        // DayZPlayerCamera3rdPerson*:
        //   CameraTM[3] = player_pos + msOffset + cam_up * lsOffset.y + right * shoulderDist
        //   cam_pos     = CameraTM[3] - look * m_fDistance
        let base_y = self.cam_base_y;
        let shoulder_pivot = [
            self.pos[0] + fwd_xz[0] * self.cam_ms_z + right[0] * self.cam_shoulder + cam_up[0] * self.cam_ls_y,
            base_y + self.cam_ms_y + cam_up[1] * self.cam_ls_y,
            self.pos[2] + fwd_xz[2] * self.cam_ms_z + right[2] * self.cam_shoulder + cam_up[2] * self.cam_ls_y,
        ];
        // Collision ray starts from the character's spine/head centre so walls between player and
        // shoulder don't let the camera clip through a corner.
        let ray_origin = [self.pos[0], base_y + self.cam_ms_y + 0.12, self.pos[2]];
        let desired = [
            shoulder_pivot[0] - look[0] * self.cam_dist,
            shoulder_pivot[1] - look[1] * self.cam_dist,
            shoulder_pivot[2] - look[2] * self.cam_dist,
        ];
        let to = sub3(desired, ray_origin);
        let max_d = len3(to).max(0.01);
        let dir = mul3(to, 1.0 / max_d);
        let near = gather_near_objects(self.pos, 14.0, world, db, cache, hidden);
        let mut clamped_d = max_d;
        if let Some(hit) = self.raycast_solids(ray_origin, dir, max_d, &near) {
            clamped_d = clamped_d.min((hit - 0.16).max(0.18));
        }
        let mut cam = add3(ray_origin, mul3(dir, clamped_d));
        // Never dip below terrain outside holes.
        if !world.is_hole(cam[0], cam[2]) {
            let g = world.height.sample(cam[0], cam[2]) + 0.18;
            if cam[1] < g {
                cam[1] = g;
            }
        }
        (cam, self.cam_yaw, self.cam_pitch)
    }

    fn update_animation(&mut self, dt: f32) {
        let (want, speed) = match &self.action {
            WalkAction::Climb { kind, time, duration, .. } => {
                // Vault-over uses DayZ's two-clip sequence: `_over_in` (0..55%) then `_over_out` (55..100%).
                let u = (*time / duration.max(0.1)).clamp(0.0, 1.0);
                let (id, clip_dur) = match kind {
                    ClimbKind::LowOn => (AnimId::Climb110, 1.93),
                    ClimbKind::MidOn => (AnimId::Climb150, 2.30),
                    ClimbKind::HighOn => (AnimId::Climb190, 2.93),
                    ClimbKind::LowOver => if u < 0.55 { (AnimId::Vault110, 0.77) } else { (AnimId::Vault110Out, 0.43) },
                    ClimbKind::MidOver => if u < 0.55 { (AnimId::Vault150, 1.53) } else { (AnimId::Vault150Out, 0.80) },
                    ClimbKind::HighOver => if u < 0.55 { (AnimId::Vault190, 1.83) } else { (AnimId::Vault190Out, 1.07) },
                };
                let phase_dur = match kind {
                    ClimbKind::LowOver | ClimbKind::MidOver | ClimbKind::HighOver => {
                        if u < 0.55 { duration * 0.55 } else { duration * 0.45 }
                    }
                    _ => *duration,
                };
                (id, clip_dur / phase_dur.max(0.15))
            }
            WalkAction::Ladder { move_dir, .. } => {
                if *move_dir > 0.1 {
                    (AnimId::LadderUp, 1.0)
                } else if *move_dir < -0.1 {
                    (AnimId::LadderDown, 1.0)
                } else {
                    (AnimId::LadderIdle, 1.0)
                }
            }
            WalkAction::Swim { .. } => {
                if self.horiz_speed > 2.0 {
                    (AnimId::SwimSprint, 1.0)
                } else if self.horiz_speed > 0.25 {
                    (AnimId::SwimRun, 1.0)
                } else {
                    (AnimId::SwimIdle, 1.0)
                }
            }
            WalkAction::Airborne { air_time, jumped } => {
                if *jumped && *air_time < 0.28 {
                    (AnimId::JumpIn, 1.2)
                } else {
                    (AnimId::Fall, 1.0)
                }
            }
            WalkAction::Landing { heavy, .. } => {
                if *heavy { (AnimId::LandHeavy, 1.0) } else { (AnimId::LandLight, 1.0) }
            }
            WalkAction::Locomotion => {
                let sp = self.horiz_speed;
                let [lr, lf] = self.local_move;
                if self.water_depth > 0.45 {
                    if sp < 0.2 {
                        (AnimId::WaterIdle, 1.0)
                    } else if lf >= -0.1 {
                        (AnimId::WaterWalkF, (sp / 1.4).clamp(0.6, 1.4))
                    } else {
                        (AnimId::WaterWalkB, (sp / 1.4).clamp(0.6, 1.4))
                    }
                } else {
                    match self.stance {
                        Stance::Erect => {
                            if sp < 0.2 {
                                (AnimId::IdleErc, 1.0)
                            } else if sp > 4.9 && lf > 0.5 {
                                let id = if lr > 1.2 {
                                    AnimId::SprintErcFR
                                } else if lr < -1.2 {
                                    AnimId::SprintErcFL
                                } else {
                                    AnimId::SprintErcF
                                };
                                (id, (sp / 5.8).clamp(0.8, 1.3))
                            } else if sp > 2.4 {
                                let id = pick_dir_anim(
                                    lf, lr,
                                    AnimId::RunErcF, AnimId::RunErcB,
                                    AnimId::RunErcFL, AnimId::RunErcFR,
                                    AnimId::RunErcBL, AnimId::RunErcBR,
                                );
                                (id, (sp / 4.0).clamp(0.7, 1.35))
                            } else {
                                let id = pick_dir_anim(
                                    lf, lr,
                                    AnimId::WalkErcF, AnimId::WalkErcB,
                                    AnimId::WalkErcFL, AnimId::WalkErcFR,
                                    AnimId::WalkErcBL, AnimId::WalkErcBR,
                                );
                                (id, (sp / 1.55).clamp(0.6, 1.4))
                            }
                        }
                        Stance::Crouch => {
                            if sp < 0.15 {
                                (AnimId::IdleCro, 1.0)
                            } else if sp > 2.3 && lf > 0.3 {
                                (AnimId::RunCroF, (sp / 2.7).clamp(0.8, 1.3))
                            } else {
                                let id = pick_dir_anim(
                                    lf, lr,
                                    AnimId::WalkCroF, AnimId::WalkCroB,
                                    AnimId::WalkCroFL, AnimId::WalkCroFR,
                                    AnimId::WalkCroBL, AnimId::WalkCroBR,
                                );
                                (id, (sp / 1.6).clamp(0.65, 1.4))
                            }
                        }
                        Stance::Prone => {
                            if sp < 0.1 {
                                (AnimId::IdlePne, 1.0)
                            } else if lf.abs() >= lr.abs() {
                                (if lf >= 0.0 { AnimId::WalkPneF } else { AnimId::WalkPneB }, (sp / 0.85).clamp(0.7, 1.4))
                            } else {
                                (if lr >= 0.0 { AnimId::WalkPneR } else { AnimId::WalkPneL }, (sp / 0.85).clamp(0.7, 1.4))
                            }
                        }
                    }
                }
            }
        };

        if want != self.anim_id {
            self.anim_id = want;
            self.anim_time = 0.0;
        }
        self.anim_speed = speed;
        self.anim_time += dt * speed;
    }

    /// Resolves horizontal capsule penetration against all nearby Geometry LODs & active doors.
    fn resolve_horizontal_collisions(&mut self, near: &[NearObj]) {
        let r = Self::RADIUS;
        // Ignore low steps, curbs, sidewalks and door sills up to `step_cut` so the player steps
        // cleanly onto them via `floor_height_at` instead of getting blocked horizontally.
        let step_cut = if self.stance == Stance::Prone { 0.22 } else { Self::STEP_UP };
        let step_top = self.pos[1] + step_cut;
        let cap_top = self.pos[1] + self.capsule_height() - 0.10;
        // Place the bottom hemisphere centre at `step_top + r` (clamped to `cap_top` when prone)
        // so the lower sphere never reaches down into curbs/steps below `step_top`.
        let cap_bot = (step_top + r).min(cap_top);
        if cap_top <= self.pos[1] + 0.10 {
            return;
        }

        for _ in 0..4 {
            let mut moved = false;
            let p_a = [self.pos[0], cap_bot, self.pos[2]];
            let p_b = [self.pos[0], cap_top, self.pos[2]];
            for obj in near {
                if obj.coll.passthrough {
                    continue;
                }
                let mut push = |tri: [Vec3; 3]| {
                    let a = xform_point(&obj.axes, obj.at, tri[0]);
                    let b = xform_point(&obj.axes, obj.at, tri[1]);
                    let c = xform_point(&obj.axes, obj.at, tri[2]);
                    // Skip any triangle that sits completely within step-up height (curbs, stairs, sills).
                    let y_min = a[1].min(b[1]).min(c[1]);
                    let y_max = a[1].max(b[1]).max(c[1]);
                    if y_max <= step_top || y_min > cap_top + r {
                        return;
                    }
                    let x_min = a[0].min(b[0]).min(c[0]) - r;
                    let x_max = a[0].max(b[0]).max(c[0]) + r;
                    let z_min = a[2].min(b[2]).min(c[2]) - r;
                    let z_max = a[2].max(b[2]).max(c[2]) + r;
                    if self.pos[0] < x_min || self.pos[0] > x_max || self.pos[2] < z_min || self.pos[2] > z_max {
                        return;
                    }
                    // Skip walkable floor / ramp triangles (handled by floor snap).
                    let n = norm3(cross3(sub3(b, a), sub3(c, a)));
                    if n[1].abs() > 0.60 {
                        return;
                    }
                    // Closest point between vertical capsule axis segment [p_a, p_b] and triangle.
                    let (seg_p, tri_p) = closest_segment_triangle(p_a, p_b, a, b, c);
                    // Also ignore contact points below step-up height on tall beveled meshes.
                    if tri_p[1] <= step_top {
                        return;
                    }
                    let dx = seg_p[0] - tri_p[0];
                    let dz = seg_p[2] - tri_p[2];
                    let dy = seg_p[1] - tri_p[1];
                    let d2 = dx * dx + dy * dy + dz * dz;
                    if d2 < r * r && d2 > 1e-10 {
                        let d = d2.sqrt();
                        let pen = r - d;
                        let hlen = dx.hypot(dz);
                        if hlen > 1e-4 {
                            let nx = dx / hlen;
                            let nz = dz / hlen;
                            self.pos[0] += nx * pen;
                            self.pos[2] += nz * pen;
                            // Cancel velocity pointing into the wall so player slides smoothly.
                            let vn = self.vel[0] * nx + self.vel[2] * nz;
                            if vn < 0.0 {
                                self.vel[0] -= nx * vn;
                                self.vel[2] -= nz * vn;
                            }
                            moved = true;
                        }
                    }
                };
                for &tri in &obj.coll.solid_tris {
                    push(tri);
                }
                for (di, door) in obj.coll.doors.iter().enumerate() {
                    if door.geom_tris.is_empty() {
                        continue;
                    }
                    let phase = self.doors.get(&(obj.id, di)).map_or(0.0, |s| s.phase);
                    let (da, dt_v) = door_local_transform(door, phase);
                    for &tri in &door.geom_tris {
                        let t0 = add3(apply_mat3(&da, tri[0]), dt_v);
                        let t1 = add3(apply_mat3(&da, tri[1]), dt_v);
                        let t2 = add3(apply_mat3(&da, tri[2]), dt_v);
                        push([t0, t1, t2]);
                    }
                }
            }
            if !moved {
                break;
            }
        }
    }

    fn has_headroom(&self, height: f32, near: &[NearObj]) -> bool {
        self.point_has_clearance([self.pos[0], self.pos[1] + 0.35, self.pos[2]], height - 0.35, near)
    }

    fn point_has_clearance(&self, origin: Vec3, height: f32, near: &[NearObj]) -> bool {
        if height <= 0.1 {
            return true;
        }
        self.raycast_solids(origin, [0.0, 1.0, 0.0], height, near).is_none()
    }

    /// Finds the highest walkable floor at `(x, z)` at or below `max_y` (terrain + RoadWay +
    /// flat Geometry tops), sampling a small boot footprint so narrow curbs and stair edges catch cleanly.
    fn floor_height_at(&self, x: f32, z: f32, max_y: f32, world: &World, near: &[NearObj]) -> Option<f32> {
        let mut best: Option<f32> = None;
        if !world.is_hole(x, z) {
            let ty = world.height.sample(x, z);
            if ty <= max_y {
                best = Some(ty);
            }
        }
        const FOOT: [[f32; 2]; 5] = [[0.0, 0.0], [0.10, 0.0], [-0.10, 0.0], [0.0, 0.10], [0.0, -0.10]];
        let rd = [0.0, -1.0, 0.0];
        let max_dist = 80.0;
        for obj in near {
            if obj.coll.passthrough {
                continue;
            }
            // Check RoadWay LOD first (floors, stairs, balconies, bridges, sidewalks).
            for &tri in &obj.coll.roadway_tris {
                let a = xform_point(&obj.axes, obj.at, tri[0]);
                let b = xform_point(&obj.axes, obj.at, tri[1]);
                let c = xform_point(&obj.axes, obj.at, tri[2]);
                let x_min = a[0].min(b[0]).min(c[0]) - 0.12;
                let x_max = a[0].max(b[0]).max(c[0]) + 0.12;
                let z_min = a[2].min(b[2]).min(c[2]) - 0.12;
                let z_max = a[2].max(b[2]).max(c[2]) + 0.12;
                if x < x_min || x > x_max || z < z_min || z > z_max {
                    continue;
                }
                for [ox, oz] in FOOT {
                    if let Some(t) = ray_tri([x + ox, max_y, z + oz], rd, a, b, c, max_dist) {
                        let y = max_y - t;
                        if best.is_none_or(|b| y > b) {
                            best = Some(y);
                        }
                    }
                }
            }
            // Also allow standing on upward-facing tops of Geometry LOD (curbs, crates, walls, roofs).
            for &tri in &obj.coll.solid_tris {
                let a = xform_point(&obj.axes, obj.at, tri[0]);
                let b = xform_point(&obj.axes, obj.at, tri[1]);
                let c = xform_point(&obj.axes, obj.at, tri[2]);
                let x_min = a[0].min(b[0]).min(c[0]) - 0.12;
                let x_max = a[0].max(b[0]).max(c[0]) + 0.12;
                let z_min = a[2].min(b[2]).min(c[2]) - 0.12;
                let z_max = a[2].max(b[2]).max(c[2]) + 0.12;
                if x < x_min || x > x_max || z < z_min || z > z_max {
                    continue;
                }
                let n = norm3(cross3(sub3(b, a), sub3(c, a)));
                if n[1].abs() < 0.55 {
                    continue;
                }
                for [ox, oz] in FOOT {
                    if let Some(t) = ray_tri([x + ox, max_y, z + oz], rd, a, b, c, max_dist) {
                        let y = max_y - t;
                        if best.is_none_or(|b| y > b) {
                            best = Some(y);
                        }
                    }
                }
            }
        }
        best
    }

    /// Finds the highest solid/roadway surface at `(x, z)` between `min_y` and `max_y` (used by climb detection).
    fn top_surface_at(&self, x: f32, z: f32, max_y: f32, min_y: f32, near: &[NearObj]) -> Option<f32> {
        let ro = [x, max_y, z];
        let rd = [0.0, -1.0, 0.0];
        let max_dist = (max_y - min_y).max(0.1);
        let mut best: Option<f32> = None;
        for obj in near {
            if obj.coll.passthrough {
                continue;
            }
            for tri in obj.coll.solid_tris.iter().chain(&obj.coll.roadway_tris) {
                let a = xform_point(&obj.axes, obj.at, tri[0]);
                let b = xform_point(&obj.axes, obj.at, tri[1]);
                let c = xform_point(&obj.axes, obj.at, tri[2]);
                if let Some(t) = ray_tri(ro, rd, a, b, c, max_dist) {
                    let y = max_y - t;
                    if y >= min_y && best.is_none_or(|b| y > b) {
                        best = Some(y);
                    }
                }
            }
        }
        best
    }

    fn raycast_solids(&self, ro: Vec3, rd: Vec3, max_t: f32, near: &[NearObj]) -> Option<f32> {
        let mut best: Option<f32> = None;
        let limit = max_t;
        for obj in near {
            if obj.coll.passthrough {
                continue;
            }
            for &tri in &obj.coll.solid_tris {
                let a = xform_point(&obj.axes, obj.at, tri[0]);
                let b = xform_point(&obj.axes, obj.at, tri[1]);
                let c = xform_point(&obj.axes, obj.at, tri[2]);
                if let Some(t) = ray_tri(ro, rd, a, b, c, best.unwrap_or(limit)) {
                    best = Some(t);
                }
            }
            for (di, door) in obj.coll.doors.iter().enumerate() {
                if door.geom_tris.is_empty() {
                    continue;
                }
                let phase = self.doors.get(&(obj.id, di)).map_or(0.0, |s| s.phase);
                let (da, dt_v) = door_local_transform(door, phase);
                for &tri in &door.geom_tris {
                    let a = xform_point(&obj.axes, obj.at, add3(apply_mat3(&da, tri[0]), dt_v));
                    let b = xform_point(&obj.axes, obj.at, add3(apply_mat3(&da, tri[1]), dt_v));
                    let c = xform_point(&obj.axes, obj.at, add3(apply_mat3(&da, tri[2]), dt_v));
                    if let Some(t) = ray_tri(ro, rd, a, b, c, best.unwrap_or(limit)) {
                        best = Some(t);
                    }
                }
            }
        }
        best
    }
}

fn water_surface_at(x: f32, z: f32, sea: SeaState, near: &[NearObj]) -> Option<f32> {
    let mut best = sea.level_at(x, z);
    let ro = [x, 5000.0, z];
    let rd = [0.0, -1.0, 0.0];
    for obj in near {
        if !obj.coll.water {
            continue;
        }
        for &tri in &obj.coll.water_tris {
            let a = xform_point(&obj.axes, obj.at, tri[0]);
            let b = xform_point(&obj.axes, obj.at, tri[1]);
            let c = xform_point(&obj.axes, obj.at, tri[2]);
            if let Some(t) = ray_tri(ro, rd, a, b, c, 10_000.0) {
                let y = 5000.0 - t;
                if best.is_none_or(|b| y > b) {
                    best = Some(y);
                }
            }
        }
    }
    best
}

fn gather_near_objects(
    pos: Vec3,
    radius: f32,
    world: &World,
    db: &ModelDb,
    cache: &mut CollisionCache,
    hidden: &HashSet<u32>,
) -> Vec<NearObj> {
    let mut out = Vec::new();
    let gx0 = ((pos[0] - radius - 35.0) / GRID_CELL).floor() as i32;
    let gx1 = ((pos[0] + radius + 35.0) / GRID_CELL).floor() as i32;
    let gz0 = ((pos[2] - radius - 35.0) / GRID_CELL).floor() as i32;
    let gz1 = ((pos[2] + radius + 35.0) / GRID_CELL).floor() as i32;
    for gz in gz0..=gz1 {
        for gx in gx0..=gx1 {
            for &id in world.objects.cell((gx, gz)) {
                let Some(o) = world.objects.get(id) else { continue };
                if !world.object_visible(o) || hidden.contains(&id) {
                    continue;
                }
                let path = world.objects.model_path(o);
                let info = db.get(path);
                let reach = if info.known {
                    (info.max[0] - info.min[0])
                        .hypot(info.max[2] - info.min[2])
                        .max(info.max[1] - info.min[1])
                        * 0.5
                        * o.scale
                        + 3.0
                } else {
                    15.0
                };
                if (o.x - pos[0]).hypot(o.z - pos[2]) > radius + reach {
                    continue;
                }
                let coll = cache.get(path, db);
                if coll.passthrough && !coll.water {
                    continue;
                }
                let (axes, at) = obj_world_transform(o, &info, world);
                out.push(NearObj { id, axes, at, coll });
            }
        }
    }
    out
}

/// Computes the world-space `(axes_3x3_columns, origin)` of a placed object, matching `viewport::placed_matrix`.
pub fn obj_world_transform(o: &Obj, info: &ModelInfo, world: &World) -> ([[f32; 3]; 3], Vec3) {
    let base_y = ObjectStore::origin_y(o, &world.height);
    let (sy, cy) = o.yaw.to_radians().sin_cos();
    let (sp, cp) = o.pitch.to_radians().sin_cos();
    let (sr, cr) = o.roll.to_radians().sin_cos();
    // Matches `ObjectStore::basis` / `viewport::placed_matrix` (Y * X * Z, scaled).
    let s = o.scale;
    let axes = [
        [(cy * cr + sy * sp * sr) * s, (cp * sr) * s, (-sy * cr + cy * sp * sr) * s],
        [(-cy * sr + sy * sp * cr) * s, (cp * cr) * s, (sy * sr + cy * sp * cr) * s],
        [(sy * cp) * s, (-sp) * s, (cy * cp) * s],
    ];
    let lift = crate::model_info::shown_lift(o, info, &world.height);
    (axes, [o.x, base_y + lift, o.z])
}

fn pick_dir_anim(lf: f32, lr: f32, f: AnimId, b: AnimId, fl: AnimId, fr: AnimId, bl: AnimId, br: AnimId) -> AnimId {
    if lf >= -0.15 {
        if lr > lf.abs() * 0.45 + 0.25 {
            fr
        } else if lr < -(lf.abs() * 0.45 + 0.25) {
            fl
        } else {
            f
        }
    } else if lr > lf.abs() * 0.45 + 0.25 {
        br
    } else if lr < -(lf.abs() * 0.45 + 0.25) {
        bl
    } else {
        b
    }
}

#[inline]
fn yaw_basis(yaw: f32) -> (Vec3, Vec3) {
    let (sy, cy) = yaw.sin_cos();
    ([sy, 0.0, cy], [cy, 0.0, -sy])
}

#[inline]
fn look_dir(yaw: f32, pitch: f32) -> Vec3 {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    [sy * cp, sp, cy * cp]
}

#[inline]
fn add3(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
fn sub3(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
fn mul3(a: Vec3, k: f32) -> Vec3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
#[inline]
fn dot3(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
fn cross3(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
#[inline]
fn len3(a: Vec3) -> f32 {
    dot3(a, a).sqrt()
}
#[inline]
fn norm3(a: Vec3) -> Vec3 {
    let l = len3(a);
    if l < 1e-8 { [0.0, 1.0, 0.0] } else { mul3(a, 1.0 / l) }
}
#[inline]
fn norm_xz(a: Vec3) -> Vec3 {
    let l = a[0].hypot(a[2]);
    if l < 1e-6 { [0.0, 0.0, 1.0] } else { [a[0] / l, 0.0, a[2] / l] }
}
#[inline]
fn normalize_or_zero(a: Vec3) -> Vec3 {
    let l = len3(a);
    if l < 1e-6 { [0.0; 3] } else { mul3(a, 1.0 / l) }
}
#[inline]
fn lerp3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
#[inline]
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
#[inline]
fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let mut d = (b - a) % std::f32::consts::TAU;
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    } else if d < -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    a + d * t
}
#[inline]
fn apply_mat3(m: &[[f32; 3]; 3], v: Vec3) -> Vec3 {
    [
        m[0][0] * v[0] + m[1][0] * v[1] + m[2][0] * v[2],
        m[0][1] * v[0] + m[1][1] * v[1] + m[2][1] * v[2],
        m[0][2] * v[0] + m[1][2] * v[1] + m[2][2] * v[2],
    ]
}
#[inline]
fn xform_point(axes: &[[f32; 3]; 3], at: Vec3, p: Vec3) -> Vec3 {
    add3(apply_mat3(axes, p), at)
}

/// Rodrigues rotation matrix (3 column vectors) for unit `axis` and `angle` radians.
fn rot_axis_angle(axis: Vec3, angle: f32) -> [[f32; 3]; 3] {
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    let [x, y, z] = axis;
    [
        [t * x * x + c, t * x * y + s * z, t * x * z - s * y],
        [t * x * y - s * z, t * y * y + c, t * y * z + s * x],
        [t * x * z + s * y, t * y * z - s * x, t * z * z + c],
    ]
}

/// Möller–Trumbore double-sided ray-triangle intersection.
fn ray_tri(ro: Vec3, rd: Vec3, a: Vec3, b: Vec3, c: Vec3, max_t: f32) -> Option<f32> {
    let e1 = sub3(b, a);
    let e2 = sub3(c, a);
    let h = cross3(rd, e2);
    let det = dot3(e1, h);
    if det.abs() < 1e-7 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub3(ro, a);
    let u = inv * dot3(s, h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross3(s, e1);
    let v = inv * dot3(rd, q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = inv * dot3(e2, q);
    (t > 1e-4 && t <= max_t).then_some(t)
}

/// Closest point on triangle `(a, b, c)` to point `p`.
fn closest_point_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = sub3(b, a);
    let ac = sub3(c, a);
    let ap = sub3(p, a);
    let d1 = dot3(ab, ap);
    let d2 = dot3(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub3(p, b);
    let d3 = dot3(ab, bp);
    let d4 = dot3(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return add3(a, mul3(ab, v));
    }
    let cp = sub3(p, c);
    let d5 = dot3(ab, cp);
    let d6 = dot3(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return add3(a, mul3(ac, w));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return add3(b, mul3(sub3(c, b), w));
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    add3(a, add3(mul3(ab, v), mul3(ac, w)))
}

/// Closest pair `(point_on_segment, point_on_triangle)` for a vertical capsule segment `[s0, s1]`.
fn closest_segment_triangle(s0: Vec3, s1: Vec3, a: Vec3, b: Vec3, c: Vec3) -> (Vec3, Vec3) {
    // Sample endpoints, midpoint, and the clamped Y of the triangle centroid (exact enough and
    // branchless for vertical character capsules against building quads/walls).
    let mid_y = ((a[1] + b[1] + c[1]) / 3.0).clamp(s0[1], s1[1]);
    let samples = [
        s0,
        s1,
        [s0[0], (s0[1] + s1[1]) * 0.5, s0[2]],
        [s0[0], mid_y, s0[2]],
    ];
    let mut best_d2 = f32::MAX;
    let mut best = (s0, a);
    for sp in samples {
        let tp = closest_point_on_triangle(sp, a, b, c);
        let d = sub3(sp, tp);
        let d2 = dot3(d, d);
        if d2 < best_d2 {
            best_d2 = d2;
            best = (sp, tp);
        }
    }
    // Refine once at the Y of the closest triangle point clamped onto the capsule axis.
    let ry = best.1[1].clamp(s0[1], s1[1]);
    let sp = [s0[0], ry, s0[2]];
    let tp = closest_point_on_triangle(sp, a, b, c);
    let d = sub3(sp, tp);
    if dot3(d, d) < best_d2 {
        best = (sp, tp);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;

    fn flat_world() -> World {
        let mut w = World::new(crate::world::WorldMeta::new("Test", 64, 4.0), 20.0);
        w.meta.config.has_ocean = true;
        w.meta.sea_level = 0.0;
        w
    }

    fn box_tris(min: Vec3, max: Vec3) -> Vec<[Vec3; 3]> {
        let [x0, y0, z0] = min;
        let [x1, y1, z1] = max;
        vec![
            // Front (z0) & Back (z1)
            [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0]],
            [[x0, y0, z0], [x1, y1, z0], [x0, y1, z0]],
            [[x0, y0, z1], [x1, y1, z1], [x1, y0, z1]],
            [[x0, y0, z1], [x0, y1, z1], [x1, y1, z1]],
            // Left (x0) & Right (x1)
            [[x0, y0, z0], [x0, y1, z1], [x0, y0, z1]],
            [[x0, y0, z0], [x0, y1, z0], [x0, y1, z1]],
            [[x1, y0, z0], [x1, y0, z1], [x1, y1, z1]],
            [[x1, y0, z0], [x1, y1, z1], [x1, y1, z0]],
            // Top (y1)
            [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1]],
            [[x0, y1, z0], [x1, y1, z1], [x0, y1, z1]],
        ]
    }

    #[test]
    fn wall_blocks_movement_and_open_door_lets_player_through() {
        let mut world = flat_world();
        let m_id = world.objects.intern("dz\\test\\doorwall.p3d");
        let obj_id = world.objects.insert(Obj {
            x: 50.0,
            z: 53.0,
            elevation: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            model: m_id,
            flags: 0,
        });
        let door_tris = box_tris([-0.6, 0.0, -0.08], [0.6, 2.2, 0.08]);
        let door = DoorDef {
            name: "Doors1".into(),
            source: "doors1".into(),
            bone: "doors1".into(),
            kind: DoorKind::Rotation { angle0: 0.0, angle1: -std::f32::consts::FRAC_PI_2 },
            axis_pos: [-0.6, 0.0, 0.0],
            axis_dir: [0.0, 1.0, 0.0],
            action_pos: [0.0, 1.1, 0.0],
            geom_tris: door_tris,
            aabb: ([-0.6, 0.0, -0.08], [0.6, 2.2, 0.08]),
        };
        let mut cache = CollisionCache::default();
        cache.entries.insert(
            "dz\\test\\doorwall.p3d".into(),
            Arc::new(ModelCollision { doors: vec![door], ..Default::default() }),
        );
        let db = ModelDb::new(std::path::PathBuf::from("P:/"));
        let hidden = HashSet::new();

        // 1. Walk into closed door -> stopped before z = 53.0.
        let sea = SeaState::from_world(&world);
        let mut ctrl = WalkController::spawn([50.0, 20.0, 51.4], 0.0, true);
        let fwd = WalkInput { forward: 1.0, ..Default::default() };
        for _ in 0..90 {
            ctrl.step(1.0 / 60.0, fwd, &world, sea, &db, &mut cache, &hidden);
        }
        assert!(ctrl.pos[2] < 52.85, "closed door should block player, z={}", ctrl.pos[2]);

        // 2. Press interact (`F`) to open the door, let it swing open, then walk straight through.
        assert!(matches!(ctrl.prompt, Some(InteractPrompt::Door { obj_id: oid, door_idx: 0, is_open: false, .. }) if oid == obj_id));
        ctrl.step(1.0 / 60.0, WalkInput { interact_pressed: true, ..Default::default() }, &world, sea, &db, &mut cache, &hidden);
        for _ in 0..80 {
            ctrl.step(1.0 / 60.0, WalkInput::default(), &world, sea, &db, &mut cache, &hidden);
        }
        assert!(ctrl.doors.get(&(obj_id, 0)).unwrap().phase > 0.95);
        for _ in 0..90 {
            ctrl.step(1.0 / 60.0, fwd, &world, sea, &db, &mut cache, &hidden);
        }
        assert!(ctrl.pos[2] > 53.8, "open door should allow walking through, z={}", ctrl.pos[2]);
    }

    #[test]
    fn vault_over_fence_and_climb_onto_ledge() {
        let mut world = flat_world();
        let m_fence = world.objects.intern("dz\\test\\fence.p3d");
        world.objects.insert(Obj {
            x: 40.0,
            z: 41.2,
            elevation: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            model: m_fence,
            flags: 0,
        });
        let mut cache = CollisionCache::default();
        cache.entries.insert(
            "dz\\test\\fence.p3d".into(),
            Arc::new(ModelCollision {
                solid_tris: box_tris([-2.0, 0.0, -0.1], [2.0, 1.45, 0.1]),
                ..Default::default()
            }),
        );
        let db = ModelDb::new(std::path::PathBuf::from("P:/"));
        let hidden = HashSet::new();
        let sea = SeaState::from_world(&world);

        let mut ctrl = WalkController::spawn([40.0, 20.0, 40.4], 0.0, false);
        ctrl.step(1.0 / 60.0, WalkInput { jump_pressed: true, ..Default::default() }, &world, sea, &db, &mut cache, &hidden);
        assert!(matches!(ctrl.action, WalkAction::Climb { kind: ClimbKind::MidOver, .. }), "got {:?}", ctrl.action);
        // Complete the vault.
        for _ in 0..90 {
            ctrl.step(1.0 / 60.0, WalkInput::default(), &world, sea, &db, &mut cache, &hidden);
        }
        assert!(ctrl.pos[2] > 41.7, "player should land past fence, z={}", ctrl.pos[2]);
        assert!((ctrl.pos[1] - 20.0).abs() < 0.1, "player should be back on ground, y={}", ctrl.pos[1]);
    }

    #[test]
    fn vault_over_thin_and_open_top_fence() {
        let mut world = flat_world();
        let m_thin = world.objects.intern("dz\\test\\thin_fence.p3d");
        world.objects.insert(Obj {
            x: 40.0,
            z: 41.0,
            elevation: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            model: m_thin,
            flags: 0,
        });
        // Vertical-plane-only 0-thickness fence (no top cap!) at z = 41.0, height = 1.35 m.
        let mut cache = CollisionCache::default();
        cache.entries.insert(
            "dz\\test\\thin_fence.p3d".into(),
            Arc::new(ModelCollision {
                solid_tris: vec![
                    [[-2.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.35, 0.0]],
                    [[-2.0, 0.0, 0.0], [2.0, 1.35, 0.0], [-2.0, 1.35, 0.0]],
                ],
                ..Default::default()
            }),
        );
        let db = ModelDb::new(std::path::PathBuf::from("P:/"));
        let hidden = HashSet::new();
        let sea = SeaState::from_world(&world);

        let mut ctrl = WalkController::spawn([40.0, 20.0, 40.6], 0.0, false);
        ctrl.step(1.0 / 60.0, WalkInput { jump_pressed: true, ..Default::default() }, &world, sea, &db, &mut cache, &hidden);
        assert!(
            matches!(ctrl.action, WalkAction::Climb { kind: ClimbKind::MidOver, .. }),
            "thin open-top fence should trigger MidOver vault, got {:?}",
            ctrl.action
        );
    }

    #[test]
    fn swims_at_live_tide_and_wave_height() {
        let world = World::new(crate::world::WorldMeta::new("SeaTest", 64, 4.0), -2.0);
        let db = ModelDb::new(std::path::PathBuf::from("P:/"));
        let mut cache = CollisionCache::default();
        let hidden = HashSet::new();
        // Ocean at sea=0.0 + tide=1.25 m (above 0.0!).
        let sea = SeaState { enabled: true, sea: 0.0, tide: 1.25, waves: 0.0, time: 0.0 };
        let mut ctrl = WalkController::spawn([40.0, 0.0, 40.0], 0.0, false);
        for _ in 0..10 {
            ctrl.step(1.0 / 60.0, WalkInput::default(), &world, sea, &db, &mut cache, &hidden);
        }
        assert!(matches!(ctrl.action, WalkAction::Swim { surface_y } if (surface_y - 1.25).abs() < 0.01));
        // Head (~pos.y + 1.50) must be cleanly above the live water surface (1.25 m).
        assert!((ctrl.pos[1] - (1.25 - 1.24)).abs() < 0.02, "swimmer pos.y={}", ctrl.pos[1]);
    }

    #[test]
    fn mlod_collision_and_model_cfg_doors_work() {
        let dir = tempfile::tempdir().unwrap();
        let p3d_path = dir.path().join("house_mlod.p3d");
        let cfg_path = dir.path().join("model.cfg");
        // Build an MLOD with a Geometry LOD containing one door quad in selection `doors1`
        // and a Memory LOD containing `doors1_axis` + `doors1_action`.
        let mut geom = mlod::Lod::new(mlod::LOD_GEOMETRY);
        geom.points = vec![
            ([-0.6, 0.0, 0.0], 0),
            ([0.6, 0.0, 0.0], 0),
            ([0.6, 2.2, 0.0], 0),
            ([-0.6, 2.2, 0.0], 0),
        ];
        geom.normals = vec![[0.0, 0.0, 1.0]];
        geom.faces = vec![mlod::Face {
            count: 4,
            vertices: [
                mlod::Vertex { point: 0, normal: 0, uv: [0.0, 0.0] },
                mlod::Vertex { point: 1, normal: 0, uv: [1.0, 0.0] },
                mlod::Vertex { point: 2, normal: 0, uv: [1.0, 1.0] },
                mlod::Vertex { point: 3, normal: 0, uv: [0.0, 1.0] },
            ],
            flags: 0,
            texture: String::new(),
            material: String::new(),
        }];
        geom.tags.push(("doors1".into(), vec![1, 1, 1, 1, 1]));

        let mut mem = mlod::Lod::new(mlod::LOD_MEMORY);
        mem.points = vec![
            ([-0.6, 0.0, 0.0], 0),
            ([-0.6, 2.0, 0.0], 0),
            ([0.0, 1.1, 0.0], 0),
        ];
        mem.tags.push(("doors1_axis".into(), vec![1, 1, 0]));
        mem.tags.push(("doors1_action".into(), vec![0, 0, 1]));

        let mlod_bytes = mlod::Model { lods: vec![geom, mem] }.write();
        std::fs::write(&p3d_path, &mlod_bytes).unwrap();
        std::fs::write(
            &cfg_path,
            r#"class CfgModels {
                class house_mlod {
                    class Animations {
                        class Doors1 {
                            type = "rotation";
                            source = "doors1";
                            selection = "doors1";
                            axis = "doors1_axis";
                            angle0 = 0;
                            angle1 = "rad -90";
                        };
                    };
                };
            };"#,
        )
        .unwrap();

        let coll = load_model_collision(&p3d_path, "test\\house_mlod.p3d", &ModelInfo::default());
        assert_eq!(coll.doors.len(), 1);
        assert_eq!(coll.doors[0].bone, "doors1");
        assert!(!coll.doors[0].geom_tris.is_empty());
        assert!((coll.doors[0].action_pos[1] - 1.1).abs() < 0.01);
    }

    #[test]
    fn walks_smoothly_up_curb_and_steps() {
        let mut world = flat_world();
        let m_curb = world.objects.intern("dz\\test\\curb.p3d");
        world.objects.insert(Obj {
            x: 30.0,
            z: 33.5,
            elevation: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            model: m_curb,
            flags: 0,
        });
        let mut cache = CollisionCache::default();
        // A 0.22 m tall sidewalk/curb slab stretching from z = 31.5 to 35.5.
        cache.entries.insert(
            "dz\\test\\curb.p3d".into(),
            Arc::new(ModelCollision {
                solid_tris: box_tris([-5.0, 0.0, -2.0], [5.0, 0.22, 2.0]),
                ..Default::default()
            }),
        );
        let db = ModelDb::new(std::path::PathBuf::from("P:/"));
        let hidden = HashSet::new();
        let sea = SeaState::from_world(&world);

        let mut ctrl = WalkController::spawn([30.0, 20.0, 30.5], 0.0, false);
        let fwd = WalkInput { forward: 1.0, ..Default::default() };
        for _ in 0..45 {
            ctrl.step(1.0 / 60.0, fwd, &world, sea, &db, &mut cache, &hidden);
        }
        assert!(ctrl.pos[2] > 32.0 && ctrl.pos[2] < 35.0, "player should be on the curb slab, z={}", ctrl.pos[2]);
        assert!((ctrl.pos[1] - 20.22).abs() < 0.03, "player should stand on top of the 0.22 m curb, y={}", ctrl.pos[1]);
    }

    #[test]
    fn real_dayz_sidewalk_models_are_walkable() {
        let root = std::path::Path::new("P:/");
        if !root.join("DZ/structures/roads/sidewalks/Sidewalk1_10m.p3d").exists() {
            return;
        }
        let db = ModelDb::new(root.to_path_buf());
        let mut cache = CollisionCache::default();
        for rel in [
            "DZ\\structures\\roads\\sidewalks\\Sidewalk1_10m.p3d",
            "DZ\\structures\\roads\\sidewalks\\Sidewalk2_5m.p3d",
            "DZ\\structures\\roads\\sidewalks\\Sidewalk3_Border.p3d",
            "DZ\\structures\\roads\\sidewalks\\Sidewalk3_Wide_4m.p3d",
        ] {
            let c = cache.get(rel, &db);
            eprintln!(
                "{rel}: passthrough={} solid={} aabb={:?} roadway={} aabb={:?}",
                c.passthrough, c.solid_tris.len(), c.solid_aabb, c.roadway_tris.len(), c.roadway_aabb
            );
            assert!(!c.passthrough, "{rel} should not be passthrough");
            assert!(
                !c.solid_tris.is_empty() || !c.roadway_tris.is_empty(),
                "{rel} should have walkable collision or roadway geometry"
            );
        }
    }

    #[test]
    fn teleport_to_aim_lands_on_terrain_ahead() {
        let world = flat_world();
        let db = ModelDb::new(std::path::PathBuf::from("P:/"));
        let mut cache = CollisionCache::default();
        let hidden = HashSet::new();
        let mut ctrl = WalkController::spawn([40.0, 20.0, 40.0], 0.0, true);
        ctrl.cam_pitch = -0.20; // Looking slightly down toward terrain ahead along +Z.
        assert!(ctrl.teleport_to_aim(&world, &db, &mut cache, &hidden, None));
        assert!(ctrl.pos[2] > 45.0 && ctrl.pos[2] < 55.0, "expected teleport ~8m ahead, z={}", ctrl.pos[2]);
        assert!((ctrl.pos[1] - 20.0).abs() < 0.05, "expected feet on terrain, y={}", ctrl.pos[1]);
    }
}
