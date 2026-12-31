//! Where the panels of the window go. Each panel is a tab, as in Unreal and Workbench: tabs are
//! dragged to another panel, to an edge of one to split it, or out of the window to float, and
//! the default layout can always be brought back. In full screen the panels slide in at the
//! edges instead (tools left, outliner and details right, the rest at the bottom), and a pinned
//! one stays.
use crate::app::{App, BottomTab};
use crate::i18n::t;
use crate::icons;
use crate::theme;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Rect, Sense, Stroke};
use egui_dock::{DockArea, DockState, NodeIndex};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Where a panel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dock {
    Left,
    Right,
    Bottom,
    Window,
    Hidden,
}

/// A panel of the window, shown as a tab. Tabs are dragged by their title to another panel,
/// to an edge of a panel to split it, or out of the window to float.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tab {
    Viewport,
    Tools,
    Outliner,
    Details,
    Content,
    Output,
    Build,
    History,
    Performance,
}

impl Tab {
    pub const ALL: [Tab; 9] = [Tab::Viewport, Tab::Tools, Tab::Outliner, Tab::History, Tab::Performance, Tab::Details, Tab::Content, Tab::Output, Tab::Build];
    pub fn name(self) -> &'static str {
        match self {
            Tab::Viewport => "Viewport",
            Tab::Tools => "Tools",
            Tab::Outliner => "Outliner",
            Tab::Details => "Details",
            Tab::Content => "Content Browser",
            Tab::Output => "Output Log",
            Tab::Build => "Build",
            Tab::History => "History",
            Tab::Performance => "Performance",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Tab::Viewport => icons::MONITOR,
            Tab::Tools => icons::WRENCH,
            Tab::Outliner => icons::TREE_STRUCTURE,
            Tab::Details => icons::LIST_DASHES,
            Tab::Content => icons::SQUARES_FOUR,
            Tab::Output => icons::TERMINAL_WINDOW,
            Tab::Build => icons::HAMMER,
            Tab::History => icons::CLOCK_COUNTER_CLOCKWISE,
            Tab::Performance => icons::GAUGE,
        }
    }
    /// Panels without a project have nothing to show, except the view and the content browser.
    fn needs_project(self) -> bool {
        matches!(self, Tab::Tools | Tab::Outliner | Tab::History | Tab::Performance | Tab::Details)
    }
    fn bottom(self) -> Option<BottomTab> {
        match self {
            Tab::Content => Some(BottomTab::Content),
            Tab::Output => Some(BottomTab::Output),
            Tab::Build => Some(BottomTab::Build),
            _ => None,
        }
    }
    fn of_bottom(b: BottomTab) -> Tab {
        match b {
            BottomTab::Content => Tab::Content,
            BottomTab::Output => Tab::Output,
            BottomTab::Build => Tab::Build,
        }
    }
}

fn default_true() -> bool { true }
fn default_edge_sizes() -> [f32; 3] { [320.0, 340.0, 280.0] }

/// The layout of the window, kept with the settings.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// Where the three panels of older versions went. Read once to lay out the tabs the first
    /// time, and kept so that an older version still finds its panels.
    pub tools: Dock,
    pub scene: Dock,
    pub content: Dock,
    /// Panels kept on screen in full screen: the menu bar, then the panels in `Pane::ALL` order.
    pub pinned: [bool; 4],
    /// Whether hovering the screen edges opens panels automatically in full screen.
    #[serde(default = "default_true")]
    pub edge_hover: bool,
    /// Saved sizes of the full screen edge panels: [left_width, right_width, bottom_height].
    #[serde(default = "default_edge_sizes")]
    pub edge_sizes: [f32; 3],
    /// Bumped by going back to the default layout, so panels forget the sizes they were given.
    pub generation: u32,
    /// The tabs and how they are split. A layout this version cannot read (one saved by a newer
    /// version with tabs it does not know) is dropped for the default one, never the settings.
    #[serde(deserialize_with = "lenient_dock", serialize_with = "save_dock", skip_serializing_if = "Option::is_none")]
    pub dock: Option<DockState<Tab>>,
    /// The History tab was put beside the Outliner once in a layout saved before there was one;
    /// closed after that, it stays closed.
    pub history_added: bool,
    /// The Performance tab was put beside History once in a layout saved before there was one;
    /// closed after that, it stays closed.
    #[serde(default)]
    pub perf_added: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            tools: Dock::Left,
            scene: Dock::Right,
            content: Dock::Bottom,
            pinned: [false; 4],
            edge_hover: true,
            edge_sizes: default_edge_sizes(),
            generation: 0,
            dock: None,
            history_added: false,
            perf_added: false,
        }
    }
}

fn lenient_dock<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<DockState<Tab>>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<DockState<Tab>>(v).ok().filter(valid))
}

