#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! DZ World Editor: terrain, objects and roads for DayZ maps.
//! Copyright (C) 2026 MrKamil404. Licensed under the GNU GPL version 3 or later, with the
//! additional terms of section 7 in the NOTICE file (author attribution in the About window).
mod app;
mod asset_browser;
mod brush_ground;
mod brushes;
mod camera;
mod commands;
mod crash;
mod crossroads;
mod history_ui;
mod joining;
mod deleting;
mod details_search;
mod drawing;
mod exporting;
mod forest_tool;
mod i18n;
mod kits_ui;
mod icons;
mod keys;
mod launcher;
mod layout;
mod library_ui;
mod loot_proto_ui;
mod find_ui;
mod goto;
mod ground_ui;
mod tool_icons;
mod map_check;
mod maskmods;
mod material_ui;
mod mcp_bridge;
mod mission_ui;
mod models;
mod occlusion;
mod palette;
mod panels;
mod path_notices;
mod perf_ui;
mod radial_menu;
mod real_terrain_ui;
mod render;
mod satellite;
mod settings;
mod sign_ui;
mod skip_lists;
mod sky;
mod slots;
mod stamps_ui;
mod surfaces_ui;
mod theme;
mod proxies;
mod road_draw;
mod road_joins;
mod road_net_ui;
mod roundabouts;
mod team_ui;
mod updater;
mod viewport;
mod walk_mode;

use eframe::egui;

struct Host {
    app: app::App,
    last: std::time::Instant,
    /// When the next frame may start, with a limit of frames per second.
    due: std::time::Instant,
}

/// How long to wait before a frame that comes at `now` when `limit` frames a second are the most
/// (0 is no limit), and when the one after it is due. A frame that comes a little late does not
/// push the later ones back, so the rate holds; after a pause the count starts anew.
fn frame_wait(now: std::time::Instant, due: std::time::Instant, limit: u32) -> (std::time::Duration, std::time::Instant) {
    if limit == 0 {
        return (std::time::Duration::ZERO, now);
    }
    let step = std::time::Duration::from_secs_f64(1.0 / limit as f64);
    let start = if due + step < now { now } else { due };
    // Never longer than one frame, also just after the limit was changed.
    let wait = start.saturating_duration_since(now).min(step);
    (wait, start.min(now + step) + step)
}

impl eframe::App for Host {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let wait;
        (wait, self.due) = frame_wait(std::time::Instant::now(), self.due, self.app.settings.fps_limit);
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
        let now = std::time::Instant::now();
        let dt_ms = (now - self.last).as_secs_f32() * 1000.0;
        self.app.frame_ms = self.app.frame_ms * 0.9 + dt_ms * 0.1;
        if let Some(v) = &mut self.app.perf {
            v.push(dt_ms);
        }
        {
            let cache = if self.app.perf_state.view_index == 0 { &self.app.view3 } else { &self.app.view2 };
            let rebuilt = cache.last_frame_rebuilt;
            let cpu_ms = if rebuilt { cache.timings.total_ms } else { 0.0 };
            let gpu_ms = (dt_ms - cpu_ms).max(0.0);
            self.app.perf_state.record(perf_ui::PerfSample { frame_ms: dt_ms, cpu_ms, gpu_ms });
        }
        self.last = now;
        // Road and track pieces are looked for on the work drive of the settings.
        dayz_road_tool::drive::set(&self.app.settings.tools.work_drive);
        self.app.tick();
        panels::ui(&mut self.app, ctx);
        if self.app.walk_drop_drag && !ctx.input(|i| i.pointer.primary_down()) {
            self.app.walk_drop_drag = false;
        }
        theme::follow_windows(ctx, &self.app.settings.theme);
        viewport::run_script(&mut self.app, ctx);
        self.app.handle_screenshots(ctx);
    }
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        raw.events.append(&mut self.app.synthetic);
        if self.app.autoscript.is_some() {
            raw.modifiers = self.app.synthetic_modifiers;
        }
    }
    fn on_exit(&mut self) {
        if self.app.walk.is_some() {
            crate::walk_mode::release_cursor(&self.app.ctx);
        }
        self.app.settings.camera_speed = self.app.camera.speed;
        self.app.settings.save();
        if self.app.lib_dirty {
            self.app.lib_dirty = false;
            let _ = self.app.library.save(&crate::library_ui::library_path());
        }
        self.app.updater.on_exit();
        self.app.mcp.stop();
        // When the editor is idle, exit right away instead of spending seconds
        // dropping project tiles and Vulkan resources one by one on the UI thread;
        // the OS reclaims all process memory and GPU handles on process exit.
        if self.app.can_fast_exit() {
            use std::io::Write;
            let _ = std::io::stdout().flush();
            let _ = std::io::stderr().flush();
            std::process::exit(0);
        }
    }
}

