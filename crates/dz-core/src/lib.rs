//! Core of DZ World Editor: no UI code lives here.

/// Starts the job log lines that are warnings.
pub const WARN_MARK: &str = "\u{1}warn:";

pub mod analysis;
pub mod airfield;
pub mod apart;
pub mod assets;
pub mod biomes;
pub mod build;
pub mod bulk;
pub mod camp;
pub mod castle;
pub mod check;
pub mod climate;
pub mod clutter;
pub mod dayz_editor;
pub mod dressing;
pub mod edit;
pub mod export;
pub mod export_files;
pub mod concepts;
pub mod dams;
pub mod hydro_dam;
pub mod lakes;
pub mod find;
pub mod uses;
pub mod footprint;
pub mod forest_brush;
pub mod fsutil;
pub mod gen;
pub mod game_map;
pub mod ground_parts;
pub mod goto;
pub mod import;
pub mod infra;
pub mod ivy;
mod ivy_shapes;
pub mod holes;
pub mod layer_material;
pub mod layers_cfg;
pub mod modules;
pub mod library;
pub mod keypoints;
pub mod landform;
pub mod landscape;
pub mod map2d;
pub mod mask_limit;
pub mod military;
pub mod model_import;
pub mod model_info;
pub mod noise;
pub mod objects;
pub mod owned;
pub mod paa_write;
pub mod pbo;
pub mod pictures;
pub mod ponds;
pub mod power_net;
pub mod plant_ground;
pub mod rivers;
pub mod pond_shore;
pub mod maskmod;
pub mod mesh_simplify;
pub mod mission;
pub mod places;
pub mod planner;
pub mod project;
pub mod projects;
pub mod real_terrain;
pub mod repair;
pub mod road_net;
pub mod road_plan;
pub mod rail_plan;
pub mod runway;
pub mod satgen;
pub mod satmod;
pub mod sea_ice;
pub mod shapes;
pub mod sky;
pub mod stands;
pub mod snap;
pub mod snow;
pub mod snow_look;
pub mod surfaces;
pub mod team;
pub mod terrain;
pub mod terrain_level;
pub mod terrain_stamps;
pub mod town;
pub mod town_signs;
pub mod tv4l;
pub mod underground;
pub mod walk;
pub mod world;
pub mod world_preview;
pub mod wrp;

pub use forest_core;
pub use dayz_road_tool as road_core;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Progress and log of a background task, shared with the UI.
#[derive(Clone, Default)]
pub struct Job {
    inner: Arc<JobInner>,
}
#[derive(Default)]
struct JobInner {
    cancel: AtomicBool,
    stops_anywhere: AtomicBool,
    progress: AtomicU32,
    log: Mutex<Vec<String>>,
    stage: Mutex<String>,
}
/// What a cancelled job unwinds with.
struct Stopped;
impl Job {
    /// Lets a cancelled job end wherever it next tells its progress, also deep in code that
    /// does not look whether it was cancelled. Only for work whose result is thrown away then,
    /// run where the unwinding is caught ([`Job::was_stopped`]).
    pub fn stop_anywhere(&self) {
        self.inner.stops_anywhere.store(true, Ordering::Relaxed);
    }
    fn stop_here(&self) {
        if self.cancelled() && self.inner.stops_anywhere.load(Ordering::Relaxed) {
            // Unlike a panic this writes no message.
            std::panic::resume_unwind(Box::new(Stopped));
        }
    }
    /// Whether what was caught is a cancelled job ending, not a fault.
    pub fn was_stopped(caught: &(dyn std::any::Any + Send)) -> bool {
        caught.is::<Stopped>()
    }
    pub fn set_progress(&self, value: f32) {
        self.stop_here();
        self.inner.progress.store((value.clamp(0.0, 1.0) * 1_000_000.0) as u32, Ordering::Relaxed);
    }
    pub fn progress(&self) -> f32 {
        self.inner.progress.load(Ordering::Relaxed) as f32 / 1_000_000.0
    }
    pub fn stage(&self, text: impl Into<String>) {
        self.stop_here();
        let text = text.into();
        self.log(text.clone());
        *self.inner.stage.lock().unwrap() = text;
    }
    pub fn current_stage(&self) -> String {
        self.inner.stage.lock().unwrap().clone()
    }
    pub fn log(&self, line: impl Into<String>) {
        self.inner.log.lock().unwrap().push(line.into());
    }
    /// A line the log marks as a warning.
    pub fn warn(&self, line: impl Into<String>) {
        self.log(format!("{WARN_MARK}{}", line.into()));
    }
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.inner.log.lock().unwrap())
    }
    pub fn cancel(&self) {
        self.inner.cancel.store(true, Ordering::Relaxed);
    }
    pub fn cancelled(&self) -> bool {
        self.inner.cancel.load(Ordering::Relaxed)
    }
    pub fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.cancelled(), "Cancelled");
        Ok(())
    }
}

#[cfg(test)]
mod job_tests {
    use super::Job;
    use rayon::prelude::*;

    /// Work that never asks whether it was cancelled still ends, also on other threads.
    #[test]
    fn a_cancelled_job_stops_where_it_tells_its_progress() {
        let job = Job::default();
        job.stop_anywhere();
        job.set_progress(0.5);
        job.cancel();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (0..100).into_par_iter().for_each(|_| job.set_progress(0.6)))).unwrap_err();
        assert!(Job::was_stopped(&*caught));
        assert_eq!(job.progress(), 0.5);
        assert!(!Job::was_stopped(&"a fault"));
    }

    #[test]
    fn other_jobs_end_only_where_they_check() {
        let job = Job::default();
        job.cancel();
        job.stage("Packing");
        job.set_progress(0.5);
        assert!(job.check().is_err());
    }
}