/// The layout as saved. Panels and splits not drawn yet have endless rectangles, which JSON
/// writes as null and cannot read back, so those numbers are saved as 0; the rectangles are
/// worked out again when the panels are drawn.
fn save_dock<S: serde::Serializer>(dock: &Option<DockState<Tab>>, s: S) -> Result<S::Ok, S::Error> {
    fn fix(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                if m.contains_key("x") && m.contains_key("y") {
                    for k in ["x", "y"] {
                        if m[k].is_null() { m[k] = 0.0.into(); }
                    }
                }
                m.values_mut().for_each(fix);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(fix),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(dock).map_err(serde::ser::Error::custom)?;
    fix(&mut v);
    v.serialize(s)
}

/// A layout holds the view once and no tab twice.
fn valid(s: &DockState<Tab>) -> bool {
    let mut seen = std::collections::HashSet::new();
    s.iter_all_tabs().all(|(_, t)| seen.insert(*t)) && s.find_main_surface_tab(&Tab::Viewport).is_some()
}

/// The tabs as they are at first: tools on the left, outliner over details on the right, the
/// content browser, log and build under the view. Panels an older version had elsewhere start
/// there.
pub fn default_dock(old: &Layout) -> DockState<Tab> {
    let mut s = DockState::new(vec![Tab::Viewport]);
    let mut bottom = Vec::new();
    let mut windows = Vec::new();
    let tree = s.main_surface_mut();
    let mut centre = NodeIndex::root();
    // `below` tabs stand under the others, or beside them where there is no room for both.
    let mut side = |dock: Dock, first: Vec<Tab>, below: Vec<Tab>| {
        let tabs = [first.clone(), below.clone()].concat();
        let node = match dock {
            Dock::Left => { let [c, n] = tree.split_left(centre, 0.19, first); centre = c; n }
            Dock::Right => { let [c, n] = tree.split_right(centre, 0.74, first); centre = c; n }
            Dock::Bottom => { bottom.extend(tabs); return; }
            Dock::Window => { windows.push(tabs); return; }
            Dock::Hidden => return,
        };
        if !below.is_empty() { tree.split_below(node, 0.42, below); }
    };
    side(old.tools, vec![Tab::Tools], vec![]);
    side(old.scene, vec![Tab::Outliner, Tab::History, Tab::Performance], vec![Tab::Details]);
    side(old.content, vec![Tab::Content, Tab::Output, Tab::Build], vec![]);
    if !bottom.is_empty() { tree.split_below(centre, 0.70, bottom); }
    for w in windows { s.add_window(w); }
    s
}

/// Shows a tab, opening it again next to its usual neighbours if it was closed.
fn show_tab(s: &mut DockState<Tab>, tab: Tab) {
    if let Some(at) = s.find_tab(&tab) {
        s.set_active_tab(at);
        return;
    }
    let neighbours: &[Tab] = match tab {
        Tab::Content | Tab::Output | Tab::Build => &[Tab::Content, Tab::Output, Tab::Build],
        Tab::Outliner => &[Tab::History, Tab::Performance, Tab::Details],
        Tab::History => &[Tab::Outliner, Tab::Performance, Tab::Details],
        Tab::Performance => &[Tab::History, Tab::Outliner, Tab::Details],
        Tab::Details => &[Tab::Outliner, Tab::History, Tab::Performance],
        _ => &[],
    };
    let tree = s.main_surface_mut();
    for n in neighbours {
        if let Some((node, _)) = tree.find_tab(n) {
            tree[node].append_tab(tab);
            return;
        }
    }
    let Some((view, _)) = tree.find_tab(&Tab::Viewport) else { return };
    match tab {
        Tab::Tools => { tree.split_left(view, 0.22, vec![tab]); }
        Tab::Outliner | Tab::History | Tab::Performance | Tab::Details => { tree.split_right(view, 0.72, vec![tab]); }
        _ => { tree.split_below(view, 0.70, vec![tab]); }
    }
}

/// Puts the History tab beside the Outliner of a layout from before there was one, behind the
/// tab that is in front there. Without an Outliner on screen it is left to the Window layout menu.
fn add_history(s: &mut DockState<Tab>) {
    if s.find_tab(&Tab::History).is_some() { return; }
    let Some((surface, node, _)) = s.find_tab(&Tab::Outliner) else { return };
    if let egui_dock::Node::Leaf { tabs, .. } = &mut s[surface][node] { tabs.push(Tab::History); }
}

/// Puts the Performance tab beside History (or Outliner) of a layout from before there was one.
fn add_performance(s: &mut DockState<Tab>) {
    if s.find_tab(&Tab::Performance).is_some() { return; }
    let anchor = s.find_tab(&Tab::History).or_else(|| s.find_tab(&Tab::Outliner));
    let Some((surface, node, pos)) = anchor else { return };
    if let egui_dock::Node::Leaf { tabs, .. } = &mut s[surface][node] {
        let idx = (pos.0 + 1).min(tabs.len());
        tabs.insert(idx, Tab::Performance);
    }
}

/// Brings the History tab to the front, for scripts.
pub fn show_history(app: &mut App) {
    if let Some(s) = &mut app.settings.layout.dock { show_tab(s, Tab::History); }
}

/// Brings the Performance tab to the front, for scripts.
pub fn show_performance(app: &mut App) {
    if let Some(s) = &mut app.settings.layout.dock { show_tab(s, Tab::Performance); }
}

struct Viewer<'a> {
    app: &'a mut App,
    /// Where each tab title was drawn this frame, for the marks drawn over them.
    buttons: Vec<(Tab, Rect)>,
    clicked: Option<Tab>,
}

impl egui_dock::TabViewer for Viewer<'_> {
    type Tab = Tab;

    fn title(&mut self, tab: &mut Tab) -> egui::WidgetText {
        let (icon, name) = match tab {
            // The tools tab is named after the mode it holds the tools of.
            Tab::Tools => crate::panels::MODES.iter().find(|m| m.0 == self.app.mode).map(|m| (m.1, t(m.2))).unwrap_or((tab.icon(), t(tab.name()))),
            _ => (tab.icon(), t(tab.name())),
        };
        let mut text = icons::with(icon, &name);
        if *tab == Tab::Output {
            // Room for the mark of errors and warnings drawn over the title.
            let (errors, warnings) = unseen(self.app);
            if errors + warnings > 0 { text.push_str(&" ".repeat(6 + (errors + warnings).to_string().len() * 2)); }
        }
        text.into()
    }

    fn id(&mut self, tab: &mut Tab) -> egui::Id {
        egui::Id::new(("dock_tab", *tab))
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Tab) {
        tab_ui(self.app, ui, *tab);
    }

    fn closeable(&mut self, tab: &mut Tab) -> bool {
        *tab != Tab::Viewport
    }

    fn allowed_in_windows(&self, tab: &mut Tab) -> bool {
        *tab != Tab::Viewport
    }

    fn on_tab_button(&mut self, tab: &mut Tab, response: &egui::Response) {
        self.buttons.push((*tab, response.rect));
        if response.clicked() || response.drag_started() { self.clicked = Some(*tab); }
    }

    fn scroll_bars(&self, _tab: &Tab) -> [bool; 2] {
        [false, false]
    }

    fn tab_style_override(&self, tab: &Tab, global: &egui_dock::TabStyle) -> Option<egui_dock::TabStyle> {
        // Lists, details and the browser keep a little room from the edge; the view and the
        // tools run their bars from edge to edge.
        let margin = match tab {
            Tab::Viewport | Tab::Tools => return None,
            Tab::Outliner | Tab::History | Tab::Performance => egui::Margin::symmetric(4, 2),
            Tab::Details => egui::Margin::symmetric(6, 4),
            _ => egui::Margin::same(4),
        };
        let mut s = global.clone();
        s.tab_body.inner_margin = margin;
        Some(s)
    }
}

