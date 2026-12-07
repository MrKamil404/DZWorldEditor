//! The map check: what would break the build or the game, and what is most likely a mistake,
//! in a window where a click goes to the place or puts it right. Building checks the map first,
//! and stops on errors until the user says to build anyway.
use crate::app::{App, Finish};
use crate::i18n::{t, tf};
use crate::icons;
use dz_core::check::{Issue, IssueKind, Level};
use dz_core::edit::Change;
use eframe::egui;
use std::collections::HashSet;

#[derive(Default)]
pub struct MapCheck {
    pub open: bool,
    pub issues: Option<Vec<Issue>>,
    /// A build (and whether to play) the check was made for, held back by its errors.
    pub held_build: Option<bool>,
    pub show_info: bool,
}

/// Checks the map in the background; `build` builds (and plays) afterwards when nothing is in
/// the way.
pub fn run(app: &mut App, build: Option<bool>) {
    let Some(d) = &app.doc else { return };
    let world = d.world.clone();
    let (db, root) = (app.db.clone(), app.settings.tools.work_drive.clone());
    app.spawn(t("Checking the map"), move |job| {
        job.stage("Checking the map");
        let issues = dz_core::check::check(&world, &db, Some(&root), job);
        Ok(Box::new(move |app: &mut App| {
            let errors = issues.iter().filter(|i| i.level() == Level::Error).count();
            let warnings = issues.iter().filter(|i| i.level() == Level::Warning).count();
            app.check.issues = Some(issues);
            match build {
                Some(play) if errors == 0 => {
                    if warnings > 0 {
                        app.warn(tf("The map check found {0} warnings; they are in Build > Check the map", &[&warnings.to_string()]));
                    }
                    app.build_checked(play);
                }
                Some(play) => {
                    app.check.held_build = Some(play);
                    app.check.open = true;
                    app.error(tf("The map check found {0} errors: the build waits", &[&errors.to_string()]));
                }
                None => {
                    app.check.held_build = None;
                    app.check.open = true;
                    app.info(tf("Map check: {0} errors, {1} warnings", &[&errors.to_string(), &warnings.to_string()]));
                }
            }
        }) as Finish)
    });
}

/// What an issue says, in words.
fn describe(i: &Issue) -> String {
    let n = i.count.to_string();
    match i.kind {
        IssueKind::BadMapId => tf("The map id '{0}' may only have letters, digits and underscores (File > Project settings)", &[&i.name]),
        IssueKind::BadTerrainSize => t("The terrain size does not divide into the land grid (File > Project settings)"),
        IssueKind::NoSatellite => t("The map has no satellite image: import one or make it from the mask in the Satellite tab"),
        IssueKind::MissingLayerTexture => tf("The texture of the surface '{0}' is not on the work drive", &[&i.name]),
        IssueKind::MissingModel => tf("{0} objects of a model that is not on the work drive: {1}", &[&n, &i.name]),
        IssueKind::TileSurfaces => tf("{0} texture tiles hold more surfaces than the project allows; the rarest are replaced in the build", &[&n]),
        IssueKind::Floating => tf("{0} objects hang over the ground", &[&n]),
        IssueKind::Buried => tf("{0} objects are wholly under the ground but not marked as underground", &[&n]),
        IssueKind::InSea => tf("{0} trees or buildings stand in the sea", &[&n]),
        IssueKind::Outside => tf("{0} objects lie outside the map", &[&n]),
        IssueKind::Duplicate => tf("{0} objects stand twice in the same place", &[&n]),
        IssueKind::Overlap => tf("{0} buildings stand in other buildings", &[&n]),
        IssueKind::PlantInBuilding => tf("{0} trees or bushes grow inside buildings", &[&n]),
        IssueKind::PlantOnRoad => tf("{0} trees or bushes grow on roads or railways", &[&n]),
        IssueKind::EmptyRoad => tf("The road '{0}' has no parts", &[&i.name]),
        IssueKind::BadSpawn => t("The player start is outside the map or in the sea"),
        IssueKind::NoKeyPoints => t("The map has no key points, so the in-game map shows no names"),
        IssueKind::NoNavmesh => t("No navmesh yet: the game spawns no infected and no animals until it is generated (Build > Generate navmesh)"),
        IssueKind::Mission => tf("The mission has {0} errors (Mission tab)", &[&n]),
        IssueKind::DenseArea => tf("{0} objects in one 100 m square (may lower FPS)", &[&n]),
    }
}

