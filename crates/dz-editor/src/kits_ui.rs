//! Bridges, tunnels and railway tracks in the content browser and the window that makes kits of
//! one's own models (`dz_core::road_net::kit`): the built-in kinds and the kits of the library
//! side by side, each shown as a short bridge over a dip, a short tunnel or a short railway,
//! made by the same code a build uses. Kits are shared as their files: exported from the
//! library and imported into it.
use crate::app::{App, Dialog};
use crate::asset_browser::Preview3d;
use crate::i18n::{t, tf};
use crate::panels::hint;
use crate::sign_ui::SIGN;
use crate::theme::row;
use dz_core::road_net::{bridge, kit, tunnel};
use eframe::egui;
use forest_core::model3d::ModelMesh;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// Side of the small pictures of bridges.
const THUMB: u32 = 128;
/// How the browser names a built-in kind of tunnel: `tunnel:<kind>`. Built-in kinds of bridges
/// go by their id, kits by `kit:<file>`.
pub const TUNNEL: &str = "tunnel:";
/// How the browser names the track the editor makes itself.
pub const TRACK: &str = "track:";
/// How the browser names built-in underground passage styles (`underground:cave`, `mine`, `bunker`).
pub const UNDERGROUND: &str = "underground:";

/// A sample bridge of one kind: its mesh and small picture, once made.
enum Sample {
    Busy,
    Done { mesh: Option<Arc<ModelMesh>>, thumb: Option<egui::TextureHandle> },
}

type Made = (String, Option<Arc<ModelMesh>>, Option<Vec<u8>>);

/// A kit made from its files in the background: what it was made from, and the kit with its
/// sample bridge or why it could not be made.
type KitJob = (BTreeMap<String, String>, kit::Settings, Result<(Arc<kit::Kit>, Option<Arc<ModelMesh>>), String>);

type SourceCache = Arc<Mutex<HashMap<String, (Option<SystemTime>, kit::Source)>>>;

/// The kit being made or changed in the kit window.
struct Editor {
    /// `bridge`, `tunnel` or `track`.
    kind: &'static str,
    name: String,
    /// Files of the parts, by role.
    sources: BTreeMap<String, String>,
    settings: kit::Settings,
    /// The library file being changed, if it is not a new kit.
    editing: Option<String>,
    made: Option<Arc<kit::Kit>>,
    made_from: Option<(BTreeMap<String, String>, kit::Settings)>,
    /// Debounce timer for settings changes after the first preview is built.
    pending_for: Option<(BTreeMap<String, String>, kit::Settings, Instant)>,
    /// Cached parsed FBX/OBJ/glTF/P3D sources keyed by path + mtime so tweaking settings does not re-parse files.
    source_cache: SourceCache,
    job: Option<Receiver<KitJob>>,
    error: Option<String>,
    preview: Preview3d,
    /// Counts the kits made, so the preview shows the latest.
    made_count: u64,
}

