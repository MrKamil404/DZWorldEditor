//! The search of the Details: leaves only the settings and groups whose names hold the words
//! typed.
//!
//! The panels are laid out as always, but into a hidden child that is never painted or clicked.
//! Whatever has a name asks here whether it is wanted: [`item`] for a row, a switch or a button,
//! [`fold`] for a group that folds away. What is wanted is drawn at the next free place of the
//! panel; everything else (hints, separators, lists without a name) stays hidden by itself. A
//! group is shown whole when its own name matches, and otherwise with just the settings found in
//! it, opened. [`keep`] marks what stays in sight during a search: the name, the main button and
//! the buttons at the bottom.
//!
//! Without a search nothing here changes how a panel looks.
use eframe::egui::{self, pos2, Rect, Sense, UiBuilder};
use std::cell::RefCell;

struct Search {
    words: Vec<String>,
    /// The part of the panel that can be seen.
    clip: Rect,
    left: f32,
    right: f32,
    /// Where the next thing found goes.
    y: f32,
    /// How many things were found, and how many were drawn with those that always stay.
    found: usize,
    drawn: usize,
    /// Whether the last named thing was wanted: a row without a name belongs to it.
    last: bool,
    /// Nothing is kept in sight for its own sake here.
    quiet: bool,
}

thread_local! {
    static SEARCH: RefCell<Option<Search>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Search) -> R) -> Option<R> {
    SEARCH.with_borrow_mut(|s| s.as_mut().map(f))
}

/// Lower case without the marks over and under letters, so `zrodlo` finds `Źródło`.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ą' | 'ä' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' | 'ö' => 'o',
            'ś' => 's',
            'ü' => 'u',
            'ź' | 'ż' => 'z',
            'ё' => 'е',
            c => c,
        })
        .collect()
}

fn words(text: &str) -> Vec<String> {
    plain(text).split_whitespace().map(str::to_string).collect()
}

fn matches(words: &[String], name: &str) -> bool {
    let name = plain(name);
    words.iter().all(|w| name.contains(w.as_str()))
}

/// True while a search hides what is not wanted.
pub fn active() -> bool {
    SEARCH.with_borrow(Option::is_some)
}

/// Lays out `add` with only what the words of `text` find. False when they found nothing.
pub fn scope(ui: &mut egui::Ui, text: &str, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let words = words(text);
    if words.is_empty() {
        add(ui);
        return true;
    }
    let area = ui.available_rect_before_wrap();
    let search = Search { words, clip: ui.clip_rect(), left: area.left(), right: area.right(), y: area.top(), found: 0, drawn: 0, last: false, quiet: false };
    SEARCH.set(Some(search));
    let mut hidden = ui.new_child(UiBuilder::new().id_salt("details_search").max_rect(area));
    // Far outside the window: nothing in it is painted or takes the pointer.
    hidden.set_clip_rect(Rect::from_min_size(pos2(-1.0e6, -1.0e6), egui::Vec2::ZERO));
    add(&mut hidden);
    let Some(s) = SEARCH.take() else { return true };
    ui.allocate_rect(Rect::from_min_max(area.min, pos2(area.right(), s.y.max(area.top()))), Sense::hover());
    s.found > 0
}

/// Draws at a place of the panel, with the search put aside. Returns where it ends.
fn draw_at<R>(ui: &mut egui::Ui, mut s: Search, y: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> (R, f32) {
    let place = Rect::from_min_max(pos2(s.left, y), pos2(s.right, f32::INFINITY));
    let mut child = ui.new_child(UiBuilder::new().id_salt("found").max_rect(place).layout(egui::Layout::top_down(egui::Align::Min)));
    child.set_clip_rect(s.clip);
    let out = add(&mut child);
    let bottom = child.min_rect().bottom().max(y) + child.spacing().item_spacing.y;
    s.drawn += 1;
    SEARCH.set(Some(s));
    (out, bottom)
}

/// Draws `add` at the next free place.
fn show<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let Some(s) = SEARCH.take() else { return add(ui) };
    let y = s.y;
    let (out, bottom) = draw_at(ui, s, y, add);
    with(|s| s.y = bottom);
    out
}

/// Whether something of this name was searched for. False without a search.
fn hit(names: &[&str]) -> bool {
    with(|s| {
        // A row without a name goes with the setting before it.
        if !names.iter().all(|n| n.is_empty()) {
            s.last = names.iter().any(|n| matches(&s.words, n));
            s.found += usize::from(s.last);
        }
        s.last
    })
    .unwrap_or(false)
}

/// Something known by any of `names`. Without a search it is simply drawn; in a search it is
/// drawn only when it is wanted, and `None` comes back when it is not.
pub fn item<R>(ui: &mut egui::Ui, names: &[&str], add: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    if !active() {
        return Some(add(ui));
    }
    hit(names).then(|| show(ui, add))
}

/// A widget with its name on it. It always gives its response, for panels that ask it something.
pub fn widget(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>, add: impl FnOnce(&mut egui::Ui, egui::WidgetText) -> egui::Response) -> egui::Response {
    let text = text.into();
    if hit(&[text.text()]) { show(ui, |ui| add(ui, text)) } else { add(ui, text) }
}