/// Errors and warnings the log took in since it was last on screen.
fn unseen(app: &App) -> (usize, usize) {
    let unseen = &app.log[app.log_seen.min(app.log.len())..];
    (unseen.iter().filter(|l| l.level >= 2).count(), unseen.iter().filter(|l| l.level == 1).count())
}

/// What a tab holds.
fn tab_ui(app: &mut App, ui: &mut egui::Ui, tab: Tab) {
    if tab.needs_project() && app.doc.is_none() {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| ui.label(egui::RichText::new(t("Open or create a project")).color(theme::pal().text_dim)));
        return;
    }
    match tab {
        Tab::Viewport => {
            if app.detached { crate::panels::detached_placeholder(app, ui); } else { crate::viewport::central(app, ui); }
        }
        Tab::Tools => crate::panels::modes_panel(app, ui),
        Tab::Outliner => crate::panels::outliner_tab(app, ui),
        Tab::Details => crate::panels::details_tab(app, ui),
        Tab::History => crate::history_ui::ui(app, ui),
        Tab::Performance => crate::perf_ui::ui(app, ui),
        Tab::Content => crate::panels::content_tab(app, ui),
        Tab::Output => {
            app.log_seen = app.log.len();
            crate::panels::output_log(app, ui);
        }
        Tab::Build => crate::panels::build_tab(app, ui),
    }
}

/// The panels of the window as tabs around the view, in the space the menu, toolbar and status
/// bar leave.
pub fn docked(app: &mut App, ctx: &egui::Context) {
    // A copy, so that the settings saved by a panel while it is drawn still hold the layout.
    let mut state = app.settings.layout.dock.clone().unwrap_or_else(|| default_dock(&app.settings.layout));
    if !app.settings.layout.history_added {
        add_history(&mut state);
        app.settings.layout.history_added = true;
    }
    if !app.settings.layout.perf_added {
        add_performance(&mut state);
        app.settings.layout.perf_added = true;
    }
    // A tab of the bottom asked for elsewhere (a build shows the Build tab) comes to the front.
    let asked = egui::Id::new("dock_bottom_asked");
    if ctx.data(|d| d.get_temp::<BottomTab>(asked)) != Some(app.bottom) {
        show_tab(&mut state, Tab::of_bottom(app.bottom));
        ctx.data_mut(|d| d.insert_temp(asked, app.bottom));
    }
    // The menu of a tab (right click on its title) in the language of the interface.
    state.translations.tab_context_menu.close_button = t("Close");
    state.translations.tab_context_menu.eject_button = t("Float in a window");
    state.translations.leaf.close_button_disabled_tooltip = t("The view cannot be closed.");
    egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::pal().gap).inner_margin(egui::Margin::same(3))).show(ctx, |ui| {
        let generation = app.settings.layout.generation;
        let mut viewer = Viewer { app: &mut *app, buttons: Vec::new(), clicked: None };
        DockArea::new(&mut state)
            .id(egui::Id::new(("dock", generation)))
            .style(theme::dock_style(ui.style()))
            .show_leaf_collapse_buttons(false)
            .show_leaf_close_all_buttons(false)
            .show_close_buttons(false)
            .show_inside(ui, &mut viewer);
        let Viewer { buttons, clicked, .. } = viewer;
        if let Some(b) = clicked.and_then(Tab::bottom) {
            app.bottom = b;
            ui.ctx().data_mut(|d| d.insert_temp(asked, b));
        }
        decorate(app, ui, &state, &buttons);
    });
    // Saved once a drag of a tab or a splitter is over.
    if !ctx.input(|i| i.pointer.any_down()) {
        let now = shape_of(&state);
        let key = egui::Id::new("dock_saved");
        let before = ctx.data(|d| d.get_temp::<std::sync::Arc<String>>(key));
        if before.as_deref() != Some(&now) {
            ctx.data_mut(|d| d.insert_temp(key, std::sync::Arc::new(now)));
            if before.is_some() {
                app.settings.layout.dock = Some(state.clone());
                app.settings.save();
            }
        }
    }
    app.settings.layout.dock = Some(state);
}

