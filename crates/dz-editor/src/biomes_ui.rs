//! The biome generator in the editor: its panel, the picture of the biomes over the map, the
//! biomes given to shapes, and running it as one step to undo.
use super::*;
use dz_core::biomes::{self, Biome, BiomeEntry, BiomeForest, BiomeGen, BiomeStones, BiomeSurface, StonePlace, SurfaceRef};
use crate::camera::View;
use dz_core::biomes::waters::{Pick, State, WaterOff, Waters};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Pixels a side of the picture of the biomes over the map.
const PICTURE: usize = 1024;

/// What the editor keeps about the biome generators.
#[derive(Default)]
pub struct Biomes {
    /// The biomes are drawn over the map while their generator is chosen.
    pub show: bool,
    /// Its rivers and lakes are drawn there too.
    pub show_water: bool,
    /// What the layout was made from, and when that was last looked at.
    key: u64,
    looked: Option<Instant>,
    waiting: Option<std::sync::mpsc::Receiver<anyhow::Result<Layout>>>,
    /// Worked out last: for which generator, the shares of its biomes and its plants.
    layout: Option<Layout>,
    /// The key of the picture that lies over the map, 0 for none.
    drawn: u64,
    /// Which waters of the layout are off, kept for as long as the layout and that list last.
    states: std::cell::RefCell<Option<(u64, Vec<WaterOff>, Rc<(Vec<State>, Vec<State>)>)>>,
    /// The water under the pointer in the list of the panel.
    pointed: std::cell::Cell<Option<Pick>>,
    /// Where the button went down on a river or lake with the Select tool.
    pressed: Option<egui::Pos2>,
    /// Surfaces the user went on without, by generator.
    declined: HashSet<(u64, String)>,
}

impl Biomes {
    fn states_of(&self, l: &Layout, off: &[WaterOff]) -> Rc<(Vec<State>, Vec<State>)> {
        let mut kept = self.states.borrow_mut();
        if let Some((_, _, s)) = kept.as_ref().filter(|(key, o, _)| *key == l.key && o == off) { return s.clone(); }
        let s = Rc::new(l.waters.states(off));
        *kept = Some((l.key, off.to_vec(), s.clone()));
        s
    }
}

struct Layout {
    id: u64,
    /// What it was made from, see [`layout_key`].
    key: u64,
    shares: Vec<f32>,
    plants: usize,
    rgba: Vec<u8>,
    waters: Arc<Waters>,
}

/// What the panel needs to know besides the generator.
#[derive(Default)]
pub struct PanelContext {
    own: Vec<Biome>,
    shape_layers: Vec<String>,
    selected_areas: usize,
    /// Set on the map, so there is something to draw over it.
    placed: bool,
    show: bool,
    show_water: bool,
    water: Option<(Arc<Waters>, Rc<(Vec<State>, Vec<State>)>)>,
    layout: Option<(Vec<f32>, usize)>,
    /// The ground is the game's own: only objects are made.
    locked: bool,
    has_satellite: bool,
    max_tile_surfaces: u8,
    /// Metres a side of the map.
    size: f32,
    /// Parts of the game the biomes take files from that are not on the work drive.
    absent: Vec<&'static str>,
    acts: std::cell::RefCell<Vec<Act>>,
    /// True when editing a saved user biome in the library rather than one inside a generator.
    library_biome: bool,
    /// Only what says where the water goes is shown, for that step of the planner.
    pub(super) only_water: bool,
}

enum Act {
    Show(bool),
    ShowWater(bool),
    /// Switches a river or lake off or on.
    Water(Pick),
    AllWater,
    GoToWater(Pick),
    PointWater(Pick),
    /// Gives the selected shapes the biome with this place in the list.
    Shapes(usize),
    /// Keeps the biome with this place in the list in the library.
    Save(usize),
    /// Takes the plants of a forest preset for a forest of a biome.
    Plants(usize, usize, String),
}

/// A biome by its name, as it is shown: the built-in ones are translated.
pub fn shown(name: &str) -> String {
    if biomes::built_in_biomes().iter().any(|x| x.name == name) { t(name) } else { name.to_string() }
}

pub fn name_of(b: &Biome) -> String {
    shown(&b.name)
}

pub fn summary_of(b: &Biome) -> String {
    if biomes::built_in_biomes().iter().any(|x| x.summary == b.summary) { t(&b.summary) } else { b.summary.clone() }
}

