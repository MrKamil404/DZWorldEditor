//! In-editor DayZ character playtest / walk mode: skeletal character rendering (`XOB6` +
//! `ANIMSET6` + ODOL skinning), dynamic building door leaf rendering, input handling,
//! drag-to-spawn placement preview, and compact HUD overlay.

use crate::camera::{Camera, View};
use crate::i18n::{t, tf};
use crate::icons;
use crate::keys::{Action, KeyMap};
use crate::render::{MeshData, Renderer};
use crate::theme;
use dz_core::model_info::ModelDb;
use dz_core::walk::{
    door_local_transform, AnimId, CollisionCache, InteractPrompt, SeaState, Stance, WalkAction,
    WalkController, WalkInput,
};
use dz_core::world::World;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, CursorGrab, Margin, PointerButton, RichText, Stroke, ViewportCommand};
use forest_core::anm::{self, AnimClip, BoneXf, Skeleton};
use forest_core::model3d::{self, SkinnedPart};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Reserved model ID ranges for walk-mode dynamic GPU meshes.
pub const WALK_CHAR_BASE: u32 = 0x9000_0000;
pub const DOOR_BODY_BASE: u32 = 0x9200_0000;
pub const DOOR_LEAF_BASE: u32 = 0x9400_0000;

/// Selectable vanilla DayZ character presets assembled from `P:\DZ\characters\`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterPreset {
    SurvivorMale,
    SurvivorFemale,
    CivilianMale,
}

impl CharacterPreset {
    pub const ALL: [CharacterPreset; 3] = [
        Self::SurvivorMale,
        Self::SurvivorFemale,
        Self::CivilianMale,
    ];

    pub fn label(self) -> String {
        match self {
            Self::SurvivorMale => t("Survivor (BDU)"),
            Self::SurvivorFemale => t("Survivor (Female)"),
            Self::CivilianMale => t("Civilian"),
        }
    }

    /// `(relative_p3d_path, is_head, optional_skin_texture_override)` list for this preset.
    fn parts(self) -> &'static [(&'static str, bool, Option<&'static str>)] {
        match self {
            Self::SurvivorMale => &[
                ("DZ/characters/heads/m_Adam.p3d", true, Some("DZ\\characters\\heads\\data\\m_Adam\\hhl_m_Adam_body_shaved_co.paa")),
                ("DZ/characters/tops/BDU_Jacket_m.p3d", false, None),
                ("DZ/characters/pants/BDU_Pants_m.p3d", false, None),
                ("DZ/characters/shoes/athleticShoes_m.p3d", false, None),
                ("DZ/characters/gloves/hands3_m.p3d", false, Some("DZ\\characters\\heads\\data\\m_Adam\\hhl_m_Adam_body_shaved_co.paa")),
            ],
            Self::SurvivorFemale => &[
                ("DZ/characters/heads/f_Eva_2.p3d", true, Some("DZ\\characters\\heads\\data\\f_Eva\\hhl_f_Eva_body_co.paa")),
                ("DZ/characters/tops/BDU_Jacket_f.p3d", false, None),
                ("DZ/characters/pants/BDU_Pants_f.p3d", false, None),
                ("DZ/characters/shoes/athleticShoes_f.p3d", false, None),
                ("DZ/characters/gloves/hands3_f.p3d", false, Some("DZ\\characters\\heads\\data\\f_Eva\\hhl_f_Eva_body_co.paa")),
            ],
            Self::CivilianMale => &[
                ("DZ/characters/heads/m_Boris.p3d", true, Some("DZ\\characters\\heads\\data\\m_Boris\\hhl_m_Boris_body_shaved_co.paa")),
                ("DZ/characters/tops/tshirt_m.p3d", false, None),
                ("DZ/characters/pants/jeans_m.p3d", false, None),
                ("DZ/characters/shoes/athleticShoes_m.p3d", false, None),
                ("DZ/characters/gloves/hands3_m.p3d", false, Some("DZ\\characters\\heads\\data\\m_Boris\\hhl_m_Boris_body_shaved_co.paa")),
            ],
        }
    }
}

struct LoadedCharPart {
    key: (u32, u8),
    is_head: bool,
    part: SkinnedPart,
    /// Scratch buffer reused each frame for 10-float vertex uploads.
    verts_buf: Vec<f32>,
}

/// Loaded DayZ skeleton, skinned character parts, and lazily cached `.anm` clips.
pub struct CharacterRig {
    skeleton: Option<Skeleton>,
    parts: Vec<LoadedCharPart>,
    fallback_key: Option<(u32, u8)>,
    clips: HashMap<AnimId, Option<AnimClip>>,
    upper_body_mask: Vec<bool>,
    head_bone: Option<usize>,
    spine_bone: Option<usize>,
    /// Current animated `Head` bone position in character model space (used by 1PP camera).
    head_ms: Option<[f32; 3]>,
    prev_pose: Vec<BoneXf>,
    cur_pose: Vec<BoneXf>,
    overlay_pose: Vec<BoneXf>,
    last_anim: AnimId,
    blend_t: f32,
    loaded_preset: Option<CharacterPreset>,
    /// Generation counter so preset switches get fresh GPU mesh IDs cleanly.
    gen: u32,
}

