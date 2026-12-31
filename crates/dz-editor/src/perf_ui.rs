//! The Performance tab beside History: live frame-time graph, VRAM budget bar, object visibility
//! funnel (drawn vs hidden and why), GPU draw stats, and CPU prepare breakdown.
use crate::app::App;
use crate::i18n::{t, tf};
use crate::{icons, theme};
use eframe::egui::{self, pos2, vec2, Align, Color32, CornerRadius, FontId, Layout, Margin, Rect, RichText, Sense, Stroke};
use std::collections::VecDeque;

const HISTORY_LEN: usize = 180;
const CONTROL_H: f32 = 24.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct PerfSample {
    pub frame_ms: f32,
    pub cpu_ms: f32,
    pub gpu_ms: f32,
}

#[derive(Clone, Debug)]
pub struct PerfState {
    pub samples: VecDeque<PerfSample>,
    pub paused: bool,
    /// 0 = 3D view, 1 = 2D top view.
    pub view_index: usize,
    pub peak_ms: f32,
    pub last_report_copied: Option<std::time::Instant>,
}

impl Default for PerfState {
    fn default() -> Self {
        Self {
            samples: VecDeque::with_capacity(HISTORY_LEN),
            paused: false,
            view_index: 0,
            peak_ms: 0.0,
            last_report_copied: None,
        }
    }
}

impl PerfState {
    pub fn record(&mut self, sample: PerfSample) {
        if self.paused {
            return;
        }
        if self.samples.len() >= HISTORY_LEN {
            self.samples.pop_front();
        }
        if sample.frame_ms > self.peak_ms {
            self.peak_ms = sample.frame_ms;
        }
        self.samples.push_back(sample);
    }

    pub fn reset_peaks(&mut self) {
        self.samples.clear();
        self.peak_ms = 0.0;
    }

    pub fn low_1_pct_fps(&self) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        let mut sorted: Vec<f32> = self.samples.iter().map(|s| s.frame_ms).collect();
        sorted.sort_by(|a, b| b.total_cmp(a));
        let take = (sorted.len() / 100).max(1);
        let avg_worst = sorted.iter().take(take).sum::<f32>() / take as f32;
        if avg_worst > 0.001 { 1000.0 / avg_worst } else { 0.0 }
    }
}