/// What a layout is without where its panels happened to be drawn: the tabs, the splits and
/// their sizes. A change of it is saved; resizing the window alone is not.
fn shape_of(state: &DockState<Tab>) -> String {
    fn strip(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                m.remove("rect");
                m.remove("viewport");
                m.values_mut().for_each(strip);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(Layout { dock: Some(state.clone()), ..Default::default() }).unwrap_or_default();
    strip(&mut v);
    v.to_string()
}

/// Marks over the tabs: a line on top of the tab in front of each panel (blue, yellow for the
/// view), a yellow frame round the view, and the count of new errors and warnings on the log.
fn decorate(app: &App, ui: &egui::Ui, state: &DockState<Tab>, buttons: &[(Tab, Rect)]) {
    let p = ui.painter();
    for node in state.main_surface().iter() {
        let egui_dock::Node::Leaf { tabs, active, viewport, .. } = node else { continue };
        let Some(front) = tabs.get(active.0) else { continue };
        let view = *front == Tab::Viewport;
        if let Some((_, r)) = buttons.iter().find(|(t, _)| t == front) {
            p.hline(r.x_range(), r.top() + 1.0, egui::Stroke::new(2.0_f32, if view { theme::pal().focus } else { theme::pal().accent }));
        }
        if view && !app.detached && app.doc.is_some() {
            p.rect_stroke(*viewport, 0.0, egui::Stroke::new(1.0_f32, theme::pal().focus), egui::StrokeKind::Inside);
        }
    }
    let (errors, warnings) = unseen(app);
    if errors + warnings > 0 {
        if let Some((_, r)) = buttons.iter().find(|(t, _)| *t == Tab::Output) {
            let (n, color, glyph) = if errors > 0 { (errors, theme::pal().error, icons::X_CIRCLE) } else { (warnings, theme::pal().warn, icons::WARNING) };
            let galley = p.layout_no_wrap(format!("{glyph} {n}"), egui::FontId::proportional(11.0), egui::Color32::BLACK);
            let pill = Rect::from_min_size(pos2(r.right() - galley.size().x - 16.0, r.center().y - 7.5), vec2(galley.size().x + 8.0, 15.0));
            p.rect_filled(pill, 7.5, color);
            p.galley(pill.center() - galley.size() * 0.5, galley, egui::Color32::BLACK);
        }
    }
}

/// The Window layout submenu: which panels are open, and back to the default.
pub fn menu(app: &mut App, ui: &mut egui::Ui) {
    ui.menu_button(icons::with(icons::LAYOUT, &t("Window layout")), |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let mut state = app.settings.layout.dock.clone().unwrap_or_else(|| default_dock(&app.settings.layout));
        let mut changed = false;
        for tab in Tab::ALL {
            if tab == Tab::Viewport { continue; }
            let open = state.find_tab(&tab).is_some();
            if ui.checkbox(&mut open.clone(), icons::with(tab.icon(), &t(tab.name()))).clicked() {
                if open {
                    if let Some(at) = state.find_tab(&tab) { state.remove_tab(at); }
                } else {
                    show_tab(&mut state, tab);
                }
                changed = true;
            }
        }
        if changed {
            app.settings.layout.dock = Some(state);
            app.settings.save();
        }
        ui.separator();
        ui.label(egui::RichText::new(t("Drag a tab by its title to move it, to the edge of a panel to split it, or out of the window to float.")).small().color(theme::pal().text_dim));
        if ui.button(icons::with(icons::ARROW_COUNTER_CLOCKWISE, &t("Default layout"))).on_hover_text(t("Puts every panel back where it was at first, at its first size.")).clicked() {
            reset(app);
            ui.close_menu();
        }
    });
}

/// Every panel back where and as big as it was at first; pins and edge hover stay.
pub fn reset(app: &mut App) {
    let l = &mut app.settings.layout;
    let generation = l.generation + 1;
    *l = Layout { pinned: l.pinned, edge_hover: l.edge_hover, generation, ..Default::default() };
    app.settings.save();
}

/// Clamped `[left_width, right_width, bottom_height]` for full screen edge panels.
fn clamped_edge_sizes(layout: &Layout, screen: Rect) -> [f32; 3] {
    let max_side = (screen.width() * 0.42).clamp(260.0, 560.0);
    let max_bot = (screen.height() * 0.58).clamp(200.0, 560.0);
    [
        layout.edge_sizes[0].clamp(240.0, max_side),
        layout.edge_sizes[1].clamp(240.0, max_side),
        layout.edge_sizes[2].clamp(160.0, max_bot),
    ]
}

/// Insets `[top, left, right, bottom]` currently covered by visible full screen edge panels,
/// so viewport overlays (`view_header`, `minimap`) shift out of the way instead of being hidden.
pub fn fullscreen_insets(app: &App, ctx: &egui::Context) -> [f32; 4] {
    if !app.fullscreen || app.fullscreen_clean {
        return [0.0; 4];
    }
    let screen = ctx.screen_rect();
    let sizes = clamped_edge_sizes(&app.settings.layout, screen);
    let vis = |k: usize| app.edge_open[k] || app.settings.layout.pinned[k];
    let top_h = app.fullscreen_top_h.clamp(48.0, 140.0);
    [
        if vis(0) { top_h + 4.0 } else { 0.0 },
        if vis(1) { sizes[0] + 6.0 } else { 0.0 },
        if vis(2) { sizes[1] + 6.0 } else { 0.0 },
        if vis(3) { sizes[2] + 6.0 } else { 0.0 },
    ]
}

/// Pin and close buttons for a full screen panel header.
/// Returns `(pin_changed, close_clicked)`.
fn panel_header_actions(ui: &mut egui::Ui, pinned: &mut bool) -> (bool, bool) {
    let mut pin_changed = false;
    let mut close_clicked = false;
    // Right to left: close first, then pin.
    let close_text = egui::RichText::new(icons::X).color(theme::pal().text_dim);
    if ui.add(egui::Button::new(close_text).small().frame(false)).on_hover_text(t("Close")).clicked() {
        close_clicked = true;
    }
    let icon = if *pinned { icons::PUSH_PIN } else { icons::PUSH_PIN_SLASH };
    let tip = if *pinned { t("Pinned: stays on screen. Click to let it slide away again.") } else { t("Pin: keep this panel on screen.") };
    let text = egui::RichText::new(icon).color(if *pinned { theme::pal().accent } else { theme::pal().text_dim });
    if ui.add(egui::Button::new(text).small().frame(*pinned)).on_hover_text(tip).clicked() {
        *pinned = !*pinned;
        pin_changed = true;
    }
    (pin_changed, close_clicked)
}