impl Default for CharacterRig {
    fn default() -> Self {
        Self {
            skeleton: None,
            parts: Vec::new(),
            fallback_key: None,
            clips: HashMap::new(),
            upper_body_mask: Vec::new(),
            head_bone: None,
            spine_bone: None,
            head_ms: None,
            prev_pose: Vec::new(),
            cur_pose: Vec::new(),
            overlay_pose: Vec::new(),
            last_anim: AnimId::IdleErc,
            blend_t: 1.0,
            loaded_preset: None,
            gen: 0,
        }
    }
}

impl CharacterRig {
    /// Ensures the skeleton and skinned meshes for `preset` are loaded and uploaded to `renderer`.
    pub fn ensure_loaded(&mut self, preset: CharacterPreset, root: &Path, renderer: &mut Renderer) {
        if self.loaded_preset == Some(preset) && (!self.parts.is_empty() || self.fallback_key.is_some()) {
            return;
        }
        // Drop previous preset meshes from GPU.
        let mut drop_keys: Vec<(u32, u8)> = self.parts.iter().map(|p| p.key).collect();
        if let Some(fk) = self.fallback_key.take() {
            drop_keys.push(fk);
        }
        if !drop_keys.is_empty() {
            renderer.drop_models(drop_keys);
        }
        self.parts.clear();
        self.loaded_preset = Some(preset);
        self.gen = self.gen.wrapping_add(1);

        // Load skeleton once from `P:\DZ\characters\bodies\player_testing.xob`.
        if self.skeleton.is_none() {
            let xob_path = root.join("DZ/characters/bodies/player_testing.xob");
            if let Ok(bytes) = std::fs::read(&xob_path) {
                if let Ok(skel) = Skeleton::from_xob(&bytes) {
                    let n = skel.bones.len();
                    let mut mask = vec![false; n];
                    if let Some(sp) = skel.bone_index("Spine2").or_else(|| skel.bone_index("Spine1")) {
                        // Mark Spine2 and all its descendants as upper body for door-open overlay.
                        mask[sp] = true;
                        for &bi in &skel.order {
                            if let Some(p) = skel.bones[bi].parent {
                                if mask[p] {
                                    mask[bi] = true;
                                }
                            }
                        }
                    }
                    self.head_bone = skel.bone_index("Head");
                    self.spine_bone = skel.bone_index("Spine3");
                    self.upper_body_mask = mask;
                    self.prev_pose = skel.bind_pose();
                    self.cur_pose = skel.bind_pose();
                    self.overlay_pose = skel.bind_pose();
                    self.skeleton = Some(skel);
                }
            }
        }

        if let Some(skel) = &self.skeleton {
            let base_id = WALK_CHAR_BASE + (self.gen % 1024) * 16;
            for (idx, &(rel, is_head, skin_tex)) in preset.parts().iter().enumerate() {
                let p = root.join(rel);
                if let Ok(sp) = model3d::load_skinned_part(&p, root, 512, 512, skel, skin_tex) {
                    let key = (base_id + idx as u32, 0);
                    let md = crate::models::from_model3d(&sp.mesh, [0.0; 3], key, false);
                    let verts_buf = md.vertices.clone();
                    renderer.add_mesh(md);
                    self.parts.push(LoadedCharPart { key, is_head, part: sp, verts_buf });
                }
            }
        }

        // Fallback capsule mesh when `P:\` game character assets are unavailable.
        if self.parts.is_empty() {
            let key = (WALK_CHAR_BASE + 0xFFFF, 0);
            renderer.add_mesh(build_fallback_mannequin(key));
            self.fallback_key = Some(key);
        }
    }

    fn clip_mut(&mut self, id: AnimId, root: &Path) -> Option<&AnimClip> {
        if !self.clips.contains_key(&id) {
            let loaded = self.skeleton.as_ref().and_then(|skel| {
                let bytes = std::fs::read(root.join(id.rel_path())).ok()?;
                let mut clip = AnimClip::from_anm(&bytes).ok()?;
                clip.bind(skel);
                Some(clip)
            });
            self.clips.insert(id, loaded);
        }
        self.clips.get(&id).and_then(|o| o.as_ref())
    }

