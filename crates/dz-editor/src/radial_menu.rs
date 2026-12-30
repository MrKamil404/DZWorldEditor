//! Radial context menu for the 3D / top viewport.
//!
//! Renders an animated ring of iconographic slices around the right-click point, with nested
//! submenus: Variants (with 3D thumbnails, NoLC twin, random mix & pagination), Edit (align,
//! duplicate, reset tilt & scale, move to layer, delete), Ground (level & paint under selection),
//! Create (prefab, preset, forest), Model (eyedropper, browser, select same), and Place/Spot.
use crate::i18n::{t, tf};
use crate::icons;
use crate::models::Thumbnails;
use crate::theme;
use dz_core::model_info::{ModelVariant, VariantKind};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, TextureId, Vec2};
use std::f32::consts::{FRAC_PI_2, TAU};

/// Maximum number of variant tiles shown in one ring before paginating (leaving room for Random + Next page).
const VARIANTS_PER_PAGE: usize = 6;
/// Maximum number of object layers shown per page in the Layer submenu.
const LAYERS_PER_PAGE: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RadialSubmenu {
    #[default]
    Root,
    Create,
    Edit,
    Layer { page: usize },
    Ground,
    Model,
    Spot,
    Variants { page: usize },
}

impl RadialSubmenu {
    fn parent(self) -> Self {
        match self {
            Self::Layer { .. } => Self::Edit,
            _ => Self::Root,
        }
    }

    fn level_key(self) -> u8 {
        match self {
            Self::Root => 0,
            Self::Create => 1,
            Self::Edit => 2,
            Self::Ground => 3,
            Self::Model => 4,
            Self::Spot => 5,
            Self::Layer { page } => 20 + (page as u8),
            Self::Variants { page } => 80 + (page as u8),
        }
    }
}

/// Persistent state for the viewport radial menu (stored on `App`).
#[derive(Default)]
pub struct RadialState {
    pub open: bool,
    pub center: Pos2,
    pub submenu: RadialSubmenu,
    pub opened_at: f64,
    pub level_at: f64,
    /// Cached sibling variants for the selected model when the menu opened.
    pub variants: Vec<ModelVariant>,
    pub selected_model: Option<String>,
    pub target_ground: Option<[f32; 3]>,
    pub game_pick: Option<(u32, String, bool)>,
    pub areas: usize,
    pub can_place_model: bool,
    pub can_paste: bool,
    pub ground_locked: bool,
    /// Available non-deleted object layers `(id, name)` and the layer of the first selected object.
    pub layers: Vec<(u16, String)>,
    pub current_layer: Option<u16>,
}

/// Snapshot of context passed when opening the radial menu.
pub struct RadialContext {
    pub selected_model: Option<String>,
    pub variants: Vec<ModelVariant>,
    pub target_ground: Option<[f32; 3]>,
    pub game_pick: Option<(u32, String, bool)>,
    pub areas: usize,
    pub can_place_model: bool,
    pub can_paste: bool,
    pub ground_locked: bool,
    pub layers: Vec<(u16, String)>,
    pub current_layer: Option<u16>,
}

impl RadialState {
    pub fn close(&mut self) {
        self.open = false;
        self.submenu = RadialSubmenu::Root;
        self.variants.clear();
        self.layers.clear();
    }

    pub fn open_at(&mut self, center: Pos2, now: f64, c: RadialContext) {
        self.open = true;
        self.center = center;
        self.submenu = RadialSubmenu::Root;
        self.opened_at = now;
        self.level_at = now;
        self.selected_model = c.selected_model;
        self.variants = c.variants;
        self.target_ground = c.target_ground;
        self.game_pick = c.game_pick;
        self.areas = c.areas;
        self.can_place_model = c.can_place_model;
        self.can_paste = c.can_paste;
        self.ground_locked = c.ground_locked;
        self.layers = c.layers;
        self.current_layer = c.current_layer;
    }
}

/// Action chosen by the user from the radial menu.
pub enum RadialAction {
    ReplaceVariant(String),
    ReplaceRandomVariant(Vec<String>),
    CreatePrefab,
    CreatePreset,
    CreateForestPreset,
    ShowInBrowser(String),
    PickModel(String),
    SelectSameModel(String),
    AlignToGround,
    Duplicate,
    ResetTiltAndScale,
    MoveToLayer(u16),
    DeleteSelection,
    LevelGroundUnder,
    PaintSurfaceUnder,
    SetPlayerStart([f32; 3]),
    PlaceSelectedModel([f32; 3]),
    PasteHere([f32; 3]),
    MoveCamera([f32; 3]),
    HideGameObject(u32, bool),
    SelectInside(bool),
}

