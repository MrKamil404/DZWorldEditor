//! The colours of the interface: the built-in themes, the user's own colours and the accent.
//! Widgets read the colours in use through [`current`] (`theme::pal()`), so a theme changes the
//! whole interface at once. What is drawn over the map in the views (gizmos, outlines, labels on
//! their own dark plates) keeps its colours in every theme.
use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use std::sync::RwLock;

/// Every colour of the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Light text on a dark ground.
    pub dark: bool,
    /// The ground between panels.
    pub gap: Color32,
    /// The strip that holds the tabs of a panel, the menu and the status bar.
    pub strip: Color32,
    /// The toolbar.
    pub panel: Color32,
    /// The body of a panel.
    pub bg: Color32,
    /// Every other row of a list, a shade off the panel.
    pub row_alt: Color32,
    /// Section headers and buttons.
    pub section: Color32,
    /// Text fields and numbers.
    pub field: Color32,
    /// Cards and boxes of text inside a panel.
    pub card: Color32,
    pub hover: Color32,
    pub border: Color32,
    /// What is active.
    pub accent: Color32,
    /// The ground of a selected row.
    pub accent_soft: Color32,
    /// An icon toggle that is on, and its icon.
    pub toggle_on: Color32,
    pub toggle_on_text: Color32,
    /// A widget while it is pressed.
    pub pressed: Color32,
    /// Text on [`Palette::accent`].
    pub on_accent: Color32,
    /// Text on [`Palette::accent_soft`], and the smaller note beside it.
    pub selected_text: Color32,
    pub selected_note: Color32,
    pub link: Color32,
    /// The frame round the view in use.
    pub focus: Color32,
    pub text: Color32,
    pub text_bright: Color32,
    pub text_dim: Color32,
    /// The names of the rows of a panel.
    pub label: Color32,
    /// A button that cannot be used.
    pub disabled: Color32,
    /// The switches of a list row, on and off, and its drag grip.
    pub switch_on: Color32,
    pub switch_off: Color32,
    pub grip: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub error: Color32,
    /// The text of buttons that delete.
    pub danger: Color32,
    /// The ground of a warning.
    pub warn_soft: Color32,
    /// The star of a favourite.
    pub gold: Color32,
    /// The Play button.
    pub play: Color32,
    /// The moving part of the tool icons.
    pub tool_hot: Color32,
    pub window_edge: Color32,
    pub hover_edge: Color32,
    pub splitter_hover: Color32,
    pub tab_hover: Color32,
    pub row_hover: Color32,
    /// The plate that groups buttons of the toolbar, and its edge.
    pub plate: Color32,
    pub plate_edge: Color32,
    /// Lines and the chosen word of the toolbar, and the ground of its Build button.
    pub control: Color32,
    pub control_fill: Color32,
    /// A fold inside a section: under the pointer, and its line.
    pub fold_hover: Color32,
    pub fold_line: Color32,
    /// The frame of a floating box, of a thumbnail, and of a field under the pointer.
    pub edge: Color32,
    pub outline: Color32,
    pub outline_hover: Color32,
    /// The ground of entries of libraries: folders' neighbours, tiles, and behind a picture.
    pub tile_deep: Color32,
    pub tile: Color32,
    pub tile_art: Color32,
    /// The sunk square a thumbnail lies in, and a list with no picture for an item.
    pub well: Color32,
    pub blank: Color32,
    pub keycap: Color32,
    pub keycap_edge: Color32,
    pub keycap_text: Color32,
    /// The filled part of a number field: at rest, under the pointer and while dragged.
    pub value: Color32,
    pub value_hover: Color32,
    pub value_active: Color32,
    /// A faint wash over the row under the pointer in a drop-down.
    pub veil: Color32,
    /// The backing of the controls that lie on a view of the map.
    pub overlay: Color32,
    /// The colours of the kinds of things in lists, so a road reads as a road at a glance.
    pub kind_terrain: Color32,
    pub kind_road: Color32,
    pub kind_generator: Color32,
    pub kind_point: Color32,
    pub kind_shape: Color32,
    pub kind_layer: Color32,
    pub kind_model: Color32,
    pub kind_image: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const fn gray(v: u8) -> Color32 {
    Color32::from_rgb(v, v, v)
}