    /// Evaluates the current blended skeletal pose, skins every part on CPU, and pushes updated
    /// vertex buffers to `renderer`.
    pub fn update_pose(&mut self, ctrl: &WalkController, dt: f32, root: &Path, renderer: &mut Renderer) {
        if self.parts.is_empty() {
            return;
        }
        // Preload needed clips before borrowing `self.skeleton`.
        let _ = self.clip_mut(ctrl.anim_id, root);
        let door_clip_id = ctrl.door_anim_time.map(|_| {
            if ctrl.stance == Stance::Crouch { AnimId::DoorOpenCro } else { AnimId::DoorOpenErc }
        });
        if let Some(did) = door_clip_id {
            let _ = self.clip_mut(did, root);
        }

        let Some(skel) = &self.skeleton else { return };

        // Start cross-fade when the locomotion/action clip changes.
        if ctrl.anim_id != self.last_anim {
            self.prev_pose.clone_from(&self.cur_pose);
            self.last_anim = ctrl.anim_id;
            self.blend_t = 0.0;
        }
        self.blend_t = (self.blend_t + dt / 0.14).min(1.0);

        if let Some(Some(clip)) = self.clips.get(&ctrl.anim_id) {
            clip.sample_into(skel, ctrl.anim_time, ctrl.anim_id.looping(), &mut self.cur_pose);
        } else {
            self.cur_pose = skel.bind_pose();
        }

        // Cross-fade from previous pose.
        let mut final_pose = self.prev_pose.clone();
        anm::blend_poses(&mut final_pose, &self.cur_pose, self.blend_t);

        // Upper-body overlay for door opening.
        if let (Some(dt_door), Some(did)) = (ctrl.door_anim_time, door_clip_id) {
            if let Some(Some(dclip)) = self.clips.get(&did) {
                dclip.sample_into(skel, dt_door, false, &mut self.overlay_pose);
                let fade = if dt_door < 0.12 {
                    dt_door / 0.12
                } else if dt_door > 0.50 {
                    ((0.65 - dt_door) / 0.15).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                for (i, slot) in final_pose.iter_mut().enumerate() {
                    if self.upper_body_mask.get(i).copied().unwrap_or(false) {
                        *slot = slot.lerp(self.overlay_pose[i], fade);
                    }
                }
            }
        }

        // Subtle head/spine pitch tilt matching camera look pitch.
        let pitch = ctrl.cam_pitch.clamp(-0.65, 0.65);
        if let Some(hi) = self.head_bone {
            let q = anm::q_from_axis_angle([0.0, 0.0, 1.0], -pitch * 0.45);
            final_pose[hi].rot = anm::q_norm(anm::q_mul(final_pose[hi].rot, q));
        }

        // DayZ climb/vault `.anm` clips animate `Pelvis` relative to `EntityPosition` (which jumps
        // up to the top of the obstacle early while the feet are still below, making `Pelvis.y`
        // negative in local clip space). Align the rendered character root Y with the clip's
        // `EntityPosition.y` progression so the character never sinks into the ground.
        let mut root_y_offset = 0.0f32;
        if let WalkAction::Climb { kind, start, grab, end, .. } = &ctrl.action {
            if let Some(Some(clip)) = self.clips.get(&ctrl.anim_id) {
                let dy_total = clip.root_delta[1];
                if dy_total.abs() > 0.25 {
                    let cur_ry = clip.sample_root_pos(ctrl.anim_time)[1] - clip.root_start()[1];
                    let frac = (cur_ry / dy_total).clamp(0.0, 1.0);
                    let target_y = match ctrl.anim_id {
                        AnimId::Vault110Out | AnimId::Vault150Out | AnimId::Vault190Out => {
                            grab[1] + (end[1] - grab[1]) * frac
                        }
                        _ => {
                            let dest_y = match kind {
                                dz_core::walk::ClimbKind::LowOn
                                | dz_core::walk::ClimbKind::MidOn
                                | dz_core::walk::ClimbKind::HighOn => end[1].max(grab[1]),
                                _ => grab[1],
                            };
                            start[1] + (dest_y - start[1]) * frac
                        }
                    };
                    root_y_offset = target_y - ctrl.pos[1];
                }
            }
        }

        let skin_mats = skel.compute_skinning(&final_pose);
        self.head_ms = self.head_bone.and_then(|hi| {
            let bind_p = skel.bones.get(hi)?.world_bind.pos;
            let sm = skin_mats.get(hi)?;
            let mut p = sm.transform_point(bind_p);
            p[1] += root_y_offset;
            Some(p)
        });

        for cp in &mut self.parts {
            if ctrl.first_person && cp.is_head {
                continue;
            }
            let src = &cp.part.mesh.vertices;
            let weights = &cp.part.weights;
            if cp.verts_buf.len() != src.len() * 10 {
                cp.verts_buf.resize(src.len() * 10, 0.0);
            }
            for (i, (v, &sw)) in src.iter().zip(weights).enumerate() {
                let (p, n) = anm::skin_vertex(v.pos, v.normal, sw, &skin_mats);
                let o = i * 10;
                cp.verts_buf[o] = p[0];
                cp.verts_buf[o + 1] = p[1] + root_y_offset;
                cp.verts_buf[o + 2] = p[2];
                cp.verts_buf[o + 3] = n[0];
                cp.verts_buf[o + 4] = n[1];
                cp.verts_buf[o + 5] = n[2];
                cp.verts_buf[o + 6] = v.uv[0];
                cp.verts_buf[o + 7] = v.uv[1];
                cp.verts_buf[o + 8] = v.uv2[0];
                cp.verts_buf[o + 9] = v.uv2[1];
            }
            renderer.update_mesh_vertices(cp.key, cp.verts_buf.clone());
        }
    }

    /// Returns the live animated `Head` bone position in character model space, if available.
    pub fn head_ms(&self) -> Option<[f32; 3]> {
        self.head_ms
    }

    /// Returns the GPU mesh keys to draw for the character this frame (hides head in 1PP).
    pub fn visible_keys(&self, first_person: bool) -> Vec<(u32, u8)> {
        if !self.parts.is_empty() {
            self.parts
                .iter()
                .filter(|p| !(first_person && p.is_head))
                .map(|p| p.key)
                .collect()
        } else if let Some(fk) = self.fallback_key {
            if first_person { Vec::new() } else { vec![fk] }
        } else {
            Vec::new()
        }
    }

    pub fn release(&mut self, renderer: &mut Renderer) {
        let mut keys: Vec<(u32, u8)> = self.parts.iter().map(|p| p.key).collect();
        if let Some(fk) = self.fallback_key.take() {
            keys.push(fk);
        }
        if !keys.is_empty() {
            renderer.drop_models(keys);
        }
        self.parts.clear();
        self.loaded_preset = None;
    }
}

/// Cached GPU meshes for a building split into its doorless hull + individual door leaves.
pub struct SplitBuildingGpu {
    pub body_key: Option<(u32, u8)>,
    /// `(door_index_in_ModelCollision, gpu_key)`
    pub leaf_keys: Vec<(usize, (u32, u8))>,
}

struct LoadedSplitDoor {
    model_id: u32,
    door_bones: Vec<String>,
    split: Option<model3d::SplitDoorMeshes>,
}

/// Asynchronously loads and caches split door meshes on GPU for buildings whose doors are
/// approached or opened, so opening a door never freezes the UI thread.
pub struct DoorMeshCache {
    by_model: HashMap<u32, Option<SplitBuildingGpu>>,
    in_flight: HashSet<u32>,
    tx: std::sync::mpsc::Sender<LoadedSplitDoor>,
    rx: std::sync::mpsc::Receiver<LoadedSplitDoor>,
    next_body_id: u32,
    next_leaf_id: u32,
}

impl Default for DoorMeshCache {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Self {
            by_model: HashMap::new(),
            in_flight: HashSet::new(),
            tx,
            rx,
            next_body_id: 0,
            next_leaf_id: 0,
        }
    }
}