/// What stays in sight during a search.
pub fn keep<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    if with(|s| !s.quiet).unwrap_or(false) { show(ui, add) } else { add(ui) }
}

/// Lays out `add` with nothing kept in sight for its own sake: [`keep`] does nothing in it.
pub fn quietly(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let before = with(|s| std::mem::replace(&mut s.quiet, true));
    add(ui);
    if let Some(before) = before { with(|s| s.quiet = before); }
}

/// A group known by any of `names`. `normal` draws it as always, told to start open when it was
/// the group itself that was searched for. When only something in it was found, `head`, `height`
/// high, goes over that, set in by `indent`; when nothing was, the group is left out.
pub fn fold<F: FnOnce(&mut egui::Ui)>(ui: &mut egui::Ui, names: &[&str], height: f32, indent: f32, head: impl FnOnce(&mut egui::Ui), normal: impl FnOnce(&mut egui::Ui, bool, F), add: F) {
    if !active() {
        normal(ui, false, add);
        return;
    }
    if names.iter().any(|n| !n.is_empty()) && hit(names) {
        show(ui, |ui| normal(ui, true, add));
        return;
    }
    let gap = ui.spacing().item_spacing.y;
    let Some((top, left, drawn)) = with(|s| {
        let before = (s.y, s.left, s.drawn);
        s.y += height + gap;
        s.left += indent;
        before
    }) else { return };
    add(ui);
    let Some(mut s) = SEARCH.take() else { return };
    s.left = left;
    if s.drawn == drawn {
        s.y = top;
        SEARCH.set(Some(s));
    } else {
        draw_at(ui, s, top, head);
    }
}

/// A group that is always open under its `head`: [`fold`] for lists that have a look of their own.
pub fn under<F: FnOnce(&mut egui::Ui)>(ui: &mut egui::Ui, names: &[&str], height: f32, indent: f32, head: impl Fn(&mut egui::Ui), add: F) {
    fold(ui, names, height, indent, &head, |ui, _, add: F| { head(ui); add(ui); }, add);
}

/// A part of a list with a name of its own, such as a step or a biome.
pub fn part(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    fold(ui, &[name], HEAD, 8.0, |ui| head(ui, name), |ui, _, add| add(ui), add);
}

pub const HEAD: f32 = 20.0;

/// The name of an open group over what was found in it.
pub fn head(ui: &mut egui::Ui, name: &str) {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), HEAD), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(egui::RichText::new(crate::icons::CARET_DOWN).size(11.0).color(crate::theme::pal().text_dim));
        ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    /// A panel like that of a generator; returns whether anything was found, what was drawn and
    /// how high it is.
    fn panel(search: &str) -> (bool, Vec<&'static str>, f32) {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(egui::FontFamily::Name(crate::icons::STRONG.into()), fonts.families[&egui::FontFamily::Proportional].clone());
        ctx.set_fonts(fonts);
        let (mut out, mut seen, mut high) = (false, Vec::new(), 0.0);
        let mut on = true;
        for _ in 0..2 {
            seen.clear();
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let top = ui.cursor().top();
                    out = scope(ui, search, |ui| {
                        keep(ui, |ui| { let _ = ui.button("Generate"); seen.push("generate"); });
                        theme::row(ui, "Radius", |_| seen.push("radius"));
                        ui.weak("A long hint about the radius that nobody searches for.");
                        theme::fold(ui, "streets", "Ulice i ścieżki", true, false, |ui| {
                            theme::row(ui, "Długość", |_| seen.push("length"));
                            let level = theme::check(ui, &mut on, "Level the ground");
                            if level.interact_rect.is_positive() { seen.push("level"); }
                            theme::row(ui, "", |_| seen.push("level value"));
                        });
                        theme::section(ui, "Yards", false, |ui| {
                            quietly(ui, |ui| keep(ui, |ui| if ui.is_rect_visible(ui.max_rect()) { seen.push("quiet") }));
                            theme::row(ui, "Fences", |_| seen.push("fences"));
                        });
                    });
                    high = ui.cursor().top() - top;
                });
            });
            assert!(!active());
        }
        (out, seen, high)
    }

    #[test]
    fn a_search_leaves_what_it_finds_and_the_main_button() {
        // Closed groups stay closed without a search.
        assert_eq!(panel("").1, ["generate", "radius"]);
        assert_eq!(panel("  ").1, ["generate", "radius"]);
        // A setting inside a closed group, typed without the Polish letters.
        assert_eq!(panel("dlugosc").1, ["generate", "length"]);
        // A switch brings the row without a name after it.
        assert_eq!(panel("ground level").1, ["generate", "level", "level value"]);
        // The name of a group shows all of it.
        assert_eq!(panel("sciezki").1, ["generate", "length", "level", "level value"]);
        assert_eq!(panel("FENC").1, ["generate", "fences"]);
    }

    #[test]
    fn nothing_found_says_so_and_takes_no_room() {
        let (found, seen, high) = panel("volcano");
        assert!(!found);
        assert_eq!(seen, ["generate"]);
        assert!(high < 40.0, "{high}");
        let (found, _, one) = panel("radius");
        assert!(found && one > high && one < panel("").2, "{one}");
    }
}
