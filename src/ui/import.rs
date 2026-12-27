//! The progress and the outcome of importing a CSV list, on the Downloads page.

use super::icons;
use super::kit::{self, Tone, Variant, pal};
use super::theme;
use crate::app::App;
use crate::catalog::import::Listing;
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
    let (owned, missing) = (!report.owned.is_empty(), !report.missing.is_empty());
    let detail = report.stopped.as_ref().map_or_else(|| report.describe(), |reason| format!("{}. {reason}", report.describe()));
    let tone = if report.stopped.is_some() { Tone::Warning } else { Tone::Success };
    let title = format!("Imported {}", report.name);
    kit::banner(ui, "import-report", tone, &title, &detail, |ui| {
        if owned && kit::button(ui, "import-skipped", "Show Skipped", None, Variant::Outline).clicked() {
            report.open = Some(Listing::Owned);
        }
        if missing && kit::button(ui, "import-missing", "Show Missing", None, Variant::Outline).clicked() {
            report.open = Some(Listing::Missing);
        }
        close = kit::icon_button(ui, "import-close", icons::X, "Close").clicked();
    });

    const KEY: &str = "import-list-dialog";
    kit::sync_dialog(ui, KEY, report.open.is_some());
    let mut done = false;
    let skipped = report.open == Some(Listing::Owned);
    let title = if skipped { "Songs You Already Have" } else { "Songs Not Found" };
    ui.dialog(KEY).title(title).children(|ui| {
        let p = pal();
        let total = if skipped { report.owned.len() } else { report.missing.len() };
        let rows: Vec<(String, Option<&str>)> = if skipped {
            report.owned.iter().take(SHOWN).map(|(song, place)| (song.describe(), Some(place.as_str()))).collect()
        } else {
            report.missing.iter().take(SHOWN).map(|song| (song.describe(), None)).collect()
        };
        ui.column().w_fill().gap(12).children(|ui| {
            let help = if skipped {
                "These were left out of the import."
            } else {
                "Save them as a CSV to correct the names, or to try again with another service chosen in Browse."
            };
            ui.text(help).w_fill().text_sm().text_color(p.text_muted);
            ui.scroll().w_fill().max_h(320).children(|ui| {
                kit::group(ui, |ui| {
                    for (index, (song, place)) in rows.iter().enumerate() {
                        if index > 0 {
                            kit::separator(ui);
                        }
                        ui.column().w_fill().min_h(theme::CONTROL).px(12).py(6).gap(2).justify_center().children(|ui| {
                            ui.text(song).w_fill().text_color(p.text).truncate();
                            if let Some(place) = place {
                                ui.text(*place).w_fill().text_sm().text_color(p.text_muted).truncate();
                            }
                        });
                    }
                });
            });
            if total > SHOWN {
                ui.text(format!("And {} more.", total - SHOWN)).text_sm().text_color(p.text_muted);
            }
            ui.row().w_fill().gap(8).justify_end().children(|ui| {
                done = kit::button(ui, "import-list-close", "Close", None, Variant::Outline).clicked();
                if !skipped {
                    save = kit::button(ui, "import-missing-save", "Save as CSV", Some(icons::DOWNLOAD), Variant::Primary).clicked();
                }
            });
        });
    });
    if done || report.open.is_some() && ui.dialog_dismissed(KEY) {
        report.open = None;
    }
    if save {
        s.save_missing(tx);
    }
    if close {
        s.catalog.report = None;
    }
}
