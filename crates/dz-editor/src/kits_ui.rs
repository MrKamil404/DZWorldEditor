//! Bridges in the content browser and the window that makes kits of one's own models
//! (`dz_core::road_net::kit`): the built-in kinds and the kits of the library side by side,
//! each shown as a short bridge over a dip, made by the same code a build uses.
use crate::app::{App, Dialog};
use crate::asset_browser::Preview3d;
use crate::i18n::{t, tf};
use crate::panels::hint;
use crate::theme::row;
use dz_core::road_net::{bridge, kit};
use eframe::egui;
use forest_core::model3d::ModelMesh;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// Side of the small pictures of bridges.
const THUMB: u32 = 128;

/// A sample bridge of one kind: its mesh and small picture, once made.
enum Sample {
    Busy,
    Done { mesh: Option<Arc<ModelMesh>>, thumb: Option<egui::TextureHandle> },
}

type Made = (String, Option<Arc<ModelMesh>>, Option<Vec<u8>>);

/// A kit made from its files in the background: what it was made from, and the kit with its
/// sample bridge or why it could not be made.
type KitJob = (BTreeMap<String, String>, kit::Settings, Result<(Arc<kit::Kit>, Option<Arc<ModelMesh>>), String>);

/// The kit being made or changed in the kit window.
struct Editor {
    name: String,
    /// Files of the parts, by role.
    sources: BTreeMap<String, String>,
    settings: kit::Settings,
    /// The library file being changed, if it is not a new kit.
    editing: Option<String>,
    made: Option<Arc<kit::Kit>>,
    made_from: Option<(BTreeMap<String, String>, kit::Settings)>,
    job: Option<Receiver<KitJob>>,
    error: Option<String>,
    preview: Preview3d,
    /// Counts the kits made, so the preview shows the latest.
    made_count: u64,
}

impl Default for Editor {
    fn default() -> Self {
        Editor { name: String::new(), sources: BTreeMap::new(), settings: kit::Settings::default(), editing: None, made: None, made_from: None, job: None, error: None, preview: Preview3d::default(), made_count: 0 }
    }
}

/// Bridges of the browser and the kit window.
pub struct KitTool {
    /// The kits of the library: file name and what each is; read when first needed.
    library: std::cell::RefCell<Option<Vec<(String, kit::Manifest)>>>,
    samples: HashMap<String, Sample>,
    tx: Sender<Made>,
    rx: Receiver<Made>,
    /// The view of the bridge selected in the browser.
    pub preview: Preview3d,
    editor: Editor,
    /// A kit of the library waiting for its deletion to be confirmed.
    delete: Option<String>,
}

impl Default for KitTool {
    fn default() -> Self {
        let (tx, rx) = channel();
        KitTool { library: Default::default(), samples: HashMap::new(), tx, rx, preview: Preview3d::default(), editor: Editor::default(), delete: None }
    }
}

/// Folder of the kits of the library.
pub fn library_dir() -> PathBuf {
    crate::settings::data_dir().join(kit::DIR)
}

impl KitTool {
    /// The kits of the library.
    pub fn library(&self) -> Vec<(String, kit::Manifest)> {
        self.library.borrow_mut().get_or_insert_with(|| kit::library(&library_dir())).clone()
    }

    /// Reads the library again, and forgets the samples of the kits.
    fn reread(&mut self) {
        *self.library.borrow_mut() = None;
        self.samples.retain(|k, _| kit::name_in(k).is_none());
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((kind, mesh, px)) = self.rx.try_recv() {
            let thumb = px.map(|px| ctx.load_texture(format!("bridge_{kind}"), egui::ColorImage::from_rgba_unmultiplied([THUMB as usize; 2], &px), egui::TextureOptions::LINEAR));
            self.samples.insert(kind, Sample::Done { mesh, thumb });
        }
    }