/// Compact header bar for left/right full screen panels (icon + title on the left, pin + close on the right).
/// Returns `(pin_changed, close_clicked)`.
fn side_panel_header(ui: &mut egui::Ui, icon: &str, title: &str, pinned: &mut bool) -> (bool, bool) {
    let mut result = (false, false);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(icons::with(icon, title)).family(egui::FontFamily::Name(icons::STRONG.into())).color(theme::pal().text_bright));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            result = panel_header_actions(ui, pinned);
        });
    });
    ui.separator();
    result
}

/// Interactive resize grip drawn along one edge of a full screen panel.
/// Returns `true` when the size changed and `drag_stopped` when the drag ended.
fn resize_grip(ctx: &egui::Context, id: &str, rect: Rect, vertical: bool, value: &mut f32, delta_sign: f32, range: std::ops::RangeInclusive<f32>) -> (bool, bool) {
    let mut changed = false;
    let mut stopped = false;
    egui::Area::new(egui::Id::new(("edge_resize", id)))
        .order(egui::Order::Middle)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(rect.size(), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ctx.set_cursor_icon(if vertical { egui::CursorIcon::ResizeVertical } else { egui::CursorIcon::ResizeHorizontal });
                let p = ui.painter();
                let col = theme::pal().accent.gamma_multiply(if resp.dragged() { 0.9 } else { 0.55 });
                if vertical {
                    p.hline(rect.x_range(), rect.center().y, Stroke::new(2.0_f32, col));
                } else {
                    p.vline(rect.center().x, rect.y_range(), Stroke::new(2.0_f32, col));
                }
            }
            if resp.dragged() {
                let d = if vertical { resp.drag_delta().y } else { resp.drag_delta().x } * delta_sign;
                let next = (*value + d).clamp(*range.start(), *range.end());
                if (next - *value).abs() > 0.01 {
                    *value = next;
                    changed = true;
                }
            }
            if resp.drag_stopped() {
                stopped = true;
            }
        });
    (changed, stopped)
}

/// Discreet edge handle shown for a closed panel in full screen.
/// Clicking opens the panel immediately; hovering opens it after a short dwell when edge hover is on.
fn draw_edge_handle(
    ctx: &egui::Context,
    k: usize,
    rect: Rect,
    icon: &str,
    label: Option<&str>,
    badge: Option<(usize, Color32)>,
    tip: String,
) -> bool {
    let mut clicked = false;
    let radii = match k {
        0 => CornerRadius { nw: 0, ne: 0, sw: 6, se: 6 },
        1 => CornerRadius { nw: 0, ne: 6, sw: 0, se: 6 },
        2 => CornerRadius { nw: 6, ne: 0, sw: 6, se: 0 },
        _ => CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 },
    };
    egui::Area::new(egui::Id::new(("edge_handle", k)))
        .order(egui::Order::Middle)
        .fade_in(false)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(rect.size(), Sense::click());
            let hovered = resp.hovered();
            let pal = theme::pal();
            let fill = if hovered {
                pal.panel
            } else {
                Color32::from_rgba_unmultiplied(pal.panel.r(), pal.panel.g(), pal.panel.b(), 220)
            };
            let stroke_col = if hovered { pal.accent } else { pal.edge };
            let fg = if hovered { pal.text_bright } else { pal.text };
            let p = ui.painter();
            p.rect_filled(r, radii, fill);
            p.rect_stroke(r, radii, Stroke::new(1.0_f32, stroke_col), egui::StrokeKind::Inside);
            if k == 1 || k == 2 {
                // Vertical side handle: icon stacked above a small caret pointing inward.
                let caret = if k == 1 { icons::CARET_RIGHT } else { icons::CARET_LEFT };
                p.text(pos2(r.center().x, r.center().y - 10.0), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(14.0), fg);
                p.text(pos2(r.center().x, r.center().y + 12.0), egui::Align2::CENTER_CENTER, caret, egui::FontId::proportional(10.0), fg);
            } else {
                // Horizontal top/bottom handle: icon + short label (+ optional unseen log badge).
                let text = match label {
                    Some(l) if !l.is_empty() => format!("{icon}  {l}"),
                    _ => icon.to_string(),
                };
                if let Some((count, bcol)) = badge {
                    let galley = p.layout_no_wrap(text, egui::FontId::proportional(11.5), fg);
                    let bgalley = p.layout_no_wrap(count.to_string(), egui::FontId::proportional(10.0), Color32::BLACK);
                    let badge_w = bgalley.size().x + 8.0;
                    let total_w = galley.size().x + 6.0 + badge_w;
                    let x0 = r.center().x - total_w * 0.5;
                    p.galley(pos2(x0, r.center().y - galley.size().y * 0.5), galley, fg);
                    let pill = Rect::from_min_size(pos2(x0 + total_w - badge_w, r.center().y - 7.0), vec2(badge_w, 14.0));
                    p.rect_filled(pill, 7.0, bcol);
                    p.galley(pill.center() - bgalley.size() * 0.5, bgalley, Color32::BLACK);
                } else {
                    p.text(r.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(11.5), fg);
                }
            }
            if resp.on_hover_text(tip).clicked() {
                clicked = true;
            }
        });
    clicked
}