/// The dark theme, modelled on Unreal Engine 5 and Enfusion Workbench; the default.
pub const DARK: Palette = Palette {
    dark: true,
    gap: gray(16),
    strip: gray(26),
    panel: gray(28),
    bg: gray(36),
    row_alt: gray(39),
    section: gray(46),
    field: gray(15),
    card: gray(21),
    hover: gray(56),
    border: gray(56),
    accent: rgb(10, 116, 224),
    accent_soft: rgb(29, 53, 80),
    toggle_on: rgb(45, 58, 74),
    toggle_on_text: rgb(125, 188, 255),
    pressed: rgb(10, 116, 224),
    on_accent: Color32::WHITE,
    selected_text: Color32::WHITE,
    selected_note: rgb(190, 215, 245),
    link: rgb(77, 163, 255),
    focus: rgb(226, 179, 60),
    text: gray(200),
    text_bright: gray(236),
    text_dim: gray(150),
    label: gray(180),
    disabled: gray(90),
    switch_on: gray(175),
    switch_off: gray(80),
    grip: gray(95),
    ok: rgb(90, 180, 90),
    warn: rgb(230, 170, 60),
    error: rgb(230, 80, 70),
    danger: rgb(235, 110, 100),
    warn_soft: rgb(60, 44, 24),
    gold: rgb(240, 200, 90),
    play: rgb(47, 143, 62),
    tool_hot: rgb(240, 170, 70),
    window_edge: gray(10),
    hover_edge: gray(80),
    splitter_hover: gray(70),
    tab_hover: gray(32),
    row_hover: gray(50),
    plate: gray(18),
    plate_edge: gray(44),
    control: gray(51),
    control_fill: gray(38),
    fold_hover: gray(44),
    fold_line: gray(52),
    edge: gray(60),
    outline: gray(80),
    outline_hover: gray(85),
    tile_deep: gray(30),
    tile: rgb(44, 44, 46),
    tile_art: gray(52),
    well: gray(24),
    blank: gray(38),
    keycap: gray(30),
    keycap_edge: gray(78),
    keycap_text: gray(220),
    value: rgb(35, 54, 75),
    value_hover: rgb(42, 66, 94),
    value_active: rgb(38, 72, 110),
    veil: Color32::from_rgba_premultiplied(10, 10, 10, 10),
    overlay: Color32::from_rgba_premultiplied(0, 0, 0, 150),
    kind_terrain: rgb(176, 143, 106),
    kind_road: rgb(201, 168, 106),
    kind_generator: rgb(143, 191, 127),
    kind_point: rgb(226, 179, 60),
    kind_shape: rgb(176, 127, 217),
    kind_layer: rgb(127, 156, 191),
    kind_model: rgb(109, 158, 232),
    kind_image: rgb(96, 180, 200),
};

/// A theme made of three colours; [`Palette::derived`] works out the rest.
struct Seed {
    background: [u8; 3],
    text: [u8; 3],
    accent: [u8; 3],
}

const LIGHT: Seed = Seed { background: [238, 239, 241], text: [38, 41, 46], accent: [10, 105, 205] };
const MIDNIGHT: Seed = Seed { background: [29, 34, 46], text: [198, 207, 222], accent: [78, 122, 236] };
const OLIVE: Seed = Seed { background: [39, 41, 33], text: [206, 206, 190], accent: [122, 138, 52] };

/// How bright a colour looks, 0 black to 1 white.
fn brightness(c: Color32) -> f32 {
    (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0
}

/// The contrast of two colours, 1 (the same) to 21 (black on white), as accessibility rules
/// measure it.
fn contrast(a: Color32, b: Color32) -> f32 {
    let luminance = |c: Color32| {
        let part = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `a` moved towards `b` by `t`, 0 to 1.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let part = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)).round() as u8;
    rgb(part(a.r(), b.r()), part(a.g(), b.g()), part(a.b(), b.b()))
}

