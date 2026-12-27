//! The popup that offers a newer version of NuudlTunes and installs it.

use super::icons;
use super::kit::{self, Tone, Variant, pal};
use crate::app::{App, Stage};
use crate::compat::Tx;
use crate::updates::{self, Note};
use cpui::Ui;

/// The button of the status bar while there is a newer version.
pub(super) fn label(s: &App) -> Option<String> {
    let release = s.available_update.as_ref()?;
    Some(match &s.updater.stage {
        Stage::Offered => format!("v{} Available", release.version),
        Stage::Downloading(progress, _) => format!("Updating… {:.0}%", progress * 100.0),
        Stage::Installed => "Restart to Update".to_owned(),
    })
}

enum Act {
    Install,
    Cancel,
    Restart,
    WhenDone,
    Close,
    Page,
}

pub(super) fn dialog(s: &mut App, ui: &mut Ui<'_>, tx: &mut Tx) {
    const KEY: &str = "app-update";
    let release = s.available_update.clone().filter(|_| s.updater.popup);
    kit::sync_dialog(ui, KEY, release.is_some());
    let title = release.as_ref().map_or_else(String::new, |release| format!("NuudlTunes {} Is Out", release.version));
    let mut act = None;
    ui.dialog(KEY).title(title).children(|ui| {
        let Some(release) = &release else { return };
        let p = pal();
        ui.column().w_fill().gap(14).children(|ui| {
            let running = s.running_downloads();
            let detail = match (&s.updater.stage, running) {
                (Stage::Installed, 0) => "The new version is in place and starts with the next launch.".to_owned(),
                (Stage::Installed, 1) => "The new version is in place. A download is still running; restarting now puts it back in the queue.".to_owned(),
                (Stage::Installed, n) => format!("The new version is in place. {n} downloads are still running; restarting now puts them back in the queue."),
                _ => format!("You have {}. Your settings, library and queue stay as they are.", updates::CURRENT_VERSION),
            };
            ui.text(detail).text_sm().text_color(p.text_muted);
            let notes = updates::notes(&release.notes);
            if !notes.is_empty() && !matches!(s.updater.stage, Stage::Installed) {
                ui.scroll().w_fill().max_h(260).children(|ui| {
                    ui.column().w_fill().gap(6).children(|ui| {
                        for note in &notes {
                            match note {
                                Note::Heading(text) => {
                                    ui.text(text).font_semibold().text_color(p.text);
                                }
                                Note::Point(text) => {
                                    ui.row().w_fill().gap(8).children(|ui| {
                                        ui.text("•").text_color(p.accent);
                                        ui.text(text).w_fill().text_color(p.text);
                                    });
                                }
                                Note::Text(text) => {
                                    ui.text(text).w_fill().text_color(p.text);
                                }
                            }
                        }
                    });
                });
            }
            if let Some(error) = &s.updater.error {
                kit::banner(ui, "update-error", Tone::Error, "Could Not Update", error, |_| {});
            }
            if let Stage::Downloading(progress, _) = &s.updater.stage {
                ui.column().w_fill().gap(8).children(|ui| {
                    ui.text(format!("Downloading… {:.0}%", progress * 100.0)).text_sm().tabular_nums(true).text_color(p.text_muted);
                    kit::progress(ui, Some(*progress));
                });
            }
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                let mut choice = |ui: &mut Ui<'_>, key: &str, label: &str, icon, variant, chosen: Act| {
                    if kit::button(ui, key, label, icon, variant).clicked() {
                        act = Some(chosen);
                    }
                };
                match &s.updater.stage {
                    Stage::Offered if s.can_install_update() => {
                        choice(ui, "update-page", "See on GitHub", None, Variant::Ghost, Act::Page);
                        ui.spacer();
                        choice(ui, "update-later", "Later", None, Variant::Outline, Act::Close);
                        choice(ui, "update-install", "Update and Restart", None, Variant::Primary, Act::Install);
                    }
                    Stage::Offered => {
                        ui.spacer();
                        choice(ui, "update-later", "Later", None, Variant::Outline, Act::Close);
                        choice(ui, "update-page", "Get It on GitHub", Some(icons::EXTERNAL_LINK), Variant::Primary, Act::Page);
                    }
                    Stage::Downloading(..) => {
                        ui.spacer();
                        choice(ui, "update-cancel", "Cancel", None, Variant::Outline, Act::Cancel);
                        choice(ui, "update-hide", "Continue in Background", None, Variant::Outline, Act::Close);
                    }
                    Stage::Installed if running > 0 => {
                        ui.spacer();
                        choice(ui, "update-restart", "Restart Now", None, Variant::Outline, Act::Restart);
                        choice(ui, "update-when-done", "Restart When Done", None, Variant::Primary, Act::WhenDone);
                    }
                    Stage::Installed => {
                        ui.spacer();
                        choice(ui, "update-later", "Later", None, Variant::Outline, Act::Close);
                        choice(ui, "update-restart", "Restart Now", None, Variant::Primary, Act::Restart);
                    }
                }
            });
        });
    });
    if s.updater.popup && ui.dialog_dismissed(KEY) {
        act = Some(Act::Close);
    }
    match act {
        Some(Act::Install) => s.install_update(),
        Some(Act::Cancel) => s.cancel_update(),
        Some(Act::Restart) => s.restart_updated(tx),
        Some(Act::WhenDone) => {
            s.updater.when_done = true;
            s.close_update();
        }
        Some(Act::Close) => s.close_update(),
        Some(Act::Page) => {
            if let Some(release) = &release {
                super::open_url(s, tx, release.url.as_str());
            }
        }
        None => {}
    }
}