/// The panels of the full screen view: discreet handles at the four edges, optional edge-hover
/// with dwell/close hysteresis (blocked while dragging or orbiting), resizable floating overlays
/// that shift viewport HUD elements out of the way, and pin/close controls.
pub fn edge_panels(app: &mut App, ctx: &egui::Context) {
    if app.fullscreen_clean {
        app.edge_timers = [(None, None); 4];
        return;
    }
    const EDGE: f32 = 4.0;
    const OPEN_DELAY: Duration = Duration::from_millis(180);
    const CLOSE_DELAY: Duration = Duration::from_millis(260);
    let screen = ctx.screen_rect();
    let pointer = ctx.pointer_latest_pos();
    let now = Instant::now();
    let any_down = ctx.input(|i| i.pointer.any_down());
    let any_pressed = ctx.input(|i| i.pointer.any_pressed());
    // A menu, a drag, a camera orbit, or a typed field keeps its panel open and blocks hover-open.
    let busy = any_down
        || ctx.is_using_pointer()
        || egui::DragAndDrop::has_any_payload(ctx)
        || ctx.wants_keyboard_input()
        || ctx.memory(|m| m.any_popup_open());

    let sizes = clamped_edge_sizes(&app.settings.layout, screen);
    let pinned = app.settings.layout.pinned;
    let edge_hover = app.settings.layout.edge_hover;
    let top_h = app.fullscreen_top_h.clamp(48.0, 140.0);

    let top_vis_prev = app.edge_open[0] || pinned[0];
    let bot_vis_prev = app.edge_open[3] || pinned[3];
    let side_top = screen.top() + if top_vis_prev { top_h + 4.0 } else { 8.0 };
    let side_bot = (screen.bottom() - if bot_vis_prev { sizes[2] + 4.0 } else { 8.0 }).max(side_top + 120.0);

    let panel_rects = [
        Rect::from_min_size(screen.min, vec2(screen.width(), top_h)),
        Rect::from_min_max(pos2(screen.left(), side_top), pos2(screen.left() + sizes[0], side_bot)),
        Rect::from_min_max(pos2(screen.right() - sizes[1], side_top), pos2(screen.right(), side_bot)),
        Rect::from_min_max(pos2(screen.left() + 8.0, screen.bottom() - sizes[2]), pos2(screen.right() - 8.0, screen.bottom())),
    ];

    let handle_rects = [
        Rect::from_center_size(pos2(screen.center().x, screen.top() + 11.0), vec2(170.0, 22.0)),
        Rect::from_center_size(pos2(screen.left() + 11.0, screen.center().y), vec2(22.0, 76.0)),
        Rect::from_center_size(pos2(screen.right() - 11.0, screen.center().y), vec2(22.0, 76.0)),
        Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 11.0), vec2(150.0, 22.0)),
    ];

    // Keep the top-left view header area free from top-edge hover triggers when the left panel is closed.
    let header_guard_x = screen.left() + if app.edge_open[1] || pinned[1] { sizes[0] } else { 0.0 } + 560.0;
    let in_trigger = |k: usize| -> bool {
        pointer.is_some_and(|p| {
            if handle_rects[k].contains(p) {
                return true;
            }
            match k {
                0 => p.y <= screen.top() + EDGE && p.x >= header_guard_x,
                1 => p.x <= screen.left() + EDGE && p.y >= screen.top() + 44.0 && p.y <= screen.bottom() - 44.0,
                2 => p.x >= screen.right() - EDGE && p.y >= screen.top() + 44.0 && p.y <= screen.bottom() - 44.0,
                _ => p.y >= screen.bottom() - EDGE && p.x >= screen.left() + 44.0 && p.x <= screen.right() - 44.0,
            }
        })
    };

    for k in 0..4 {
        let open_or_pinned = app.edge_open[k] || pinned[k];
        if !open_or_pinned {
            app.edge_timers[k].1 = None;
            if edge_hover && !busy && in_trigger(k) {
                let since = *app.edge_timers[k].0.get_or_insert(now);
                if now.saturating_duration_since(since) >= OPEN_DELAY {
                    app.edge_open[k] = true;
                    app.edge_timers[k] = (None, None);
                } else {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            } else {
                app.edge_timers[k].0 = None;
            }
        } else if app.edge_open[k] && !pinned[k] {
            app.edge_timers[k].0 = None;
            let inside = pointer.is_some_and(|p| panel_rects[k].expand(14.0).contains(p));
            if !inside && any_pressed {
                // Clicking in the viewport immediately dismisses an unpinned panel.
                app.edge_open[k] = false;
                app.edge_timers[k] = (None, None);
            } else if !inside && !busy {
                let since = *app.edge_timers[k].1.get_or_insert(now);
                if now.saturating_duration_since(since) >= CLOSE_DELAY {
                    app.edge_open[k] = false;
                    app.edge_timers[k] = (None, None);
                } else {
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            } else {
                app.edge_timers[k].1 = None;
            }
        } else {
            app.edge_timers[k] = (None, None);
        }
    }

    // Draw discreet handles for closed edges.
    let hover_hint = if edge_hover { t("Click or hover edge to open") } else { t("Click to open") };
    if !(app.edge_open[0] || pinned[0]) {
        let title = app.doc.as_ref().map(|d| {
            if d.history.dirty() { format!("{} *", d.world.meta.name) } else { d.world.meta.name.clone() }
        }).unwrap_or_else(|| t("Menu"));
        let tip = format!("{}\n{}", t("Menu & toolbar"), hover_hint);
        if draw_edge_handle(ctx, 0, handle_rects[0], icons::LIST, Some(&title), None, tip) {
            app.edge_open[0] = true;
            app.edge_timers[0] = (None, None);
        }
    }
    if !(app.edge_open[1] || pinned[1]) {
        let (mode_icon, mode_name) = crate::panels::MODES
            .iter()
            .find(|m| m.0 == app.mode)
            .map(|m| (m.1, t(m.2)))
            .unwrap_or((icons::WRENCH, t("Tools")));
        let tip = format!("{mode_name}\n{hover_hint}");
        if draw_edge_handle(ctx, 1, handle_rects[1], mode_icon, None, None, tip) {
            app.edge_open[1] = true;
            app.edge_timers[1] = (None, None);
        }
    }
    if !(app.edge_open[2] || pinned[2]) {
        let tip = format!("{}\n{hover_hint}", t("Outliner & Details"));
        if draw_edge_handle(ctx, 2, handle_rects[2], icons::TREE_STRUCTURE, None, None, tip) {
            app.edge_open[2] = true;
            app.edge_timers[2] = (None, None);
        }
    }
    if !(app.edge_open[3] || pinned[3]) {
        let (errors, warnings) = unseen(app);
        let badge = if errors > 0 {
            Some((errors, theme::pal().error))
        } else if warnings > 0 {
            Some((warnings, theme::pal().warn))
        } else {
            None
        };
        let tip = format!("{}\n{hover_hint}", t("Content Browser"));
        if draw_edge_handle(ctx, 3, handle_rects[3], icons::SQUARES_FOUR, Some(&t("Content")), badge, tip) {
            app.edge_open[3] = true;
            app.edge_timers[3] = (None, None);
        }
    }

    // Draw open or pinned panels (Order::Middle so dialogs and floating windows stay above them).
    let shadow = egui::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(90) };
    let frame = egui::Frame::new()
        .fill(theme::pal().panel)
        .stroke(Stroke::new(1.0_f32, theme::pal().edge))
        .inner_margin(egui::Margin::same(6))
        .corner_radius(theme::round().window)
        .shadow(shadow);
    let top_frame = egui::Frame::new()
        .fill(theme::pal().panel)
        .stroke(Stroke::new(1.0_f32, theme::pal().edge))
        .inner_margin(egui::Margin::symmetric(8, 4))
        .shadow(shadow);

    let mut save_settings = false;
    let max_side = (screen.width() * 0.42).clamp(260.0, 560.0);
    let max_bot = (screen.height() * 0.58).clamp(200.0, 560.0);

    // Recompute panel rects using current open states so panels open immediately on handle click.
    let top_vis = app.edge_open[0] || app.settings.layout.pinned[0];
    let bot_vis = app.edge_open[3] || app.settings.layout.pinned[3];
    let side_top = screen.top() + if top_vis { top_h + 4.0 } else { 8.0 };
    let side_bot = (screen.bottom() - if bot_vis { sizes[2] + 4.0 } else { 8.0 }).max(side_top + 120.0);

    // Left panel: Tools
    if app.edge_open[1] || app.settings.layout.pinned[1] {
        let r = Rect::from_min_max(pos2(screen.left(), side_top), pos2(screen.left() + sizes[0], side_bot));
        let (mode_icon, mode_name) = crate::panels::MODES
            .iter()
            .find(|m| m.0 == app.mode)
            .map(|m| (m.1, t(m.2)))
            .unwrap_or((icons::WRENCH, t("Tools")));
        let mut close = false;
        egui::Area::new(egui::Id::new(("edge", "tools")))
            .order(egui::Order::Middle)
            .fade_in(false)
            .fixed_pos(r.min)
            .constrain(false)
            .show(ctx, |ui| {
                frame.show(ui, |ui| {
                    ui.set_min_size(r.size() - vec2(12.0, 12.0));
                    ui.set_max_size(r.size() - vec2(12.0, 12.0));
                    let (p_ch, c_cl) = side_panel_header(ui, mode_icon, &mode_name, &mut app.settings.layout.pinned[1]);
                    save_settings |= p_ch;
                    close = c_cl;
                    crate::panels::modes_panel(app, ui);
                });
            });
        if close {
            app.edge_open[1] = false;
            if app.settings.layout.pinned[1] {
                app.settings.layout.pinned[1] = false;
                save_settings = true;
            }
        }
        let grip = Rect::from_min_max(pos2(r.right() - 3.0, r.top() + 6.0), pos2(r.right() + 4.0, r.bottom() - 6.0));
        let (_, stopped) = resize_grip(ctx, "left", grip, false, &mut app.settings.layout.edge_sizes[0], 1.0, 240.0..=max_side);
        save_settings |= stopped;
    }

    // Right panel: Outliner & Details
    if app.edge_open[2] || app.settings.layout.pinned[2] {
        let r = Rect::from_min_max(pos2(screen.right() - sizes[1], side_top), pos2(screen.right(), side_bot));
        let mut close = false;
        egui::Area::new(egui::Id::new(("edge", "scene")))
            .order(egui::Order::Middle)
            .fade_in(false)
            .fixed_pos(r.min)
            .constrain(false)
            .show(ctx, |ui| {
                frame.show(ui, |ui| {
                    ui.set_min_size(r.size() - vec2(12.0, 12.0));
                    ui.set_max_size(r.size() - vec2(12.0, 12.0));
                    let (p_ch, c_cl) = side_panel_header(ui, icons::TREE_STRUCTURE, &t("Outliner & Details"), &mut app.settings.layout.pinned[2]);
                    save_settings |= p_ch;
                    close = c_cl;
                    crate::panels::right_panel(app, ui);
                });
            });
        if close {
            app.edge_open[2] = false;
            if app.settings.layout.pinned[2] {
                app.settings.layout.pinned[2] = false;
                save_settings = true;
            }
        }
        let grip = Rect::from_min_max(pos2(r.left() - 4.0, r.top() + 6.0), pos2(r.left() + 3.0, r.bottom() - 6.0));
        let (_, stopped) = resize_grip(ctx, "right", grip, false, &mut app.settings.layout.edge_sizes[1], -1.0, 240.0..=max_side);
        save_settings |= stopped;
    }

    // Bottom panel: Content Browser / Output Log / Build
    if app.edge_open[3] || app.settings.layout.pinned[3] {
        let r = Rect::from_min_max(pos2(screen.left() + 8.0, screen.bottom() - sizes[2]), pos2(screen.right() - 8.0, screen.bottom()));
        let mut close = false;
        egui::Area::new(egui::Id::new(("edge", "content")))
            .order(egui::Order::Middle)
            .fade_in(false)
            .fixed_pos(r.min)
            .constrain(false)
            .show(ctx, |ui| {
                frame.show(ui, |ui| {
                    ui.set_min_size(r.size() - vec2(12.0, 12.0));
                    ui.set_max_size(r.size() - vec2(12.0, 12.0));
                    crate::panels::bottom_panel_with_right(app, ui, |app, ui| {
                        let (p_ch, c_cl) = panel_header_actions(ui, &mut app.settings.layout.pinned[3]);
                        save_settings |= p_ch;
                        close = c_cl;
                    });
                });
            });
        if close {
            app.edge_open[3] = false;
            if app.settings.layout.pinned[3] {
                app.settings.layout.pinned[3] = false;
                save_settings = true;
            }
        }
        let grip = Rect::from_min_max(pos2(r.left() + 6.0, r.top() - 4.0), pos2(r.right() - 6.0, r.top() + 3.0));
        let (_, stopped) = resize_grip(ctx, "bottom", grip, true, &mut app.settings.layout.edge_sizes[2], -1.0, 160.0..=max_bot);
        save_settings |= stopped;
    }

    // Top panel: Menu bar (with full screen controls on the right) + Toolbar
    if app.edge_open[0] || app.settings.layout.pinned[0] {
        let resp = egui::Area::new(egui::Id::new(("edge", "top")))
            .order(egui::Order::Middle)
            .fade_in(false)
            .fixed_pos(screen.min)
            .constrain(false)
            .show(ctx, |ui| {
                top_frame.show(ui, |ui| {
                    ui.set_min_width((screen.width() - 16.0).max(200.0));
                    ui.set_max_width((screen.width() - 16.0).max(200.0));
                    crate::panels::menu_contents(app, ui);
                    ui.add_space(2.0);
                    crate::panels::toolbar_contents(app, ui);
                });
            });
        app.fullscreen_top_h = resp.response.rect.height();
    }

    if save_settings {
        app.settings.save();
    }
}