impl DoorMeshCache {
    /// Returns the doorless hull GPU key for `model_id` if it has already been queued/uploaded.
    pub fn body_key(&self, model_id: u32) -> Option<(u32, u8)> {
        self.by_model.get(&model_id)?.as_ref()?.body_key
    }

    /// Uploads any split building meshes that finished loading on background worker threads.
    /// Returns `true` if at least one building finished loading this frame.
    pub fn poll(&mut self, renderer: &mut Renderer) -> bool {
        let mut any = false;
        while let Ok(done) = self.rx.try_recv() {
            self.in_flight.remove(&done.model_id);
            let loaded = done.split.map(|split| {
                let body_key = split.body.map(|bm| {
                    let id = DOOR_BODY_BASE + self.next_body_id;
                    self.next_body_id += 1;
                    let key = (id, 0);
                    renderer.add_mesh(crate::models::from_model3d(&bm, split.center, key, false));
                    key
                });
                let mut leaf_keys = Vec::new();
                for (bone, lm) in split.leaves {
                    for (di, d_bone) in done.door_bones.iter().enumerate() {
                        if d_bone.eq_ignore_ascii_case(&bone) {
                            let id = DOOR_LEAF_BASE + self.next_leaf_id;
                            self.next_leaf_id += 1;
                            let key = (id, 0);
                            renderer.add_mesh(crate::models::from_model3d(&lm, split.center, key, false));
                            leaf_keys.push((di, key));
                        }
                    }
                }
                SplitBuildingGpu { body_key, leaf_keys }
            });
            self.by_model.insert(done.model_id, loaded);
            any = true;
        }
        any
    }

    /// Schedules asynchronous background loading for `model_id` if not already loaded or in flight.
    pub fn request_load(
        &mut self,
        model_id: u32,
        model_path: &str,
        db: &ModelDb,
        coll_cache: &mut CollisionCache,
        ctx: &egui::Context,
    ) {
        if self.by_model.contains_key(&model_id) || self.in_flight.contains(&model_id) {
            return;
        }
        let coll = coll_cache.get(model_path, db);
        if coll.doors.is_empty() {
            self.by_model.insert(model_id, None);
            return;
        }
        let door_bones: Vec<String> = coll.doors.iter().map(|d| d.bone.clone()).collect();
        let file = db.file(model_path);
        let root = db.root().to_path_buf();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.in_flight.insert(model_id);
        std::thread::spawn(move || {
            let split = model3d::load_split_door_meshes(&file, &root, 1024, 1024, &door_bones).ok();
            let _ = tx.send(LoadedSplitDoor { model_id, door_bones, split });
            ctx.request_repaint();
        });
    }

    pub fn get_or_request(
        &mut self,
        model_id: u32,
        model_path: &str,
        db: &ModelDb,
        coll_cache: &mut CollisionCache,
        ctx: &egui::Context,
    ) -> Option<&SplitBuildingGpu> {
        self.request_load(model_id, model_path, db, coll_cache, ctx);
        self.by_model.get(&model_id).and_then(|o| o.as_ref())
    }

    pub fn release(&mut self, renderer: &mut Renderer) {
        let mut keys = Vec::new();
        for entry in self.by_model.values().flatten() {
            if let Some(bk) = entry.body_key {
                keys.push(bk);
            }
            for &(_, lk) in &entry.leaf_keys {
                keys.push(lk);
            }
        }
        if !keys.is_empty() {
            renderer.drop_models(keys);
        }
        self.by_model.clear();
        self.in_flight.clear();
    }
}

/// Active playtest / walk session attached to [`crate::app::App`].
pub struct WalkSession {
    pub ctrl: WalkController,
    pub rig: CharacterRig,
    pub door_meshes: DoorMeshCache,
    pub coll_cache: CollisionCache,
    pub preset: CharacterPreset,
    pub saved_camera: Camera,
    pub saved_view_mode: crate::app::ViewMode,
    pub show_help: bool,
    /// True while the OS cursor is captured & hidden for direct mouse look.
    pub cursor_locked: bool,
    /// True when the user temporarily unlocked the cursor by holding Alt.
    alt_unlock: bool,
    /// Editor camera vertical FOV (radians) captured on entering walk mode, used as the unzoomed base.
    base_fov: f32,
}