/// `c` as see-through as `alpha` says.
pub fn tint(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

/// `accent` made light or dark enough to be seen on `ground`; Windows, for one, allows navy
/// and black accents.
fn visible_on(accent: [u8; 3], ground: Color32, dark: bool) -> Color32 {
    let away = if dark { Color32::WHITE } else { Color32::BLACK };
    let mut c = colour(accent);
    let mut step = 0;
    while contrast(c, ground) < 2.0 && step < 20 {
        step += 1;
        c = mix(colour(accent), away, step as f32 * 0.05);
    }
    c
}

fn colour(c: [u8; 3]) -> Color32 {
    rgb(c[0], c[1], c[2])
}

impl Palette {
    /// A whole theme from its background, text and accent colours. A text colour that could not
    /// be read on the background gives way to a light or dark one, so that no choice of colours
    /// can hide the settings that undo it.
    pub fn derived(background: [u8; 3], text: [u8; 3], accent: [u8; 3]) -> Palette {
        let bg = colour(background);
        let dark = contrast(bg, Color32::WHITE) >= contrast(bg, Color32::BLACK);
        let mut text = colour(text);
        if contrast(text, bg) < 3.0 {
            text = if dark { gray(215) } else { gray(30) };
        }
        let shade = |t: f32| mix(bg, Color32::BLACK, t);
        let raise = |t: f32| mix(bg, Color32::WHITE, t);
        let faded = |t: f32| mix(text, bg, t);
        let mut p = if dark {
            Palette {
                gap: shade(0.55), strip: shade(0.28), panel: shade(0.22), bg, row_alt: raise(0.014), section: raise(0.046), field: shade(0.58), card: shade(0.42), hover: raise(0.1), border: raise(0.1),
                text, text_bright: mix(text, Color32::WHITE, 0.65), text_dim: faded(0.3), label: faded(0.12), disabled: faded(0.65), switch_on: faded(0.15), switch_off: faded(0.72), grip: faded(0.62),
                window_edge: shade(0.72), hover_edge: raise(0.2), splitter_hover: raise(0.16), tab_hover: shade(0.11), row_hover: raise(0.065), plate: shade(0.5), plate_edge: raise(0.04), control: raise(0.07), control_fill: raise(0.01),
                fold_hover: raise(0.04), fold_line: raise(0.075), edge: raise(0.11), outline: raise(0.2), outline_hover: raise(0.23), tile_deep: shade(0.17), tile: raise(0.04), tile_art: raise(0.075), well: shade(0.33), blank: raise(0.01),
                keycap: shade(0.17), keycap_edge: raise(0.19), keycap_text: mix(text, Color32::WHITE, 0.36),
                ..DARK
            }
        } else {
            Palette {
                dark: false,
                gap: shade(0.22), strip: shade(0.11), panel: shade(0.07), bg, row_alt: shade(0.025), section: shade(0.075), field: raise(0.85), card: raise(0.55), hover: shade(0.14), border: shade(0.2),
                text, text_bright: mix(text, Color32::BLACK, 0.7), text_dim: faded(0.26), label: faded(0.08), disabled: faded(0.6), switch_on: faded(0.1), switch_off: faded(0.62), grip: faded(0.5),
                window_edge: shade(0.35), hover_edge: shade(0.34), splitter_hover: shade(0.36), tab_hover: shade(0.05), row_hover: shade(0.095), plate: shade(0.045), plate_edge: shade(0.17), control: shade(0.16), control_fill: shade(0.035),
                fold_hover: shade(0.065), fold_line: shade(0.15), edge: shade(0.23), outline: shade(0.3), outline_hover: shade(0.42), tile_deep: raise(0.55), tile: shade(0.05), tile_art: shade(0.1), well: shade(0.09), blank: shade(0.07),
                keycap: raise(0.85), keycap_edge: shade(0.26), keycap_text: text,
                // Darker than on the dark theme, to be read on a light ground.
                focus: rgb(196, 134, 0), ok: rgb(32, 124, 46), warn: rgb(160, 94, 0), error: rgb(196, 42, 32), danger: rgb(184, 48, 38), warn_soft: rgb(252, 232, 196), gold: rgb(176, 128, 0), tool_hot: rgb(196, 112, 8),
                veil: Color32::from_rgba_premultiplied(0, 0, 0, 14),
                overlay: Color32::from_rgba_premultiplied(205, 206, 208, 215),
                kind_terrain: rgb(128, 92, 52), kind_road: rgb(136, 100, 28), kind_generator: rgb(56, 118, 46), kind_point: rgb(150, 108, 0), kind_shape: rgb(122, 68, 168), kind_layer: rgb(58, 92, 138), kind_model: rgb(36, 92, 180), kind_image: rgb(14, 112, 134),
                ..DARK
            }
        };
        p.set_accent(accent);
        p
    }

    /// Takes another accent colour, with everything that is made of it. One that would vanish
    /// into the background is made lighter or darker.
    pub fn set_accent(&mut self, accent: [u8; 3]) {
        let a = visible_on(accent, self.bg, self.dark);
        let dark = self.dark;
        // Dark letters only on accents too bright for white ones.
        self.on_accent = if brightness(a) < 0.64 { Color32::WHITE } else { gray(16) };
        self.accent = a;
        self.accent_soft = mix(self.bg, a, if dark { 0.27 } else { 0.24 });
        self.toggle_on = mix(self.section, a, if dark { 0.22 } else { 0.24 });
        self.toggle_on_text = if dark { mix(a, Color32::WHITE, 0.48) } else { mix(a, Color32::BLACK, 0.3) };
        self.link = if dark { mix(a, Color32::WHITE, 0.28) } else { mix(a, Color32::BLACK, 0.18) };
        let field = self.field;
        let fill = |t: f32| mix(field, a, if dark { t } else { t * 0.8 });
        (self.value, self.value_hover, self.value_active) = (fill(0.24), fill(0.31), fill(0.4));
        self.selected_text = if dark { Color32::WHITE } else { self.text_bright };
        self.selected_note = mix(self.selected_text, a, 0.25);
        // Pressed widgets keep their usual text, so they take the accent only where that reads.
        self.pressed = if dark && self.on_accent == Color32::WHITE { a } else { mix(self.section, a, 0.45) };
    }
}

/// The themes to choose from: the name kept in the settings, and the name shown (in English).
pub const THEMES: [(&str, &str); 6] = [("dark", "Dark"), ("light", "Light"), ("midnight", "Midnight"), ("olive", "Olive"), ("windows", "Like Windows"), ("custom", "Own colours")];

/// The corner rounding presets to choose from: the name kept in settings, and the name shown.
pub const ROUNDINGS: [(&str, &str); 4] = [
    ("none", "None"),
    ("small", "Small"),
    ("medium", "Medium"),
    ("large", "Large"),
];

/// Corner radii used across the interface, in points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rounding {
    /// Small elements like list rows and progress fills.
    pub row: u8,
    /// Standard widgets: buttons, fields, tabs, chips.
    pub widget: u8,
    /// Windows, popups, menus, sidebar buttons, cards.
    pub window: u8,
    /// Larger plates and containers: toolbar groups, project tiles.
    pub card: u8,
}