enum SliceIcon {
    Phosphor(&'static str),
    /// Custom vector glyph: an intact/broken fence split with a crack line.
    VariantGlyph,
    /// 3D thumbnail texture (or `None` while loading asynchronously).
    Thumb(Option<TextureId>),
}

enum SliceOutcome {
    Action(RadialAction),
    Enter(RadialSubmenu),
}

struct Slice {
    label: String,
    detail: Option<String>,
    icon: SliceIcon,
    enabled: bool,
    has_submenu: bool,
    danger: bool,
    outcome: SliceOutcome,
}

impl Slice {
    fn action(label: String, detail: Option<String>, icon: SliceIcon, enabled: bool, act: RadialAction) -> Self {
        Self { label, detail, icon, enabled, has_submenu: false, danger: false, outcome: SliceOutcome::Action(act) }
    }

    fn submenu(label: String, detail: Option<String>, icon: SliceIcon, target: RadialSubmenu) -> Self {
        Self { label, detail, icon, enabled: true, has_submenu: true, danger: false, outcome: SliceOutcome::Enter(target) }
    }
}

/// Renders the radial menu if open, returning an action once the user picks one.
pub fn show(
    ctx: &egui::Context,
    viewport_rect: Rect,
    state: &mut RadialState,
    thumbs: &mut Thumbnails,
    user_scale: f32,
) -> Option<RadialAction> {
    if !state.open {
        return None;
    }

    let now = ctx.input(|i| i.time);
    let shift = ctx.input(|i| i.modifiers.shift);

    // Build slices for the active level.
    let is_variants = matches!(state.submenu, RadialSubmenu::Variants { .. });
    let slices = build_slices(state, thumbs, shift);
    if slices.is_empty() {
        state.close();
        return None;
    }

    // Ring dimensions (larger when showing 3D thumbnails).
    let (r_hub, r_in, r_out) = if is_variants {
        (42.0_f32, 48.0_f32, 168.0_f32)
    } else {
        (36.0_f32, 42.0_f32, 126.0_f32)
    };

    let user_scale = user_scale.clamp(0.7, 1.5);

    // Keep the whole ring and the detail pill below it inside the viewport.
    let margin_x = r_out * user_scale + 24.0;
    let margin_top = r_out * user_scale + 24.0;
    let margin_bottom = (r_out + 44.0) * user_scale;
    let center = pos2(
        state.center.x.clamp(viewport_rect.left() + margin_x, (viewport_rect.right() - margin_x).max(viewport_rect.left() + margin_x)),
        state.center.y.clamp(viewport_rect.top() + margin_top, (viewport_rect.bottom() - margin_bottom).max(viewport_rect.top() + margin_top)),
    );

    // Lightweight animations: ease-out cubic open + submenu transition.
    let open_raw = ((now - state.opened_at) / 0.13).clamp(0.0, 1.0) as f32;
    let level_raw = ((now - state.level_at) / 0.11).clamp(0.0, 1.0) as f32;
    let open_t = 1.0 - (1.0 - open_raw).powi(3);
    let level_t = 1.0 - (1.0 - level_raw).powi(3);
    if open_raw < 1.0 || level_raw < 1.0 {
        ctx.request_repaint();
    }
    let scale = (0.80 + 0.20 * open_t) * (0.90 + 0.10 * level_t) * user_scale;
    let alpha = open_t * level_t;

    // Keyboard shortcuts: Esc closes, Backspace goes up one level.
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.close();
        return None;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Backspace)) && state.submenu != RadialSubmenu::Root {
        state.submenu = state.submenu.parent();
        state.level_at = now;
        ctx.request_repaint();
        return None;
    }

    // Mouse wheel pages through Variants or Layer submenus when there are multiple pages.
    let scroll_y = ctx.input(|i| i.raw_scroll_delta.y);
    if scroll_y.abs() > 1.0 {
        match state.submenu {
            RadialSubmenu::Variants { page } => {
                let total_pages = state.variants.len().div_ceil(VARIANTS_PER_PAGE).max(1);
                if total_pages > 1 {
                    let next = if scroll_y < 0.0 { (page + 1) % total_pages } else { (page + total_pages - 1) % total_pages };
                    state.submenu = RadialSubmenu::Variants { page: next };
                    state.level_at = now;
                    ctx.request_repaint();
                }
            }
            RadialSubmenu::Layer { page } => {
                let total_pages = state.layers.len().div_ceil(LAYERS_PER_PAGE).max(1);
                if total_pages > 1 {
                    let next = if scroll_y < 0.0 { (page + 1) % total_pages } else { (page + total_pages - 1) % total_pages };
                    state.submenu = RadialSubmenu::Layer { page: next };
                    state.level_at = now;
                    ctx.request_repaint();
                }
            }
            _ => {}
        }
    }

    let mut chosen_action: Option<RadialAction> = None;
    let mut next_submenu: Option<RadialSubmenu> = None;
    let mut should_close = false;

    let area_id = Id::new("viewport_radial_menu");
    let level_key = state.submenu.level_key();

    egui::Area::new(area_id)
        .order(egui::Order::Foreground)
        .fixed_pos(viewport_rect.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(viewport_rect.size(), Sense::click());
            let painter = ui.painter_at(rect);
            let pal = theme::pal();

            let pointer = ctx.pointer_hover_pos();
            let delta = pointer.map(|p| p - center);
            let dist = delta.map(|d| d.length()).unwrap_or(f32::INFINITY);
            let angle = delta.map(|d| d.y.atan2(d.x));

            let n = slices.len();
            let step = TAU / n as f32;
            let start_base = -FRAC_PI_2 - step * 0.5;

            let hub_hovered = dist <= r_hub * scale;
            let hovered_idx = if dist >= r_in * scale * 0.92 && dist <= (r_out + 24.0) * scale {
                angle.map(|a| {
                    let mut rel = (a - start_base) % TAU;
                    if rel < 0.0 {
                        rel += TAU;
                    }
                    ((rel / step).floor() as usize).min(n - 1)
                })
            } else {
                None
            };

            // Draw each ring sector with its own soft drop shadow so gaps stay clean and transparent.
            let mut hovered_detail: Option<String> = None;
            let shadow_col = Color32::from_black_alpha((alpha * if pal.dark { 90.0 } else { 45.0 }) as u8);
            for (i, slice) in slices.iter().enumerate() {
                let is_hovered = hovered_idx == Some(i) && slice.enabled;
                let hover_t = ctx.animate_bool_with_time(area_id.with(("slice", level_key, i)), is_hovered, 0.09);

                let a0 = start_base + i as f32 * step;
                let a1 = a0 + step;
                let a_mid = (a0 + a1) * 0.5;

                // Slight outward push on hover.
                let push = 7.0 * hover_t * scale;
                let offset = Vec2::angled(a_mid) * push;
                let sc = center + offset;

                let ri = r_in * scale;
                let ro = (r_out + 2.0 * hover_t) * scale;

                // Angular gap between slices (skip gap if only 1 slice).
                let (ga_in, ga_out) = if n > 1 {
                    let gap_px = 3.2 * scale;
                    ((gap_px / ri.max(1.0)).min(step * 0.2), (gap_px / ro.max(1.0)).min(step * 0.2))
                } else {
                    (0.0, 0.0)
                };

                draw_ring_sector(
                    &painter,
                    sc + vec2(0.0, 3.0 * scale),
                    ri,
                    ro,
                    a0 + ga_in,
                    a1 - ga_in,
                    a0 + ga_out,
                    a1 - ga_out,
                    shadow_col,
                    Stroke::NONE,
                );

                let accent_col = if slice.danger { pal.danger } else { pal.accent };
                let hover_bg = if slice.danger {
                    lerp_color(pal.card, pal.danger, 0.28)
                } else {
                    pal.accent_soft
                };
                let base_fill = if !slice.enabled {
                    mul_alpha(pal.panel, alpha * 0.72)
                } else {
                    let bg = lerp_color(pal.card, hover_bg, hover_t * 0.85);
                    mul_alpha(bg, alpha * (0.93 + 0.05 * hover_t))
                };
                let edge_col = if !slice.enabled {
                    mul_alpha(pal.border, alpha * 0.5)
                } else {
                    mul_alpha(lerp_color(pal.border, accent_col, hover_t), alpha * (0.85 + 0.15 * hover_t))
                };

                draw_ring_sector(
                    &painter,
                    sc,
                    ri,
                    ro,
                    a0 + ga_in,
                    a1 - ga_in,
                    a0 + ga_out,
                    a1 - ga_out,
                    base_fill,
                    Stroke::new(1.0_f32 + 0.8_f32 * hover_t, edge_col),
                );

                // Submenu outer arc indicator.
                if slice.has_submenu && slice.enabled {
                    let ind_col = mul_alpha(lerp_color(pal.text_dim, pal.accent, hover_t), alpha);
                    let ind_span = (step * 0.22).min(0.28);
                    draw_arc(&painter, sc, ro - 4.5 * scale, a_mid - ind_span, a_mid + ind_span, Stroke::new(2.2_f32, ind_col));
                }

                // Position content along the sector bisector.
                let mid_r = (ri + ro) * 0.5;
                let content_center = sc + Vec2::angled(a_mid) * mid_r;
                let fg = if !slice.enabled {
                    mul_alpha(pal.disabled, alpha)
                } else if slice.danger {
                    mul_alpha(lerp_color(pal.danger, pal.text_bright, hover_t * 0.35), alpha)
                } else {
                    mul_alpha(lerp_color(pal.text, pal.text_bright, hover_t), alpha)
                };

                match &slice.icon {
                    SliceIcon::Phosphor(glyph) => {
                        let icon_pos = content_center - vec2(0.0, 8.0 * scale);
                        let icon_size = (20.0 + 2.0 * hover_t) * scale;
                        painter.text(icon_pos, Align2::CENTER_CENTER, *glyph, FontId::proportional(icon_size), fg);
                        let label_pos = content_center + vec2(0.0, 12.0 * scale);
                        let label_col = if !slice.enabled {
                            mul_alpha(pal.disabled, alpha)
                        } else if slice.danger {
                            mul_alpha(lerp_color(pal.danger, pal.text_bright, hover_t * 0.35), alpha)
                        } else {
                            mul_alpha(lerp_color(pal.text_dim, pal.text_bright, hover_t), alpha)
                        };
                        painter.text(label_pos, Align2::CENTER_CENTER, &slice.label, FontId::proportional(11.0 * scale), label_col);
                    }
                    SliceIcon::VariantGlyph => {
                        let icon_size = (22.0 + 2.0 * hover_t) * scale;
                        let icon_rect = Rect::from_center_size(content_center - vec2(0.0, 8.0 * scale), vec2(icon_size, icon_size));
                        let hot = lerp_color(pal.tool_hot, Color32::from_rgb(255, 224, 150), hover_t);
                        draw_variant_glyph(&painter, icon_rect, fg, mul_alpha(hot, alpha));
                        let label_pos = content_center + vec2(0.0, 13.0 * scale);
                        let label_col = mul_alpha(lerp_color(pal.text_dim, pal.text_bright, hover_t), alpha);
                        painter.text(label_pos, Align2::CENTER_CENTER, &slice.label, FontId::proportional(11.0 * scale), label_col);
                    }
                    SliceIcon::Thumb(tex) => {
                        let thumb_sz = (52.0 + 4.0 * hover_t) * scale;
                        let thumb_rect = Rect::from_center_size(content_center - vec2(0.0, 8.0 * scale), vec2(thumb_sz, thumb_sz));
                        painter.rect_filled(thumb_rect, CornerRadius::same(6), mul_alpha(pal.well, alpha));
                        if let Some(tid) = tex {
                            painter.image(
                                *tid,
                                thumb_rect.shrink(2.0),
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::from_white_alpha((255.0 * alpha) as u8),
                            );
                        } else {
                            painter.text(thumb_rect.center(), Align2::CENTER_CENTER, icons::CUBE, FontId::proportional(18.0 * scale), mul_alpha(pal.text_dim, alpha * 0.7));
                            ctx.request_repaint();
                        }
                        painter.rect_stroke(
                            thumb_rect,
                            CornerRadius::same(6),
                            Stroke::new(1.0_f32 + 0.6_f32 * hover_t, mul_alpha(lerp_color(pal.outline, pal.accent, hover_t), alpha)),
                            egui::StrokeKind::Inside,
                        );
                        let label_pos = content_center + vec2(0.0, (thumb_sz * 0.5) + 4.0 * scale);
                        let label_col = mul_alpha(lerp_color(pal.text, pal.text_bright, hover_t), alpha);
                        painter.text(label_pos, Align2::CENTER_CENTER, &slice.label, FontId::proportional(10.5 * scale), label_col);
                    }
                }

                if is_hovered {
                    hovered_detail = slice.detail.clone();
                }
            }

            // Center hub (Cancel on Root, Back on submenus).
            let hub_hover_t = ctx.animate_bool_with_time(area_id.with(("hub", level_key)), hub_hovered, 0.09);
            let hub_r = r_hub * scale;
            let hub_fill = mul_alpha(lerp_color(pal.panel, pal.hover, hub_hover_t), alpha * 0.96);
            let hub_edge = mul_alpha(lerp_color(pal.border, pal.accent, hub_hover_t), alpha);
            painter.circle_filled(center, hub_r, hub_fill);
            painter.circle_stroke(center, hub_r, Stroke::new(1.2_f32, hub_edge));

            // Direction indicator arc on the hub rim pointing towards the cursor.
            if let Some(a) = angle {
                if dist > hub_r {
                    draw_arc(&painter, center, hub_r - 2.0, a - 0.24, a + 0.24, Stroke::new(2.5_f32, mul_alpha(pal.accent, alpha)));
                }
            }

            match state.submenu {
                RadialSubmenu::Root => {
                    let fg = mul_alpha(lerp_color(pal.text_dim, pal.text_bright, hub_hover_t), alpha);
                    painter.text(center, Align2::CENTER_CENTER, icons::X, FontId::proportional(15.0 * scale), fg);
                }
                RadialSubmenu::Variants { page } => {
                    let fg = mul_alpha(lerp_color(pal.text, pal.text_bright, hub_hover_t), alpha);
                    let total_pages = state.variants.len().div_ceil(VARIANTS_PER_PAGE).max(1);
                    painter.text(center - vec2(0.0, 7.0 * scale), Align2::CENTER_CENTER, icons::ARROW_LEFT, FontId::proportional(15.0 * scale), fg);
                    let sub = if total_pages > 1 { format!("{}/{}", page + 1, total_pages) } else { t("Back") };
                    painter.text(center + vec2(0.0, 10.0 * scale), Align2::CENTER_CENTER, sub, FontId::proportional(10.0 * scale), mul_alpha(pal.text_dim, alpha));
                }
                RadialSubmenu::Layer { page } => {
                    let fg = mul_alpha(lerp_color(pal.text, pal.text_bright, hub_hover_t), alpha);
                    let total_pages = state.layers.len().div_ceil(LAYERS_PER_PAGE).max(1);
                    painter.text(center - vec2(0.0, 7.0 * scale), Align2::CENTER_CENTER, icons::ARROW_LEFT, FontId::proportional(15.0 * scale), fg);
                    let sub = if total_pages > 1 { format!("{}/{}", page + 1, total_pages) } else { t("Back") };
                    painter.text(center + vec2(0.0, 10.0 * scale), Align2::CENTER_CENTER, sub, FontId::proportional(10.0 * scale), mul_alpha(pal.text_dim, alpha));
                }
                _ => {
                    let fg = mul_alpha(lerp_color(pal.text, pal.text_bright, hub_hover_t), alpha);
                    painter.text(center - vec2(0.0, 6.0 * scale), Align2::CENTER_CENTER, icons::ARROW_LEFT, FontId::proportional(15.0 * scale), fg);
                    painter.text(center + vec2(0.0, 10.0 * scale), Align2::CENTER_CENTER, t("Back"), FontId::proportional(10.0 * scale), mul_alpha(pal.text_dim, alpha));
                }
            }

            // Detail pill below the ring (shows full filename or description of the hovered slice).
            let pill_text = hovered_detail.or_else(|| {
                if is_variants {
                    state.selected_model.as_ref().map(|m| file_stem(m).to_string())
                } else {
                    None
                }
            });
            if let Some(txt) = pill_text {
                let pill_y = center.y + (r_out + 24.0) * scale;
                let galley = painter.layout_no_wrap(txt, FontId::proportional(11.5), mul_alpha(pal.text_bright, alpha));
                let pad = vec2(10.0, 4.0);
                let pill_rect = Rect::from_center_size(pos2(center.x, pill_y), galley.size() + pad * 2.0);
                painter.rect_filled(pill_rect, CornerRadius::same(6), mul_alpha(pal.panel, alpha * 0.94));
                painter.rect_stroke(pill_rect, CornerRadius::same(6), Stroke::new(1.0_f32, mul_alpha(pal.border, alpha * 0.85)), egui::StrokeKind::Inside);
                painter.galley(pill_rect.min + pad, galley, Color32::WHITE);
            }

            // Handle clicks (left click picks slice / enters submenu; right click goes back or closes).
            if resp.clicked() {
                if hub_hovered {
                    if state.submenu == RadialSubmenu::Root {
                        should_close = true;
                    } else {
                        next_submenu = Some(state.submenu.parent());
                    }
                } else if let Some(idx) = hovered_idx {
                    if let Some(slice) = slices.into_iter().nth(idx) {
                        if slice.enabled {
                            match slice.outcome {
                                SliceOutcome::Action(act) => {
                                    chosen_action = Some(act);
                                    should_close = true;
                                }
                                SliceOutcome::Enter(sub) => {
                                    next_submenu = Some(sub);
                                }
                            }
                        }
                    }
                } else {
                    should_close = true;
                }
            } else if resp.secondary_clicked() {
                if state.submenu == RadialSubmenu::Root {
                    should_close = true;
                } else {
                    next_submenu = Some(state.submenu.parent());
                }
            }
        });

    if let Some(sub) = next_submenu {
        state.submenu = sub;
        state.level_at = now;
        ctx.request_repaint();
    }
    if should_close {
        state.close();
    }
    chosen_action
}