pub(super) fn panel_context(app: &App, kind: &GeneratorKind, id: Option<u64>) -> Option<PanelContext> {
    let GeneratorKind::Biomes(g) = kind else { return None };
    let drive = &app.settings.tools.work_drive;
    let mut absent: Vec<&'static str> = g.active().flat_map(|(_, e)| e.biome.expansions()).collect();
    absent.sort();
    absent.dedup();
    absent.retain(|n| !drive.join(if *n == "Sakhal" { r"DZ\surfaces_sakhal" } else { r"DZ\surfaces_takistan" }).is_dir());
    Some(PanelContext {
        own: app.library.biomes.clone(),
        shape_layers: app.doc.as_ref().map(|d| d.world.shape_layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default(),
        selected_areas: app.selected_areas(),
        placed: id.is_some(),
        show: app.biomes.show,
        show_water: app.biomes.show_water,
        water: id.and_then(|id| app.biomes.layout.as_ref().filter(|l| l.id == id)).map(|l| (l.waters.clone(), app.biomes.states_of(l, &g.waters_off))),
        layout: app.biomes.layout.as_ref().filter(|l| Some(l.id) == id).map(|l| (l.shares.clone(), l.plants)),
        locked: id.is_some() && app.ground_locked(),
        has_satellite: app.doc.as_ref().is_some_and(|d| d.world.satellite.is_some()),
        max_tile_surfaces: app.doc.as_ref().map(|d| d.world.meta.max_tile_surfaces).unwrap_or(6),
        size: app.doc.as_ref().map_or(0.0, |d| d.world.meta.size_m()),
        absent,
        acts: Default::default(),
        library_biome: false,
        only_water: false,
    })
}

// ---------------------------------------------------------------- the panel

pub(super) fn panel(ui: &mut egui::Ui, g: &mut BiomeGen, cx: &KindContext) {
    let Some(p) = &cx.biomes else { return };
    let whole = !p.only_water;
    if whole { ui.weak(t("Divides the map, or the shapes it is put on, between biomes and makes the ground, forests, rocks and satellite of each. A shape with a biome of its own always gets that one.")); }
    if p.placed && whole {
        let mut show = p.show;
        if crate::theme::check(ui, &mut show, t("Show the biomes on the map")).on_hover_text(t("Colours the map with the biomes as they would be laid out, before anything is made.")).changed() {
            p.acts.borrow_mut().push(Act::Show(show));
        }
    }
    if let Some((_, plants)) = p.layout.as_ref().filter(|_| g.forests && whole) {
        ui.weak(tf("About {0} trees and bushes", &[&grouped(*plants)]));
        if *plants > biomes::run::MAX_PLANTS {
            ui.colored_label(crate::theme::pal().warn, tf("That is more than {0}, the most one generator can plant: the forests will be made thinner everywhere.", &[&grouped(biomes::run::MAX_PLANTS)]));
        }
    }
    if !p.absent.is_empty() {
        ui.colored_label(crate::theme::pal().warn, tf("These biomes use files of {0}, which are not on the work drive: what is missing is left out.", &[&p.absent.join(", ")]));
    }
    group(ui, "biome_parts", t("What to make"), true, |ui| {
        if whole { ui.add_enabled_ui(!p.locked, |ui| crate::theme::check(ui, &mut g.mask, t("Surface mask"))); }
        if whole && g.mask && !p.locked {
            let max_res = p.max_tile_surfaces.saturating_sub(1);
            g.tile_reserve = g.tile_reserve.min(max_res);
            let budget = g.tile_budget(p.max_tile_surfaces);
            row(ui, &t("Free surfaces per tile"), |ui| {
                let mut r = g.tile_reserve as usize;
                ui.add(egui::DragValue::new(&mut r).range(0..=max_res as usize))
                    .on_hover_text(tf("Leaves this many surface slots free on each texture tile for hand painting. With the project limit at {0}, the generator uses at most {1} per tile.", &[&p.max_tile_surfaces.to_string(), &budget.to_string()]));
                g.tile_reserve = r as u8;
                ui.weak(tf("max {0} of {1}", &[&budget.to_string(), &p.max_tile_surfaces.to_string()]));
            });
        }
        if whole {
            crate::theme::check(ui, &mut g.forests, t("Forests and bushes"));
            crate::theme::check(ui, &mut g.rocks, t("Rocks and stones"));
            ui.add_enabled_ui(!p.locked, |ui| crate::theme::check(ui, &mut g.satellite, t("Satellite image")));
        }
        ui.add_enabled_ui(!p.locked, |ui| crate::theme::check(ui, &mut g.water, t("Ponds and lakes")));
        ui.add_enabled_ui(!p.locked, |ui| crate::theme::check(ui, &mut g.streams, t("Streams and rivers")));
        if whole {
            ui.add_enabled_ui(!p.locked, |ui| crate::theme::check(ui, &mut g.wetlands, t("Wetlands")));
            if p.placed && (g.water || g.streams) && !p.locked {
                crate::theme::check(ui, &mut g.keep_water, t("Keep the water that was made")).on_hover_text(t("Running the generator again leaves its rivers and lakes where they are, whatever was built since. Switch it off to have new ones."));
            }
        }
        if p.locked { ui.weak(t("A map of the game keeps its ground and satellite, so only the forests and rocks are made.")); }
    });
    if p.placed && !p.locked && (g.water || g.streams) {
        group(ui, "biome_water", t("Rivers and lakes on the map"), true, |ui| water_ui(ui, g, p));
    }
    group(ui, "biome_list", t("Biomes"), true, |ui| {
        crate::theme::check(ui, &mut g.fit_heights, t("Fit the heights to the map")).on_hover_text(tf("Moves the belts of forest and the snow of the biomes up or down with the highest point of the map. Their heights are made for land up to {0} m above the sea. Off: they stay as written in each biome.", &[&format!("{:.0}", biomes::BELTS_TOP)]));
        list(ui, g, cx, p);
        if let Some(fits) = g.regions.as_ref().filter(|_| p.placed).map(|r| r.fits(g, p.size)) {
            if fits {
                ui.weak(t("The regions are those Realistic terrain shaped the land for."));
            } else {
                ui.colored_label(crate::theme::pal().warn, t("The biomes or the climate changed since the land was shaped for them. Run Realistic terrain again to fit the land."));
            }
            if crate::theme::button(ui, t("Lay the regions out again")).on_hover_text(t("Forgets the regions the land was shaped for: the climate lays the biomes out on the terrain as it is now.")).clicked() { g.regions = None; }
        }
        if let Some(name) = dz_core::landform::preset_for(g) {
            ui.weak(tf("The preset {0} of the Realistic terrain generator suits these biomes.", &[&t(name)]));
        }
    });
    if g.active().count() > 1 {
        group(ui, "biome_climate", t("Climate"), false, |ui| climate(ui, g));
        group(ui, "biome_borders", t("Regions and borders"), false, |ui| {
            number(ui, t("Size of regions m"), &mut g.region_m, 200.0..=10000.0);
            number(ui, t("Smallest region ha"), &mut g.min_region_ha, 0.0..=500.0);
            number(ui, t("Width of the border m"), &mut g.border_m, 0.0..=600.0);
            number(ui, t("Ragged border m"), &mut g.ragged_m, 0.0..=300.0);
            number(ui, t("Patches across the border"), &mut g.patches, 0.0..=1.0);
        });
    }
    if g.water && !p.locked {
        group(ui, "biome_ponds", t("Ponds and lakes"), false, |ui| {
            let s = &mut g.ponds;
            let _ = hinted(ui, t("Per km²"), &mut s.per_km2, 0.0..=20.0, t("About how many in a square kilometre of a biome whose amount of ponds is 1."));
            range_row(ui, t("Length m"), &mut s.min_m, &mut s.max_m, 4.0..=3000.0, 1.0);
            let _ = hinted(ui, t("Lakes among them"), &mut s.lakes, 0.0..=1.0, t("0 makes most of them about as small as the shortest length, 1 spreads them evenly up to the longest."));
            let _ = hinted(ui, t("Longer than wide"), &mut s.elongation, 1.0..=6.0, t("How many times longer than wide they may be. 1 makes them round."));
            let _ = hinted(ui, t("Uneven shore"), &mut s.irregular, 0.0..=1.0, t("0 gives a smooth shore, 1 deep bays and points."));
            let _ = hinted(ui, t("Steepest ground °"), &mut s.max_slope, 0.0..=20.0, t("How much the ground under a pond may slope. Ponds go only where it is flatter."));
            let _ = hinted(ui, t("Low places first"), &mut s.lowland, 0.0..=1.0, t("How much hollows and valleys are preferred to open ground."));
            let _ = hinted(ui, t("In hollows"), &mut s.from_hollows, 0.0..=1.0, t("The share of them that fill the hollows of the ground, shaped by where the water would stand. Streams run into them and out again. The rest go on flat, low land."));
            let _ = hinted(ui, t("Distance m"), &mut s.gap_m, 0.0..=500.0, t("From one pond to the next, and from roads and buildings."));
            crate::theme::check(ui, &mut s.dig, t("Modify the terrain"));
            ui.add_enabled_ui(s.dig, |ui| {
                number(ui, t("Depth"), &mut s.depth, 0.3..=30.0);
                number(ui, t("Blend"), &mut s.blend, 0.0..=80.0);
                number(ui, t("Bank width m"), &mut s.bank, 0.0..=100.0);
            });
            ui.weak(t("Each biome sets how many ponds it has and the look of their water in Edit the biome. The water is a model of the Pond generator, packed into the map by Build."));
            pond_shore_ui(ui, "biome_pond", &mut s.shore, cx, g.mask, false);
        });
    }
    if g.streams && !p.locked {
        group(ui, "biome_streams", t("Streams and rivers"), false, |ui| {
            find_fields(ui, &mut g.river.find);
            river_fields(ui, "biome_river", &mut g.river, false, false);
            ui.weak(t("Streams run where water gathers on the terrain and widen as they go. Each biome sets how wide its streams are in Edit the biome, 0 for none."));
            pond_shore_ui(ui, "biome_river", &mut g.river.shore, cx, g.mask, false);
        });
    }
    if whole { panel_land(ui, g, cx, p); }
    if !cx.hide_seed {
        crate::library_ui::seed_row(ui, false, dz_core::library::SeedMut::U32(&mut g.seed));
    }
}

/// The settings of all but the water.
fn panel_land(ui: &mut egui::Ui, g: &mut BiomeGen, cx: &KindContext, p: &PanelContext) {
    group(ui, "biome_beach", t("Coast and beaches"), false, |ui| {
        if g.mask && !p.locked {
            crate::theme::check(ui, &mut g.beach.paint, t("Paint beaches"));
            ui.add_enabled_ui(g.beach.paint, |ui| {
                layer_pick(ui, "biome_beach_surface", t("Beach surface"), &mut g.beach.surface, &cx.layers, &cx.layer_pics);
                number(ui, t("Beach height above sea m"), &mut g.beach.height_m, 0.0..=15.0);
                number(ui, t("Steepest beach °"), &mut g.beach.max_slope, 5.0..=60.0);
                number(ui, t("Ragged edge m"), &mut g.beach.ragged_m, 0.0..=5.0);
            });
        }
        if g.forests {
            let _ = hinted(ui, t("Keep trees from sea m"), &mut g.beach.tree_margin_m, 0.0..=50.0, t("Distance from the sea kept free of trees and bushes, so forests never step into the water."));
        }
        crate::theme::check(ui, &mut g.beach.objects, t("Place beach objects"))
            .on_hover_text(t("Places small coastal stones, driftwood, reeds, coastal shrubs and optional boats along sea beaches."));
        if g.beach.objects {
            use dz_core::biomes::{BeachPresets, BeachStyle};
            let prev_style = g.beach.style;
            row(ui, &t("Beach style"), |ui| {
                beach_style_combo(ui, "biome_beach_style", &mut g.beach.style);
            });
            if g.beach.style == BeachStyle::Custom && prev_style != BeachStyle::Custom && g.beach.custom.is_empty() {
                g.beach.custom = BeachPresets::for_style(prev_style);
            }
            number(ui, t("Density"), &mut g.beach.density, 0.1..=4.0);
            crate::theme::check(ui, &mut g.beach.wrecks, t("Boats and wrecks"))
                .on_hover_text(t("Places rare fishing boats and buoys along the beach."));
            if g.beach.style == BeachStyle::Custom {
                beach_presets_ui(ui, "biome_beach", &mut g.beach.custom, g.beach.wrecks, cx);
            }
        }
    });
    if g.forests {
        group(ui, "biome_forests", t("Forests"), false, |ui| {
            number(ui, t("Amount of forest"), &mut g.forest_cover, 0.0..=3.0);
            number(ui, t("Density of the trees"), &mut g.forest_density, 0.1..=3.0);
            number(ui, t("Size of woods and clearings m"), &mut g.forest_patch_m, 60.0..=3000.0);
            number(ui, t("Bushes along the edge m"), &mut g.forest_edge_m, 0.0..=60.0);
        });
    }
    if g.rocks {
        group(ui, "biome_rocks", t("Rocks and stones"), false, |ui| number(ui, t("Amount of rocks"), &mut g.rock_amount, 0.0..=5.0));
    }
    if g.forests || g.rocks || g.beach.objects {
        group(ui, "biome_existing", t("What is there already"), false, |ui| {
            number(ui, t("Distance from roads m"), &mut g.road_gap, 0.0..=60.0);
            number(ui, t("Distance from buildings m"), &mut g.building_gap, 0.0..=100.0);
            number(ui, t("Distance from other objects m"), &mut g.object_gap, 0.0..=30.0);
            if !p.shape_layers.is_empty() || !g.keep_off.is_empty() {
                row(ui, &t("Nothing grows on"), |ui| {
                    let shown = if g.keep_off.is_empty() { t("Choose layers of shapes...") } else { g.keep_off.join(", ") };
                    egui::ComboBox::from_id_salt("biome_keep_off").width(ui.available_width()).selected_text(shown).truncate().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
                        let gone: Vec<String> = g.keep_off.iter().filter(|l| !p.shape_layers.contains(l)).cloned().collect();
                        for l in p.shape_layers.iter().chain(&gone) {
                            let mut on = g.keep_off.contains(l);
                            if ui.checkbox(&mut on, l).changed() {
                                if on { g.keep_off.push(l.clone()) } else { g.keep_off.retain(|k| k != l) }
                            }
                        }
                    }).response.on_hover_text(t("Trees, rocks and ponds stay off the polygons of these layers, as the planner has it with the fields."));
                });
            }
            let back = t("They come back when the generator is deleted. Locked objects and those of other generators and roads stay.");
            crate::theme::check(ui, &mut g.replace_plants, t("Replace the trees and bushes there")).on_hover_text(&back);
            crate::theme::check(ui, &mut g.replace_rocks, t("Replace the rocks there")).on_hover_text(&back);
        });
    }
    if g.satellite && !p.locked {
        group(ui, "biome_satellite", t("Satellite"), false, |ui| {
            crate::satellite::gen_fields(ui, &mut g.sat);
            ui.weak(t("Biomes with a satellite style of their own keep it. Set it in Edit the biome."));
            if !p.has_satellite { ui.weak(t("The project has no satellite image yet: a new one is made, with the metres a pixel set in the Satellite tool.")); }
        });
    }
}

/// A number with a space between the thousands.
/// A number with a hint; true when it changed.
fn hinted(ui: &mut egui::Ui, label: String, v: &mut f32, range: std::ops::RangeInclusive<f32>, hint: String) -> bool {
    crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(v, range)).on_hover_text(hint).changed()
}

fn grouped(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 { out.push('\u{a0}'); }
        out.push(c);
    }
    out
}

fn list(ui: &mut egui::Ui, g: &mut BiomeGen, cx: &KindContext, p: &PanelContext) {
    let mut remove = None;
    let several = g.biomes.len() > 1;
    for (i, e) in g.biomes.iter_mut().enumerate() {
        ui.push_id(("biome", i), |ui| {
            let title = name_of(&e.biome);
            details_search::part(ui, &title, |ui| { egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.color_edit_button_srgb(&mut e.biome.color).on_hover_text(t("Its colour on the map of the biomes"));
                    ui.checkbox(&mut e.on, egui::RichText::new(name_of(&e.biome)).strong()).on_hover_text(summary_of(&e.biome));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() { remove = Some(i); }
                        if let Some(s) = p.layout.as_ref().filter(|_| e.on).and_then(|l| l.0.get(i)) {
                            ui.weak(format!("{:.0}%", s * 100.0)).on_hover_text(t("Part of the land it gets"));
                        }
                    });
                });
                if several {
                    crate::theme::slider_field(ui, &t("Share"), crate::theme::ValueField::new(&mut e.share, 0.0..=100.0)).on_hover_text(t("How much of the land it gets against the other biomes. 0 only inside its shapes."));
                    row(ui, &t("Shape layer"), |ui| {
                        let now = if e.shape_layer.is_empty() { t("(none)") } else { e.shape_layer.clone() };
                        egui::ComboBox::from_id_salt("biome_layer").selected_text(now).show_ui(ui, |ui| {
                            ui.selectable_value(&mut e.shape_layer, String::new(), t("(none)"));
                            for l in &p.shape_layers { ui.selectable_value(&mut e.shape_layer, l.clone(), l); }
                        }).response.on_hover_text(t("All polygons of this layer get the biome."));
                    });
                    if p.placed && ui.add_enabled(p.selected_areas > 0, egui::Button::new(t("Give it to the selected shapes"))).on_hover_text(t("The selected polygons get this biome, whatever the climate. It is kept with the shape, as its attribute Biome.")).clicked() {
                        p.acts.borrow_mut().push(Act::Shapes(i));
                    }
                }
                crate::theme::fold(ui, "biome_edit", &t("Edit the biome"), false, false, |ui| biome_fields(ui, i, &mut e.biome, cx, p));
            }); });
        });
    }
    if let Some(i) = remove { g.biomes.remove(i); }
    if g.biomes.iter().all(|b| !b.on) { ui.colored_label(crate::theme::pal().warn, t("Switch at least one biome on")); }
    let room = g.biomes.len() < biomes::MAX_BIOMES;
    ui.add_enabled_ui(room, |ui| {
        ui.menu_button(format!("+ {}", t("Add a biome")), |ui| {
            for b in biomes::all(&p.own) {
                if crate::theme::button(ui, name_of(b)).on_hover_text(summary_of(b)).clicked() {
                    let mut biome = b.clone();
                    // Shapes tell biomes apart by their names.
                    let taken = |n: &str| g.biomes.iter().any(|e| e.biome.name == n);
                    if taken(&biome.name) { biome.name = (2..).map(|k| format!("{} {k}", name_of(b))).find(|n| !taken(n)).unwrap_or_default(); }
                    g.biomes.push(BiomeEntry { share: 25.0, biome, ..Default::default() });
                    ui.close_menu();
                }
            }
        });
    });
}

