//! The progress and the outcome of importing a CSV list, on the Downloads page.

use super::icons;
use super::kit::{self, Tone, Variant, pal};
use super::theme;
use crate::app::App;
use crate::compat::Tx;
use cpui::Ui;

/// Songs shown at most; the saved file has them all.
const SHOWN: usize = 200;

pub(super) fn bar(s: &mut App, ui: &mut Ui<'_>, tx: &mut Tx) {
    if let Some(import) = &s.catalog.import {
        let (title, detail) = (format!("Importing {}", import.name()), import.progress());
        let mut cancel = false;
        ui.key("import", |ui| {
            kit::group(ui, |ui| {
                kit::group_row(ui, |ui| {
                    ui.spinner().size(16);
                    kit::row_text(ui, &title, Some(&detail));
                    cancel = kit::button(ui, "import-cancel", "Cancel", Some(icons::X), Variant::Outline).clicked();
                });
            });
        });
        if cancel {
            s.cancel_import();
        }
        return;
    }
    let Some(report) = &mut s.catalog.report else { return };
    let (mut close, mut save) = (false, false);
    let missing = !report.missing.is_empty();
    let detail = report.stopped.as_ref().map_or_else(|| report.describe(), |reason| format!("{}. {reason}", report.describe()));
    let tone = if report.stopped.is_some() { Tone::Warning } else { Tone::Success };
    let title = format!("Imported {}", report.name);
    kit::banner(ui, "import-report", tone, &title, &detail, |ui| {
        if missing {
            report.open |= kit::button(ui, "import-missing", "Show Missing", None, Variant::Outline).clicked();
        }
        close = kit::icon_button(ui, "import-close", icons::X, "Close").clicked();
    });

    const KEY: &str = "import-missing-dialog";
    kit::sync_dialog(ui, KEY, report.open);
    let mut done = false;
    ui.dialog(KEY).title("Songs Not Found").children(|ui| {
        let p = pal();
        ui.column().w_fill().gap(12).children(|ui| {
            ui.text("Save them as a CSV to correct the names, or to try again with another service chosen in Browse.").w_fill().text_sm().text_color(p.text_muted);
            ui.scroll().w_fill().max_h(320).children(|ui| {
                kit::group(ui, |ui| {
                    for (index, song) in report.missing.iter().take(SHOWN).enumerate() {
                        if index > 0 {
                            kit::separator(ui);
                        }
                        ui.row().w_fill().min_h(theme::CONTROL).px(12).py(6).items_center().children(|ui| {
                            ui.text(song.describe()).w_fill().text_color(p.text).truncate();
                        });
                    }
                });
            });
            if report.missing.len() > SHOWN {
                ui.text(format!("And {} more, which the file has too.", report.missing.len() - SHOWN)).text_sm().text_color(p.text_muted);
            }
            ui.row().w_fill().gap(8).justify_end().children(|ui| {
                done = kit::button(ui, "import-missing-close", "Close", None, Variant::Outline).clicked();
                save = kit::button(ui, "import-missing-save", "Save as CSV", Some(icons::DOWNLOAD), Variant::Primary).clicked();
            });
        });
    });
    if done || report.open && ui.dialog_dismissed(KEY) {
        report.open = false;
    }
    if save {
        s.save_missing(tx);
    }
    if close {
        s.catalog.report = None;
    }
}