impl Rounding {
    pub const NONE: Self = Self { row: 0, widget: 0, window: 0, card: 0 };
    pub const SMALL: Self = Self { row: 2, widget: 3, window: 4, card: 6 };
    pub const MEDIUM: Self = Self { row: 4, widget: 6, window: 7, card: 9 };
    pub const LARGE: Self = Self { row: 6, widget: 9, window: 10, card: 12 };

    pub fn from_name(name: &str) -> Self {
        match name {
            "none" => Self::NONE,
            "medium" => Self::MEDIUM,
            "large" => Self::LARGE,
            _ => Self::SMALL,
        }
    }
}

/// The look of the interface, as kept in the settings. Names are text, not enums, so that
/// settings saved by a newer version still load: an unknown name is the dark theme.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ThemeSettings {
    /// One of [`THEMES`].
    pub name: String,
    /// Where the accent colour comes from: `theme`, `windows` or `own`.
    pub accent_from: String,
    /// The own accent colour.
    pub accent: [u8; 3],
    /// The own colours.
    pub background: [u8; 3],
    pub text: [u8; 3],
    /// Corner rounding of the interface: one of [`ROUNDINGS`].
    pub rounding: String,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self { name: "dark".into(), accent_from: "theme".into(), accent: [10, 116, 224], background: [36, 36, 36], text: [200, 200, 200], rounding: "small".into() }
    }
}