fn main() -> eframe::Result<()> {
    crash::install();
    let start = settings::Settings::load();
    // Scripted runs keep the size they ask for. Otherwise the window follows what it shows: small
    // with the list of projects, all of the screen with a project open.
    let scripted = std::env::var_os("DZWE_AUTO").is_some();
    let last = start.recent.first().filter(|_| start.open_last_project && !scripted).cloned();
    let editor = scripted || last.is_some();
    let scaled = |s: [f32; 2]| s.map(|v| v * start.ui_scale);
    let options = eframe::NativeOptions {
        centered: !editor,
        // Without the Windows title bar when the editor draws its own.
        viewport: egui::ViewportBuilder::default().with_title(format!("DZ World Editor {}", updater::version())).with_inner_size(if editor { window_size() } else { scaled(launcher::SIZE) }).with_min_inner_size(if editor && !scripted { launcher::EDITOR_MIN_SIZE } else { scaled(launcher::MIN_SIZE) }).with_decorations(!start.own_title_bar).with_icon(icons::window_icon()),
        depth_buffer: 0,
        multisampling: 0,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(eframe::egui_wgpu::WgpuSetupCreateNew {
                device_descriptor: std::sync::Arc::new(|adapter| {
                    let supported = adapter.features();
                    let mut features = eframe::wgpu::Features::empty();
                    if supported.contains(eframe::wgpu::Features::TEXTURE_COMPRESSION_BC) {
                        features |= eframe::wgpu::Features::TEXTURE_COMPRESSION_BC;
                    }
                    if supported.contains(eframe::wgpu::Features::POLYGON_MODE_LINE) {
                        features |= eframe::wgpu::Features::POLYGON_MODE_LINE;
                    }
                    let alim = adapter.limits();
                    let mut limits = eframe::wgpu::Limits::default();
                    limits.max_texture_dimension_2d = alim.max_texture_dimension_2d.min(16384).max(8192);
                    limits.max_texture_array_layers = alim.max_texture_array_layers.min(2048);
                    limits.max_sampled_textures_per_shader_stage = alim.max_sampled_textures_per_shader_stage.min(32);
                    limits.max_samplers_per_shader_stage = alim.max_samplers_per_shader_stage.min(16);
                    eframe::wgpu::DeviceDescriptor {
                        label: Some("DZWorldEditor wgpu device"),
                        required_features: features,
                        required_limits: limits,
                        memory_hints: eframe::wgpu::MemoryHints::Performance,
                    }
                }),
                ..Default::default()
            }),
            ..Default::default()
        },
        vsync: true,
        ..Default::default()
    };
    eframe::run_native("DZ World Editor", options, Box::new(move |cc| {
        if let Some(ws) = &cc.wgpu_render_state {
            let card = ws.adapter.get_info();
            let _ = crash::CARD.set(format!("{}, driver {} {}", card.name, card.driver, card.driver_info));
            ws.renderer.write().callback_resources.insert(render::TargetFormat(ws.target_format));
        }
        // Maximised only now, with the first frame: a window made maximised is shown empty for a
        // moment before eframe hides it until there is something to see.
        if last.is_some() {
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        let mut app = app::App::new(cc.egui_ctx.clone());
        if let (Some(ws), Ok(mut r)) = (&cc.wgpu_render_state, app.renderer.lock()) {
            r.card_memory = render::card_memory(&ws.adapter);
        }
        if let Ok(s) = std::env::var("DZWE_AUTO") {
            app.launcher.window.follows = false;
            app.autoscript = Some(viewport::AutoScript { steps: s.split(';').map(str::to_string).collect(), wait: 3, spin: (0, 0.0), asks: false });
        }
        if let Some(dir) = last {
            app.launcher.open_last();
            app.open_project(dir);
        }
        Ok(Box::new(Host { app, last: std::time::Instant::now(), due: std::time::Instant::now() }))
    }))
}

#[cfg(test)]
mod tests {
    use super::frame_wait;
    use std::time::{Duration, Instant};

    #[test]
    fn the_frame_limit_holds_its_rate() {
        let begin = Instant::now();
        let ms = Duration::from_millis;
        // Frames of 5 ms, one in ten of 20 ms: still 50 a second.
        let (mut now, mut due) = (begin, begin);
        for i in 0..500 {
            let (wait, next) = frame_wait(now, due, 50);
            assert!(wait <= ms(20));
            now += wait + if i % 10 == 9 { ms(20) } else { ms(5) };
            due = next;
        }
        assert!((now - begin).abs_diff(ms(10_000)) < ms(40), "{:?}", now - begin);
        // After a pause it does not hurry to make up for the frames not drawn.
        now += ms(5000);
        let (wait, next) = frame_wait(now, due, 50);
        assert_eq!((wait, next), (Duration::ZERO, now + ms(20)));
        assert_eq!(frame_wait(now, next, 50).0, ms(20));
        // No limit, no wait.
        assert_eq!(frame_wait(now, next, 0).0, Duration::ZERO);
    }
}

/// The size the window opens at: `DZWE_SIZE="width height"` sets another, for screenshots of tall
/// panels in scripted runs.
fn window_size() -> [f32; 2] {
    let asked: Vec<f32> = std::env::var("DZWE_SIZE").unwrap_or_default().split_whitespace().filter_map(|v| v.parse().ok()).collect();
    match asked[..] {
        [w, h] if w >= launcher::MIN_SIZE[0] && h >= launcher::MIN_SIZE[1] => [w, h],
        _ => launcher::EDITOR_SIZE,
    }
}