impl Default for Editor {
    fn default() -> Self {
        Editor {
            kind: "bridge",
            name: String::new(),
            sources: BTreeMap::new(),
            settings: kit::Settings::default(),
            editing: None,
            made: None,
            made_from: None,
            pending_for: None,
            source_cache: Arc::new(Mutex::new(HashMap::new())),
            job: None,
            error: None,
            preview: Preview3d::default(),
            made_count: 0,
        }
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
    /// The style of place-name signs being made.
    pub signs: crate::sign_ui::Editor,
    /// A kit of the library waiting for its deletion to be confirmed.
    delete: Option<String>,
}

impl Default for KitTool {
    fn default() -> Self {
        let (tx, rx) = channel();
        KitTool { library: Default::default(), samples: HashMap::new(), tx, rx, preview: Preview3d::default(), editor: Editor::default(), signs: Default::default(), delete: None }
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
    pub fn reread(&mut self) {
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
            let pieces = match (kit::name_in(&kind), kind.strip_prefix(TUNNEL), kind.strip_prefix(UNDERGROUND)) {
                (Some(file), _, _) => std::fs::read(library_dir().join(file)).ok().and_then(|b| kit::Kit::from_bytes(&b, 512).ok()).map(|k| kit::sample(false, "", Some(Arc::new(k)))).unwrap_or_default(),
                (None, Some(id), _) => kit::sample(true, id, None),
                (None, None, Some(id)) => dz_core::underground::style_sample(match id {
                    "cave" => dz_core::underground::UndergroundStyle::Cave,
                    "bunker" => dz_core::underground::UndergroundStyle::Bunker,
                    _ => dz_core::underground::UndergroundStyle::Mine,
                }),
                (None, None, None) if kind == TRACK => track_sample(),
                (None, None, None) if kind.starts_with(SIGN) => dz_core::town_signs::sample(crate::sign_ui::style_of(&kind), None, None),
                (None, None, None) => kit::sample(false, &kind, None),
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

/// The sample railway of the track the editor makes: the sample of a kit without parts of its
/// own is not possible, so a plain one.
fn track_sample() -> Vec<dz_core::road_net::Piece> {
    use dz_core::road_net::{self as net, RoadNet};
    let mut n = RoadNet::default();
    let [a, s, b, c] = [[8.0, 20.0], [26.0, 20.0], [68.0, 20.0], [68.0, 34.0]].map(|p| n.add_node(p));
    for (from, to) in [(a, s), (s, b), (s, c)] {
        n.connect(from, to, "Rail_Track");
    }
    let styles = net::styles(None, &n);
    let h = dz_core::terrain::Heightmap::new(64, 16, 4.0, 50.0);
    let ground = net::structure::Ground::around(&n, &net::layout(&n, &styles), &h);
    net::pieces(&n, &styles, None, &ground, "sample").into_iter().filter(|p| p.height.is_some()).collect()
}

/// The kinds the browser shows of `of` (`bridge`, `tunnel` or `track`): the built-in ones, then
/// the kits of the library.
pub fn kinds(app: &App, of: &str) -> Vec<String> {
    let mut out: Vec<String> = match of {
        "tunnel" => tunnel::KINDS.iter().map(|k| format!("{TUNNEL}{}", k.id)).collect(),
        "track" => vec![TRACK.to_string()],
        "underground" => vec![format!("{UNDERGROUND}cave"), format!("{UNDERGROUND}mine"), format!("{UNDERGROUND}bunker")],
        // The first one is no look of its own: it chooses by the letters.
        "sign" => dz_core::town_signs::styles().iter().skip(1).map(|s| format!("{SIGN}{}", s.0)).collect(),
        _ => bridge::KINDS.iter().map(|k| k.id.to_string()).collect(),
    };
    out.extend(app.kits.library().iter().filter(|(_, m)| m.kind() == of).map(|(file, _)| format!("{}{file}", kit::PREFIX)));
    out
}

/// What the kit `file` is: from the library, or else from the project.
fn manifest_of(app: &App, file: &str) -> Option<kit::Manifest> {
    app.kits.library().into_iter().find(|(f, _)| f == file).map(|(_, m)| m).or_else(|| app.doc.as_ref().and_then(|d| kit::Kit::manifest(d.world.pictures.get(file)?).ok()))
}

/// What a kind of the browser is for: `bridge`, `tunnel` or `track`.
pub fn kind_of(app: &App, kind: &str) -> &'static str {
    match kit::name_in(kind) {
        Some(file) => manifest_of(app, file).map_or("bridge", |m| m.kind()),
        None if kind.starts_with(TUNNEL) => "tunnel",
        None if kind.starts_with(TRACK) => "track",
        None if kind.starts_with(UNDERGROUND) => "underground",
        None if kind.starts_with(SIGN) => "sign",
        None => "bridge",
    }
}

/// What a kind of the browser is called: a built-in kind by its name, a kit by the name it was
/// given.
pub fn kind_name(app: &App, kind: &str) -> String {
    match (kit::name_in(kind), kind.strip_prefix(TUNNEL), kind.strip_prefix(UNDERGROUND)) {
        (Some(file), _, _) => manifest_of(app, file).map(|m| m.name).unwrap_or_else(|| dz_core::pictures::shown_name(file)),
        (None, Some(id), _) => t(tunnel::kind(id).name),
        (None, None, Some("cave")) => t("Natural rock cave"),
        (None, None, Some("bunker")) => t("Concrete bunker"),
        (None, None, Some(_)) => t("Timbered mine adit"),
        (None, None, None) if kind == TRACK => t("Track made by the editor"),
        (None, None, None) if kind.starts_with(SIGN) => crate::sign_ui::style_name(app, crate::sign_ui::style_of(kind)),
        (None, None, None) => t(bridge::kind(kind).name),
    }
}

/// What a kind of the browser is, said plainly.
pub fn sort_of(app: &App, kind: &str) -> String {
    match (kit::name_in(kind).is_some(), kind_of(app, kind)) {
        (true, "tunnel") => t("Tunnel kit of your own models"),
        (true, "track") => t("Track kit of your own models"),
        (true, "underground") => t("Underground kit of your own models"),
        (true, "sign") => t("Your own style of place-name signs"),
        (false, "sign") => t("Built-in style of place-name signs"),
        (true, _) => t("Bridge kit of your own models"),
        (false, "tunnel") => t("Built-in tunnel"),
        (false, "track") => t("Built-in track"),
        (false, "underground") => t("Built-in underground passage"),
        (false, _) => t("Built-in bridge"),
    }
}

/// What a new kit of `of` is called in buttons and menus.
pub fn new_kit(of: &str) -> String {
    match of {
        "tunnel" => t("New tunnel kit..."),
        "track" => t("New track kit..."),
        "underground" => t("New underground kit..."),
        "sign" => t("New sign style..."),
        _ => t("New bridge kit..."),
    }
}

/// The name of a part of a kit.
pub fn role_name(role: &str) -> String {
    match role {
        "span" => t("Span"),
        "end" => t("End of the bridge"),
        "pier" => t("Pier"),
        "tower" => t("Pylon"),
        "tube" => t("Tube"),
        "track" => t("Track"),
        "buffer" => t("Buffer stop"),
        "crossing" => t("Level crossing"),
        "deck" => t("Track on bridges"),
        "corridor" => t("Corridor"),
        _ => t("Portal"),
    }
}

/// The kits a bridge or tunnel may take: those of the project and those of the library, by
/// file name, each with what it is and whether it is in the project already.
pub fn choices(app: &App) -> Vec<(String, kit::Manifest, bool)> {
    let mut out: Vec<(String, kit::Manifest, bool)> = Vec::new();
    let ext = format!(".{}", kit::EXTENSION);
    if let Some(d) = &app.doc {
        for (file, bytes) in &d.world.pictures {
            if file.to_ascii_lowercase().ends_with(&ext) {
                if let Ok(m) = kit::Kit::manifest(bytes) {
                    out.push((file.clone(), m, true));
                }
            }
        }
    }
    // Styles of signs are no models to build with.
    for (file, m) in app.kits.library().into_iter().filter(|(_, m)| m.kind() != kit::SIGN) {
        if !out.iter().any(|c| c.0 == file) {
            out.push((file, m, false));
        }
    }
    out.sort_by(|a, b| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()).then(a.0.cmp(&b.0)));
    out
}

/// Opens the kit window: for the kit `file` of the library, or for a new one of `of` (`bridge`,
/// `tunnel` or `track`).
pub fn open_window(app: &mut App, file: Option<&str>, of: &str) {
    if of == kit::SIGN || file.is_some_and(|f| manifest_of(app, f).is_some_and(|m| m.kind() == kit::SIGN)) {
        crate::sign_ui::open_window(app, file, "");
        return;
    }
    let ed = &mut app.kits.editor;
    *ed = Editor { kind: kit::kind_of(of), ..Editor::default() };
    if ed.kind == "track" {
        ed.settings = track_settings();
    }
    if let Some(file) = file {
        match std::fs::read(library_dir().join(file)).map_err(|e| e.to_string()).and_then(|b| kit::Kit::from_bytes(&b, 4096).map_err(|e| e.to_string())) {
            Ok(k) => {
                ed.kind = k.manifest.kind();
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

/// How the parts of a new track kit are made: walked on like gravel, stopping bullets like stone.
fn track_settings() -> kit::Settings {
    kit::Settings { surface: "gravel_large_ext".into(), penetration: "granite".into(), ..kit::Settings::default() }
}

/// Makes the kit of the window again from its files, or only its sample bridge when `made` is
/// given.
fn start(ed: &mut Editor, root: &std::path::Path, made: Option<Arc<kit::Kit>>) {
    let (tx, rx) = channel();
    let (kind, name, sources, settings, root, cache) = (
        ed.kind,
        ed.name.clone(),
        ed.sources.clone(),
        ed.settings.clone(),
        root.to_path_buf(),
        ed.source_cache.clone(),
    );
    std::thread::spawn(move || {
        let kit = match made {
            Some(k) => Ok(k),
            None => (|| -> anyhow::Result<Arc<kit::Kit>> {
                let mut parts = Vec::with_capacity(sources.len());
                for (role, file) in &sources {
                    if !kit::roles(kind).contains(&role.as_str()) {
                        anyhow::bail!("{role} is not a part of a {kind} kit ({})", kit::roles(kind).join(", "));
                    }
                    let path = std::path::Path::new(file);
                    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
                    let cached = cache
                        .lock()
                        .ok()
                        .and_then(|g| g.get(file).filter(|(mt, _)| *mt == mtime).map(|(_, s)| s.clone()));
                    let src = match cached {
                        Some(s) => s,
                        None => {
                            let s = kit::Source::read(path).map_err(|e| anyhow::anyhow!("{}: {e:#}", path.display()))?;
                            if let Ok(mut g) = cache.lock() {
                                g.insert(file.clone(), (mtime, s.clone()));
                            }
                            s
                        }
                    };
                    parts.push((role.clone(), file.clone(), src));
                }
                let k = kit::Kit::from_parts(&name, kind, &parts, &settings, Some(root.as_path()).filter(|p| p.is_dir()))?;
                Ok(Arc::new(k))
            })()
            .map_err(|e| format!("{e:#}")),
        };
        let out = kit.map(|k| {
            let mesh = crate::models::pieces_mesh(&kit::sample(false, "", Some(k.clone())), &root).map(Arc::new);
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
    let of = app.kits.editor.kind;
    let title = match of {
        "tunnel" => t("Tunnel kit"),
        "track" => t("Track kit"),
        "underground" => t("Underground kit"),
        _ => t("Bridge kit"),
    };
    let main = kit::main_part(app.kits.editor.kind);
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
        // Made again when its files or settings change (debounced while tweaking settings).
        let now = (ed.sources.clone(), ed.settings.clone());
        if ed.job.is_none() && ed.sources.contains_key(main) && ed.made_from.as_ref() != Some(&now) {
            if ed.made.is_none() {
                ed.pending_for = None;
                start(ed, &root, None);
            } else {
                let delay = Duration::from_millis(250);
                let ready = match &ed.pending_for {
                    Some((s, st, since)) if *s == now.0 && *st == now.1 => since.elapsed() >= delay,
                    _ => {
                        ed.pending_for = Some((now.0, now.1, Instant::now()));
                        false
                    }
                };
                if ready {
                    ed.pending_for = None;
                    start(ed, &root, None);
                } else {
                    ctx.request_repaint_after(Duration::from_millis(60));
                }
            }
        } else {
            ed.pending_for = None;
        }

        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            if ed.editing.is_none() {
                // A new kit may still change what it is for.
                row(ui, &t("Kind"), |ui| {
                    let mut kind = ed.kind;
                    egui::ComboBox::from_id_salt("kit_kind").selected_text(t(kit::KINDS.iter().find(|k| k.0 == kind).map_or("Bridge", |k| k.1))).width(ui.available_width()).show_ui(ui, |ui| {
                        for (id, name, _) in kit::KINDS.iter().filter(|k| k.0 != kit::SIGN) {
                            ui.selectable_value(&mut kind, *id, t(name));
                        }
                    });
                    if kind != ed.kind {
                        // Tracks are walked on like gravel; other kits like concrete.
                        if ed.settings == kit::Settings::default() && kind == "track" {
                            ed.settings = track_settings();
                        } else if ed.settings == track_settings() && kind != "track" {
                            ed.settings = kit::Settings::default();
                        }
                        ed.kind = kind;
                        ed.sources.retain(|r, _| kit::roles(kind).contains(&r.as_str()));
                        ed.made = None;
                        ed.made_count = 0;
                    }
                });
            }
            row(ui, &t("Name"), |ui| {
                let example = match of {
                    "tunnel" => t("My concrete tunnel"),
                    "track" => t("My railway"),
                    "underground" => t("My mine adit"),
                    _ => t("My stone bridge"),
                };
                ui.add(egui::TextEdit::singleline(&mut ed.name).hint_text(example).desired_width(ui.available_width()));
            });
            crate::theme::subsection(ui, &t("Parts"), true, |ui| {
                let parts = if ed.kind == "underground" {
                    vec![
                        ("corridor", t("A length of underground passage (cave, mine or bunker) laid along the polyline with its floor at height 0. Segments are tiled and bent along the path.")),
                        ("portal", t("The entrance mouth placed where an open end emerges from the hillside. May be left out.")),
                        ("end", t("The dead-end cap, rockfall or bulkhead placed at closed underground ends. May be left out.")),
                    ]
                } else if ed.kind == "track" {
                    vec![
                        ("track", t("A length of railway track with its ballast, laid along the railway, drawn with the ground at height 0: what is lower goes into the ground, so let the ballast reach about a metre down. Tracks are laid one after another, bent with the railway and following the ground.")),
                        ("buffer", t("A buffer stop, drawn standing on the end of a track that comes from -z and ends at z = 0. Stands at the free ends of railways that ask for buffer stops. May be left out: the editor makes one.")),
                        ("crossing", t("A level crossing: boards on the track, drawn like a track with the ground at height 0 and the boards as high as the tops of the rails. Laid where a road crosses the railway, as wide as the road; the editor brings the road up to the rails beside it. May be left out: the editor lays concrete or timber slabs.")),
                        ("deck", t("The track as it lies on a bridge or in a tunnel, without ballast, drawn with the deck at height 0. May be left out: the editor lays its own sleepers and rails there.")),
                    ]
                } else if ed.kind == "tunnel" {
                    vec![
                        ("tube", t("A length of tunnel with its road inside, laid along the road. Tubes are laid one after another through the hill and bent with the road; the ground is taken out round them.")),
                        ("portal", t("The entrance: its start outside, its end where the first tube begins. Laid at both ends. May be left out: the tunnel then gets a wall of its own there.")),
                    ]
                } else {
                    vec![
                        ("span", t("A length of bridge with its road on top, laid along the road. Spans are laid one after another and bent with the road.")),
                        ("end", t("Where the bridge meets the bank: its start on the bank, its end where the first span begins. Laid at both ends. May be left out.")),
                        ("pier", t("What holds the spans up, drawn under the span as it stands under it. Stands where two spans meet and reaches down to the ground. May be left out.")),
                        ("tower", t("For a bridge hanging from cables: drawn standing over the road, its legs beside it. Two stand on the bridge and the editor hangs the cables between them; empties LC and PC mark where the cables lie on it. May be left out.")),
                    ]
                };
                for (role, tip) in parts {
                    let label = role_name(role);
                    row(ui, &label, |ui| {
                        ui.horizontal(|ui| {
                            let file = ed.sources.get(role).cloned();
                            let shown = file.as_deref().map(|f| f.rsplit(['\\', '/']).next().unwrap_or(f).to_string()).unwrap_or_else(|| t("(none)"));
                            if ui.button(crate::icons::FOLDER_OPEN).on_hover_text(t("Choose a file: FBX, OBJ, glTF or P3D as Object Builder saves it (MLOD)")).clicked() {
                                let mut dlg = rfd::FileDialog::new().add_filter(t("3D models"), kit::PART_EXTENSIONS);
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
                if ed.kind == "track" {
                    hint(ui, &t("The highest points near the middle of the track are taken as the tops of its rails."));
                }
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
                row(ui, &t("Scale"), |ui| {
                    ui.add(crate::theme::ValueField::new(&mut ed.settings.scale, 0.01..=100.0).logarithmic(true).custom_formatter(|v, _| format!("× {v:.2}")).custom_parser(|s| s.trim().trim_start_matches(['×', 'x']).trim().parse::<f64>().ok()))
                        .on_hover_text(t("How many times bigger the parts are than in their files. 1 when the model was made in metres; set more for models made smaller, such as game tiles."));
                });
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
            } else if !ed.sources.contains_key(main) {
                ui.weak(match of {
                    "tunnel" => t("Choose the file of the tube to begin."),
                    "track" => t("Choose the file of the track to begin."),
                    "underground" => t("Choose the file of the corridor to begin."),
                    _ => t("Choose the file of the span to begin."),
                });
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
                let span = k.parts.get(main).and_then(|p| p.lod(forest_core::mlod::LOD_MEMORY)).map(|l| l.selection_centres()).map(|c| {
                    let z = |n: &str| c.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map_or(0.0, |p| p.1[2]);
                    z("LE") - z("LB")
                });
                if m.track() {
                    ui.label(tf("Rails {0} m apart, their tops {1} m over the ground", &[&format!("{:.2}", m.gauge), &format!("{:.2}", m.rails)]));
                } else {
                    ui.label(tf("Road {0} m wide and {1} m high", &[&format!("{:.1}", m.half * 2.0), &format!("{:.1}", m.level)]));
                }
                if let Some(s) = span {
                    let s = format!("{s:.1}");
                    ui.label(match m.kind() {
                        "tunnel" => tf("Tube {0} m long", &[&s]),
                        "track" => tf("Track {0} m long", &[&s]),
                        "underground" => tf("Corridor {0} m long", &[&s]),
                        _ => tf("Span {0} m long", &[&s]),
                    });
                }
                ui.weak(match m.kind() {
                    "tunnel" => t("Shown as a short tunnel on flat ground, as the generator lays it."),
                    "track" => t("Shown as a short railway with a switch, a level crossing and buffer stops, as the generator lays it."),
                    "underground" => t("Shown as a short curved passage with an entrance and a closed end, as the generator lays it."),
                    _ => t("Shown as a short bridge over a dip, as the generator lays it."),
                });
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

/// What the browser shows of a selected kind of bridge or tunnel.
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
    let of = kind_of(app, kind);
    ui.horizontal_wrapped(|ui| {
        ui.weak(t("Kind"));
        ui.label(sort_of(app, kind));
    });
    if let Some(m) = manifest.as_ref().filter(|m| m.kind() != kit::SIGN) {
        let parts: Vec<String> = kit::roles(m.kind()).iter().filter(|r| m.sources.contains_key(**r)).map(|r| role_name(r)).collect();
        ui.horizontal_wrapped(|ui| {
            ui.weak(t("Parts"));
            ui.label(parts.join(", "));
        });
        if m.track() {
            ui.horizontal_wrapped(|ui| {
                ui.weak(t("Rails"));
                ui.label(tf("{0} m apart, {1} m high", &[&format!("{:.2}", m.gauge), &format!("{:.2}", m.rails)]));
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.weak(t("Road"));
                ui.label(tf("{0} m wide, {1} m high", &[&format!("{:.1}", m.half * 2.0), &format!("{:.1}", m.level)]));
            });
        }
    }
    let edge = app.doc.as_ref().and(app.net.selected_edge);
    ui.horizontal_wrapped(|ui| {
        if of == kit::SIGN {
            if ui.button(t("Use for the signs of the map")).on_hover_text(t("Chooses this style in the Key points tool, where the signs are made.")).clicked() {
                crate::sign_ui::choose(app, crate::sign_ui::style_of(kind));
            }
            if ui.button(t("Make a style from it...")).clicked() {
                crate::sign_ui::open_window(app, None, crate::sign_ui::style_of(kind));
            }
        } else if ui.add_enabled(edge.is_some(), egui::Button::new(t("Use for the selected road"))).on_disabled_hover_text(t("Select a generated road first.")).clicked() {
            use_for_selected(app, kind);
        }
        if let Some(f) = &file {
            if ui.button(t("Edit")).clicked() {
                open_window(app, Some(f), of);
            }
            if ui.button(t("Export...")).on_hover_text(t("Saves the kit as a file to give to others. They add it with Import kits.")).clicked() {
                export(app, f);
            }
            if ui.button(t("Delete")).clicked() {
                app.kits.delete = Some(f.clone());
                app.dialog = Dialog::Confirm { text: t("Delete this kit from the library? Projects that use it keep their own copy."), action: delete_confirmed };
            }
        }
        if ui.button(format!("+ {}", new_kit(of))).clicked() {
            open_window(app, None, of);
        }
        if ui.button(t("Import kits...")).on_hover_text(t("Adds kit files (.dzkit) others made to the library.")).clicked() {
            import(app);
        }
    });
    ui.weak(t("A double click on a kit opens it for editing."));
}

/// Saves the kit `file` of the library where the user chooses, to give to others.
pub fn export(app: &mut App, file: &str) {
    let name = manifest_of(app, file).map(|m| m.name).unwrap_or_else(|| dz_core::pictures::shown_name(file));
    let Some(to) = rfd::FileDialog::new().add_filter(t("Kits"), &[kit::EXTENSION]).set_file_name(format!("{}.{}", kit::file_stem(&name), kit::EXTENSION)).save_file() else { return };
    app.status = match kit::export(&library_dir(), file, &to) {
        Ok(()) => tf("The kit was saved as {0}.", &[&to.display().to_string()]),
        Err(e) => format!("{e:#}"),
    };
}

/// Asks for kit files and adds them to the library.
pub fn import(app: &mut App) {
    if let Some(files) = rfd::FileDialog::new().add_filter(t("Kits"), &[kit::EXTENSION]).pick_files() {
        import_files(app, &files);
    }
}

/// Adds the kit files `files` to the library, and says how it went.
pub fn import_files(app: &mut App, files: &[PathBuf]) {
    let mut added = Vec::new();
    let mut failed = Vec::new();
    for f in files {
        match kit::import(f, &library_dir()) {
            Ok(file) => added.push(file),
            Err(e) => failed.push(format!("{}: {e:#}", f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())),
        }
    }
    app.kits.reread();
    if let Some(last) = added.last() {
        app.browser.selected = vec![crate::asset_browser::Pick::Bridge(format!("{}{last}", kit::PREFIX))];
    }
    app.status = match (added.len(), failed.first()) {
        (_, Some(e)) => tf("Could not import {0}", &[e]),
        (1, None) => t("The kit was added to the library."),
        (n, None) => tf("{0} kits were added to the library.", &[&n.to_string()]),
    };
    for file in &added {
        eprintln!("KIT imported {file}");
    }
}

fn delete_confirmed(app: &mut App) {
    if let Some(f) = app.kits.delete.take() {
        let _ = std::fs::remove_file(library_dir().join(&f));
        app.kits.reread();
        app.browser.selected.clear();
    }
}

/// Makes the selected generated road a bridge or tunnel of `kind`, keeping its rise and
/// walkways (and the other settings of a tunnel); a kit of the library is copied into the
/// project.
pub fn use_for_selected(app: &mut App, kind: &str) {
    let of = kind_of(app, kind);
    let tunnels = of == "tunnel";
    let (Some(doc), Some(edge)) = (&mut app.doc, app.net.selected_edge) else { return };
    // A track is laid of the kit, or made by the editor again.
    if of == "track" {
        let Some(e) = doc.world.road_net.edge(edge) else { return };
        if !dz_core::road_net::rail::is_rail(&e.family) {
            app.status = t("Select a railway first.");
            return;
        }
        let taken = match kit::name_in(kind) {
            Some(file) => match kit::take_from_library(&mut doc.world.pictures, &library_dir(), file) {
                Ok(k) => k,
                Err(e) => {
                    app.status = format!("{e:#}");
                    return;
                }
            },
            None => String::new(),
        };
        let before = doc.world.road_net.clone();
        let parts = app.net.parts_marked();
        for id in if parts.is_empty() { vec![edge] } else { parts } {
            let Some(e) = doc.world.road_net.edge(id) else { continue };
            if !dz_core::road_net::rail::is_rail(&e.family) {
                continue;
            }
            let mut r = e.rail.clone().unwrap_or_else(|| dz_core::road_net::rail::Rail::for_family(&e.family));
            r.kit = taken.clone();
            let plain = r == dz_core::road_net::rail::Rail::for_family(&e.family);
            doc.world.road_net.set_rail(id, (!plain).then_some(r));
        }
        if doc.world.road_net != before {
            doc.history.push(t("Railway track"), dz_core::edit::Change::RoadNet(before));
        }
        return;
    }
    let kind = match kit::name_in(kind) {
        Some(file) => match kit::take_from_library(&mut doc.world.pictures, &library_dir(), file) {
            Ok(k) => k,
            Err(e) => {
                app.status = format!("{e:#}");
                return;
            }
        },
        None => kind.strip_prefix(TUNNEL).unwrap_or(kind).to_string(),
    };
    let Some(e) = doc.world.road_net.edge(edge) else { return };
    let before = doc.world.road_net.clone();
    if tunnels {
        let mut u = e.tunnel.clone().unwrap_or_default();
        match kit::name_in(&kind).and_then(|f| Some((f, kit::Kit::manifest(doc.world.pictures.get(f)?).ok()?))) {
            Some((f, m)) => u.take_kit(f, &m),
            None => u = tunnel::Tunnel { kind: tunnel::kind(&kind).id.into(), shape: Vec::new(), ..u },
        }
        doc.world.road_net.set_built(edge, None, Some(u));
    } else {
        let old = e.bridge.clone().unwrap_or_default();
        let b = bridge::Bridge { kind: kind.clone(), rise: old.rise, walk: old.walk, ..bridge::Bridge::new(&kind) };
        doc.world.road_net.set_built(edge, Some(b), None);
    }
    if doc.world.road_net != before {
        doc.history.push(t("Bridge or tunnel"), dz_core::edit::Change::RoadNet(before));
    }
}