/// Goes to the place of an issue and selects its objects.
fn go_to(app: &mut App, i: &Issue) {
    let Some([x, z]) = i.at else { return };
    crate::goto::fly_to(app, dz_core::goto::Spot { x, z, radius: 30.0 });
    let Some(d) = &app.doc else { return };
    if !i.objects.is_empty() {
        app.selection = i.objects.iter().copied().filter(|id| d.world.objects.get(*id).is_some()).collect();
        app.selection_rev += 1;
    }
}

/// What a button of the window does.
enum Act {
    GoTo(Issue),
    /// Puts the objects of these kinds right; of one issue, or of all of them.
    Fix(Vec<IssueKind>, Option<Issue>),
}

/// The issues an object that hangs can be let down for, and those whose objects can go.
const DROP: [IssueKind; 1] = [IssueKind::Floating];
const PLANTS: [IssueKind; 2] = [IssueKind::PlantInBuilding, IssueKind::PlantOnRoad];
const DELETE: [IssueKind; 4] = [IssueKind::Duplicate, IssueKind::Outside, IssueKind::PlantInBuilding, IssueKind::PlantOnRoad];

/// Lets hanging objects down or deletes what should not be there, as one undo step, and takes
/// them off the list.
fn fix(app: &mut App, kinds: &[IssueKind], one: Option<Issue>) {
    let all = app.check.issues.iter().flatten().filter(|i| kinds.contains(&i.kind));
    let mut ids: Vec<u32> = one.map_or_else(|| all.flat_map(|i| i.objects.iter().copied()).collect(), |i| i.objects);
    ids.sort_unstable();
    ids.dedup();
    let drop = kinds.iter().all(|k| DROP.contains(k));
    let done = if drop { drop_to_ground(app, &ids) } else { remove(app, &ids) };
    if done.is_empty() {
        app.warn(t("Nothing was changed: the objects are locked, belong to a road or hang over a building or the sea"));
        return;
    }
    let n = done.len().to_string();
    app.info(if drop { tf("Dropped {0} objects onto the ground", &[&n]) } else { tf("Deleted {0} objects", &[&n]) });
    // Deleted objects are no longer a problem of any kind.
    for i in app.check.issues.iter_mut().flatten().filter(|i| !drop || kinds.contains(&i.kind)) {
        if !i.objects.is_empty() {
            i.objects.retain(|id| !done.contains(id));
            i.count = i.objects.len();
        }
    }
    if let Some(issues) = &mut app.check.issues {
        issues.retain(|i| i.count > 0 || !has_objects(i.kind));
    }
}

/// Lets all hanging objects down, or removes the plants in the way.
pub fn fix_all(app: &mut App, plants: bool) {
    fix(app, if plants { &PLANTS } else { &DROP }, None);
}

/// Whether an issue of this kind is about objects, so it is gone with them.
fn has_objects(kind: IssueKind) -> bool {
    use IssueKind::*;
    matches!(kind, MissingModel | Floating | Buried | InSea | Outside | Duplicate | Overlap | PlantInBuilding | PlantOnRoad)
}

/// Lets objects down onto the ground. Gives those that are there now.
fn drop_to_ground(app: &mut App, ids: &[u32]) -> HashSet<u32> {
    let Some(d) = &mut app.doc else { return HashSet::new() };
    let moved = dz_core::repair::drop_to_ground(&d.world, &app.db, ids);
    if moved.is_empty() {
        return HashSet::new();
    }
    for (id, _, after) in &moved {
        d.world.objects.update(*id, *after);
    }
    let done = moved.iter().map(|m| m.0).filter(|id| ids.binary_search(id).is_ok()).collect();
    d.history.push(t("Drop onto the ground"), Change::Objects(moved.into_iter().map(|(id, before, after)| (id, Some(before), Some(after))).collect()));
    d.dirty.objects = true;
    done
}