fn fmt_int(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(' ');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn fmt_u64(n: u64) -> String {
    fmt_int(n as usize)
}

fn fmt_compact(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn fmt_gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
}

fn fmt_gb_short(bytes: u64) -> String {
    format!("{:.1}G", bytes as f64 / (1u64 << 30) as f64)
}

fn fps_color(fps: f32) -> Color32 {
    let p = theme::pal();
    if fps >= 55.0 { p.ok } else if fps >= 30.0 { p.warn } else { p.error }
}

fn ms_color(ms: f32) -> Color32 {
    let p = theme::pal();
    if ms <= 18.0 { p.ok } else if ms <= 33.3 { p.warn } else { p.error }
}

fn build_report(app: &App) -> String {
    let idx = app.perf_state.view_index.min(1);
    let cache = if idx == 0 { &app.view3 } else { &app.view2 };
    let (stats, mem) = {
        let r = app.renderer.lock().unwrap();
        (r.view_stats[idx], r.memory_stats())
    };
    let c = cache.culling;
    let tm = cache.timings;
    let fps = if app.frame_ms > 0.001 { 1000.0 / app.frame_ms } else { 0.0 };
    let rebuilds = cache.rebuild_times.len();
    let drawn_total = c.drawn_meshes + c.drawn_impostors + c.drawn_proxies + c.drawn_boxes;
    let culled_total = c.culled_range + c.culled_frustum + c.culled_small + c.occluded_terrain + c.occluded_objects + c.hidden_manual;
    format!(
        "DZ World Editor Performance Report ({view})\n\
         FPS: {fps:.0} ({ms:.1} ms, 1% low: {low:.0} FPS, peak: {peak:.1} ms)\n\
         CPU prepare: {cpu:.2} ms (frustum={fr:.2}, occlusion={oc:.2}, clutter={cl:.2}, pack={pk:.2}) | Rebuilds/s: {rebuilds}\n\
         GPU submit: {sub:.2} ms\n\
         VRAM: models={tot} (tex={tex}, geo={geo}) / budget={bud} / card={card} | evictions={ev}\n\
         Objects: total={all}, drawn={drawn_total} (meshes={dm} [L0:{l0} L1:{l1} L2+:{l2}], impostors={imp}, proxies={px}, boxes={bx}, clutter={clu})\n\
         Hidden: {culled_total} (range={cr}, frustum={cf}, small={cs}, terrain_occ={ot}, obj_occ={oo}, manual={hm})\n\
         Occluders: {occs} ({oct} tris)\n\
         Draw calls: total={dc} (terrain={tdc}, roads={rdc}, csm={sdc}) | Triangles: main={tri}, csm={stri}\n\
         Loaded: models={mc}, textures={tc}, queue={q}",
        view = if idx == 0 { "3D" } else { "2D" },
        ms = app.frame_ms,
        low = app.perf_state.low_1_pct_fps(),
        peak = app.perf_state.peak_ms,
        cpu = tm.total_ms,
        fr = tm.frustum_ms,
        oc = tm.occlusion_ms,
        cl = tm.clutter_ms,
        pk = tm.pack_ms,
        sub = stats.gpu_submit_ms,
        tot = fmt_gb(mem.total_model_bytes as u64),
        tex = fmt_gb(mem.textures_bytes as u64),
        geo = fmt_gb(mem.geometry_bytes as u64),
        bud = fmt_gb(mem.budget_bytes as u64),
        card = fmt_gb(mem.card_memory_bytes),
        ev = mem.evictions_total,
        all = c.total_objects,
        dm = c.drawn_meshes,
        l0 = c.lod0,
        l1 = c.lod1,
        l2 = c.lod2_plus,
        imp = c.drawn_impostors,
        px = c.drawn_proxies,
        bx = c.drawn_boxes,
        clu = c.drawn_clutter,
        cr = c.culled_range,
        cf = c.culled_frustum,
        cs = c.culled_small,
        ot = c.occluded_terrain,
        oo = c.occluded_objects,
        hm = c.hidden_manual,
        occs = c.occluders,
        oct = c.occluder_tris,
        dc = stats.draw_calls + stats.shadow_draw_calls,
        tdc = stats.terrain_draw_calls,
        rdc = stats.road_draw_calls,
        sdc = stats.shadow_draw_calls,
        tri = stats.triangles,
        stri = stats.shadow_triangles,
        mc = mem.model_count,
        tc = mem.texture_count,
        q = mem.upload_queue,
    )
}

fn draw_frame_graph(ui: &mut egui::Ui, samples: &VecDeque<PerfSample>) {
    let p = theme::pal();
    let h = 72.0;
    let (rect, _resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let painter = ui.painter_at(rect);
    let r = CornerRadius::same(theme::round().widget);
    painter.rect_filled(rect, r, p.field);
    painter.rect_stroke(rect, r, Stroke::new(1.0_f32, p.plate_edge), egui::StrokeKind::Inside);

    let max_sample = samples.iter().map(|s| s.frame_ms).fold(0.0f32, f32::max);
    let max_ms = if max_sample > 45.0 { (max_sample * 1.15).min(250.0) } else { 40.0 };

    // Reference lines for 60 FPS (16.6 ms) and 30 FPS (33.3 ms), skipping labels that would overlap.
    let mut last_label_y = f32::INFINITY;
    for (ref_ms, label, col) in [
        (16.6f32, "60 FPS", p.ok.gamma_multiply(0.45)),
        (33.3f32, "30 FPS", p.warn.gamma_multiply(0.45)),
    ] {
        if ref_ms >= max_ms {
            continue;
        }
        let y = rect.bottom() - (ref_ms / max_ms) * rect.height();
        let mut x = rect.left() + 2.0;
        while x < rect.right() - 2.0 {
            let x_end = (x + 4.0).min(rect.right() - 2.0);
            painter.line_segment([pos2(x, y), pos2(x_end, y)], Stroke::new(1.0_f32, col));
            x += 7.0;
        }
        let ly = (y - 2.0).max(rect.top() + 10.0);
        if (last_label_y - ly).abs() >= 12.0 {
            painter.text(
                pos2(rect.left() + 4.0, ly),
                egui::Align2::LEFT_BOTTOM,
                label,
                FontId::monospace(9.5),
                col.gamma_multiply(1.7),
            );
            last_label_y = ly;
        }
    }

    if samples.is_empty() {
        return;
    }
    let inner = rect.shrink(1.0);
    let bar_w = inner.width() / HISTORY_LEN as f32;
    let offset = HISTORY_LEN.saturating_sub(samples.len());
    for (i, s) in samples.iter().enumerate() {
        let x0 = inner.left() + (offset + i) as f32 * bar_w;
        let x1 = x0 + (bar_w - 0.35).max(0.8);
        let gpu_h = (s.gpu_ms / max_ms * inner.height()).clamp(0.0, inner.height());
        let cpu_h = (s.cpu_ms / max_ms * inner.height()).clamp(0.0, inner.height() - gpu_h);
        if gpu_h > 0.2 {
            painter.rect_filled(
                Rect::from_min_max(pos2(x0, inner.bottom() - gpu_h), pos2(x1, inner.bottom())),
                CornerRadius::ZERO,
                p.accent.gamma_multiply(0.88),
            );
        }
        if cpu_h > 0.2 {
            painter.rect_filled(
                Rect::from_min_max(pos2(x0, inner.bottom() - gpu_h - cpu_h), pos2(x1, inner.bottom() - gpu_h)),
                CornerRadius::ZERO,
                p.warn.gamma_multiply(0.92),
            );
        }
    }
}

fn stat_row(ui: &mut egui::Ui, alt: bool, label: &str, value: String, value_color: Color32, tip: Option<&str>) {
    let p = theme::pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    if alt {
        ui.painter().rect_filled(rect, CornerRadius::same(2), p.row_alt);
    }
    let mut r = resp;
    if let Some(tip) = tip {
        r = r.on_hover_text(tip);
    }
    let _ = r;
    ui.painter().text(
        pos2(rect.left() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        p.text,
    );
    ui.painter().text(
        pos2(rect.right() - 6.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        value,
        FontId::monospace(12.0),
        value_color,
    );
}

fn mini_card(ui: &mut egui::Ui, label: &str, value: &str, sub: &str, value_color: Color32, tip: &str) {
    let p = theme::pal();
    let frame = egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.plate_edge))
        .corner_radius(CornerRadius::same(theme::round().widget))
        .inner_margin(Margin::symmetric(7, 5));
    let r = frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(RichText::new(label).small().color(p.text_dim));
        ui.label(RichText::new(value).font(FontId::monospace(14.0)).strong().color(value_color));
        ui.label(RichText::new(sub).font(FontId::monospace(10.5)).color(p.text_dim));
    });
    r.response.on_hover_text(tip);
}