fn climate(ui: &mut egui::Ui, g: &mut BiomeGen) {
    crate::theme::check(ui, &mut g.keep_shares, t("Keep the shares")).on_hover_text(t("On: every biome gets its share of the land, the coldest places going to the coldest biome and so on. Off: only the climate decides, and a biome that suits no place gets none."));
    climate_fields(ui, &mut g.climate);
}

/// The fields of a climate, shared by the Biomes and the Realistic terrain generators.
pub fn climate_fields(ui: &mut egui::Ui, c: &mut dz_core::climate::Climate) {
    number(ui, t("Temperature at the sea °C"), &mut c.temperature, -20.0..=35.0);
    number(ui, t("Colder every 100 m up °C"), &mut c.drop_per_100m, 0.0..=5.0);
    number(ui, t("Colder on one side °C"), &mut c.north_south, 0.0..=40.0);
    crate::theme::slider_field(ui, &t("Cold side °"), crate::theme::ValueField::new(&mut c.cold_side, 0.0..=360.0)).on_hover_text(t("0 north, 90 east, 180 south, 270 west."));
    crate::theme::slider_field(ui, &t("Moisture"), crate::theme::ValueField::new(&mut c.moisture, 0.0..=1.0)).on_hover_text(t("0 desert, 1 swamp."));
    number(ui, t("Wetter near water"), &mut c.water, 0.0..=1.0);
    number(ui, t("Wetter in valleys"), &mut c.valleys, 0.0..=1.0);
    crate::theme::slider_field(ui, &t("Rain shadow"), crate::theme::ValueField::new(&mut c.rain_shadow, 0.0..=1.0)).on_hover_text(t("How much the wind and the hills share out the rain: wet slopes facing the wind, dry land behind the ranges. 0 for even rain."));
    ui.add_enabled_ui(c.rain_shadow > 0.0, |ui| {
        crate::theme::slider_field(ui, &t("Wind from °"), crate::theme::ValueField::new(&mut c.wind_from, 0.0..=360.0)).on_hover_text(t("Where the rainy wind comes from: 0 north, 90 east, 180 south, 270 west."));
    });
}

/// The surface a part of a biome uses: the one found for it, or a layer chosen by hand.
fn surface_row(ui: &mut egui::Ui, salt: &str, label: String, s: &mut SurfaceRef, cx: &KindContext) {
    layer_pick(ui, salt, label, &mut s.layer, &cx.layers, &cx.layer_pics);
}

/// The bin that takes a part of a biome away, at the end of its row.
fn bin(ui: &mut egui::Ui) -> bool {
    ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked()
}

fn biome_fields(ui: &mut egui::Ui, index: usize, b: &mut Biome, cx: &KindContext, p: &PanelContext) {
    row(ui, &t("Name"), |ui| {
        let mut name = name_of(b);
        // Shapes know the biome by its name, so it always has one.
        if ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).changed() && !name.trim().is_empty() {
            // The land of a built-in biome goes by its name when it has none of its own.
            b.relief = Some(b.relief());
            b.name = name;
        }
    });
    let [lo, hi] = &mut b.temperature;
    range_row(ui, t("Temperature °C"), lo, hi, -30.0..=40.0, 0.2);
    let [lo, hi] = &mut b.moisture;
    range_row(ui, t("Moisture"), lo, hi, 0.0..=1.0, 0.01);
    let mut amount = b.ponds.unwrap_or(1.0);
    if hinted(ui, t("Ponds and lakes"), &mut amount, 0.0..=10.0, t("How many against the number set in the generator: 0 none, 2 twice as many.")) {
        b.ponds = Some(amount);
    }
    let mut amount = b.streams.unwrap_or(1.0);
    if hinted(ui, t("Streams and rivers"), &mut amount, 0.0..=3.0, t("How wide against the width set in the generator: 0 none, 2 twice as wide.")) {
        b.streams = Some(amount);
    }
    let mut wet = b.wetlands.unwrap_or(0.0);
    if hinted(ui, t("Wetlands"), &mut wet, 0.0..=1.0, t("Share of flat, low ground in this biome covered by shallow marsh pools using vanilla pond_50x50.p3d: 0 none, 0.35 about a third.")) {
        b.wetlands = (wet > 0.0).then_some(wet);
    }
    row(ui, &t("Water of the ponds"), |ui| {
        let usual = t("By the satellite style");
        let now = b.pond_style.map_or(usual.clone(), |s| t(s.name()));
        egui::ComboBox::from_id_salt(("biome_pond_style", index)).selected_text(now).show_ui(ui, |ui| {
            ui.selectable_value(&mut b.pond_style, None, &usual);
            for s in dz_core::ponds::PondStyle::ALL { ui.selectable_value(&mut b.pond_style, Some(s), t(s.name())); }
        });
    });
    row(ui, &t("Satellite style"), |ui| {
        let styles = crate::satellite::styles();
        let usual = t("As in the generator");
        let now = b.sat_style.and_then(|s| styles.iter().find(|x| x.0 == s)).map_or(usual.clone(), |x| x.1.clone());
        egui::ComboBox::from_id_salt(("biome_sat_style", index)).selected_text(now).show_ui(ui, |ui| {
            ui.selectable_value(&mut b.sat_style, None, &usual).on_hover_text(t("The style chosen in the Satellite group of the generator."));
            for (s, name, hint) in &styles { ui.selectable_value(&mut b.sat_style, Some(*s), name).on_hover_text(hint); }
        }).response.on_hover_text(t("How the satellite of this biome is painted. Where two biomes with different styles meet, the two mix in a narrow band."));
    });
    let mut dry = b.dry_grass.unwrap_or(0.0);
    if hinted(ui, t("Dry grass"), &mut dry, 0.0..=1.0, t("How far the grass has dried to straw on the satellite: 0 fresh, 1 straw. Works in the styles of Chernarus, Livonia and Sakhal.")) {
        b.dry_grass = (dry > 0.0).then_some(dry);
    }
    {
        use dz_core::biomes::{BeachPresets, BeachStyle};
        let prev_beach = b.beach_style;
        row(ui, &t("Beach style"), |ui| {
            beach_style_combo(ui, ("biome_own_beach_style", index), &mut b.beach_style);
        });
        if b.beach_style == BeachStyle::Custom && prev_beach != BeachStyle::Custom && b.beach_objects.is_empty() {
            b.beach_objects = BeachPresets::for_style(prev_beach);
        }
        if b.beach_style == BeachStyle::Custom {
            beach_presets_ui(ui, &format!("biome_own_beach_{index}"), &mut b.beach_objects, true, cx);
        }
    }
    crate::theme::fold(ui, "biome_relief", &t("Shape of the land"), false, false, |ui| relief(ui, b));
    crate::theme::fold(ui, "biome_surfaces", &format!("{} ({})", t("Surfaces"), b.surfaces.len()), false, false, |ui| surfaces(ui, &mut b.surfaces, cx));
    crate::theme::fold(ui, "biome_forests", &format!("{} ({})", t("Forests"), b.forests.len()), false, false, |ui| forests(ui, index, b, cx, p));
    crate::theme::fold(ui, "biome_rocks", &t("Rocks and stones"), false, false, |ui| rocks(ui, b, cx));
    if !p.library_biome && crate::theme::button(ui, t("Save as my biome")).on_hover_text(t("Keeps the biome with its changes in the library, for other maps too.")).clicked() {
        p.acts.borrow_mut().push(Act::Save(index));
    }
}

/// The shape of its land in the Realistic terrain generator.
fn relief(ui: &mut egui::Ui, b: &mut Biome) {
    ui.weak(t("How the Realistic terrain generator shapes the land of this biome when Shape the land by biome is on. 1 is as in the step."));
    let mut r = b.relief();
    let _ = hinted(ui, t("Height of the hills"), &mut r.height, 0.0..=3.0, t("Times the height of the Uplift step: 0.05 is flat as a swamp, 0.7 old hills, 1.7 high mountains."));
    let _ = hinted(ui, t("Cutting of the rivers"), &mut r.rivers, 0.0..=3.0, t("Times how hard the rivers cut. More gives deeper valleys."));
    let _ = hinted(ui, t("Rounding of the slopes"), &mut r.creep, 0.0..=3.0, t("Times how much soil creeps down and smooths the slopes. Little leaves bare, sharp land, much gives soft hills."));
    let _ = hinted(ui, t("Width of the valley floors"), &mut r.floors, 0.0..=3.0, t("Times the width of the flat floors along the big rivers."));
    let _ = hinted(ui, t("Sharp crests"), &mut r.crests, 0.0..=3.0, t("Times the strength of the Sharpen ridges step."));
    let _ = hinted(ui, t("Rock benches"), &mut r.benches, 0.0..=2.0, t("Times the strength of the Terraces step: steps of hard rock on the slopes, as in dry country."));
    let _ = hinted(ui, t("Small bumps"), &mut r.roughness, 0.0..=3.0, t("Times the fine roughness of the Detail step."));
    let _ = hinted(ui, t("Dunes m"), &mut r.dunes, 0.0..=30.0, t("Height of the sand dunes on open, flat ground. They lie across the wind of the climate, with their steep side away from it. 0 for none."));
    let _ = hinted(ui, t("Wet hollows m"), &mut r.hollows, 0.0..=5.0, t("Depth of the shallow hollows on flat ground where water stands, as in swamps and bogs. 0 for none."));
    if r != b.relief() { b.relief = Some(r); }
    if ui.add_enabled(b.relief() != b.usual_relief(), egui::Button::new(t("Back to the usual shape"))).on_hover_text(t("The shape a built-in biome comes with; for a biome of your own, the steps as they are.")).clicked() {
        b.relief = Some(b.usual_relief());
    }
}