fn build_slices(state: &RadialState, thumbs: &mut Thumbnails, shift: bool) -> Vec<Slice> {
    match state.submenu {
        RadialSubmenu::Root => {
            let mut out = Vec::new();
            if let Some((id, model, hidden)) = &state.game_pick {
                let (icon, label) = if *hidden { (icons::EYE, t("Show")) } else { (icons::EYE_SLASH, t("Hide")) };
                out.push(Slice::action(label, Some(file_stem(model).to_string()), SliceIcon::Phosphor(icon), true, RadialAction::HideGameObject(*id, !*hidden)));
            }
            if state.areas > 0 {
                out.push(Slice::action(t("Select inside"), Some(t("Select objects inside")), SliceIcon::Phosphor(icons::SELECTION_ALL), true, RadialAction::SelectInside(shift)));
            }
            if state.selected_model.is_some() {
                if !state.variants.is_empty() {
                    out.push(Slice::submenu(
                        tf("Variants ({0})", &[&state.variants.len().to_string()]),
                        Some(t("Replace with a variant of this object")),
                        SliceIcon::VariantGlyph,
                        RadialSubmenu::Variants { page: 0 },
                    ));
                }
                out.push(Slice::submenu(
                    t("Edit"),
                    Some(t("Align, duplicate, reset, move to layer or delete")),
                    SliceIcon::Phosphor(icons::PENCIL_SIMPLE),
                    RadialSubmenu::Edit,
                ));
                if !state.ground_locked {
                    out.push(Slice::submenu(
                        t("Ground"),
                        Some(t("Level terrain or paint surface under selection")),
                        SliceIcon::Phosphor(icons::MOUNTAINS),
                        RadialSubmenu::Ground,
                    ));
                }
                out.push(Slice::submenu(
                    t("Create"),
                    Some(t("Create prefab, preset or forest preset")),
                    SliceIcon::Phosphor(icons::PLUS_CIRCLE),
                    RadialSubmenu::Create,
                ));
                out.push(Slice::submenu(
                    t("Model"),
                    Some(t("Pick for placing, show in browser or select same")),
                    SliceIcon::Phosphor(icons::CUBE),
                    RadialSubmenu::Model,
                ));
                if state.target_ground.is_some() {
                    out.push(Slice::submenu(
                        t("Spot"),
                        Some(t("Place model, paste here, move camera or set player start")),
                        SliceIcon::Phosphor(icons::MAP_PIN),
                        RadialSubmenu::Spot,
                    ));
                }
            } else if let Some(h) = state.target_ground {
                // Empty ground: 4 direct slices with no unnecessary nesting.
                out.extend(spot_slices(state, h));
            }
            out
        }
        RadialSubmenu::Create => vec![
            Slice::action(t("Prefab"), Some(t("Create prefab from the selection")), SliceIcon::Phosphor(icons::PACKAGE), true, RadialAction::CreatePrefab),
            Slice::action(t("Preset"), Some(t("Create preset from the selection")), SliceIcon::Phosphor(icons::SQUARES_FOUR), true, RadialAction::CreatePreset),
            Slice::action(t("Forest"), Some(t("Create forest preset from the selection")), SliceIcon::Phosphor(icons::TREE_EVERGREEN), true, RadialAction::CreateForestPreset),
        ],
        RadialSubmenu::Edit => {
            let mut out = vec![
                Slice::action(t("Align"), Some(t("Align to the ground")), SliceIcon::Phosphor(icons::ARROW_LINE_DOWN), true, RadialAction::AlignToGround),
                Slice::action(t("Duplicate"), Some(t("Duplicate selection")), SliceIcon::Phosphor(icons::COPY), true, RadialAction::Duplicate),
                Slice::action(t("Reset"), Some(t("Reset tilt and scale")), SliceIcon::Phosphor(icons::ARROW_COUNTER_CLOCKWISE), true, RadialAction::ResetTiltAndScale),
            ];
            if !state.layers.is_empty() {
                out.push(Slice::submenu(t("Layer"), Some(t("Move selection to another layer")), SliceIcon::Phosphor(icons::STACK), RadialSubmenu::Layer { page: 0 }));
            }
            let mut del = Slice::action(t("Delete"), Some(t("Delete selection")), SliceIcon::Phosphor(icons::TRASH), true, RadialAction::DeleteSelection);
            del.danger = true;
            out.push(del);
            out
        }
        RadialSubmenu::Layer { page } => {
            let total = state.layers.len();
            let total_pages = total.div_ceil(LAYERS_PER_PAGE).max(1);
            let page = page.min(total_pages - 1);
            let start = page * LAYERS_PER_PAGE;
            let end = (start + LAYERS_PER_PAGE).min(total);
            let mut out: Vec<Slice> = state.layers[start..end]
                .iter()
                .map(|(id, name)| {
                    let is_cur = state.current_layer == Some(*id);
                    let short = truncate_label(name, 14);
                    let icon = if is_cur { icons::CHECK_CIRCLE } else { icons::STACK };
                    Slice::action(short, Some(name.clone()), SliceIcon::Phosphor(icon), !is_cur, RadialAction::MoveToLayer(*id))
                })
                .collect();
            if total_pages > 1 {
                let next_page = (page + 1) % total_pages;
                out.push(Slice::submenu(
                    t("Next page"),
                    Some(tf("Page {0} of {1}", &[&(next_page + 1).to_string(), &total_pages.to_string()])),
                    SliceIcon::Phosphor(icons::ARROW_RIGHT),
                    RadialSubmenu::Layer { page: next_page },
                ));
            }
            out
        }
        RadialSubmenu::Ground => vec![
            Slice::action(t("Level ground"), Some(t("Level the ground under the selected objects")), SliceIcon::Phosphor(icons::MOUNTAINS), true, RadialAction::LevelGroundUnder),
            Slice::action(t("Paint surface"), Some(t("Paint a surface under the selected objects")), SliceIcon::Phosphor(icons::PAINT_BRUSH), true, RadialAction::PaintSurfaceUnder),
        ],
        RadialSubmenu::Model => {
            let Some(m) = &state.selected_model else { return Vec::new() };
            vec![
                Slice::action(t("Pick model"), Some(t("Use this model for placing")), SliceIcon::Phosphor(icons::EYEDROPPER), true, RadialAction::PickModel(m.clone())),
                Slice::action(t("Browser"), Some(m.clone()), SliceIcon::Phosphor(icons::FOLDER_OPEN), true, RadialAction::ShowInBrowser(m.clone())),
                Slice::action(t("Select same"), Some(t("Select all objects of this model")), SliceIcon::Phosphor(icons::SELECTION_ALL), true, RadialAction::SelectSameModel(m.clone())),
            ]
        }
        RadialSubmenu::Spot => match state.target_ground {
            Some(h) => spot_slices(state, h),
            None => Vec::new(),
        },
        RadialSubmenu::Variants { page } => {
            let total = state.variants.len();
            let total_pages = total.div_ceil(VARIANTS_PER_PAGE).max(1);
            let page = page.min(total_pages - 1);
            let start = page * VARIANTS_PER_PAGE;
            let end = (start + VARIANTS_PER_PAGE).min(total);
            let mut out: Vec<Slice> = state.variants[start..end]
                .iter()
                .map(|v| {
                    let tex = thumbs.get(&v.path).map(|t| t.id());
                    Slice::action(
                        translate_variant_label(v),
                        Some(file_stem(&v.path).to_string()),
                        SliceIcon::Thumb(tex),
                        true,
                        RadialAction::ReplaceVariant(v.path.clone()),
                    )
                })
                .collect();
            // Random variant / mix option (exclude FreeHeight `_nolc` twins from random visual mix).
            let pool: Vec<String> = state.variants.iter().filter(|v| v.kind != VariantKind::FreeHeight).map(|v| v.path.clone()).collect();
            if !pool.is_empty() {
                out.push(Slice::action(
                    t("Random"),
                    Some(t("Replace with a random variant (mixes when several are selected)")),
                    SliceIcon::Phosphor(icons::SHUFFLE),
                    true,
                    RadialAction::ReplaceRandomVariant(pool),
                ));
            }
            if total_pages > 1 {
                let next_page = (page + 1) % total_pages;
                out.push(Slice::submenu(
                    t("Next page"),
                    Some(tf("Page {0} of {1}", &[&(next_page + 1).to_string(), &total_pages.to_string()])),
                    SliceIcon::Phosphor(icons::ARROW_RIGHT),
                    RadialSubmenu::Variants { page: next_page },
                ));
            }
            out
        }
    }
}