/// True when no panel of the full screen view is on screen.
#[allow(dead_code)]
pub fn none_open(app: &App) -> bool {
    !app.edge_open.iter().any(|o| *o) && !app.settings.layout.pinned.iter().any(|p| *p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(s: &DockState<Tab>) -> Vec<Tab> {
        let mut v: Vec<Tab> = s.iter_all_tabs().map(|(_, t)| *t).collect();
        v.sort_by_key(|t| Tab::ALL.iter().position(|a| a == t));
        v
    }

    #[test]
    fn the_default_layout_holds_every_tab_once() {
        let s = default_dock(&Layout::default());
        assert_eq!(tabs(&s), Tab::ALL.to_vec());
        assert!(valid(&s));
    }

    #[test]
    fn panels_an_older_version_had_elsewhere_start_there() {
        let old = Layout { tools: Dock::Right, scene: Dock::Window, content: Dock::Hidden, ..Default::default() };
        let s = default_dock(&old);
        assert_eq!(tabs(&s), vec![Tab::Viewport, Tab::Tools, Tab::Outliner, Tab::History, Tab::Performance, Tab::Details]);
        assert_eq!(s.surfaces_count(), 2, "the outliner and details float in a window");
    }

    #[test]
    fn settings_of_an_older_version_still_load() {
        let l: Layout = serde_json::from_str(r#"{"tools":"Left","scene":"Right","content":"Bottom","pinned":[false,true,false,false],"generation":2}"#).unwrap();
        assert!(l.dock.is_none());
        assert!(l.pinned[1]);
        assert!(l.edge_hover);
        assert_eq!(l.edge_sizes, default_edge_sizes());
        assert_eq!(l.generation, 2);
    }

    #[test]
    fn a_layout_this_version_cannot_read_falls_back_without_losing_the_rest() {
        let mut saved = serde_json::to_value(Layout { dock: Some(default_dock(&Layout::default())), generation: 5, ..Default::default() }).unwrap();
        let back: Layout = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(back.dock.as_ref().map(tabs), Some(Tab::ALL.to_vec()));
        // A newer version's tab, unknown here.
        let text = saved["dock"].to_string().replacen("\"Build\"", "\"Profiler\"", 1);
        saved["dock"] = serde_json::from_str(&text).unwrap();
        let back: Layout = serde_json::from_value(saved).unwrap();
        assert!(back.dock.is_none());
        assert_eq!(back.generation, 5);
    }

    #[test]
    fn a_layout_from_before_the_history_gets_it_beside_the_outliner() {
        let mut s = default_dock(&Layout::default());
        let at = s.find_tab(&Tab::History).unwrap();
        s.remove_tab(at);
        let (surface, node, _) = s.find_tab(&Tab::Outliner).unwrap();
        add_history(&mut s);
        add_history(&mut s);
        assert_eq!(tabs(&s), Tab::ALL.to_vec());
        assert_eq!(s.find_tab(&Tab::History).map(|(a, b, _)| (a, b)), Some((surface, node)));
        assert!(matches!(&s[surface][node], egui_dock::Node::Leaf { active, .. } if active.0 == 0), "the outliner stays in front");
    }

    #[test]
    fn a_layout_from_before_performance_gets_it_beside_history() {
        let mut s = default_dock(&Layout::default());
        let at = s.find_tab(&Tab::Performance).unwrap();
        s.remove_tab(at);
        let (surface, node, _) = s.find_tab(&Tab::History).unwrap();
        add_performance(&mut s);
        add_performance(&mut s);
        assert_eq!(tabs(&s), Tab::ALL.to_vec());
        assert_eq!(s.find_tab(&Tab::Performance).map(|(a, b, _)| (a, b)), Some((surface, node)));
    }

    #[test]
    fn a_closed_tab_comes_back_next_to_its_neighbours() {
        let mut s = default_dock(&Layout::default());
        let at = s.find_tab(&Tab::Output).unwrap();
        s.remove_tab(at);
        assert!(s.find_tab(&Tab::Output).is_none());
        show_tab(&mut s, Tab::Output);
        let (surface, node, _) = s.find_tab(&Tab::Output).unwrap();
        assert_eq!(s.find_tab(&Tab::Content).map(|(a, b, _)| (a, b)), Some((surface, node)));
    }
}