    /// The sample bridge of `kind` (a built-in kind or `kit:<library file>`), begun when it is
    /// first asked for: its mesh and small picture, `None` while it is made.
    fn sample(&mut self, ctx: &egui::Context, kind: &str, root: &std::path::Path) -> Option<(Option<Arc<ModelMesh>>, Option<egui::TextureId>)> {
        self.poll(ctx);
        match self.samples.get(kind) {
            Some(Sample::Done { mesh, thumb }) => return Some((mesh.clone(), thumb.as_ref().map(|t| t.id()))),
            Some(Sample::Busy) => return None,
            None => {}
        }
        self.samples.insert(kind.to_string(), Sample::Busy);
        let (tx, kind, root, ctx) = (self.tx.clone(), kind.to_string(), root.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let pieces = match kit::name_in(&kind) {
                Some(file) => std::fs::read(library_dir().join(file)).ok().and_then(|b| kit::Kit::from_bytes(&b, 512).ok()).map(|k| kit::sample("", Some(Arc::new(k)))).unwrap_or_default(),
                None => kit::sample(&kind, None),
            };
            let mesh = crate::models::pieces_mesh(&pieces, &root).map(Arc::new);
            let px = mesh.as_ref().map(|m| forest_core::model3d::render_thumbnail(m, THUMB));
            let _ = tx.send((kind, mesh, px));
            ctx.request_repaint();
        });
        None
    }

    /// The small picture of the sample bridge of `kind`, once it is made.
    pub fn thumb(&mut self, ctx: &egui::Context, kind: &str, root: &std::path::Path) -> Option<egui::TextureId> {
        self.sample(ctx, kind, root).and_then(|s| s.1)
    }
}

/// The kinds of bridges the browser shows: the built-in ones, then the kits of the library.
pub fn kinds(app: &App) -> Vec<String> {
    let mut out: Vec<String> = bridge::KINDS.iter().map(|k| k.id.to_string()).collect();
    out.extend(app.kits.library().iter().map(|(file, _)| format!("{}{file}", kit::PREFIX)));
    out
}

/// What a bridge kind is called: a built-in kind by its name, a kit by the name it was given.
pub fn kind_name(app: &App, kind: &str) -> String {
    match kit::name_in(kind) {
        Some(file) => app
            .kits
            .library()
            .into_iter()
            .find(|(f, _)| f == file)
            .map(|(_, m)| m.name)
            .or_else(|| app.doc.as_ref().and_then(|d| kit::Kit::manifest(d.world.pictures.get(file)?).ok()).map(|m| m.name))
            .unwrap_or_else(|| dz_core::pictures::shown_name(file)),
        None => t(bridge::kind(kind).name),
    }
}

/// The kits a bridge may take: those of the project and those of the library, by file name,
/// each with its name and whether it is in the project already.
pub fn choices(app: &App) -> Vec<(String, String, bool)> {
    let mut out: Vec<(String, String, bool)> = Vec::new();
    if let Some(d) = &app.doc {
        for (file, bytes) in &d.world.pictures {
            if let Ok(m) = kit::Kit::manifest(bytes) {
                out.push((file.clone(), m.name, true));
            }
        }
    }
    for (file, m) in app.kits.library() {
        if !out.iter().any(|c| c.0 == file) {
            out.push((file, m.name, false));
        }
    }
    out.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
    out
}

/// Opens the kit window: for the kit `file` of the library, or for a new one.
pub fn open_window(app: &mut App, file: Option<&str>) {
    let ed = &mut app.kits.editor;
    *ed = Editor::default();
    if let Some(file) = file {
        match std::fs::read(library_dir().join(file)).map_err(|e| e.to_string()).and_then(|b| kit::Kit::from_bytes(&b, 4096).map_err(|e| e.to_string())) {
            Ok(k) => {
                ed.name = k.manifest.name.clone();
                ed.sources = k.manifest.sources.clone();
                ed.settings = k.manifest.settings.clone();
                ed.editing = Some(file.to_string());
                ed.made_from = Some((ed.sources.clone(), ed.settings.clone()));
                start(ed, &app.settings.tools.work_drive, Some(Arc::new(k)));
            }
            Err(e) => ed.error = Some(e),
        }
    }
    app.dialog = Dialog::BridgeKit;
}

/// Makes the kit of the window again from its files, or only its sample bridge when `made` is
/// given.
fn start(ed: &mut Editor, root: &std::path::Path, made: Option<Arc<kit::Kit>>) {
    let (tx, rx) = channel();
    let (name, sources, settings, root) = (ed.name.clone(), ed.sources.clone(), ed.settings.clone(), root.to_path_buf());
    std::thread::spawn(move || {
        let kit = match made {
            Some(k) => Ok(k),
            None => {
                let files: Vec<(&str, &std::path::Path)> = sources.iter().map(|(r, f)| (r.as_str(), std::path::Path::new(f))).collect();
                kit::Kit::make(&name, &files, &settings).map(Arc::new).map_err(|e| format!("{e:#}"))
            }
        };
        let out = kit.map(|k| {
            let mesh = crate::models::pieces_mesh(&kit::sample("", Some(k.clone())), &root).map(Arc::new);
            (k, mesh)
        });
        let _ = tx.send((sources, settings, out));
    });
    ed.job = Some(rx);
}