fn spot_slices(state: &RadialState, h: [f32; 3]) -> Vec<Slice> {
    vec![
        Slice::action(t("Place model"), Some(t("Place selected model here")), SliceIcon::Phosphor(icons::CUBE), state.can_place_model, RadialAction::PlaceSelectedModel(h)),
        Slice::action(t("Paste here"), Some(t("Paste copied objects here")), SliceIcon::Phosphor(icons::CLIPBOARD_TEXT), state.can_paste, RadialAction::PasteHere(h)),
        Slice::action(t("Camera"), Some(t("Move camera here")), SliceIcon::Phosphor(icons::VIDEO_CAMERA), true, RadialAction::MoveCamera(h)),
        Slice::action(t("Player start"), Some(t("Set player start here")), SliceIcon::Phosphor(icons::MAP_PIN), true, RadialAction::SetPlayerStart(h)),
    ]
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() { format!("{taken}…") } else { taken }
}

fn translate_variant_label(v: &ModelVariant) -> String {
    match (v.kind, v.label.as_str()) {
        (VariantKind::Intact, "Intact") => t("Intact"),
        (VariantKind::Damaged, "Damaged") => t("Damaged"),
        (VariantKind::Damaged, "Crashed") => t("Crashed"),
        (VariantKind::Damaged, "Ruins") => t("Ruins"),
        (VariantKind::Hole, "Hole") => t("Hole"),
        (VariantKind::Part, "Pole") => t("Pole"),
        (VariantKind::Part, "Corner") => t("Corner"),
        (VariantKind::Part, "End") => t("End"),
        (VariantKind::Part, "Slope") => t("Slope"),
        (VariantKind::Part, "Open") => t("Open"),
        (VariantKind::Part, "Left") => t("Left"),
        (VariantKind::Part, "Right") => t("Right"),
        (VariantKind::FreeHeight, "Standard") => t("Standard"),
        _ => v.label.clone(),
    }
}