/// DayZ eye-zoom (focus) full vertical FOV in radians (`DZPLAYER_CAMERA_FOV_EYEZOOM = 0.3926` is half-FOV -> 45 deg).
const DAYZ_EYEZOOM_FOV_RAD: f32 = 0.3926 * 2.0;

impl WalkSession {
    pub fn start(
        pos: [f32; 3],
        yaw: f32,
        saved_camera: Camera,
        saved_view_mode: crate::app::ViewMode,
        preset: CharacterPreset,
        lock_cursor: bool,
    ) -> Self {
        let base_fov = saved_camera.fov;
        Self {
            ctrl: WalkController::spawn(pos, yaw, false),
            rig: CharacterRig::default(),
            door_meshes: DoorMeshCache::default(),
            coll_cache: CollisionCache::default(),
            preset,
            saved_camera,
            saved_view_mode,
            show_help: false,
            cursor_locked: lock_cursor,
            alt_unlock: false,
            base_fov,
        }
    }

    /// Captures and hides the mouse cursor and clears any active widget focus so the user can
    /// steer immediately with mouse and keyboard.
    pub fn apply_cursor_lock(&mut self, ctx: &egui::Context, lock: bool) {
        self.cursor_locked = lock;
        if lock {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            ctx.send_viewport_cmd(ViewportCommand::CursorGrab(CursorGrab::Locked));
            ctx.send_viewport_cmd(ViewportCommand::CursorVisible(false));
        } else {
            release_cursor(ctx);
        }
    }

    /// Current animated `Head` bone position in world coordinates (for DayZ 1PP camera).
    pub fn head_world_pos(&self) -> Option<[f32; 3]> {
        let local = self.rig.head_ms()?;
        let (axes, at) = self.character_transform();
        Some([
            at[0] + axes[0][0] * local[0] + axes[1][0] * local[1] + axes[2][0] * local[2],
            at[1] + axes[0][1] * local[0] + axes[1][1] * local[1] + axes[2][1] * local[2],
            at[2] + axes[0][2] * local[0] + axes[1][2] * local[1] + axes[2][2] * local[2],
        ])
    }

    /// World-space 3x3 axes and origin of the character (facing `ctrl.yaw`, matching DayZ +Z forward).
    pub fn character_transform(&self) -> ([[f32; 3]; 3], [f32; 3]) {
        let (sy, cy) = self.ctrl.yaw.sin_cos();
        // Basis where model +Z maps to (sy, 0, cy) and +X maps to (cy, 0, -sy).
        ([[cy, 0.0, -sy], [0.0, 1.0, 0.0], [sy, 0.0, cy]], self.ctrl.pos)
    }

    /// Combines building world placement `(b_axes, b_at)` with a door's local transform `(d_axes, d_t)`.
    pub fn compose_door_transform(
        b_axes: &[[f32; 3]; 3],
        b_at: [f32; 3],
        door: &dz_core::walk::DoorDef,
        phase: f32,
    ) -> ([[f32; 3]; 3], [f32; 3]) {
        let (d_axes, d_t) = door_local_transform(door, phase);
        let apply = |v: [f32; 3]| -> [f32; 3] {
            std::array::from_fn(|k| b_axes[0][k] * v[0] + b_axes[1][k] * v[1] + b_axes[2][k] * v[2])
        };
        let axes = [apply(d_axes[0]), apply(d_axes[1]), apply(d_axes[2])];
        let t = apply(d_t);
        (axes, [b_at[0] + t[0], b_at[1] + t[1], b_at[2] + t[2]])
    }

    pub fn release(&mut self, renderer: &mut Renderer) {
        self.rig.release(renderer);
        self.door_meshes.release(renderer);
    }
}

/// Always restores normal cursor grab & visibility when leaving walk mode or exiting the app.
pub fn release_cursor(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::CursorGrab(CursorGrab::None));
    ctx.send_viewport_cmd(ViewportCommand::CursorVisible(true));
}