/// The kit window.
pub fn window(app: &mut App, ctx: &egui::Context, open: &mut bool) {
    let root = app.settings.tools.work_drive.clone();
    let db = app.db.clone();
    let mut saved: Option<String> = None;
    let title = t("Bridge kit");
    crate::theme::PopupWindow::new(egui::Id::new("bridge_kit"), &title).default_size([760.0, 560.0]).min_size([560.0, 400.0]).show(ctx, open, |ui| {
        let ed = &mut app.kits.editor;
        // What the background made.
        if let Some(rx) = &ed.job {
            if let Ok((sources, settings, out)) = rx.try_recv() {
                ed.job = None;
                match out {
                    Ok((k, mesh)) => {
                        ed.made_count += 1;
                        if let Some(m) = mesh {
                            ed.preview.show_mesh(&format!("bridge-kit:{}", ed.made_count), m);
                        }
                        ed.made = Some(k);
                        ed.error = None;
                    }
                    Err(e) => {
                        ed.made = None;
                        ed.error = Some(e);
                    }
                }
                ed.made_from = Some((sources, settings));
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        // Made again when its files or settings change.
        let now = (ed.sources.clone(), ed.settings.clone());
        if ed.job.is_none() && ed.sources.contains_key("span") && ed.made_from.as_ref() != Some(&now) {
            start(ed, &root, None);
        }

        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            row(ui, &t("Name"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut ed.name).hint_text(t("My stone bridge")).desired_width(ui.available_width()));
            });
            crate::theme::subsection(ui, &t("Parts"), true, |ui| {
                for (role, label, tip) in [
                    ("span", t("Span"), t("A length of bridge with its road on top, laid along the road. Spans are laid one after another and bent with the road.")),
                    ("end", t("End of the bridge"), t("Where the bridge meets the bank: its start on the bank, its end where the first span begins. Laid at both ends. May be left out.")),
                    ("pier", t("Pier"), t("What holds the spans up, drawn under the span as it stands under it. Stands where two spans meet and reaches down to the ground. May be left out.")),
                ] {
                    row(ui, &label, |ui| {
                        ui.horizontal(|ui| {
                            let file = ed.sources.get(role).cloned();
                            let shown = file.as_deref().map(|f| f.rsplit(['\\', '/']).next().unwrap_or(f).to_string()).unwrap_or_else(|| t("(none)"));
                            if ui.button(crate::icons::FOLDER_OPEN).on_hover_text(t("Choose a file: FBX, OBJ or glTF")).clicked() {
                                let mut dlg = rfd::FileDialog::new().add_filter(t("3D models"), dz_core::model_import::EXTENSIONS);
                                if let Some(dir) = file.as_deref().and_then(|f| std::path::Path::new(f).parent()) {
                                    dlg = dlg.set_directory(dir);
                                }
                                if let Some(f) = dlg.pick_file() {
                                    ed.sources.insert(role.to_string(), f.display().to_string());
                                    if ed.name.trim().is_empty() {
                                        ed.name = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                                    }
                                }
                            }
                            if file.is_some() && ui.small_button(crate::icons::X).on_hover_text(t("Leave it out")).clicked() {
                                ed.sources.remove(role);
                            }
                            ui.add(egui::Label::new(shown).truncate()).on_hover_text(format!("{tip}\n{}", file.unwrap_or_default()));
                        });
                    });
                }
                hint(ui, &t("Name meshes UCX_ for collision, _LOD1, _LOD2 for further LODs and roadway for what is driven on; empties LB, PB, LE and PE mark the ends of the road. Whatever is missing is made."));
            });
            crate::theme::subsection(ui, &t("Settings"), true, |ui| {
                let combo = |ui: &mut egui::Ui, salt: &str, value: &mut String, list: &[(&str, &str)]| {
                    let name = list.iter().find(|x| x.0 == value).map_or_else(|| value.clone(), |x| t(x.1));
                    egui::ComboBox::from_id_salt(salt).selected_text(name).width(ui.available_width()).show_ui(ui, |ui| {
                        for (id, n) in list {
                            ui.selectable_value(value, id.to_string(), t(n));
                        }
                    });
                };
                row(ui, &t("Driven on like"), |ui| combo(ui, "kit_surface", &mut ed.settings.surface, kit::SURFACES));
                row(ui, &t("Bullets stopped like"), |ui| combo(ui, "kit_penetration", &mut ed.settings.penetration, kit::PENETRATIONS));
                row(ui, &t("Further LODs"), |ui| {
                    ui.add(crate::theme::ValueField::new(&mut ed.settings.lods, 0..=4)).on_hover_text(t("How many simpler LODs to make for parts whose files have none."));
                });
                crate::theme::check_row(ui, &mut ed.settings.normal_directx, t("Normal maps made for DirectX (Unreal)"));
            });
            ui.add_space(6.0);
            let busy = ed.job.is_some();
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t("Making the kit..."));
                });
            } else if let Some(e) = &ed.error {
                ui.colored_label(crate::theme::pal().warn, crate::icons::with(crate::icons::WARNING, e));
            } else if !ed.sources.contains_key("span") {
                ui.weak(t("Choose the file of the span to begin."));
            }
            ui.horizontal(|ui| {
                let can = !busy && ed.made.is_some() && !ed.name.trim().is_empty();
                if ui.add_enabled(can, egui::Button::new(crate::icons::with(crate::icons::FLOPPY_DISK, &t("Save to the library")))).clicked() {
                    saved = save_editor(ed);
                }
            });

            let ui = &mut cols[1];
            let key = format!("bridge-kit:{}", ed.made_count);
            if ed.made_count > 0 {
                ed.preview.view(ui, &key, &db, None);
            } else {
                let w = ui.available_width().clamp(120.0, 320.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(w, w), egui::Sense::hover());
                ui.painter().rect_filled(rect, 4.0, crate::theme::pal().tile);
                if busy {
                    ui.put(egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0)), egui::Spinner::new());
                }
            }
            if let Some(k) = &ed.made {
                let m = &k.manifest;
                let span = k.parts.get("span").and_then(|p| p.lod(forest_core::mlod::LOD_MEMORY)).map(|l| l.selection_centres()).map(|c| {
                    let z = |n: &str| c.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map_or(0.0, |p| p.1[2]);
                    z("LE") - z("LB")
                });
                ui.label(tf("Road {0} m wide and {1} m high", &[&format!("{:.1}", m.half * 2.0), &format!("{:.1}", m.level)]));
                if let Some(s) = span {
                    ui.label(tf("Span {0} m long", &[&format!("{s:.1}")]));
                }
                ui.weak(t("Shown as a short bridge over a dip, as the generator lays it."));
                if !m.warnings.is_empty() {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().id_salt("kit_warnings").max_height(140.0).show(ui, |ui| {
                        for w in &m.warnings {
                            ui.weak(format!("• {w}"));
                        }
                    });
                }
            }
        });
    });
    if let Some(file) = saved {
        saved_as(app, &file);
    }
}