/// Edits a user biome saved in the library directly in the Details panel.
pub fn library_details(app: &mut App, ui: &mut egui::Ui, name: &str) {
    let Some(pos) = app.library.biomes.iter().position(|b| b.name == name) else {
        app.edit_biome = None;
        return;
    };
    let mut b = app.library.biomes[pos].clone();
    let before = b.clone();
    let cx = super::context(app, &[]);
    let p = PanelContext { library_biome: true, ..Default::default() };
    let color = egui::Color32::from_rgb(b.color[0], b.color[1], b.color[2]);
    details_search::keep(ui, |ui| crate::theme::details_head(ui, crate::icons::GLOBE_HEMISPHERE_WEST, color, &b.name, &t("Biomes")));
    biome_fields(ui, pos, &mut b, &cx, &p);
    if b != before {
        let renamed = b.name != before.name;
        let new_name = b.name.clone();
        app.library.biomes[pos] = b;
        app.lib_dirty = true;
        if renamed {
            let old_key = format!("biome:{}", before.name);
            let home = app.library.home(&old_key).to_string();
            if !home.is_empty() {
                app.library.move_homes_to_library_folder(&home, &[format!("biome:{new_name}")]);
            }
            app.edit_biome = Some(new_name);
        }
    }
}

fn beach_style_combo(ui: &mut egui::Ui, salt: impl std::hash::Hash, style: &mut dz_core::biomes::BeachStyle) {
    use dz_core::biomes::BeachStyle;
    let label = |s: BeachStyle| match s {
        BeachStyle::ByBiome => t("By biome"),
        BeachStyle::Chernarus => t("Chernarus"),
        BeachStyle::Livonia => t("Livonia"),
        BeachStyle::Sakhal => t("Sakhal"),
        BeachStyle::SakhalVolcanic => t("Sakhal (volcanic)"),
        BeachStyle::Takistan => t("Takistan (Nasdara)"),
        BeachStyle::Custom => t("Custom"),
    };
    egui::ComboBox::from_id_salt(salt)
        .selected_text(label(*style))
        .show_ui(ui, |ui| {
            for s in [BeachStyle::ByBiome, BeachStyle::Chernarus, BeachStyle::Livonia, BeachStyle::Sakhal, BeachStyle::SakhalVolcanic, BeachStyle::Takistan, BeachStyle::Custom] {
                ui.selectable_value(style, s, label(s));
            }
        });
}

fn beach_presets_ui(ui: &mut egui::Ui, salt: &str, p: &mut dz_core::biomes::BeachPresets, wrecks: bool, cx: &KindContext) {
    group(ui, &format!("{salt}_stones"), t("Beach stones"), false, |ui| {
        objects_ui(ui, &mut p.stones, cx);
    });
    group(ui, &format!("{salt}_waterline"), t("Waterline (reeds and sea ice)"), false, |ui| {
        objects_ui(ui, &mut p.waterline, cx);
    });
    group(ui, &format!("{salt}_driftwood"), t("Driftwood"), false, |ui| {
        objects_ui(ui, &mut p.driftwood, cx);
    });
    group(ui, &format!("{salt}_shrubs"), t("Beach shrubs"), false, |ui| {
        objects_ui(ui, &mut p.shrubs, cx);
    });
    if wrecks {
        group(ui, &format!("{salt}_wrecks"), t("Boats and wrecks"), false, |ui| {
            objects_ui(ui, &mut p.wreck_objects, cx);
        });
    }
}

fn surfaces(ui: &mut egui::Ui, list: &mut Vec<BiomeSurface>, cx: &KindContext) {
    ui.weak(t("Each rule paints its surface where the height and slope fit; later rules paint over earlier ones."));
    ui.weak(t("Heights are above the sea level."));
    let mut remove = None;
    for (i, r) in list.iter_mut().enumerate() {
        ui.push_id(("surface", i), |ui| {
            let name = if r.surface.role.is_empty() { t("Surface") } else { t(&r.surface.role) };
            details_search::part(ui, &name, |ui| { egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(&name);
                    if bin(ui) { remove = Some(i); }
                });
                surface_row(ui, "layer", t("Surface"), &mut r.surface, cx);
                range_row(ui, t("Height m"), &mut r.min_height, &mut r.max_height, -1000.0..=9000.0, 1.0);
                range_row(ui, t("Slope °"), &mut r.min_slope, &mut r.max_slope, 0.0..=90.0, 0.5);
                number(ui, t("Blotch size m"), &mut r.noise_scale, 0.0..=2000.0);
                number(ui, t("Coverage"), &mut r.coverage, 0.0..=1.0);
                conditions_ui(ui, &mut r.conditions);
            }); });
        });
    }
    if let Some(i) = remove { list.remove(i); }
    if crate::theme::button(ui, format!("+ {}", t("Add rule"))).clicked() { list.push(BiomeSurface::default()); }
}

fn forests(ui: &mut egui::Ui, index: usize, b: &mut Biome, cx: &KindContext, p: &PanelContext) {
    let mut remove = None;
    for (i, f) in b.forests.iter_mut().enumerate() {
        ui.push_id(("forest", i), |ui| {
            let name = t(&f.name);
            details_search::part(ui, &name, |ui| { egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(&name);
                    if bin(ui) { remove = Some(i); }
                });
                crate::theme::slider_field(ui, &t("Covers"), crate::theme::ValueField::new(&mut f.cover, 0.0..=1.0)).on_hover_text(t("Part of the land of the biome under this forest, 0 to 1."));
                number(ui, t("Per hectare"), &mut f.density, 1.0..=2000.0);
                range_row(ui, t("Height m"), &mut f.min_height, &mut f.max_height, -200.0..=9000.0, 1.0);
                number(ui, t("Max slope"), &mut f.max_slope, 0.0..=90.0);
                surface_row(ui, "floor", t("Ground under the trees"), &mut f.floor, cx);
                crate::theme::check(ui, &mut f.edge, t("Bushes along its edge"));
                conditions_ui(ui, &mut f.conditions);
                crate::theme::fold(ui, "plants", &format!("{} ({})", t("Plants"), f.plants.len()), false, false, |ui| {
                    let mut from = String::new();
                    forest_field(ui, &t("Take from a preset"), "plants_from", &mut from, cx, Some(t("Choose...")), None);
                    if !from.is_empty() { p.acts.borrow_mut().push(Act::Plants(index, i, from)); }
                    let mut gone = None;
                    for (k, (m, weight)) in f.plants.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(weight).speed(0.05).range(0.0..=1000.0)).on_hover_text(t("Weight"));
                            ui.add(egui::Label::new(m.as_str()).truncate());
                            if ui.small_button("✖").clicked() { gone = Some(k); }
                        });
                    }
                    if let Some(k) = gone { f.plants.remove(k); }
                });
            }); });
        });
    }
    if let Some(i) = remove { b.forests.remove(i); }
    if crate::theme::button(ui, format!("+ {}", t("Add a forest"))).clicked() { b.forests.push(BiomeForest { name: t("Forest"), ..Default::default() }); }
    number(ui, t("Bushes along the edge per ha"), &mut b.edge_density, 0.0..=2000.0);
}

fn rocks(ui: &mut egui::Ui, b: &mut Biome, cx: &KindContext) {
    let mut on = b.cliffs.is_some();
    if crate::theme::check(ui, &mut on, t("Rocks on steep slopes")).changed() { b.cliffs = on.then(Default::default); }
    if let Some(c) = &mut b.cliffs {
        ui.push_id("cliffs", |ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                number(ui, t("Slopes steeper than °"), &mut c.min_slope, 15.0..=75.0);
                number(ui, t("Per hectare"), &mut c.density, 0.5..=200.0);
                number(ui, t("Minimum distance"), &mut c.min_distance, 1.0..=60.0);
                number(ui, t("Sunk into the slope"), &mut c.sink, 0.0..=1.0);
                number(ui, t("Follow the slope"), &mut c.slope_align, 0.0..=1.0);
                number(ui, t("Random tilt ±°"), &mut c.random_tilt, 0.0..=30.0);
                objects_ui(ui, &mut c.objects, cx);
            });
        });
    }
    let mut remove = None;
    for (i, s) in b.stones.iter_mut().enumerate() {
        ui.push_id(("stones", i), |ui| {
            details_search::part(ui, &t("Stones"), |ui| { egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(t("Stones"));
                    if bin(ui) { remove = Some(i); }
                });
                row(ui, &t("Where"), |ui| {
                    crate::theme::segmented(ui, &mut s.place, &[
                        (StonePlace::Anywhere, t("Everywhere"), String::new()),
                        (StonePlace::Forest, t("In forests"), String::new()),
                        (StonePlace::Open, t("In the open"), String::new()),
                    ]);
                });
                preset_pick(ui, &mut s.rule.preset, cx);
                if s.rule.preset.is_none() { models_list(ui, &mut s.rule.models, cx); }
                number(ui, t("Per hectare"), &mut s.rule.density, 0.1..=600.0);
                number(ui, t("Minimum distance"), &mut s.rule.min_distance, 0.5..=100.0);
                range_row(ui, t("Slope °"), &mut s.rule.min_slope, &mut s.rule.max_slope, 0.0..=90.0, 0.5);
                range_row(ui, t("Scale"), &mut s.rule.scale_min, &mut s.rule.scale_max, 0.1..=4.0, 0.01);
                conditions_ui(ui, &mut s.rule.conditions);
            }); });
        });
    }
    if let Some(i) = remove { b.stones.remove(i); }
    if crate::theme::button(ui, format!("+ {}", t("Add stones"))).clicked() { b.stones.push(BiomeStones::default()); }
}

// ---------------------------------------------------------------- what the panel asks for

/// Where the generator of a panel is kept.
#[derive(Clone, Copy)]
pub(super) enum Owner {
    Map(u64),
    Library(u64),
}

fn gen_mut(app: &mut App, owner: Owner) -> Option<&mut BiomeGen> {
    let kind = match owner {
        Owner::Map(id) => &mut app.doc.as_mut()?.world.generators.iter_mut().find(|g| g.id == id)?.kind,
        Owner::Library(id) => &mut app.library.generators.iter_mut().find(|g| g.id == id)?.kind,
    };
    if let GeneratorKind::Biomes(g) = kind { Some(g) } else { None }
}

/// The names of the biomes of a generator, to see which were renamed.
pub(super) fn names(g: &GeneratorKind) -> Vec<String> {
    if let GeneratorKind::Biomes(g) = g { g.biomes.iter().map(|e| e.biome.name.clone()).collect() } else { Vec::new() }
}

/// Shapes follow a biome that gets another name.
pub(super) fn follow_names(w: &mut World, before: &[String], after: &[String]) {
    if before.len() != after.len() { return; }
    for (old, new) in before.iter().zip(after).filter(|(a, b)| a != b) {
        if after.contains(old) { continue; }
        for s in w.shape_layers.iter_mut().flat_map(|l| &mut l.shapes) {
            if biomes::map::shape_biome(s).is_some_and(|n| n.eq_ignore_ascii_case(old)) { biomes::map::set_shape_biome(s, Some(new)); }
        }
    }
}