fn timing_bar(ui: &mut egui::Ui, label: &str, ms: f32, max_ms: f32, color: Color32) {
    let p = theme::pal();
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).small().color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(format!("{ms:.2} ms")).font(FontId::monospace(11.5)).color(color));
        });
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
    let cr = CornerRadius::same(2);
    ui.painter().rect_filled(rect, cr, p.field);
    let frac = (ms / max_ms.max(1.0)).clamp(0.0, 1.0);
    if frac > 0.005 {
        let filled = Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * frac, rect.bottom()));
        ui.painter().rect_filled(filled, cr, color);
    }
    ui.add_space(2.0);
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let p = theme::pal();

    // Top compact control bar (24 px height).
    ui.horizontal(|ui| {
        let (pause_icon, pause_label) = if app.perf_state.paused {
            (icons::PLAY, t("Resume"))
        } else {
            (icons::PAUSE, t("Pause"))
        };
        let pause_btn = egui::Button::new(RichText::new(icons::with(pause_icon, &pause_label)).small()).min_size(vec2(0.0, CONTROL_H));
        if ui.add(pause_btn).on_hover_text(t("Pause or resume the performance graph")).clicked() {
            app.perf_state.paused = !app.perf_state.paused;
        }
        let reset_btn = egui::Button::new(RichText::new(icons::ARROW_COUNTER_CLOCKWISE).small()).min_size(vec2(CONTROL_H, CONTROL_H));
        if ui.add(reset_btn).on_hover_text(t("Reset graph and peak timings")).clicked() {
            app.perf_state.reset_peaks();
        }
        let copied_recently = app.perf_state.last_report_copied.is_some_and(|at| at.elapsed().as_secs_f32() < 1.2);
        let copy_col = if copied_recently { p.ok } else { p.text };
        let copy_btn = egui::Button::new(RichText::new(icons::COPY).small().color(copy_col)).min_size(vec2(CONTROL_H, CONTROL_H));
        if ui.add(copy_btn).on_hover_text(t("Copy diagnostic report to clipboard")).clicked() {
            ui.ctx().copy_text(build_report(app));
            app.perf_state.last_report_copied = Some(std::time::Instant::now());
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::Frame::new()
                .fill(p.plate)
                .stroke(Stroke::new(1.0_f32, p.plate_edge))
                .corner_radius(CornerRadius::same(theme::round().widget))
                .inner_margin(Margin::same(2))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    for (idx, lbl) in [(1usize, "2D"), (0usize, "3D")] {
                        let on = app.perf_state.view_index == idx;
                        let bg = if on { p.toggle_on } else { Color32::TRANSPARENT };
                        let fg = if on { p.toggle_on_text } else { p.text_dim };
                        let btn = egui::Button::new(RichText::new(lbl).small().color(fg))
                            .fill(bg)
                            .stroke(Stroke::NONE)
                            .min_size(vec2(26.0, CONTROL_H - 6.0));
                        if ui.add(btn).clicked() {
                            app.perf_state.view_index = idx;
                        }
                    }
                });
        });
    });

    ui.add_space(4.0);

    let idx = app.perf_state.view_index.min(1);
    let (stats, mem) = {
        let r = app.renderer.lock().unwrap();
        (r.view_stats[idx], r.memory_stats())
    };
    let pending = app.loader.pending();
    let cache = if idx == 0 { &app.view3 } else { &app.view2 };
    let c = cache.culling;
    let tm = cache.timings;
    let rebuilds = cache.rebuild_times.iter().filter(|t| t.elapsed().as_secs_f32() <= 1.0).count();

    let fps = if app.frame_ms > 0.001 { 1000.0 / app.frame_ms } else { 0.0 };
    let low_fps = app.perf_state.low_1_pct_fps();

    egui::ScrollArea::vertical().id_salt("performance_tab_scroll").auto_shrink([false, false]).show(ui, |ui| {
        // HERO CARD: FPS + stacked frame-time graph.
        theme::card(ui, p.border, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{fps:.0} FPS")).font(FontId::monospace(19.0)).strong().color(fps_color(fps)));
                ui.label(RichText::new(format!("{:.1} ms", app.frame_ms)).font(FontId::monospace(12.0)).color(p.text_bright));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let low_txt = if low_fps > 0.0 && low_fps < 1.0 { "<1".to_string() } else { format!("{low_fps:.0}") };
                    ui.label(RichText::new(tf("1% low: {0} FPS", &[&low_txt])).font(FontId::monospace(10.5)).color(p.text_dim));
                });
            });
            ui.add_space(3.0);
            draw_frame_graph(ui, &app.perf_state.samples);
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let cpu_col = ms_color(tm.total_ms * 2.0);
                let (dot_r, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                ui.painter().rect_filled(dot_r, CornerRadius::same(2), p.warn);
                ui.label(RichText::new(format!("CPU {:.1}", tm.total_ms)).font(FontId::monospace(10.5)).color(cpu_col))
                    .on_hover_text(t("CPU time spent preparing draw lists, culling, occlusion and grass on the last rebuild."));
                ui.add_space(2.0);
                let (dot_r2, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                ui.painter().rect_filled(dot_r2, CornerRadius::same(2), p.accent);
                let gpu_est = (app.frame_ms - if cache.last_frame_rebuilt { tm.total_ms } else { 0.0 }).max(0.0);
                ui.label(RichText::new(format!("GPU {:.1}", gpu_est)).font(FontId::monospace(10.5)).color(p.text))
                    .on_hover_text(tf("Estimated frame time outside CPU prepare. Command encoding took {0} ms.", &[&format!("{:.2}", stats.gpu_submit_ms)]));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let rc = if rebuilds > 8 { p.warn } else { p.text_dim };
                    ui.label(RichText::new(format!("{rebuilds}/s")).font(FontId::monospace(10.5)).color(rc))
                        .on_hover_text(t("How many times per second the visible object list was rebuilt."));
                });
            });
        });

        ui.add_space(5.0);

        // VRAM CARD.
        theme::card(ui, p.border, |ui| {
            let rt_est_bytes = (512u64 << 20).max(if mem.card_memory_bytes > 0 { mem.card_memory_bytes / 18 } else { 512 << 20 });
            let used_with_rt = mem.total_model_bytes as u64 + rt_est_bytes;
            let bar_cap = mem.card_memory_bytes.max(mem.budget_bytes as u64).max(used_with_rt).max(1);
            let sum_col = if mem.budget_bytes > 0 && mem.total_model_bytes > mem.budget_bytes * 95 / 100 {
                p.warn
            } else {
                p.ok
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(icons::with(icons::HARD_DRIVES, &t("VRAM"))).small().strong().color(p.text_bright));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let card_txt = if mem.card_memory_bytes > 0 {
                        format!(" ({})", fmt_gb(mem.card_memory_bytes))
                    } else {
                        String::new()
                    };
                    ui.label(RichText::new(card_txt).font(FontId::monospace(11.0)).color(p.text_dim));
                    let budget_txt = if mem.budget_bytes > 0 { fmt_gb(mem.budget_bytes as u64) } else { t("Auto") };
                    ui.label(RichText::new(format!("{} / {budget_txt}", fmt_gb(mem.total_model_bytes as u64))).font(FontId::monospace(11.5)).color(sum_col));
                });
            });
            ui.add_space(2.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
            let cr = CornerRadius::same(2);
            ui.painter().rect_filled(rect, cr, p.field);
            ui.painter().rect_stroke(rect, cr, Stroke::new(1.0_f32, p.plate_edge), egui::StrokeKind::Inside);
            let w_tex = (mem.textures_bytes as f32 / bar_cap as f32 * rect.width()).max(0.0);
            let w_geo = (mem.geometry_bytes as f32 / bar_cap as f32 * rect.width()).max(0.0);
            let w_rt = (rt_est_bytes as f32 / bar_cap as f32 * rect.width()).max(0.0);
            let mut x = rect.left();
            for (w, col) in [(w_tex, p.kind_model), (w_geo, p.kind_image), (w_rt, p.kind_shape)] {
                let x_end = (x + w).min(rect.right());
                if x_end > x + 0.5 {
                    ui.painter().rect_filled(Rect::from_min_max(pos2(x, rect.top() + 1.0), pos2(x_end, rect.bottom() - 1.0)), CornerRadius::ZERO, col);
                }
                x = x_end;
            }
            if mem.budget_bytes > 0 {
                let bx = rect.left() + (mem.budget_bytes as f32 / bar_cap as f32).clamp(0.0, 1.0) * rect.width();
                ui.painter().line_segment([pos2(bx, rect.top()), pos2(bx, rect.bottom())], Stroke::new(2.0_f32, p.warn));
            }
            resp.on_hover_text(tf(
                "Textures: {0}, Geometry: {1}, Estimated RT/CSM/Terrain: {2}. Yellow line marks the model memory budget.",
                &[&fmt_gb(mem.textures_bytes as u64), &fmt_gb(mem.geometry_bytes as u64), &fmt_gb(rt_est_bytes)],
            ));

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (lbl, val, col) in [
                    ("T", mem.textures_bytes as u64, p.kind_model),
                    ("G", mem.geometry_bytes as u64, p.kind_image),
                    ("R", rt_est_bytes, p.kind_shape),
                ] {
                    let (dr, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                    ui.painter().rect_filled(dr, CornerRadius::same(3), col);
                    ui.label(RichText::new(format!("{lbl} {}", fmt_gb_short(val))).font(FontId::monospace(10.0)).color(p.text_dim))
                        .on_hover_text(tf(
                            "Textures: {0}, Geometry: {1}, Estimated RT/CSM/Terrain: {2}. Yellow line marks the model memory budget.",
                            &[&fmt_gb(mem.textures_bytes as u64), &fmt_gb(mem.geometry_bytes as u64), &fmt_gb(rt_est_bytes)],
                        ));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ev_col = if mem.evictions_total > 0 { p.error } else { p.ok };
                    ui.label(RichText::new(tf("Evict: {0}", &[&mem.evictions_total.to_string()])).font(FontId::monospace(10.0)).color(ev_col))
                        .on_hover_text(t("Total models evicted from VRAM since start because usage exceeded the budget."));
                });
            });
        });

        ui.add_space(5.0);

        // OBJECTS SECTION (Visible vs Hidden funnel).
        let drawn_total = c.drawn_meshes + c.drawn_impostors + c.drawn_proxies + c.drawn_boxes;
        let culled_total = c.culled_range + c.culled_frustum + c.culled_small + c.occluded_terrain + c.occluded_objects + c.hidden_manual;
        let total = c.total_objects.max(drawn_total + culled_total);
        let obj_badge = format!("{} / {}", fmt_int(drawn_total), fmt_int(total));
        theme::section_badge(ui, &icons::with(icons::CUBE, &t("Objects")), true, Some((&obj_badge, p.text)), |ui| {
            let denom = total.max(1) as f32;
            let occ = c.occluded_terrain + c.occluded_objects;
            let fru = c.culled_frustum + c.culled_small;
            let rng = c.culled_range + c.hidden_manual;

            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
            let cr = CornerRadius::same(2);
            ui.painter().rect_filled(rect, cr, p.field);
            let mut x = rect.left();
            for (cnt, col) in [
                (drawn_total, p.ok),
                (occ, p.warn),
                (fru, Color32::from_rgb(74, 85, 104)),
                (rng, Color32::from_rgb(45, 49, 56)),
            ] {
                let w = (cnt as f32 / denom) * rect.width();
                if w > 0.5 {
                    let x_end = (x + w).min(rect.right());
                    ui.painter().rect_filled(Rect::from_min_max(pos2(x, rect.top()), pos2(x_end, rect.bottom())), CornerRadius::ZERO, col);
                    x = x_end;
                }
            }
            let vis_pct = drawn_total as f32 / denom * 100.0;
            let hid_pct = (100.0 - vis_pct).max(0.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tf("Visible: {0}%", &[&format!("{vis_pct:.1}")])).font(FontId::monospace(11.0)).color(p.ok));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(tf("Hidden: {0}%", &[&format!("{hid_pct:.1}")])).font(FontId::monospace(11.0)).color(p.text_dim));
                });
            });

            ui.add_space(3.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Drawn on screen")).small().strong().color(p.ok));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(fmt_int(drawn_total)).font(FontId::monospace(11.5)).color(p.ok));
                });
            });
            let mesh_tip = format!("L0: {}  |  L1: {}  |  L2+: {}", fmt_int(c.lod0), fmt_int(c.lod1), fmt_int(c.lod2_plus));
            stat_row(ui, true, &t("3D models"), fmt_int(c.drawn_meshes), p.text_bright, Some(&mesh_tip));
            stat_row(ui, false, &t("LOD 0 / 1 / 2+"), format!("{} / {} / {}", fmt_compact(c.lod0 as u64), fmt_compact(c.lod1 as u64), fmt_compact(c.lod2_plus as u64)), p.text_dim, Some(&mesh_tip));
            stat_row(ui, true, &t("Impostors (billboards)"), fmt_int(c.drawn_impostors), p.text, Some(&t("Distant trees rendered as flat billboard images.")));
            stat_row(ui, false, &t("Proxies (interiors)"), fmt_int(c.drawn_proxies), p.text, Some(&t("Interior and attached sub-models inside buildings.")));
            stat_row(ui, true, &t("Placeholders (loading)"), fmt_int(c.drawn_boxes), if c.drawn_boxes > 0 { p.warn } else { p.text_dim }, Some(&t("Models still loading from disk, drawn as boxes.")));
            stat_row(ui, false, &t("Grass (clutter)"), fmt_int(c.drawn_clutter), p.text, Some(&t("Ground clutter instances placed around the camera.")));

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Hidden (not sent to GPU)")).small().strong().color(p.text_dim));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(fmt_int(culled_total)).font(FontId::monospace(11.5)).color(p.text_dim));
                });
            });
            stat_row(ui, true, &t("Out of draw distance"), fmt_int(c.culled_range), p.text_dim, None);
            stat_row(ui, false, &t("Outside camera frustum"), fmt_int(c.culled_frustum), p.text_dim, None);
            stat_row(ui, true, &t("Too small on screen"), fmt_int(c.culled_small), p.text_dim, None);
            stat_row(ui, false, &t("Occluded by terrain"), fmt_int(c.occluded_terrain), if c.occluded_terrain > 0 { p.warn } else { p.text_dim }, None);
            stat_row(ui, true, &t("Occluded by buildings"), fmt_int(c.occluded_objects), if c.occluded_objects > 0 { p.warn } else { p.text_dim }, None);
            stat_row(ui, false, &t("Hidden manually / layer"), fmt_int(c.hidden_manual), p.text_dim, None);
        });

        ui.add_space(4.0);

        // RENDER & GPU SECTION.
        let total_dc = stats.draw_calls + stats.shadow_draw_calls;
        let dc_badge = format!("{} DC", fmt_int(total_dc as usize));
        let dc_col = if total_dc > 3500 { p.warn } else { p.text };
        theme::section_badge(ui, &icons::with(icons::STACK, &t("Render & GPU")), true, Some((&dc_badge, dc_col)), |ui| {
            ui.columns(2, |cols| {
                mini_card(
                    &mut cols[0],
                    &t("Draw calls"),
                    &fmt_int(total_dc as usize),
                    &format!("3D:{} CSM:{}", fmt_compact(stats.draw_calls as u64), fmt_compact(stats.shadow_draw_calls as u64)),
                    dc_col,
                    &tf("Terrain: {0}, Roads: {1}, Shadows: {2}", &[&stats.terrain_draw_calls.to_string(), &stats.road_draw_calls.to_string(), &stats.shadow_draw_calls.to_string()]),
                );
                let total_tris = stats.triangles + stats.shadow_triangles;
                mini_card(
                    &mut cols[1],
                    &t("Triangles"),
                    &fmt_compact(total_tris),
                    &format!("3D:{} CSM:{}", fmt_compact(stats.triangles), fmt_compact(stats.shadow_triangles)),
                    p.text_bright,
                    &tf("Main pass: {0} triangles, Shadow cascades: {1} triangles.", &[&fmt_u64(stats.triangles), &fmt_u64(stats.shadow_triangles)]),
                );
            });
            ui.add_space(4.0);
            ui.columns(2, |cols| {
                mini_card(
                    &mut cols[0],
                    &t("Loaded on GPU"),
                    &fmt_int(mem.model_count),
                    &tf("{0} textures", &[&fmt_int(mem.texture_count)]),
                    p.text_bright,
                    &t("Model LODs and shared textures currently resident in VRAM."),
                );
                mini_card(
                    &mut cols[1],
                    &t("Loading queue"),
                    &fmt_int(pending),
                    &format!("Occ:{} ({}kT)", c.occluders, c.occluder_tris / 1000),
                    if pending > 0 { p.warn } else { p.ok },
                    &tf("Models waiting to load: {0}. CPU occluders rasterized: {1} ({2} triangles).", &[&pending.to_string(), &c.occluders.to_string(), &c.occluder_tris.to_string()]),
                );
            });
        });

        ui.add_space(4.0);

        // CPU PREPARE BREAKDOWN (collapsed by default).
        let cpu_badge = format!("{:.1} ms", tm.total_ms);
        theme::section_badge(ui, &icons::with(icons::CPU, &t("CPU prepare breakdown")), false, Some((&cpu_badge, ms_color(tm.total_ms * 2.0))), |ui| {
            let max_stage = tm.frustum_ms.max(tm.occlusion_ms).max(tm.clutter_ms).max(tm.pack_ms).max(1.0);
            timing_bar(ui, &t("Spatial + Frustum"), tm.frustum_ms, max_stage, p.kind_model);
            timing_bar(ui, &t("Occlusion (Terrain + Objects)"), tm.occlusion_ms, max_stage, p.error);
            timing_bar(ui, &t("Grass (clutter + grid)"), tm.clutter_ms, max_stage, p.warn);
            timing_bar(ui, &t("Pack & upload prep"), tm.pack_ms, max_stage, p.kind_image);
        });
    });

    if !app.perf_state.paused {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
}