/// What Windows is set to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowsLook {
    /// Applications are asked to be light.
    pub light: bool,
    pub accent: Option<[u8; 3]>,
}

impl ThemeSettings {
    /// Corner rounding for these settings.
    pub fn rounding(&self) -> Rounding {
        Rounding::from_name(&self.rounding)
    }

    /// Whether anything here changes with the settings of Windows.
    pub fn follows_windows(&self) -> bool {
        self.name == "windows" || self.accent_from == "windows"
    }

    /// The colours these settings give.
    pub fn palette(&self, windows: WindowsLook) -> Palette {
        let of = |s: Seed| Palette::derived(s.background, s.text, s.accent);
        let mut p = match self.name.as_str() {
            "light" => of(LIGHT),
            "midnight" => of(MIDNIGHT),
            "olive" => of(OLIVE),
            "windows" if windows.light => of(LIGHT),
            "custom" => Palette::derived(self.background, self.text, self.accent_of_theme()),
            _ => DARK,
        };
        match self.accent_from.as_str() {
            "own" => p.set_accent(self.accent),
            "windows" => {
                if let Some(a) = windows.accent {
                    p.set_accent(a);
                }
            }
            _ => {}
        }
        p
    }

    /// The accent of own colours when no other is chosen: blue.
    fn accent_of_theme(&self) -> [u8; 3] {
        let a = DARK.accent;
        [a.r(), a.g(), a.b()]
    }

    /// Chooses a theme. Own colours not yet changed start from the theme in use.
    pub fn choose(&mut self, name: &str, windows: WindowsLook) {
        let untouched = { let d = Self::default(); (self.background, self.text) == (d.background, d.text) };
        if name == "custom" && self.name != "custom" && untouched {
            let p = self.palette(windows);
            self.background = [p.bg.r(), p.bg.g(), p.bg.b()];
            self.text = [p.text.r(), p.text.g(), p.text.b()];
        }
        self.name = name.to_string();
    }
}

/// The light or dark choice and the accent colour of Windows.
pub fn windows_look() -> WindowsLook {
    let light = registry_dword(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme") == Some(1);
    // Stored as 0xAABBGGRR.
    let accent = registry_dword(r"Software\Microsoft\Windows\DWM", "AccentColor").map(|v| [v as u8, (v >> 8) as u8, (v >> 16) as u8]);
    WindowsLook { light, accent }
}

/// A number in the registry of the current user.
fn registry_dword(key: &str, value: &str) -> Option<u32> {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(root: isize, key: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut u32, size: *mut u32) -> i32;
    }
    const CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const ONLY_DWORD: u32 = 0x10;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (key, value) = (wide(key), wide(value));
    let (mut data, mut size) = (0u32, 4u32);
    // SAFETY: both names end with a zero, and `data` has the four bytes `size` says.
    let result = unsafe { RegGetValueW(CURRENT_USER, key.as_ptr(), value.as_ptr(), ONLY_DWORD, std::ptr::null_mut(), &mut data, &mut size) };
    (result == 0).then_some(data)
}

static CURRENT: RwLock<Palette> = RwLock::new(DARK);
static CURRENT_ROUNDING: RwLock<Rounding> = RwLock::new(Rounding::SMALL);

/// The colours in use.
pub fn current() -> Palette {
    *CURRENT.read().unwrap_or_else(|e| e.into_inner())
}

pub fn set_current(p: Palette) {
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = p;
}

/// The corner radii in use.
pub fn current_rounding() -> Rounding {
    *CURRENT_ROUNDING.read().unwrap_or_else(|e| e.into_inner())
}