/// Does what was clicked in the panel.
pub(super) fn apply(app: &mut App, owner: Owner, cx: &KindContext) {
    let Some(p) = &cx.biomes else { return };
    for act in p.acts.take() {
        match act {
            Act::Show(on) => app.biomes.show = on,
            Act::ShowWater(on) => app.biomes.show_water = on,
            Act::Water(pick) => if let Owner::Map(id) = owner { switch_water(app, id, pick) },
            Act::AllWater => if let Owner::Map(id) = owner { change_water(app, id, Vec::clear) },
            Act::GoToWater(pick) => if let Some(spot) = app.biomes.layout.as_ref().and_then(|l| water_spot(&l.waters, pick)) { crate::goto::fly_to(app, spot) },
            Act::PointWater(pick) => app.biomes.pointed.set(Some(pick)),
            Act::Shapes(i) => {
                let Some(name) = gen_mut(app, owner).and_then(|g| g.biomes.get(i)).map(|e| e.biome.name.clone()) else { continue };
                let chosen: Vec<_> = app.shape.selection.iter().copied().collect();
                let n = give_shapes(app, &chosen, Some(&name));
                app.info(tf("{0} shapes got the biome {1}", &[&n.to_string(), &shown(&name)]));
            }
            Act::Save(i) => {
                let Some(b) = gen_mut(app, owner).and_then(|g| g.biomes.get(i)).map(|e| e.biome.clone()) else { continue };
                let old = b.name.clone();
                let name = app.library.add_biome(b);
                app.lib_dirty = true;
                if let Some(e) = gen_mut(app, owner).and_then(|g| g.biomes.get_mut(i)) { e.biome.name = name.clone(); }
                if let (Owner::Map(_), Some(d)) = (owner, &mut app.doc) { follow_names(&mut d.world, &[old], std::slice::from_ref(&name)); }
                app.info(tf("The biome {0} is in the library now", &[&name]));
            }
            Act::Plants(i, f, preset) => {
                let Some(from) = gen::find_forest_preset(&preset, &app.library.all_forest_presets()) else { continue };
                if let Some(f) = gen_mut(app, owner).and_then(|g| g.biomes.get_mut(i)).and_then(|e| e.biome.forests.get_mut(f)) {
                    f.plants = from.weights;
                    if from.density_per_ha > 0.0 { f.density = from.density_per_ha; }
                }
            }
        }
    }
}

/// Gives polygons a biome, or takes it away, as one step to undo. Returns how many there were.
fn give_shapes(app: &mut App, shapes: &[(usize, usize)], name: Option<&str>) -> usize {
    let Some(d) = &mut app.doc else { return 0 };
    let before = d.world.shape_layers.clone();
    let mut n = 0;
    for (l, s) in shapes {
        let Some(s) = d.world.shape_layers.get_mut(*l).and_then(|l| l.shapes.get_mut(*s)).filter(|s| s.kind == ShapeKind::Polygon) else { continue };
        biomes::map::set_shape_biome(s, name);
        n += 1;
    }
    if n > 0 { d.history.push(t("Biome of the shape"), Change::Shapes(before)); }
    n
}

/// The choice of a biome of a polygon, in its details; true when another one was chosen. Shown
/// once the map has a biome generator or the shape a biome.
pub fn shape_field(ui: &mut egui::Ui, w: &World, own: &[Biome], shape: &mut MapShape) -> bool {
    let now = biomes::map::shape_biome(shape).map(str::to_string);
    let mut list: Vec<String> = w.generators.iter().flat_map(|g| names(&g.kind)).collect();
    if shape.kind != ShapeKind::Polygon || (list.is_empty() && now.is_none()) { return false; }
    list.extend(biomes::all(own).map(|b| b.name.clone()));
    let mut seen = HashSet::new();
    list.retain(|n| seen.insert(n.clone()));
    let mut to = now.clone();
    row(ui, &t("Biome"), |ui| {
        egui::ComboBox::from_id_salt("shape_biome").width(ui.available_width()).selected_text(now.as_deref().map_or_else(|| t("By the climate"), shown)).show_ui(ui, |ui| {
            ui.selectable_value(&mut to, None, t("By the climate"));
            for n in &list { ui.selectable_value(&mut to, Some(n.clone()), shown(n)); }
        });
    });
    if to == now { return false; }
    biomes::map::set_shape_biome(shape, to.as_deref());
    true
}

// ---------------------------------------------------------------- adding one

/// The generator of the whole map that biomes dropped on shapes go to.
fn whole_map(w: &World) -> Option<&GeneratorInstance> {
    w.generators.iter().find(|g| g.target == GenTarget::Map && matches!(g.kind, GeneratorKind::Biomes(_)))
}

/// On a map with a biome generator of its own, a biome dropped on a shape is given to the shape
/// there. Returns the shape and that generator.
fn shape_of_map(app: &App, drop: Dropped) -> Option<((usize, usize), &GeneratorInstance)> {
    let w = &app.doc.as_ref()?.world;
    let (l, s) = drop.shape?;
    if w.shape_layers.get(l)?.shapes.get(s)?.kind != ShapeKind::Polygon { return None; }
    Some(((l, s), whole_map(w)?))
}

/// The words for a biome dragged over a shape of a map with a generator of its own.
pub(super) fn drop_hint(app: &App, index: usize, drop: Dropped) -> Option<(String, Vec<Vec<[f32; 2]>>)> {
    let ((l, s), g) = shape_of_map(app, drop)?;
    let b = biomes::get(&app.library.biomes, index)?;
    let layer = &app.doc.as_ref()?.world.shape_layers[l];
    let mut ring = layer.shapes[s].points.clone();
    ring.push(*ring.first()?);
    Some((tf("The shape {0} gets the biome {1} in {2}", &[&format!("{} #{}", layer.name, s + 1), &name_of(b), &g.name]), vec![ring]))
}

/// Puts a biome on the map: a generator of it alone, or the biome of a shape in the generator of
/// the whole map.
pub fn add(app: &mut App, index: usize, drop: Option<Dropped>) {
    let Some(b) = biomes::get(&app.library.biomes, index).cloned() else { return };
    let Some(((l, s), id)) = drop.and_then(|d| shape_of_map(app, d)).map(|(s, g)| (s, g.id)) else {
        let name = name_of(&b);
        add_kind(app, GeneratorKind::Biomes(Box::new(BiomeGen::only(b))), name, drop);
        return;
    };
    let before = app.doc.as_ref().map(|d| d.world.generators.clone()).unwrap_or_default();
    let name = b.name.clone();
    if let Some(g) = gen_mut(app, Owner::Map(id)) {
        match g.biomes.iter_mut().find(|e| e.biome.name == name) {
            Some(e) => e.on = true,
            None => g.biomes.push(BiomeEntry { share: 0.0, biome: b, ..Default::default() }),
        }
    }
    give_shapes(app, &[(l, s)], Some(&name));
    if let Some(d) = &mut app.doc {
        d.history.push(t("Biome of the shape"), Change::Generators(before));
        d.history.group_last(2, t("Biome of the shape"));
    }
    app.selected_generator = Some(id);
    app.selected_modifiers.clear();
    (app.biomes.show, app.biomes.show_water) = (true, true);
    app.info(tf("The shape has the biome {0}. Press Generate to make it.", &[&shown(&name)]));
}

// ---------------------------------------------------------------- the picture on the map

/// The shapes a generator works on and the polygons with a biome of their own.
fn input_of(w: &World, target: &GenTarget, g: &BiomeGen) -> biomes::run::Input {
    let (area, bounds) = area_bounds(&target_shapes(w, target, ShapeKind::Polygon), w.meta.size_m());
    biomes::run::Input { area, bounds, chosen: biomes::map::chosen_shapes(w, g), marks: dz_core::analysis::Landmarks::of(w), dams: dz_core::dams::Barrier::all(w), reservoirs: dz_core::ponds::held_waters(w), ..Default::default() }
}

/// A number that changes with everything the layout of the biomes depends on.
fn layout_key(w: &World, inst: &GeneratorInstance, g: &BiomeGen, locked: bool) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    inst.id.hash(&mut h);
    serde_json::to_string(g).unwrap_or_default().hash(&mut h);
    let chosen = biomes::map::chosen_shapes(w, g);
    let on = target_shapes(w, &inst.target, ShapeKind::Polygon);
    for (i, s) in chosen.iter().map(|(i, s)| (*i, s)).chain(on.iter().map(|s| (usize::MAX, s))) {
        i.hash(&mut h);
        s.points.iter().chain(s.holes.iter().flatten()).for_each(|p| (p[0].to_bits(), p[1].to_bits()).hash(&mut h));
    }
    for ring in g.keep_off_areas(w) { ring.iter().for_each(|p| (p[0].to_bits(), p[1].to_bits()).hash(&mut h)); }
    w.meta.sea_level.to_bits().hash(&mut h);
    w.meta.max_tile_surfaces.hash(&mut h);
    locked.hash(&mut h);
    let heights = &w.base.data;
    heights.iter().step_by((heights.len() / 8192).max(1)).for_each(|v| v.to_bits().hash(&mut h));
    // What others dug and built; what this generator made itself changes nothing.
    let own = own_digs(inst);
    for m in w.modifiers.iter().filter(|m| m.enabled && !own.contains(&m.id)) {
        m.id.hash(&mut h);
        for v in [m.x, m.z, m.yaw, m.amount, m.falloff, m.target.unwrap_or(f32::MIN)] { v.to_bits().hash(&mut h); }
    }
    w.road_beds.len().hash(&mut h);
    (w.objects.len() + inst.removed.len()).saturating_sub(inst.objects.len()).hash(&mut h);
    // 0 stands for none.
    h.finish().max(1)
}

fn work_out(w: &World, id: u64, g: &BiomeGen, input: &biomes::run::Input) -> anyhow::Result<Layout> {
    let p = biomes::run::preview(w, g, input, PICTURE, &dz_core::Job::default())?;
    let cell = w.meta.size_m() / p.side as f32;
    let mut rgba = Vec::with_capacity(p.biomes.len() * 4);
    for (i, b) in p.biomes.iter().enumerate() {
        let (x, z) = (((i % p.side) as f32 + 0.5) * cell, ((i / p.side) as f32 + 0.5) * cell);
        rgba.extend(match g.biomes.get(*b as usize).filter(|_| w.height.sample(x, z) >= w.meta.sea_level) {
            Some(e) => [e.biome.color[0], e.biome.color[1], e.biome.color[2], 255],
            None => [0; 4],
        });
    }
    Ok(Layout { id, key: 0, shares: p.shares, plants: p.plants, rgba, waters: Arc::new(p.waters) })
}

