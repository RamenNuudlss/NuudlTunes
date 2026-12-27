//! The Plex connection dialog, its row on the Library page, and the question about tracks Plex
//! already has.

use super::icons::{self, Lucide};
use super::kit::{self, Tone, Variant, pal};
use crate::app::App;
use crate::plex::Level;
use cpui::Ui;

pub(super) const SERVER: Lucide = Lucide::new(
    "server",
    r#"<rect width="20" height="8" x="2" y="2" rx="2" ry="2"/><rect width="20" height="8" x="2" y="14" rx="2" ry="2"/><line x1="6" x2="6.01" y1="6" y2="6"/><line x1="6" x2="6.01" y1="18" y2="18"/>"#,
);

const TOKEN_HELP: &str = "https://support.plex.tv/articles/204059436-finding-an-authentication-token-x-plex-token/";

/// What the Library row's buttons ask for.
pub(super) enum Ask {
    Refresh,
    Manage,
}

fn count(tracks: usize) -> String {
    format!("{tracks} track{}", if tracks == 1 { "" } else { "s" })
}

fn working(s: &App) -> String {
    match s.plex.progress {
        Some((done, total)) => format!("Reading {done} of {total} tracks…"),
        None => "Contacting Plex…".into(),
    }
}

/// The connected library, how fresh its track list is, and its buttons.
pub(super) fn library_row(s: &App, ui: &mut Ui<'_>) -> Option<Ask> {
    let config = s.plex.config.as_ref()?;
    let p = pal();
    let mut ask = None;
    ui.key("plex-row", |ui| {
        kit::group(ui, |ui| {
            kit::group_row(ui, |ui| {
                kit::icon(ui, SERVER, 16.0, p.accent);
                let detail = if s.plex.busy {
                    working(s)
                } else {
                    format!("{} · Updated {}", count(s.plex.index.len()), crate::automation::local_time(s.plex.updated))
                };
                kit::row_text(ui, &format!("Plex: {}", config.library.title), Some(&detail));
                if s.plex.busy {
                    ui.spinner().size(14);
                } else if kit::button(ui, "plex-refresh", "Refresh", Some(icons::REFRESH_CW), Variant::Outline).clicked() {
                    ask = Some(Ask::Refresh);
                }
                if kit::button(ui, "plex-manage", "Manage", Some(icons::SETTINGS), Variant::Ghost).clicked() {
                    ask = Some(Ask::Manage);
                }
            });
        });
    });
    ask
}

/// Both dialogs, whichever page is open.
pub(super) fn dialogs(s: &mut App, ui: &mut Ui<'_>) {
    connect(s, ui);
    review(s, ui);
}

fn connect(s: &mut App, ui: &mut Ui<'_>) {
    const KEY: &str = "plex-connect";
    kit::sync_dialog(ui, KEY, s.plex.open);
    let (mut go, mut close, mut disconnect, mut help, mut choice) = (false, false, false, false, None);
    ui.dialog(KEY).title("Connect Plex").children(|ui| {
        if !s.plex.open {
            return;
        }
        let p = pal();
        ui.column().w_fill().gap(12).children(|ui| {
            ui.text("NuudlTunes reads the track list of your music library and warns you before downloading a song you already have. It never changes anything in Plex.")
                .text_sm()
                .text_color(p.text_muted);
            if let Some((_, libraries)) = &s.plex.choices {
                ui.text("Choose a Music Library").font_medium().text_color(p.text);
                ui.flow().w_fill().gap(6).children(|ui| {
                    for (index, library) in libraries.iter().enumerate() {
                        if kit::button(ui, &format!("plex-library-{index}"), &library.title, Some(icons::LIBRARY), Variant::Outline).clicked() {
                            choice = Some(index);
                        }
                    }
                });
            } else {
                let saved = s.plex.connected();
                ui.column().w_fill().gap(6).children(|ui| {
                    ui.text("Server Address").text_sm().font_medium().text_color(p.text);
                    go |= kit::text_field(ui, "plex-server", &mut s.plex.server, "192.168.1.5:32400", Some(SERVER)).submitted();
                });
                ui.column().w_fill().gap(6).children(|ui| {
                    ui.text("Plex Token").text_sm().font_medium().text_color(p.text);
                    let hint = if saved { "Leave empty to keep the saved token" } else { "Paste your token" };
                    let field = ui.key("plex-token", |ui| ui.text_input(&mut s.plex.token.text).placeholder(hint).password().aria_label("Plex Token").response());
                    s.plex.token.focused = field.focused();
                    kit::mark("plex-token", &field);
                    go |= field.submitted();
                    ui.text("The token is saved unencrypted in NuudlTunes's data folder on this computer and is only sent to this server.").text_sm().text_color(p.text_dim);
                });
            }
            if let Some(error) = &s.plex.error {
                kit::banner(ui, "plex-error", Tone::Error, "Could Not Connect", error, |_| {});
            }
            if s.plex.busy {
                ui.row().gap(8).items_center().children(|ui| {
                    ui.spinner().size(14);
                    ui.text(working(s)).text_sm().text_color(p.text_muted);
                });
            }
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                help = kit::button(ui, "plex-token-help", "Find My Token", None, Variant::Ghost).clicked();
                if s.plex.connected() {
                    disconnect = kit::button(ui, "plex-disconnect", "Disconnect", None, Variant::Danger).clicked();
                }
                ui.spacer();
                close = kit::button(ui, "plex-close", "Close", None, Variant::Outline).clicked();
                if s.plex.choices.is_none() {
                    go |= kit::button_if(ui, "plex-go", "Connect", None, Variant::Primary, !s.plex.busy);
                }
            });
        });
    });
    close |= s.plex.open && ui.dialog_dismissed(KEY);
    if help {
        s.open(TOKEN_HELP);
    }
    if disconnect {
        s.disconnect_plex();
    } else if close {
        s.close_plex();
    } else if let Some(index) = choice {
        s.choose_plex_library(index);
    } else if go {
        s.connect_plex();
    }
}