pub fn set_current_rounding(r: Rounding) {
    *CURRENT_ROUNDING.write().unwrap_or_else(|e| e.into_inner()) = r;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(name: &str) -> ThemeSettings {
        ThemeSettings { name: name.into(), ..Default::default() }
    }

    #[test]
    fn the_default_is_the_dark_theme() {
        assert_eq!(ThemeSettings::default().palette(WindowsLook::default()), DARK);
        // A theme this version does not know, from a newer one, is the dark one too.
        assert_eq!(settings("neon").palette(WindowsLook::default()), DARK);
    }

    #[test]
    fn every_theme_can_be_read() {
        for (name, _) in THEMES {
            for light in [false, true] {
                let p = settings(name).palette(WindowsLook { light, accent: None });
                for (what, text, ground, least) in [
                    ("text", p.text, p.bg, 4.5), ("dim text", p.text_dim, p.bg, 3.0), ("text of a button", p.text, p.section, 4.0), ("text of a field", p.text_bright, p.field, 4.5),
                    ("selected row", p.selected_text, p.accent_soft, 4.5), ("text on the accent", p.on_accent, p.accent, 3.0), ("warning", p.warn, p.bg, 3.0), ("error", p.error, p.bg, 3.0),
                    ("a number over its fill", p.text_bright, p.value_active, 4.0),
                ] {
                    assert!(contrast(text, ground) >= least, "{name} (light Windows {light}): {what} has contrast {}", contrast(text, ground));
                }
            }
        }
    }

    #[test]
    fn own_colours_stay_readable() {
        // Text as dark as its ground gives way to one that can be read.
        for ground in [[0, 0, 0], [36, 36, 36], [128, 128, 128], [255, 255, 255], [200, 40, 40]] {
            let p = Palette::derived(ground, ground, [10, 116, 224]);
            assert!(contrast(p.text, p.bg) >= 3.0, "{ground:?}");
        }
        // A bright accent takes dark letters, a deep one white.
        assert_ne!(Palette::derived([36; 3], [200; 3], [250, 230, 40]).on_accent, Color32::WHITE);
        assert_eq!(Palette::derived([36; 3], [200; 3], [90, 20, 140]).on_accent, Color32::WHITE);
    }

    #[test]
    fn the_accent_can_be_changed_or_taken_from_windows() {
        let own = ThemeSettings { accent_from: "own".into(), accent: [200, 30, 90], ..Default::default() };
        let p = own.palette(WindowsLook::default());
        assert_eq!(p.accent, rgb(200, 30, 90));
        assert_eq!(p.bg, DARK.bg);
        let windows = ThemeSettings { accent_from: "windows".into(), ..settings("light") };
        assert_eq!(windows.palette(WindowsLook { light: false, accent: Some([0, 153, 188]) }).accent, rgb(0, 153, 188));
        // A navy one would vanish into the dark theme, so it is made lighter.
        let navy = ThemeSettings { accent_from: "windows".into(), ..Default::default() }.palette(WindowsLook { light: false, accent: Some([17, 31, 46]) });
        assert!(contrast(navy.accent, navy.bg) >= 2.0 && navy.accent.b() > navy.accent.r(), "{:?}", navy.accent);
        let black = ThemeSettings { accent_from: "own".into(), accent: [0, 0, 0], ..Default::default() }.palette(WindowsLook::default());
        assert!(contrast(black.accent, black.bg) >= 2.0, "{:?}", black.accent);
        // Without one from Windows the theme keeps its own.
        assert_eq!(windows.palette(WindowsLook::default()).accent, colour(LIGHT.accent));
    }

    #[test]
    fn own_colours_start_from_the_theme_in_use() {
        let mut s = settings("light");
        s.choose("custom", WindowsLook::default());
        assert_eq!(s.background, LIGHT.background);
        // Colours already changed are kept.
        s.background = [10, 20, 30];
        s.choose("dark", WindowsLook::default());
        s.choose("custom", WindowsLook::default());
        assert_eq!(s.background, [10, 20, 30]);
    }

    #[test]
    fn settings_without_a_theme_load() {
        let s: ThemeSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, ThemeSettings::default());
        assert_eq!(s.rounding(), Rounding::SMALL);
    }

    #[test]
    fn rounding_presets_resolve_and_unknown_falls_back() {
        assert_eq!(Rounding::from_name("none"), Rounding::NONE);
        assert_eq!(Rounding::from_name("small"), Rounding::SMALL);
        assert_eq!(Rounding::from_name("medium"), Rounding::MEDIUM);
        assert_eq!(Rounding::from_name("large"), Rounding::LARGE);
        assert_eq!(Rounding::from_name("future_value"), Rounding::SMALL);
    }
}