/// Deletes objects and keeps the selection of the user. Gives those that are gone.
fn remove(app: &mut App, ids: &[u32]) -> HashSet<u32> {
    let Some(d) = &app.doc else { return HashSet::new() };
    let gone: HashSet<u32> = dz_core::repair::removable(&d.world, ids).into_iter().collect();
    if gone.is_empty() {
        return gone;
    }
    let whole = app.whole.take();
    let mut selected = std::mem::replace(&mut app.selection, gone.iter().copied().collect());
    app.delete_selection();
    selected.retain(|id| !gone.contains(id));
    (app.selection, app.whole) = (selected, whole);
    gone
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.check.open {
        return;
    }
    let mut open = true;
    let mut action = None;
    let mut again = false;
    let mut build_anyway = None;
    let title = icons::with(icons::LIST_CHECKS, &t("Map check"));
    crate::theme::PopupWindow::new(egui::Id::new("map_check"), &title)
        .default_size([520.0, 420.0])
        .min_size([380.0, 260.0])
        .show(ctx, &mut open, |ui| {
        let Some(issues) = &app.check.issues else {
            ui.label(t("Checking the map"));
            return;
        };
        let count = |l: Level| issues.iter().filter(|i| i.level() == l).count();
        ui.horizontal(|ui| {
            ui.colored_label(crate::theme::pal().error, icons::with(icons::X_CIRCLE, &tf("{0} errors", &[&count(Level::Error).to_string()])));
            ui.colored_label(crate::theme::pal().warn, icons::with(icons::WARNING, &tf("{0} warnings", &[&count(Level::Warning).to_string()])));
            ui.checkbox(&mut app.check.show_info, tf("Notes ({0})", &[&count(Level::Info).to_string()]));
            if ui.button(icons::with(icons::ARROWS_CLOCKWISE, &t("Check again"))).clicked() { again = true; }
        });
        if let Some(play) = app.check.held_build {
            ui.horizontal(|ui| {
                ui.colored_label(crate::theme::pal().error, t("The build waits for the errors to be fixed."));
                if ui.button(t("Build anyway")).clicked() { build_anyway = Some(play); }
            });
        }
        let found = |kinds: &[IssueKind]| issues.iter().filter(|i| kinds.contains(&i.kind)).map(|i| i.objects.len()).sum::<usize>();
        let (hanging, plants) = (found(&DROP), found(&PLANTS));
        if hanging + plants > 0 {
            ui.horizontal_wrapped(|ui| {
                if hanging > 0 && ui.button(icons::with(icons::ARROW_DOWN, &tf("Drop hanging objects ({0})", &[&hanging.to_string()]))).on_hover_text(t("Lets all objects that hang over the ground down onto it, with what stands in them.")).clicked() {
                    action = Some(Act::Fix(DROP.to_vec(), None));
                }
                if plants > 0 && ui.button(icons::with(icons::TRASH, &tf("Remove plants in the way ({0})", &[&plants.to_string()]))).on_hover_text(t("Deletes all trees and bushes that grow inside buildings and on roads or railways.")).clicked() {
                    action = Some(Act::Fix(PLANTS.to_vec(), None));
                }
            });
        }
        if issues.is_empty() {
            ui.colored_label(crate::theme::pal().ok, icons::with(icons::CHECK_CIRCLE, &t("Nothing found")));
        }
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let mut sorted: Vec<&Issue> = issues.iter().filter(|i| app.check.show_info || i.level() != Level::Info).collect();
            sorted.sort_by_key(|i| i.level());
            for (k, i) in sorted.into_iter().enumerate() {
                ui.push_id(k, |ui| ui.horizontal(|ui| {
                    let (icon, colour) = match i.level() {
                        Level::Error => (icons::X_CIRCLE, crate::theme::pal().error),
                        Level::Warning => (icons::WARNING, crate::theme::pal().warn),
                        Level::Info => (icons::INFO, crate::theme::pal().text_dim),
                    };
                    ui.colored_label(colour, icon);
                    if i.at.is_some() && ui.small_button(icons::CROSSHAIR).on_hover_text(t("Go there and select the objects")).clicked() {
                        action = Some(Act::GoTo(i.clone()));
                    }
                    if DROP.contains(&i.kind) && ui.small_button(icons::ARROW_DOWN).on_hover_text(t("Drop these objects onto the ground")).clicked() {
                        action = Some(Act::Fix(vec![i.kind], Some(i.clone())));
                    }
                    if DELETE.contains(&i.kind) && ui.small_button(icons::TRASH).on_hover_text(t("Delete these objects")).clicked() {
                        action = Some(Act::Fix(vec![i.kind], Some(i.clone())));
                    }
                    ui.add(egui::Label::new(describe(i)).wrap());
                }));
            }
        });
    });
    app.check.open = open;
    match action {
        Some(Act::GoTo(i)) => go_to(app, &i),
        Some(Act::Fix(kinds, one)) => fix(app, &kinds, one),
        None => {}
    }
    if again {
        run(app, None);
    }
    if let Some(play) = build_anyway {
        app.check.held_build = None;
        app.build_checked(play);
    }
}
