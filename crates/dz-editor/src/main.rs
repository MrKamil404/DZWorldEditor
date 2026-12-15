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
mod crossroads;
mod deleting;
mod exporting;
mod forest_tool;
mod i18n;
mod kits_ui;
mod icons;
mod keys;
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
mod mission_ui;
mod models;
mod occlusion;
mod palette;
mod panels;
mod real_terrain_ui;
mod render;
mod satellite;
mod settings;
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

use eframe::egui;

struct Host {
    app: app::App,
    last: std::time::Instant,
}

impl eframe::App for Host {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = std::time::Instant::now();
        self.app.frame_ms = self.app.frame_ms * 0.9 + (now - self.last).as_secs_f32() * 100.0;
        if let Some(v) = &mut self.app.perf {
            v.push((now - self.last).as_secs_f32() * 1000.0);
        }
        self.last = now;
        // Road and track pieces are looked for on the work drive of the settings.
        dayz_road_tool::drive::set(&self.app.settings.tools.work_drive);
        self.app.tick();
        panels::ui(&mut self.app, ctx);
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
        self.app.settings.save();
        self.app.updater.on_exit();
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        // Without the Windows title bar when the editor draws its own.
        viewport: egui::ViewportBuilder::default().with_title(format!("DZ World Editor {}", updater::version())).with_inner_size([1600.0, 950.0]).with_min_inner_size([1000.0, 600.0]).with_maximized(std::env::var_os("DZWE_AUTO").is_none()).with_decorations(!settings::Settings::load().own_title_bar).with_icon(icons::window_icon()),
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
    eframe::run_native("DZ World Editor", options, Box::new(|cc| {
        if let Some(ws) = &cc.wgpu_render_state {
            ws.renderer.write().callback_resources.insert(render::TargetFormat(ws.target_format));
        }
        let mut app = app::App::new(cc.egui_ctx.clone());
        if let (Some(ws), Ok(mut r)) = (&cc.wgpu_render_state, app.renderer.lock()) {
            r.card_memory = render::card_memory(&ws.adapter);
        }
        if let Ok(s) = std::env::var("DZWE_AUTO") {
            app.autoscript = Some(viewport::AutoScript { steps: s.split(';').map(str::to_string).collect(), wait: 3, spin: (0, 0.0) });
        }
        Ok(Box::new(Host { app, last: std::time::Instant::now() }))
    }))
}