/// Reads keyboard & mouse input for walk mode, advances physics, updates camera & character rig.
/// Returns `true` if the user pressed `Esc` to exit walk mode.
#[allow(clippy::too_many_arguments)]
pub fn tick_walk(
    walk: &mut WalkSession,
    ctx: &egui::Context,
    resp: &egui::Response,
    world: &World,
    sea: SeaState,
    db: &ModelDb,
    renderer: &mut Renderer,
    camera: &mut Camera,
    hidden: &HashSet<u32>,
    keys: &KeyMap,
    scripted: bool,
) -> bool {
    let dt = ctx.input(|i| i.stable_dt).clamp(1.0 / 240.0, 0.05);

    let mut exit = false;
    let mut teleport = false;
    let mut input = WalkInput::default();
    let mut raw_mouse_delta = egui::Vec2::ZERO;
    let mut pointer_delta = egui::Vec2::ZERO;
    let mut alt_held = false;
    let mut secondary_down = false;
    let mut window_focused = true;
    let typing = ctx.wants_keyboard_input();

    ctx.input(|i| {
        window_focused = i.focused;
        alt_held = i.modifiers.alt;
        secondary_down = i.pointer.secondary_down();
        if i.key_pressed(egui::Key::Escape) {
            exit = true;
        }
        for ev in &i.events {
            if let egui::Event::MouseMoved(delta) = ev {
                raw_mouse_delta += *delta;
            }
        }
        pointer_delta = i.pointer.delta();

        if !typing {
            if keys.down(i, Action::WalkForward) || i.key_down(egui::Key::ArrowUp) {
                input.forward += 1.0;
            }
            if keys.down(i, Action::WalkBack) || i.key_down(egui::Key::ArrowDown) {
                input.forward -= 1.0;
            }
            if keys.down(i, Action::WalkRight) {
                input.right += 1.0;
            }
            if keys.down(i, Action::WalkLeft) {
                input.right -= 1.0;
            }
            input.sprint = i.modifiers.shift;
            input.walk = i.modifiers.ctrl;
            input.jump_pressed = keys.pressed_any_mod(i, Action::WalkJump);
            input.crouch_pressed = keys.pressed_any_mod(i, Action::WalkCrouch);
            input.prone_pressed = keys.pressed_any_mod(i, Action::WalkProne);
            input.interact_pressed = keys.pressed_any_mod(i, Action::WalkInteract);
            if keys.pressed_any_mod(i, Action::WalkToggleView) {
                walk.ctrl.first_person = !walk.ctrl.first_person;
            }
            if keys.pressed_any_mod(i, Action::WalkTeleport) {
                teleport = true;
            }
            // Arrow-key turn fallback.
            if i.key_down(egui::Key::ArrowLeft) {
                input.look_delta[0] -= 2.0 * dt;
            }
            if i.key_down(egui::Key::ArrowRight) {
                input.look_delta[0] += 2.0 * dt;
            }
        }
    });

    if exit {
        release_cursor(ctx);
        return true;
    }

    // Manage direct mouse-look capture:
    // - Locked automatically on entry so the user can look around with mouse alone (no button held).
    // - Hold Alt to temporarily show the cursor for clicking the top HUD bar; releasing Alt
    //   automatically re-locks the cursor.
    // - Always unlock if the window loses focus (e.g. Alt+Tab), and re-lock when clicking the view.
    if !scripted {
        if !window_focused {
            walk.alt_unlock = false;
            if walk.cursor_locked {
                walk.apply_cursor_lock(ctx, false);
            }
        } else if alt_held {
            if walk.cursor_locked {
                walk.alt_unlock = true;
                walk.apply_cursor_lock(ctx, false);
            }
        } else if !walk.cursor_locked && (walk.alt_unlock || resp.clicked()) {
            walk.alt_unlock = false;
            walk.apply_cursor_lock(ctx, true);
        }
    }

    // DayZ-style eye-zoom (focus): hold RMB while looking around to smoothly narrow vertical FOV
    // toward `DZPLAYER_CAMERA_FOV_EYEZOOM` (45 deg), returning smoothly on release.
    let zoom_held = walk.cursor_locked && !typing && secondary_down;
    let target_fov = if zoom_held { walk.base_fov.min(DAYZ_EYEZOOM_FOV_RAD) } else { walk.base_fov };
    let fov_k = 1.0 - (-12.0 * dt).exp();
    camera.fov += (target_fov - camera.fov) * fov_k;
    let zoom_sens = ((camera.fov * 0.5).tan() / (walk.base_fov * 0.5).tan().max(1e-4)).clamp(0.25, 1.0);

    if walk.cursor_locked {
        // Direct raw mouse motion while cursor is locked (no mouse button needed).
        let d = if raw_mouse_delta.length_sq() > 0.0 { raw_mouse_delta } else { pointer_delta };
        // Ignore single-frame cursor-warp spikes when grabbing focus.
        if d.x.abs() < 250.0 && d.y.abs() < 250.0 {
            input.look_delta[0] += d.x * 0.0032 * zoom_sens;
            input.look_delta[1] += d.y * 0.0032 * zoom_sens;
        }
    } else if resp.dragged_by(PointerButton::Secondary) || resp.dragged_by(PointerButton::Primary) {
        let d = resp.drag_delta();
        input.look_delta[0] += d.x * 0.0042;
        input.look_delta[1] += d.y * 0.0042;
    }

    // Mouse wheel switches smoothly between 1PP and 3PP.
    if walk.cursor_locked || resp.hovered() {
        let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
        if scroll > 25.0 && !walk.ctrl.first_person {
            walk.ctrl.first_person = true;
        } else if scroll < -25.0 && walk.ctrl.first_person {
            walk.ctrl.first_person = false;
        }
    }

    // Step physics & interactions.
    walk.ctrl.step(dt, input, world, sea, db, &mut walk.coll_cache, hidden);
    if teleport {
        let hw = walk.head_world_pos();
        walk.ctrl.teleport_to_aim(world, db, &mut walk.coll_cache, hidden, hw);
    }

    // Update character rig & CPU skinning BEFORE camera pose so 1PP uses this frame's exact Head bone.
    walk.rig.ensure_loaded(walk.preset, db.root(), renderer);
    walk.rig.update_pose(&walk.ctrl, dt, db.root(), renderer);

    // Sync editor 3D camera to DayZ character camera.
    let head_world = walk.head_world_pos();
    let (eye, yaw, pitch) = walk.ctrl.camera_pose(world, db, &mut walk.coll_cache, hidden, head_world);
    camera.pos = eye;
    camera.yaw = yaw;
    camera.pitch = pitch;

    // Keep animating continuously while walk mode is active.
    ctx.request_repaint();
    false
}