fn review(s: &mut App, ui: &mut Ui<'_>) {
    const KEY: &str = "plex-review";
    kit::sync_dialog(ui, KEY, s.plex.review.is_some());
    let (mut go, mut cancel) = (false, false);
    ui.dialog(KEY).title("Already in Plex?").children(|ui| {
        let Some(review) = &mut s.plex.review else { return };
        let p = pal();
        let others = review.urls.len().saturating_sub(review.items.len());
        ui.column().w_fill().gap(12).children(|ui| {
            if !review.quick {
                ui.text(found(review.items.len(), &review.new)).w_fill().font_medium().text_color(p.text);
            }
            ui.text("Tick the tracks you want to download anyway. The rest are skipped.").text_sm().text_color(p.text_muted);
            ui.scroll().w_fill().max_h(320).children(|ui| {
                kit::group(ui, |ui| {
                    for (index, item) in review.items.iter_mut().enumerate() {
                        if index > 0 {
                            kit::separator(ui);
                        }
                        ui.row().w_fill().px(12).py(8).gap(12).items_center().children(|ui| {
                            let label = format!("Download {} anyway", item.title);
                            kit::keyed(ui, format!("plex-include-{index}"), |ui| ui.checkbox(&mut item.include, "").aria_label(label).response());
                            ui.column().w_fill().min_w(0).gap(2).children(|ui| {
                                let name = if item.detail.is_empty() { item.title.clone() } else { format!("{} · {}", item.title, item.detail) };
                                ui.text(name).font_medium().text_color(p.text).truncate();
                                ui.text(format!("You have {}", item.found)).text_sm().text_color(p.text_muted);
                            });
                            badge(ui, item.level);
                        });
                    }
                });
            });
            let ticked = review.items.iter().filter(|item| item.include).count();
            let label = match (review.quick, others + ticked) {
                (_, 0) => "Skip".to_owned(),
                (true, _) => "Download Anyway".to_owned(),
                (false, total) => format!("Continue with {total}"),
            };
            ui.row().w_fill().gap(8).justify_end().children(|ui| {
                cancel = kit::button(ui, "plex-review-cancel", "Cancel", None, Variant::Outline).clicked();
                go = kit::button(ui, "plex-review-go", &label, None, Variant::Primary).clicked();
            });
        });
    });
    cancel |= s.plex.review.is_some() && ui.dialog_dismissed(KEY);
    if go {
        s.finish_plex_review();
    } else if cancel {
        s.plex.review = None;
    }
}

/// How many of the tracks are in Plex already and which are not, by name while that is short.
fn found(owned: usize, new: &[String]) -> String {
    let total = owned + new.len();
    let tracks = |n: usize| if n == 1 { "1 track".to_owned() } else { format!("{n} tracks") };
    match new {
        [] if total == 1 => "This track seems to be in Plex already.".to_owned(),
        [] => format!("Found {}. All of them seem to be in Plex already.", tracks(total)),
        new if new.len() <= 3 => format!("Found {}. {owned} seem to be in Plex already. New: {}.", tracks(total), new.join(", ")),
        new => format!("Found {}. {owned} seem to be in Plex already and {} are new.", tracks(total), new.len()),
    }
    .replace(". 1 seem ", ". 1 seems ")
}

/// Whether Plex has the track, or perhaps another version of it.
pub(super) fn badge(ui: &mut Ui<'_>, level: Level) {
    match level {
        Level::Same => kit::pill_icon(ui, icons::CIRCLE_CHECK, "In Plex", Tone::Success),
        Level::Close => kit::pill_icon(ui, icons::TRIANGLE_ALERT, "Close Match", Tone::Warning),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_question_says_what_was_found() {
        let names = |n: usize| (1..=n).map(|n| format!("Song {n}")).collect::<Vec<_>>();
        for (owned, new, text) in [
            (55, 1, "Found 56 tracks. 55 seem to be in Plex already. New: Song 1."),
            (1, 2, "Found 3 tracks. 1 seems to be in Plex already. New: Song 1, Song 2."),
            (8, 4, "Found 12 tracks. 8 seem to be in Plex already and 4 are new."),
            (2, 0, "Found 2 tracks. All of them seem to be in Plex already."),
            (1, 0, "This track seems to be in Plex already."),
        ] {
            assert_eq!(super::found(owned, &names(new)), text);
        }
    }
}
