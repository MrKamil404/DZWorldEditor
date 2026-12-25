//! Crash reports: an error inside the editor is written to `crash.txt` in the data folder, and the
//! next start shows it in a window, from where it can be copied. Nothing is sent anywhere.
//!
//! Errors in background work, which the editor survives, are written too. What Windows itself
//! ends at once (no memory left, a fault inside a graphics driver) leaves no report.
use crate::app::App;
use crate::i18n::t;
use crate::settings::data_dir;
use crate::{icons, theme, updater};
use eframe::egui::{self, RichText};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Written when an error happens; the next start renames it to `SHOWN`, so it is shown once.
const NEW: &str = "crash.txt";
const SHOWN: &str = "last_crash.txt";
/// Most errors one run writes, so that one repeated every frame does not fill the disk.
const MOST: u32 = 10;

/// The graphics card and its driver, for the report.
pub static CARD: OnceLock<String> = OnceLock::new();

/// Writes a report of every panic from now on.
pub fn install() {
    let started = Instant::now();
    let written = AtomicU32::new(0);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        before(info);
        if written.fetch_add(1, Ordering::Relaxed) >= MOST {
            return;
        }
        let since = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let thread = std::thread::current();
        let text = format!(
            "DZ World Editor {}\nTime: {} (running for {} s)\nGraphics card: {}\nThread: {}\n{info}\n\n",
            updater::version(), utc(since), started.elapsed().as_secs(),
            CARD.get().map_or("unknown", String::as_str), thread.name().unwrap_or("unnamed"),
        );
        // A report that cannot be written must not make things worse.
        let _ = append(&data_dir(), &text);
    }));
}

fn append(dir: &Path, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::OpenOptions::new().create(true).append(true).open(dir.join(NEW))?.write_all(text.as_bytes())
}

/// The report the last run left, if any. It is given once and stays on disk as `SHOWN`.
pub fn take(dir: &Path) -> Option<String> {
    let bytes = std::fs::read(dir.join(NEW)).ok()?;
    let _ = std::fs::rename(dir.join(NEW), dir.join(SHOWN));
    let text = String::from_utf8_lossy(&bytes).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Seconds since 1970 as `2026-12-25 14:03:09 UTC`.
fn utc(secs: u64) -> String {
    // Days counted in eras of 400 years that start on 1 March, so the leap day comes last.
    let z = secs / 86400 + 719_468;
    let (era, day) = (z / 146_097, z % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let in_year = day - (365 * year + year / 4 - year / 100);
    let m = (5 * in_year + 2) / 153;
    let (d, month) = (in_year - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
    let year = year + era * 400 + u64::from(month <= 2);
    format!("{year}-{month:02}-{d:02} {:02}:{:02}:{:02} UTC", secs / 3600 % 24, secs / 60 % 60, secs % 60)
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(report) = &app.crash_report else { return };
    let (mut open, mut close, mut folder) = (true, false, false);
    egui::Window::new(icons::with(icons::WARNING, &t("The editor had an error last time")))
        .id(egui::Id::new("crash-report"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(560.0)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.screen_rect().center())
        .show(ctx, |ui| {
            ui.label(t("Copy the report and send it to the author of the editor, with a few words on what you were doing. It helps to fix the error."));
            ui.label(RichText::new(t("The editor sends nothing by itself. The report can hold names of your files and folders.")).color(theme::pal().text_dim));
            ui.separator();
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(report).monospace()).selectable(true).wrap());
            });
            ui.separator();
            ui.horizontal(|ui| {
                let copy = egui::Button::new(RichText::new(t("Copy the report")).color(theme::pal().on_accent)).fill(theme::pal().accent);
                if ui.add(copy).clicked() {
                    ui.ctx().copy_text(report.clone());
                }
                folder = ui.button(t("Open its folder")).clicked();
                close = ui.button(t("Close")).clicked();
            });
        });
    if folder {
        app.open_folder(&data_dir());
    }
    if close || !open {
        app.crash_report = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_is_given_once_and_kept() {
        let dir = std::env::temp_dir().join(format!("dzwe_crash_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(take(&dir), None);
        append(&dir, "first\n\n").unwrap();
        append(&dir, "second\n\n").unwrap();
        assert_eq!(take(&dir).as_deref(), Some("first\n\nsecond"));
        assert_eq!(take(&dir), None);
        assert!(dir.join(SHOWN).is_file());
        // The next one takes the place of the one shown before.
        append(&dir, "third").unwrap();
        assert_eq!(take(&dir).as_deref(), Some("third"));
        assert_eq!(std::fs::read_to_string(dir.join(SHOWN)).unwrap(), "third");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn times_are_calendar_dates() {
        assert_eq!(utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(utc(1_767_225_599), "2025-12-31 23:59:59 UTC");
        assert_eq!(utc(1_767_225_600), "2026-01-01 00:00:00 UTC");
    }
}