/// Draws the compact walk-mode HUD overlay inside the 3D viewport (following `GEMINI.md` UI rules).
/// Returns `true` if the user clicked "Exit".
pub fn draw_walk_hud(
    walk: &mut WalkSession,
    ui: &mut egui::Ui,
    view: &View,
    keys: &KeyMap,
) -> bool {
    let pal = theme::pal();
    let r = view.rect;
    let painter = ui.painter_at(r);
    let mut want_exit = false;
    let c = r.center();

    // 1. Contextual Door / Ladder prompt (projected near the handle or centered below screen middle).
    if let Some(prompt) = &walk.ctrl.prompt {
        let (icon, text, wp) = match prompt {
            InteractPrompt::Door { is_open: false, world_pos, .. } => (icons::DOOR_OPEN, t("Open door"), *world_pos),
            InteractPrompt::Door { is_open: true, world_pos, .. } => (icons::DOOR, t("Close door"), *world_pos),
            InteractPrompt::Ladder { at_top: false, world_pos, .. } => (icons::LADDER, t("Climb up"), *world_pos),
            InteractPrompt::Ladder { at_top: true, world_pos, .. } => (icons::LADDER, t("Climb down"), *world_pos),
        };
        let key_lbl = keys.text(Action::WalkInteract);
        let label = if key_lbl.is_empty() {
            format!("{icon}  {text}")
        } else {
            format!("[{key_lbl}]  {icon}  {text}")
        };
        let anchor = view
            .project(wp)
            .filter(|p| r.shrink(40.0).contains(*p))
            .unwrap_or_else(|| pos2(c.x, c.y + 38.0));
        let galley = painter.layout_no_wrap(label, egui::FontId::proportional(13.0), pal.text_bright);
        let pill = egui::Rect::from_center_size(anchor, galley.size() + vec2(18.0, 10.0));
        painter.rect(pill, CornerRadius::same(theme::round().widget), pal.panel.gamma_multiply(0.92), Stroke::new(1.0_f32, pal.accent), egui::StrokeKind::Inside);
        painter.galley(pill.min + vec2(9.0, 5.0), galley, pal.text_bright);
    }

    // 2. Top-center compact control bar (1PP/3PP toggle, Character preset, status badge, Exit).
    let bar_id = egui::Id::new("walk_mode_hud_bar");
    egui::Area::new(bar_id)
        .anchor(Align2::CENTER_TOP, vec2(0.0, r.top() + 10.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(pal.panel.gamma_multiply(0.94))
                .stroke(Stroke::new(1.0_f32, pal.control))
                .corner_radius(CornerRadius::same(theme::round().window))
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(vec2(0.0, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        // 1PP | 3PP segmented pill inside `pal.plate`
                        egui::Frame::new()
                            .fill(pal.plate)
                            .corner_radius(CornerRadius::same(theme::round().widget))
                            .inner_margin(Margin::same(2))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    let view_tip = keys.tip(Action::WalkToggleView);
                                    for (fp, lbl) in [(false, "3PP"), (true, "1PP")] {
                                        let on = walk.ctrl.first_person == fp;
                                        let btn = egui::Button::new(
                                            RichText::new(lbl)
                                                .size(12.0)
                                                .color(if on { Color32::WHITE } else { pal.text_dim }),
                                        )
                                        .fill(if on { pal.accent } else { Color32::TRANSPARENT })
                                        .stroke(Stroke::NONE)
                                        .min_size(vec2(34.0, 20.0));
                                        if ui.add(btn).on_hover_text(&view_tip).clicked() {
                                            walk.ctrl.first_person = fp;
                                        }
                                    }
                                });
                            });

                        // Character preset dropdown
                        egui::ComboBox::from_id_salt("walk_char_preset")
                            .width(128.0)
                            .selected_text(walk.preset.label())
                            .show_ui(ui, |ui| {
                                for p in CharacterPreset::ALL {
                                    ui.selectable_value(&mut walk.preset, p, p.label());
                                }
                            });

                        // State badge (stance / action / speed)
                        let status = match &walk.ctrl.action {
                            WalkAction::Climb { .. } => t("Climbing"),
                            WalkAction::Swim { .. } => t("Swimming"),
                            WalkAction::Ladder { .. } => t("Ladder"),
                            WalkAction::Airborne { .. } => t("Airborne"),
                            _ => match walk.ctrl.stance {
                                Stance::Erect => format!("{:.1} m/s", walk.ctrl.horiz_speed),
                                Stance::Crouch => format!("{} · {:.1} m/s", t("Crouch"), walk.ctrl.horiz_speed),
                                Stance::Prone => format!("{} · {:.1} m/s", t("Prone"), walk.ctrl.horiz_speed),
                            },
                        };
                        ui.label(RichText::new(status).size(12.0).color(pal.text_dim));

                        // Controls help toggle
                        let help_btn = egui::Button::new(
                            RichText::new(icons::KEYBOARD).color(if walk.show_help { pal.accent } else { pal.text_dim }),
                        )
                        .fill(if walk.show_help { pal.toggle_on } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .min_size(vec2(24.0, 24.0));
                        if ui.add(help_btn).on_hover_text(t("Walk controls")).clicked() {
                            walk.show_help = !walk.show_help;
                        }

                        // Exit button
                        let exit_btn = egui::Button::new(
                            RichText::new(icons::with(icons::SIGN_OUT, &t("Exit"))).size(12.0).color(Color32::WHITE),
                        )
                        .fill(pal.error)
                        .stroke(Stroke::NONE)
                        .min_size(vec2(0.0, 24.0));
                        if ui.add(exit_btn).on_hover_text(t("Exit walk mode (Esc)")).clicked() {
                            want_exit = true;
                        }
                    });
                });
        });

    // 3. Optional compact controls card right beneath the bar.
    if walk.show_help {
        let mv = format!(
            "{}{}{}{}",
            keys.text(Action::WalkForward),
            keys.text(Action::WalkLeft),
            keys.text(Action::WalkBack),
            keys.text(Action::WalkRight),
        );
        let line1 = tf("{0}: move · Shift: sprint · Ctrl: walk · Mouse: look · Hold RMB: focus · Hold Alt: cursor", &[&mv]);
        let line2 = tf(
            "{0}: jump / climb · {1}: crouch · {2}: prone · {3}: door / ladder · {4}: 1PP/3PP · {5}: teleport · Esc: exit",
            &[
                &keys.text(Action::WalkJump),
                &keys.text(Action::WalkCrouch),
                &keys.text(Action::WalkProne),
                &keys.text(Action::WalkInteract),
                &keys.text(Action::WalkToggleView),
                &keys.text(Action::WalkTeleport),
            ],
        );
        egui::Area::new(egui::Id::new("walk_mode_help_card"))
            .anchor(Align2::CENTER_TOP, vec2(0.0, r.top() + 50.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(pal.panel.gamma_multiply(0.95))
                    .stroke(Stroke::new(1.0_f32, pal.control))
                    .corner_radius(CornerRadius::same(theme::round().window))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(line1).size(12.0).color(pal.text));
                        ui.label(RichText::new(line2).size(12.0).color(pal.text_dim));
                    });
            });
    }

    want_exit
}