/// Keeps the picture of the biomes over the map and the water drawn on it current while their
/// generator is chosen.
pub fn keep(app: &mut App) {
    let ready = app.biomes.waiting.as_ref().and_then(|r| match r.try_recv() {
        Ok(r) => Some(r.ok()),
        Err(std::sync::mpsc::TryRecvError::Empty) => None,
        Err(_) => Some(None),
    });
    if let Some(made) = ready {
        app.biomes.waiting = None;
        if let Some(mut l) = made {
            l.key = app.biomes.key;
            app.biomes.layout = Some(l);
        }
    }
    if app.task.is_some() { return; }
    let (show, water) = (app.biomes.show, app.biomes.show_water);
    let chosen = app.selected_generator.filter(|_| (show || water) && app.mode != Mode::Mission);
    // Over a Realistic terrain that shapes the land by biome lie the biomes of its preview.
    let land = app.landform.biomes.as_ref().filter(|b| show && Some(b.0) == chosen && !app.landform.painting).map(|(_, key, rgba)| (*key, super::landform_ui::BIOMES_SIDE, rgba));
    let own = app.biomes.layout.as_ref().filter(|l| show && Some(l.id) == chosen).map(|l| (l.key, PICTURE, &l.rgba));
    match land.or(own) {
        Some((key, side, rgba)) if app.biomes.drawn != key => {
            app.renderer.lock().unwrap().set_overlay(side, side, rgba.clone());
            app.biomes.drawn = key;
        }
        // Stays until the new one is worked out.
        None if app.biomes.drawn != 0 && !(show && app.biomes.waiting.is_some()) => {
            app.biomes.drawn = 0;
            // Drawn again if the uplift map lies there.
            app.landform.overlay = 0;
            app.renderer.lock().unwrap().set_overlay(0, 0, Vec::new());
        }
        _ => {}
    }
    if app.biomes.waiting.is_some() { return; }
    let found = chosen.zip(app.doc.as_ref()).and_then(|(id, d)| Some((&d.world, d.world.generators.iter().find(|g| g.id == id)?)));
    let Some((w, inst, g)) = found.and_then(|(w, i)| if let GeneratorKind::Biomes(g) = &i.kind { Some((w, i, g)) } else { None }).filter(|(_, _, g)| g.active().next().is_some()) else { return };
    const PAUSE: Duration = Duration::from_millis(300);
    if app.biomes.looked.is_some_and(|l| l.elapsed() < PAUSE) {
        // Looked at again once a change made meanwhile has settled.
        if app.ctx.input(|i| i.pointer.any_down() || !i.events.is_empty()) { app.ctx.request_repaint_after(PAUSE); }
        return;
    }
    let mut g = (**g).clone();
    // All the water is found whatever is off, so switching one needs no new layout.
    g.waters_off.clear();
    dz_core::landform::agree_with_terrain(w, inst.id, &mut g);
    let locked = app.ground_locked();
    let key = layout_key(w, inst, &g, locked);
    let known = key == app.biomes.key && app.biomes.layout.as_ref().is_none_or(|l| l.id == inst.id);
    app.biomes.looked = Some(Instant::now());
    if known { return; }
    let (id, mut input, mut land) = (inst.id, input_of(w, &inst.target, &g), w.lite_land());
    land.height = w.height_without(&own_digs(inst));
    input.ground_locked = locked;
    let polygons = target_shapes(w, &inst.target, ShapeKind::Polygon);
    // Ponds keep off the same things as when the generator runs.
    let buildings = (g.water && !locked).then(|| stands_in_the_way(w, inst, &g, &polygons, &mut input));
    let db = app.db.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        if let Some(raw) = buildings { input.keep_out.buildings = resolve_buildings(&raw, &db); }
        let _ = tx.send(crate::app::App::bg_pool().install(|| work_out(&land, id, &g, &input)));
        ctx.request_repaint();
    });
    app.biomes.key = key;
    app.biomes.waiting = Some(rx);
}

/// The basins and beds an earlier run of the generator dug. It works on the land without them,
/// so running it again makes the same water in the same places.
fn own_digs(inst: &GeneratorInstance) -> Vec<u64> {
    inst.modifier.into_iter().chain(inst.river_modifier).collect()
}

/// What new water, plants and rocks keep away from: roads, the objects that stay, and buildings,
/// which are returned to be measured on another thread.
fn stands_in_the_way(w: &World, inst: &GeneratorInstance, g: &BiomeGen, polygons: &[MapShape], input: &mut biomes::run::Input) -> RawBuildings {
    input.keep_out = gen::KeepOut { roads: w.road_lines().into_iter().map(|r| r.line).collect(), areas: g.keep_off_areas(w), ..Default::default() };
    input.existing = staying(w, inst, &takes_of(g), polygons);
    buildings_raw(w)
}

/// What the generator takes off the map before it makes its own.
fn takes_of(g: &BiomeGen) -> RemoveGen {
    RemoveGen { trees: g.replace_plants, bushes: g.replace_plants, rocks: g.replace_rocks, ..Default::default() }
}

// ---------------------------------------------------------------- the water on the map

/// The water of the chosen generator as it was worked out, with what is off in it.
struct Shown {
    id: u64,
    waters: Arc<Waters>,
    states: Rc<(Vec<State>, Vec<State>)>,
}

fn shown_water(app: &App) -> Option<Shown> {
    let id = app.selected_generator.filter(|_| app.biomes.show_water && app.mode != Mode::Mission && !app.ground_locked())?;
    let l = app.biomes.layout.as_ref().filter(|l| l.id == id)?;
    let inst = app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)?;
    let GeneratorKind::Biomes(g) = &inst.kind else { return None };
    Some(Shown { id, waters: l.waters.clone(), states: app.biomes.states_of(l, &g.waters_off) })
}

fn state_of(states: &(Vec<State>, Vec<State>), pick: Pick) -> State {
    match pick {
        Pick::River(i) => states.0.get(i),
        Pick::Lake(i) => states.1.get(i),
    }.copied().unwrap_or(State::On)
}

/// From this size on a pond is called a lake.
const LAKE_HA: f32 = 1.0;

fn water_label(w: &Waters, pick: Pick) -> String {
    match pick {
        Pick::River(i) => {
            let r = &w.rivers[i];
            let args = [&format!("{:.1}", r.length / 1000.0) as &str, &format!("{:.0}", r.width.max(1.0))];
            if r.into.is_some() { tf("Tributary, {0} km, up to {1} m wide", &args) } else { tf("River, {0} km, up to {1} m wide", &args) }
        }
        Pick::Lake(i) => {
            let ha = [&format!("{:.2}", w.lakes[i].hectares) as &str];
            if w.lakes[i].hectares >= LAKE_HA { tf("Lake, {0} ha", &ha) } else { tf("Pond, {0} ha", &ha) }
        }
    }
}

/// Switches a river or a lake off or on again, as a step to undo.
fn switch_water(app: &mut App, id: u64, pick: Pick) {
    let Some(waters) = app.biomes.layout.as_ref().filter(|l| l.id == id).map(|l| l.waters.clone()) else { return };
    change_water(app, id, |off| waters.switch(off, pick));
}

fn change_water(app: &mut App, id: u64, change: impl FnOnce(&mut Vec<WaterOff>)) {
    let Some(before) = app.doc.as_ref().map(|d| d.world.generators.clone()) else { return };
    let Some(g) = gen_mut(app, Owner::Map(id)) else { return };
    change(&mut g.waters_off);
    if let Some(d) = &mut app.doc { d.history.push(t("Rivers and lakes"), Change::Generators(before)); }
}

/// The water under the pointer.
fn water_at(shown: &Shown, v: &View, at: [f32; 3]) -> Option<Pick> {
    // Eight points of the screen, in metres on the ground there.
    let p = v.project(at)?;
    let ten = [[at[0] + 10.0, at[1], at[2]], [at[0], at[1], at[2] + 10.0]].iter().filter_map(|q| v.project(*q)).map(|q| q.distance(p)).fold(0.0, f32::max);
    shown.waters.at([at[0], at[2]], (80.0 / ten.max(0.01)).min(400.0))
}

/// Whether a click may switch a river or lake: with the tools that pick things on the map, but
/// not with a brush or while something is drawn, placed or moved.
pub(super) fn takes_clicks(app: &App) -> bool {
    use crate::app::{LineAction, ShapeTool};
    match app.mode {
        Mode::Generate => true,
        Mode::Select => app.drag.is_none() && app.box_select.is_none(),
        Mode::Shapes => app.shape.tool == ShapeTool::Edit && app.shape.drag_before.is_none() && app.shape.boxing.is_none(),
        Mode::Lines => app.line.action == LineAction::Edit && !app.line.join_armed && app.line.point_drag.is_none() && app.box_select.is_none(),
        Mode::KeyPoints => !app.shape.keypoint_adding && !app.shape.keypoint_moving,
        _ => false,
    }
}

/// A click on a river or lake drawn over the map switches it, whatever stands there: the
/// generator is chosen to set it up, and picking an object would let go of it. A click with a
/// key held and a box drawn from there select as usual. True when the pointer was taken.
pub fn water_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hit: Option<[f32; 3]>, mouse: egui::Pos2) -> bool {
    let held = app.biomes.pressed.take();
    if !takes_clicks(app) { return false; }
    let (down, pressed, keys) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.primary_pressed(), i.modifiers.any()));
    if let Some(from) = held {
        if down && from.distance(mouse) >= 4.0 {
            // Moved on: a box or lasso from there, as the Select tool draws one.
            app.box_select = Some((from, mouse, crate::viewport::BoxOp::Replace));
            app.lasso_points = if app.settings.lasso && !app.settings.select_brush { vec![from] } else { Vec::new() };
            app.brush_select_moved = false;
            return false;
        }
        if down {
            app.biomes.pressed = held;
            return true;
        }
    }
    let Some((shown, at)) = shown_water(app).filter(|_| !keys).zip(hit) else { return false };
    let Some(pick) = water_at(&shown, v, at) else { return false };
    // The Select tool acts as soon as the button goes down, the others on the click.
    if app.mode == Mode::Select {
        if held.is_none() && crate::viewport::on_selection(app, v, mouse) { return false; }
        if pressed && resp.is_pointer_button_down_on() {
            app.biomes.pressed = Some(mouse);
            return true;
        }
    }
    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    if !resp.clicked() { return false; }
    switch_water(app, shown.id, pick);
    true
}

/// Draws the rivers and lakes the chosen generator would make, those that are off in red.
pub fn draw_water(app: &App, painter: &egui::Painter, v: &View, hover: Option<[f32; 3]>) {
    let Some(shown) = shown_water(app) else { return };
    let Some(world) = app.doc.as_ref().map(|d| &d.world) else { return };
    let under = hover.filter(|_| takes_clicks(app)).and_then(|at| water_at(&shown, v, at));
    let marked = app.biomes.pointed.take().or(under);
    let line = |points: &[[f32; 2]], pick: Pick| {
        let state = state_of(&shown.states, pick);
        let color = match state {
            State::On => egui::Color32::from_rgb(70, 185, 255),
            State::Off => egui::Color32::from_rgb(235, 80, 70),
            State::Dry => egui::Color32::from_rgb(240, 165, 80),
        };
        let wide = if marked == Some(pick) { 4.5f32 } else if state == State::On { 2.6 } else { 1.8 };
        for (width, color) in [(wide + 1.6, egui::Color32::from_black_alpha(170)), (wide, color)] {
            crate::viewport::draw_polyline(painter, v, world, points, egui::Stroke::new(width, color));
        }
    };
    for (i, r) in shown.waters.rivers.iter().enumerate() { line(&r.points, Pick::River(i)); }
    for (i, l) in shown.waters.lakes.iter().enumerate() {
        for ring in std::iter::once(&l.points).chain(&l.holes) {
            let mut closed = ring.clone();
            closed.extend(ring.first().copied());
            line(&closed, Pick::Lake(i));
        }
    }
    let (Some(pick), Some(at)) = (under, hover.and_then(|h| v.project(h))) else { return };
    let what = match state_of(&shown.states, pick) {
        State::On => t("Click to switch it off"),
        State::Off => t("Off. Click to switch it on again"),
        State::Dry => t("Not made: the river it runs into is off"),
    };
    let galley = painter.layout_no_wrap(format!("{}\n{what}", water_label(&shown.waters, pick)), egui::FontId::proportional(12.0), egui::Color32::WHITE);
    let at = at + egui::vec2(16.0, 16.0);
    painter.rect_filled(egui::Rect::from_min_size(at - egui::vec2(6.0, 4.0), galley.size() + egui::vec2(12.0, 8.0)), 4.0, egui::Color32::from_black_alpha(200));
    painter.galley(at, galley, egui::Color32::WHITE);
}