/// Saves the kit of the window to the library, in place of the one it was opened from: its
/// file name, if it could be saved.
fn save_editor(ed: &mut Editor) -> Option<String> {
    let made = ed.made.as_ref()?;
    let mut k = (**made).clone();
    k.manifest.name = ed.name.trim().to_string();
    match kit::save_to_library(&k, &library_dir()) {
        Ok(file) => {
            if let Some(old) = ed.editing.replace(file.clone()).filter(|o| *o != file) {
                let _ = std::fs::remove_file(library_dir().join(old));
            }
            Some(file)
        }
        Err(e) => {
            ed.error = Some(format!("{e:#}"));
            None
        }
    }
}

fn saved_as(app: &mut App, file: &str) {
    app.kits.reread();
    app.browser.selected = vec![crate::asset_browser::Pick::Bridge(format!("{}{file}", kit::PREFIX))];
    app.status = t("The kit was saved to the library.");
}

/// Saves the kit of the window to the library (for scripts).
pub fn save(app: &mut App) {
    if let Some(file) = save_editor(&mut app.kits.editor) {
        saved_as(app, &file);
        eprintln!("KIT saved {file}");
    }
}

/// Gives the kit of the window the file of a part (for scripts).
pub fn set_part(app: &mut App, role: &str, file: &str) {
    let ed = &mut app.kits.editor;
    ed.sources.insert(role.to_string(), file.to_string());
    if ed.name.trim().is_empty() {
        ed.name = std::path::Path::new(file).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    }
}