/// Draws a live drop marker on the viewport while dragging the Walk button from the toolbar.
pub fn draw_drop_preview(ui: &egui::Ui, view: &View, world_pos: [f32; 3]) {
    let pal = theme::pal();
    let painter = ui.painter_at(view.rect);
    let r = 0.42f32;
    let segs = 20;
    let mut ring = Vec::with_capacity(segs);
    for i in 0..segs {
        let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
        if let Some(p) = view.project([world_pos[0] + a.cos() * r, world_pos[1] + 0.05, world_pos[2] + a.sin() * r]) {
            ring.push(p);
        }
    }
    if ring.len() >= 3 {
        painter.add(egui::Shape::closed_line(ring, Stroke::new(2.0_f32, pal.accent)));
    }
    if let (Some(bot), Some(top)) = (
        view.project(world_pos),
        view.project([world_pos[0], world_pos[1] + 1.75, world_pos[2]]),
    ) {
        painter.line_segment([bot, top], Stroke::new(2.0_f32, pal.accent));
        painter.circle_filled(top, 5.0, pal.accent);
        let msg = tf(
            "Drop character here ({0}, {1})",
            &[&format!("{:.0}", world_pos[0]), &format!("{:.0}", world_pos[2])],
        );
        let galley = painter.layout_no_wrap(msg, egui::FontId::proportional(12.0), pal.text_bright);
        let box_r = egui::Rect::from_min_size(top + vec2(10.0, -10.0), galley.size() + vec2(12.0, 6.0));
        painter.rect(box_r, CornerRadius::same(theme::round().widget), pal.panel.gamma_multiply(0.92), Stroke::new(1.0_f32, pal.accent), egui::StrokeKind::Inside);
        painter.galley(box_r.min + vec2(6.0, 3.0), galley, pal.text_bright);
    }
}

/// Builds a simple upright silhouette mesh when DayZ character `.p3d` assets are not present on `P:\`.
fn build_fallback_mannequin(key: (u32, u8)) -> MeshData {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut add_cyl = |y0: f32, y1: f32, r: f32| {
        let segs = 12u32;
        let base = (vertices.len() / 10) as u32;
        for i in 0..segs {
            let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            vertices.extend_from_slice(&[c * r, y0, s * r, c, 0.0, s, 0.0, 0.0, 0.0, 0.0]);
            vertices.extend_from_slice(&[c * r, y1, s * r, c, 0.0, s, 0.0, 1.0, 0.0, 1.0]);
        }
        for i in 0..segs {
            let n = (i + 1) % segs;
            let a = base + i * 2;
            let b = base + i * 2 + 1;
            let c = base + n * 2;
            let d = base + n * 2 + 1;
            indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    };
    add_cyl(0.0, 0.90, 0.22);  // Legs
    add_cyl(0.90, 1.48, 0.26); // Torso
    add_cyl(1.48, 1.75, 0.14); // Head
    MeshData {
        key,
        vertices,
        indices: indices.clone(),
        batches: vec![(0, indices.len() as u32, None, None)],
        textures: Vec::new(),
        raw: Vec::new(),
        lod_count: 1,
        shadings: Vec::new(),
        impostor: None,
        impostor_fit: [0.0; 3],
        conform: false,
        water: false,
        water_look: Default::default(),
        decal: false,
        road: false,
    }
}