/// The list of the rivers and lakes in the panel.
fn water_ui(ui: &mut egui::Ui, g: &BiomeGen, p: &PanelContext) {
    let mut show = p.show_water;
    if crate::theme::check(ui, &mut show, t("Show the rivers and lakes on the map")).on_hover_text(t("Draws the water as it would be made, before anything is made. Click a river or a lake on the map to leave it out, and again to bring it back.")).changed() {
        p.acts.borrow_mut().push(Act::ShowWater(show));
    }
    if !p.show_water { return; }
    let Some((waters, states)) = &p.water else {
        ui.weak(t("Finding the water..."));
        return;
    };
    // The largest first: they matter most, and a map may have hundreds of ponds.
    let mut rows: Vec<Pick> = (0..waters.rivers.len()).map(Pick::River).collect();
    rows.sort_by(|a, b| { let l = |p: &Pick| if let Pick::River(i) = p { waters.rivers[*i].length } else { 0.0 }; l(b).total_cmp(&l(a)) });
    let mut lakes: Vec<usize> = (0..waters.lakes.len()).collect();
    lakes.sort_by(|a, b| waters.lakes[*b].hectares.total_cmp(&waters.lakes[*a].hectares));
    rows.extend(lakes.into_iter().map(Pick::Lake));
    let made = |s: &[State]| s.iter().filter(|s| **s == State::On).count().to_string();
    ui.weak(tf("Made: {0} of {1} rivers, {2} of {3} lakes and ponds", &[&made(&states.0), &states.0.len().to_string(), &made(&states.1), &states.1.len().to_string()]));
    if g.streams && waters.rivers.is_empty() {
        ui.weak(t("No rivers here: they are made only where a valley leads down to the sea."));
    }
    let height = ui.spacing().interact_size.y;
    egui::ScrollArea::vertical().id_salt("biome_water_list").max_height(height * 9.0).auto_shrink([false, true]).show_rows(ui, height, rows.len(), |ui, range| {
        for pick in &rows[range] {
            let state = state_of(states, *pick);
            let line = ui.horizontal(|ui| {
                let mut on = state == State::On;
                let hint = match state {
                    State::Dry => t("Not made: the river it runs into is off"),
                    _ => t("Off: the generator leaves it out and its place stays land."),
                };
                if ui.add_enabled(state != State::Dry, egui::Checkbox::new(&mut on, water_label(waters, *pick))).on_hover_text(&hint).on_disabled_hover_text(&hint).changed() {
                    p.acts.borrow_mut().push(Act::Water(*pick));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(crate::icons::CROSSHAIR).on_hover_text(t("Show on the map")).clicked() { p.acts.borrow_mut().push(Act::GoToWater(*pick)); }
                });
            }).response;
            if ui.rect_contains_pointer(line.rect) { p.acts.borrow_mut().push(Act::PointWater(*pick)); }
        }
    });
    if ui.add_enabled(!g.waters_off.is_empty(), egui::Button::new(t("Switch all on"))).clicked() { p.acts.borrow_mut().push(Act::AllWater); }
}

/// The middle of a water and how far it reaches from there, to look at it.
fn water_spot(w: &Waters, pick: Pick) -> Option<dz_core::goto::Spot> {
    let points = match pick { Pick::River(i) => &w.rivers.get(i)?.points, Pick::Lake(i) => &w.lakes.get(i)?.points };
    let (lo, hi) = points.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(a, b), p| ([a[0].min(p[0]), a[1].min(p[1])], [b[0].max(p[0]), b[1].max(p[1])]));
    Some(dz_core::goto::Spot { x: (lo[0] + hi[0]) * 0.5, z: (lo[1] + hi[1]) * 0.5, radius: ((hi[0] - lo[0]).hypot(hi[1] - lo[1]) * 0.5).max(20.0) })
}

// ---------------------------------------------------------------- running it

/// Runs a biome generator; asks first about surfaces the project does not have.
pub(super) fn run(app: &mut App, id: u64) {
    let Some(g) = gen_mut(app, Owner::Map(id)).map(|g| g.clone()) else { return };
    let g = super::planner_ui::biomes_for(app, id, g);
    if g.mask && ask_surfaces(app, id, BiomeApplyTarget::Run(id)) { return; }
    start(app, id, g);
}

/// Asks about the surfaces a generator lacks, unless there are none or it was asked before.
pub(super) fn ask_surfaces(app: &mut App, id: u64, target: BiomeApplyTarget) -> bool {
    let Some(g) = gen_mut(app, Owner::Map(id)).map(|g| g.clone()) else { return false };
    let Some(d) = &app.doc else { return false };
    if g.mask && !app.ground_locked() {
        let missing = g.missing_surfaces(&d.world.layers);
        if missing.iter().any(|(m, _)| !app.biomes.declined.contains(&(id, m.material.clone()))) {
            let drive = &app.settings.tools.work_drive;
            let items = missing.into_iter().map(|(m, _)| {
                let exists = drive.join(&m.material).is_file();
                crate::app::BiomeLayerChoice { missing: m, add: exists, exists, replace: String::new() }
            }).collect();
            let name = d.world.generators.iter().find(|g| g.id == id).map(|g| g.name.clone()).unwrap_or_default();
            app.dialog = Dialog::BiomeLayers(BiomeLayersDialog { name, target, items });
            return true;
        }
    }
    false
}

/// The question about missing surfaces is not asked about these again.
pub(super) fn decline_rest(app: &mut App, id: u64) {
    let Some(g) = gen_mut(app, Owner::Map(id)).map(|g| g.clone()) else { return };
    let missing = app.doc.as_ref().map(|d| g.missing_surfaces(&d.world.layers)).unwrap_or_default();
    app.biomes.declined.extend(missing.into_iter().map(|(m, _)| (id, m.material)));
}

/// Goes on after the question about missing surfaces, which is not asked about these again.
pub(super) fn go_on(app: &mut App, id: u64) {
    decline_rest(app, id);
    // Something else may have started while the question was open: then it waits its turn.
    super::run_generator(app, id);
}

fn start(app: &mut App, id: u64, mut g: BiomeGen) {
    if let Some(d) = &app.doc { dz_core::landform::agree_with_terrain(&d.world, id, &mut g); }
    app.ensure_mod_layers();
    let locked = app.ground_locked();
    let presets = app.all_object_presets();
    let size = crate::satellite::image_size(app);
    let colours = crate::satellite::layer_colours(app);
    let root = app.settings.tools.work_drive.clone();
    let Some(d) = &app.doc else { return };
    let w = &d.world;
    let Some(inst) = w.generators.iter().find(|x| x.id == id) else { return };
    let polygons = target_shapes(w, &inst.target, ShapeKind::Polygon);
    if inst.target != GenTarget::Map && polygons.is_empty() {
        app.warn(t("The shape this generator works on no longer exists"));
        return;
    }
    if g.active().next().is_none() {
        app.warn(t("Switch at least one biome on"));
        return;
    }
    let g = g.resolved(&presets);
    let takes = takes_of(&g);
    let mut input = input_of(w, &inst.target, &g);
    input.ground_locked = locked;
    input.work_drive = Some(root.clone());
    input.model_surfaces = app.library.model_surfaces.clone();
    input.kept = g.keep_water.then(|| biomes::waters::Kept::of(inst)).flatten();
    let raw_buildings = if g.forests || g.rocks || g.water || g.streams {
        let goes = going(w, inst, &takes_of(&g), &polygons);
        input.standing = dz_core::footprint::Taken::of(w, &app.db, false, |i| goes.contains(&i));
        Some(stands_in_the_way(w, inst, &g, &polygons, &mut input))
    } else {
        None
    };
    if let (true, false, Some((width, height))) = (g.satellite, locked, size) {
        input.satellite = Some(biomes::run::SatelliteInput { root, colours, width, height });
    }
    // The ground is painted on what lies under this generator's own earlier result.
    let mut lite = w.lite();
    lite.height = w.height_without(&own_digs(inst));
    // Bridges and fords of the streams go into the generated roads.
    if g.streams && !locked { lite.road_net = w.road_net.clone(); }
    let roads_before = w.road_net.clone();
    let earlier = inst.mask_modifier.filter(|m| w.mask_mods.position(*m).is_some());
    input.over = if inst.target == GenTarget::Map { w.local_masks() } else { Vec::new() };
    if earlier.is_some() || !input.over.is_empty() { lite.mask_mods = w.mask_mods.clone(); }
    let start_rev = d.history.revision;
    let label = inst.name.clone();
    let assets = app.assets.clone();
    let db = app.db.clone();
    app.spawn(label.clone(), move |job| {
        if let Some(raw) = raw_buildings {
            input.keep_out.buildings = resolve_buildings(&raw, &db);
        }
        input.models = Some(db.clone());
        if let Some(m) = earlier {
            lite.mask_remove(m);
            lite.mask_mods = Default::default();
        }
        let under = (g.mask && !locked).then(|| lite.mask.data.clone());
        let mut out = biomes::run::run(&mut lite, &assets, &g, &input, job)?;
        let (mw, mh) = (lite.mask.width, lite.mask.height);
        let tiles = under.zip(out.mask.take()).map(|(a, b)| {
            let mut t = dz_core::maskmod::diff_tiles(&a, &b, mw, mh, |_, _| false);
            // What lies under towns and fields is not seen and takes no place on its tile.
            let hidden = dz_core::maskmod::split_hidden(&lite, &mut t, &input.over);
            let dropped = dz_core::maskmod::keep_tile_limit(&lite, &mut t);
            dz_core::maskmod::join_tiles(&mut t, hidden);
            (t, dropped)
        });
        let models = model_list(&lite);
        prewarm_models(&db, &models);
        let made = Made { label, takes, polygons, models, out, tiles, start_rev, size, roads_before };
        Ok(Box::new(move |a: &mut App| finish(a, id, made)) as Finish)
    });
}

/// The objects a run of the generator takes off the map: those it made and those it clears.
fn going(w: &World, inst: &GeneratorInstance, takes: &RemoveGen, polygons: &[MapShape]) -> HashSet<u32> {
    inst.objects.iter().copied().chain(removable(w, takes, polygons, &[])).collect()
}