fn file_stem(path: &str) -> &str {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    name.strip_suffix(".p3d").or_else(|| name.strip_suffix(".P3D")).unwrap_or(name)
}

/// Custom vector icon for object variants: left half intact fence/panel, right half cracked/breached.
fn draw_variant_glyph(painter: &egui::Painter, rect: Rect, fg: Color32, accent: Color32) {
    let at = |x: f32, y: f32| pos2(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let stroke = Stroke::new(1.6_f32, fg);
    // Left intact panel (2 vertical slats + horizontal rails).
    painter.line_segment([at(0.14, 0.22), at(0.14, 0.84)], stroke);
    painter.line_segment([at(0.36, 0.22), at(0.36, 0.84)], stroke);
    painter.line_segment([at(0.08, 0.36), at(0.46, 0.36)], stroke);
    painter.line_segment([at(0.08, 0.68), at(0.46, 0.68)], stroke);
    // Right broken/holed half (slanted & gapped in accent).
    let broken = Stroke::new(1.6_f32, accent);
    painter.line_segment([at(0.60, 0.50), at(0.66, 0.84)], broken);
    painter.line_segment([at(0.84, 0.28), at(0.84, 0.84)], broken);
    painter.line_segment([at(0.56, 0.68), at(0.92, 0.68)], broken);
    // Center crack / split lightning zig-zag.
    painter.add(Shape::line(
        vec![at(0.50, 0.14), at(0.46, 0.40), at(0.54, 0.56), at(0.48, 0.86)],
        Stroke::new(1.3_f32, accent),
    ));
}

/// Draws a smooth ring sector (concave polygon triangulated as a quad strip) plus its outline.
#[allow(clippy::too_many_arguments)]
fn draw_ring_sector(
    painter: &egui::Painter,
    center: Pos2,
    r_in: f32,
    r_out: f32,
    a0_in: f32,
    a1_in: f32,
    a0_out: f32,
    a1_out: f32,
    fill: Color32,
    stroke: Stroke,
) {
    if a1_in <= a0_in || a1_out <= a0_out || r_out <= r_in {
        return;
    }
    let span = (a1_out - a0_out).abs();
    let steps = ((span / 0.07).ceil() as usize).clamp(4, 64);

    let mut mesh = Mesh::default();
    let mut outer_pts = Vec::with_capacity(steps + 1);
    let mut inner_pts = Vec::with_capacity(steps + 1);

    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let ai = a0_in + (a1_in - a0_in) * t;
        let ao = a0_out + (a1_out - a0_out) * t;
        let pi = center + Vec2::angled(ai) * r_in;
        let po = center + Vec2::angled(ao) * r_out;
        inner_pts.push(pi);
        outer_pts.push(po);
        mesh.colored_vertex(pi, fill);
        mesh.colored_vertex(po, fill);
        if i > 0 {
            let base = (i as u32 - 1) * 2;
            mesh.add_triangle(base, base + 1, base + 3);
            mesh.add_triangle(base, base + 3, base + 2);
        }
    }
    painter.add(Shape::mesh(mesh));

    if stroke.width > 0.0 {
        if (a1_out - a0_out).abs() >= TAU - 1e-3 {
            painter.circle_stroke(center, r_out, stroke);
            painter.circle_stroke(center, r_in, stroke);
        } else {
            let mut border = outer_pts;
            border.extend(inner_pts.into_iter().rev());
            painter.add(Shape::closed_line(border, stroke));
        }
    }
}

fn draw_arc(painter: &egui::Painter, center: Pos2, radius: f32, a0: f32, a1: f32, stroke: Stroke) {
    let steps = (((a1 - a0).abs() / 0.08).ceil() as usize).clamp(4, 32);
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            center + Vec2::angled(a0 + (a1 - a0) * t) * radius
        })
        .collect();
    painter.add(Shape::line(pts, stroke));
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()), mix(a.a(), b.a()))
}

fn mul_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * a.clamp(0.0, 1.0)).round() as u8)
}