/// What the browser shows of a selected bridge kind.
pub fn details(app: &mut App, ui: &mut egui::Ui, kind: &str) {
    let root = app.settings.tools.work_drive.clone();
    let db = app.db.clone();
    let ctx = ui.ctx().clone();
    let sample = app.kits.sample(&ctx, kind, &root);
    let key = format!("bridge:{kind}");
    match sample {
        Some((Some(mesh), thumb)) => {
            app.kits.preview.show_mesh_once(&key, mesh);
            app.kits.preview.view(ui, &key, &db, thumb);
        }
        _ => {
            let w = ui.available_width().clamp(120.0, 320.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(w, w), egui::Sense::hover());
            ui.painter().rect_filled(rect, 4.0, crate::theme::pal().tile);
            if sample.is_none() {
                ui.put(egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0)), egui::Spinner::new());
            }
        }
    }
    ui.add_space(4.0);
    ui.strong(kind_name(app, kind));
    let file = kit::name_in(kind).map(str::to_string);
    let manifest = file.as_ref().and_then(|f| app.kits.library().into_iter().find(|(x, _)| x == f).map(|x| x.1));
    ui.horizontal_wrapped(|ui| {
        ui.weak(t("Kind"));
        ui.label(if file.is_some() { t("Bridge kit of your own models") } else { t("Built-in bridge") });
    });
    if let Some(m) = &manifest {
        let parts: Vec<String> = m.sources.keys().map(|r| match r.as_str() { "span" => t("Span"), "end" => t("End of the bridge"), _ => t("Pier") }).collect();
        ui.horizontal_wrapped(|ui| {
            ui.weak(t("Parts"));
            ui.label(parts.join(", "));
        });
        ui.horizontal_wrapped(|ui| {
            ui.weak(t("Road"));
            ui.label(tf("{0} m wide, {1} m high", &[&format!("{:.1}", m.half * 2.0), &format!("{:.1}", m.level)]));
        });
    }
    let edge = app.doc.as_ref().and(app.net.selected_edge);
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(edge.is_some(), egui::Button::new(t("Use for the selected road"))).on_disabled_hover_text(t("Select a generated road first.")).clicked() {
            use_for_selected(app, kind);
        }
        if let Some(f) = &file {
            if ui.button(t("Edit")).clicked() {
                open_window(app, Some(f));
            }
            if ui.button(t("Delete")).clicked() {
                app.kits.delete = Some(f.clone());
                app.dialog = Dialog::Confirm { text: t("Delete this kit from the library? Projects that use it keep their own copy."), action: delete_confirmed };
            }
        }
        if ui.button(format!("+ {}", t("New bridge kit..."))).clicked() {
            open_window(app, None);
        }
    });
    ui.weak(t("A double click on a kit opens it for editing."));
}

fn delete_confirmed(app: &mut App) {
    if let Some(f) = app.kits.delete.take() {
        let _ = std::fs::remove_file(library_dir().join(&f));
        app.kits.reread();
        app.browser.selected.clear();
    }
}

/// Makes the selected generated road a bridge of `kind`, keeping its rise and walkways; a kit
/// of the library is copied into the project.
pub fn use_for_selected(app: &mut App, kind: &str) {
    let (Some(doc), Some(edge)) = (&mut app.doc, app.net.selected_edge) else { return };
    let kind = match kit::name_in(kind) {
        Some(file) => match kit::take_from_library(&mut doc.world.pictures, &library_dir(), file) {
            Ok(k) => k,
            Err(e) => {
                app.status = format!("{e:#}");
                return;
            }
        },
        None => kind.to_string(),
    };
    let Some(e) = doc.world.road_net.edge(edge) else { return };
    let old = e.bridge.clone().unwrap_or_default();
    let before = doc.world.road_net.clone();
    let b = bridge::Bridge { kind: kind.clone(), rise: old.rise, walk: old.walk, ..bridge::Bridge::new(&kind) };
    doc.world.road_net.set_built(edge, Some(b), None);
    if doc.world.road_net != before {
        doc.history.push(t("Bridge or tunnel"), dz_core::edit::Change::RoadNet(before));
    }
}