/// Places of the objects that stay when the generator runs again: all but what it made before
/// and what it takes away, with those it took earlier and gives back now.
fn staying(w: &World, inst: &GeneratorInstance, takes: &RemoveGen, polygons: &[MapShape]) -> Vec<[f32; 2]> {
    let goes = going(w, inst, takes, polygons);
    let mut out: Vec<[f32; 2]> = w.objects.iter().filter(|(i, _)| !goes.contains(i)).map(|(_, o)| [o.x, o.z]).collect();
    if !inst.removed.is_empty() {
        let mut models: Vec<String> = Vec::new();
        let mut known: HashMap<&str, u32> = HashMap::new();
        let items: Vec<(f32, f32, u32)> = inst.removed.iter().map(|r| {
            let o = r.object(0);
            let m = *known.entry(r.model.as_str()).or_insert_with(|| {
                models.push(r.model.clone());
                models.len() as u32 - 1
            });
            (o.x, o.z, m)
        }).collect();
        let area = (!polygons.is_empty()).then(|| area_bounds(polygons, w.meta.size_m()).0).flatten();
        let hits = gen::remove_hits(&items, &models, takes, area.as_ref(), &[]);
        out.extend(items.iter().zip(hits).filter(|(_, hit)| !hit).map(|(i, _)| [i.0, i.1]));
    }
    out
}

/// What a run made, for the project to take.
struct Made {
    label: String,
    takes: RemoveGen,
    polygons: Vec<MapShape>,
    models: Vec<String>,
    out: biomes::run::Output,
    /// What changed in the mask and how many pixels `keep_tile_limit` dropped; none when it is not painted.
    tiles: Option<(HashMap<dz_core::maskmod::Key, dz_core::maskmod::Tile>, usize)>,
    /// Document history revision when the run started, to reuse `keep_tile_limit` if unchanged.
    start_rev: u64,
    /// Pixels of the satellite image.
    size: Option<(usize, usize)>,
    /// The generated roads before the run, which bridges and fords go into.
    roads_before: dz_core::road_net::RoadNet,
}

/// Puts what a run made into the project, all as one step to undo.
fn finish(app: &mut App, id: u64, made: Made) {
    let Made { label, takes, polygons, models, out, tiles, start_rev, size, roads_before } = made;
    let same_mask = app.doc.as_ref().is_some_and(|d| d.history.revision == start_rev);
    let Some(inst) = app.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| g.id == id)) else { return };
    let (mask, known, dug, inst_river) = (inst.mask_modifier, inst.sat_modifier, inst.modifier, inst.river_modifier);
    let had_removed = !inst.removed.is_empty();
    if let Some(d) = &mut app.doc { d.history.begin_group(); }
    if had_removed || takes.trees || takes.rocks {
        swap_objects(app, id, &takes, &polygons, &[]);
    }
    store_generated(app, id, models, out.objects);
    let ponds = out.ponds.len();
    match out.pond_modifier {
        // Joined to the step of the objects.
        Some(m) => store_modifier(app, id, m),
        None if dug.is_some() => clear_modifier(app, id),
        None => {}
    }
    let streams = out.rivers.len();
    let had_bed = inst_river.is_some();
    match out.river_modifier {
        Some(m) => store_modifier_in(app, id, m, true),
        None if had_bed => clear_modifier_in(app, id, true),
        None => {}
    }
    if let Some(g) = app.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)) { g.courses = out.rivers; g.ponds = out.kept_ponds; }
    if let Some(net) = out.roads { store_roads(app, &label, roads_before, net, out.bridges); }
    if ponds > 0 || streams > 0 {
        if let Some(d) = &app.doc { let _ = dz_core::ponds::sync_folder(&d.world, &app.settings.tools.work_drive); }
    }
    // A part that was switched off goes, with what an earlier run made of it.
    match (tiles, mask) {
        (Some((tiles, dropped)), _) => { let _ = crate::maskmods::store_checked(app, Some(id), dz_core::maskmod::MaskKind::Paint, label.clone(), tiles, same_mask.then_some(dropped)); }
        (None, Some(m)) if app.doc.as_ref().is_some_and(|d| d.world.mask_mods.position(m).is_some()) => crate::maskmods::remove(app, m, &label),
        _ => {}
    }
    let sat = match (out.satellite, size) {
        (Some(tiles), Some(size)) => crate::satellite::store_tiles(app, known, &label, label.clone(), tiles, size),
        _ => {
            if let Some(k) = known { let _ = crate::satellite::remove_tiles(app, k, &label); }
            None
        }
    };
    if let Some(d) = &mut app.doc {
        if let Some(g) = d.world.generators.iter_mut().find(|g| g.id == id) { g.sat_modifier = sat; }
        // The ground of towns, fields and the like stays on top of that of the whole map.
        let (masks, sats) = (d.world.mask_mods.modifiers.clone(), d.world.sat.modifiers.clone());
        let (mask, satellite) = d.world.under_local(id);
        if mask.is_some() { d.history.push(label.clone(), Change::MaskMods(masks)); }
        if satellite.is_some() { d.history.push(label.clone(), Change::Satellite(sats)); }
        d.history.end_group(label.clone());
        if let Some(r) = mask { app.mask_recomposed(r); }
        if let Some(r) = satellite { app.satellite_changed(r); }
    }
    // What was made can be seen now.
    (app.biomes.show, app.biomes.show_water) = (false, false);
    app.info(tf("{0}: {1} trees and bushes, {2} rocks and stones, {3} ponds and lakes, {4} streams and rivers", &[&label, &grouped(out.plants), &grouped(out.rocks), &grouped(ponds), &grouped(streams)]));
    if out.wetlands > 0 { app.info(tf("{0} wetland patches (pond_50x50)", &[&grouped(out.wetlands)])); }
    if let Some(k) = out.thinned { app.warn(tf("The forests are {0}% as dense as their settings say, to stay under the most one generator can plant", &[&format!("{:.0}", k * 100.0)])); }
    if out.missing_textures > 0 { app.warn(crate::satellite::missing_textures(out.missing_textures)); }
    if !out.missing_models.is_empty() {
        let some = out.missing_models.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        app.warn(tf("{0} kinds of plants are not on the work drive and were left out: {1}", &[&out.missing_models.len().to_string(), &some]));
    }
}

// ---------------------------------------------------------------- scripted runs

/// The command `biomes` of scripted runs: `add` puts one on the whole map, `set {...}` changes its
/// settings, `only NAME|NAME` gives it these biomes, `show 0` hides the picture, `water 1` shows the
/// rivers and lakes and `water river 0` or `water lake 0` switches one, `run` runs it
/// without asking, adding what surfaces it lacks, `drop NAME` drops a biome on the shape drawn
/// last, `delete` takes the generator away, `state` writes what there is.
pub fn script(app: &mut App, arg: &str) {
    let (what, rest) = arg.split_once(' ').unwrap_or((arg, ""));
    let id = app.selected_generator.or_else(|| app.doc.as_ref().and_then(|d| whole_map(&d.world)).map(|g| g.id)).unwrap_or(0);
    match what {
        "add" => add_kind(app, GeneratorKind::Biomes(Default::default()), t("Biomes"), None),
        "only" => {
            let list: Vec<BiomeEntry> = rest.split('|').filter_map(|n| biomes::all(&app.library.biomes).find(|b| b.name == n.trim()).cloned()).map(|biome| BiomeEntry { biome, ..Default::default() }).collect();
            if let Some(g) = gen_mut(app, Owner::Map(id)) { g.biomes = list; }
        }
        "set" => {
            let Some(g) = gen_mut(app, Owner::Map(id)) else { return };
            set_json(g, rest, "BIOMES");
        }
        "show" => app.biomes.show = rest != "0",
        "water" => match rest.split_once(' ') {
            // `water river 0`, `water lake 3`: switches that one.
            Some((kind, n)) => {
                let n = n.parse().unwrap_or(0);
                switch_water(app, id, if kind == "river" { Pick::River(n) } else { Pick::Lake(n) });
            }
            None => app.biomes.show_water = rest != "0",
        },
        "select" => app.selected_generator = Some(id),
        // `drop NAME`: the biome dropped on the shape drawn last.
        "drop" => {
            let Some(index) = biomes::all(&app.library.biomes).position(|b| b.name == rest) else { return };
            let last = app.doc.as_ref().and_then(|d| d.world.shape_layers.iter().enumerate().filter(|(_, l)| !l.shapes.is_empty()).last().map(|(i, l)| (i, l.shapes.len() - 1)));
            add(app, index, Some(Dropped { shape: last, route: None, at: [0.0, 0.0] }));
        }
        // `delete` with all it made, `delete keep` leaves its objects on the map.
        "delete" => {
            crate::deleting::request(app, crate::deleting::Target::Generator(id));
            if let Dialog::Delete(mut plan) = std::mem::replace(&mut app.dialog, Dialog::None) {
                for p in plan.parts.iter_mut().filter(|p| p.kind == crate::deleting::Kind::Objects) { p.remove = rest != "keep"; }
                crate::deleting::execute(app, &plan);
            }
        }
        "run" => {
            if app.assets_rx.is_some() {
                // Again on the next frame, once the models are known.
                if let Some(s) = app.autoscript.as_mut() { s.steps.insert(0, "biomes run".into()); }
                return;
            }
            run(app, id);
            if let Dialog::BiomeLayers(d) = &app.dialog {
                let (target, add) = (d.target.clone(), d.items.iter().filter(|i| i.exists).map(|i| i.missing.clone()).collect());
                app.dialog = Dialog::None;
                finish_biome_apply(app, target, add, Vec::new());
            }
        }
        _ => {
            let Some(d) = &app.doc else { return };
            let n = d.world.generators.iter().find(|g| g.id == id).map(|g| (g.objects.len(), g.removed.len(), g.mask_modifier, g.sat_modifier));
            eprintln!("BIOMES objects={} generator={n:?} masks={} satellites={} layers={} layout={:?} undo={:?} waters={:?}", d.world.objects.len(), d.world.mask_mods.modifiers.len(), d.world.sat.modifiers.len(), d.world.layers.len(), app.biomes.layout.as_ref().map(|l| (l.shares.clone(), l.plants)), d.history.undo_label(), app.biomes.layout.as_ref().and_then(|l| if let Some(GeneratorKind::Biomes(g)) = d.world.generators.iter().find(|g| g.id == id).map(|g| &g.kind) { Some((l.waters.states(&g.waters_off), g.waters_off.clone(), l.waters.rivers.iter().map(|r| (r.points[r.points.len() / 2], r.length, r.into)).collect::<Vec<_>>())) } else { None }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_are_set_apart() {
        assert_eq!(grouped(7), "7");
        assert_eq!(grouped(123), "123");
        assert_eq!(grouped(1234567), "1\u{a0}234\u{a0}567");
    }

    #[test]
    fn shapes_follow_a_renamed_biome() {
        let mut w = World::new(dz_core::world::WorldMeta::new("t", 64, 8.0), 5.0);
        let mut s = MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: ShapeKind::Polygon, points: vec![[0.0, 0.0], [9.0, 0.0], [9.0, 9.0]], attributes: Vec::new() };
        biomes::map::set_shape_biome(&mut s, Some("Swamp"));
        w.shape_layers = vec![ShapeLayer { name: "a".into(), visible: true, shapes: vec![s] }];
        let now = |w: &World| biomes::map::shape_biome(&w.shape_layers[0].shapes[0]).unwrap().to_string();
        follow_names(&mut w, &["Swamp".into()], &["Bog".into()]);
        assert_eq!(now(&w), "Bog");
        // Another biome keeps the old name: the shape stays with it.
        follow_names(&mut w, &["Bog".into(), "Fen".into()], &["Mire".into(), "Bog".into()]);
        assert_eq!(now(&w), "Bog");
    }
}
