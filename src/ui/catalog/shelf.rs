//! The saved shelf (Download Later, saved collections, recent searches) and the actions bar of
//! an open playlist or album.

use super::*;
use crate::catalog::shelf::Action;

pub(super) fn panel(s: &mut App, ui: &mut Ui<'_>) {
    let p = pal();
    let tab = s.catalog.shelf.tab;
    let mut chosen = tab;
    let (mut clear_searches, mut later_all) = (false, false);
    let mut search: Option<String> = None;
    let mut open: Option<usize> = None;
    let mut remove: Option<usize> = None;
    let mut intents = Vec::new();
    let saved = &s.settings.saved;
    let watches = tab == 1;
    ui.row().w_fill().gap(8).items_center().flex_wrap().children(|ui| {
        kit::tabs(ui, "saved-tabs", "Saved", &mut chosen, &[(0, "Download Later"), (1, "Playlists & Albums"), (2, "Recent Searches"), (3, "Artists")]);
        ui.spacer();
        if tab == 2 && !saved.searches.is_empty() {
            clear_searches = kit::icon_button_tinted(ui, "clear-searches", icons::TRASH_2, "Clear Recent Searches", p.error).clicked();
        }
        if tab == 0 && !saved.later.is_empty() {
            later_all = kit::button(ui, "later-all", "To Downloads", Some(icons::ARROW_RIGHT), Variant::Primary).clicked();
        }
    });
    if tab == 3 {
        artists(s, ui);
        if chosen != tab {
            s.catalog.shelf.tab = chosen;
        }
        return;
    }
    let (count, glyph, title, hint) = match tab {
        2 => (saved.searches.len(), icons::SEARCH, "No Recent Searches", "Your recent searches will appear here."),
        1 => (
            saved.collections.len(),
            icons::LIST_MUSIC,
            "No Saved Collections",
            "Open a playlist or album and choose Save Collection to check for new tracks later.",
        ),
        _ => (saved.later.len(), icons::BOOKMARK, "Nothing Saved for Later", "Use the bookmark beside a catalog track to save it for later."),
    };
    if count == 0 {
        ui.key(("saved-empty", tab), |ui| kit::empty(ui, glyph, title, hint, |_| {}));
    } else if tab == 2 {
        kit::group(ui, |ui| {
            for (i, term) in saved.searches.iter().enumerate() {
                if i > 0 {
                    kit::separator(ui);
                }
                let response = kit::pressable(ui, format!("recent-{i}"), As::Button, format_args!("Search for {term}"), |ui| {
                    kit::icon(ui, icons::SEARCH, 14.0, p.text_muted);
                    ui.text(term).text_color(p.text).truncate().w_fill();
                    kit::icon(ui, icons::ARROW_RIGHT, 14.0, p.text_dim);
                });
                if response.clicked() {
                    search = Some(term.clone());
                }
            }
        });
    } else {
        let records = if watches { &saved.collections } else { &saved.later };
        kit::group(ui, |ui| {
            for (i, item) in records.iter().enumerate() {
                if i > 0 {
                    kit::separator(ui);
                }
                ui.key(format!("saved-{i}"), |ui| {
                    kit::list_row(ui, |ui| {
                        let image = item.artwork.as_deref().and_then(|url| s.catalog.artwork(url)).cloned();
                        let glyph = if watches { icons::LIST_MUSIC } else { icons::MUSIC };
                        let cover = art(ui, "saved-artwork", image.as_ref(), glyph, theme::LEAD, false);
                        if image.is_none()
                            && let Some(url) = &item.artwork
                        {
                            want_art(ui, &cover, url, i, &mut intents);
                        }
                        ui.column().w_fill().gap(2).layout_priority(0.5).children(|ui| {
                            ui.text(&item.title).font_medium().text_color(p.text).truncate();
                            ui.text(&item.url).text_sm().text_color(p.text_dim).truncate();
                        });
                        if watches {
                            kit::pill(ui, &format!("{} Tracks", item.tracks.len()), Tone::Neutral);
                        }
                        let (label, glyph) = if watches { ("Sync", icons::REFRESH_CW) } else { ("To Downloads", icons::ARROW_RIGHT) };
                        if kit::button(ui, &format!("saved-open-{i}"), label, Some(glyph), Variant::Outline).clicked() {
                            open = Some(i);
                        }
                        if kit::icon_button_tinted(ui, &format!("saved-remove-{i}"), icons::TRASH_2, "Remove from Saved", p.error).clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
        });
    }

    apply(s, intents);
    if chosen != tab {
        s.catalog.shelf.tab = chosen;
    }
    if clear_searches {
        s.settings.saved.searches.clear();
        s.save_settings();
    }
    if later_all {
        s.prepare_later();
    }
    if let Some(query) = search {
        s.catalog.input = TextEdit::new(&query);
        s.catalog.shelf.open = false;
        s.submit_catalog();
    }
    if let Some(i) = open {
        if watches {
            s.sync_collection(i);
        } else if let Some(url) = s.settings.saved.later.get(i).map(|b| b.url.clone()) {
            let draft = s.url.text.trim().to_owned();
            if !draft.split_whitespace().any(|v| v == url) {
                s.url = TextEdit::new(format!("{draft} {url}").trim());
            }
            s.page = Page::Downloads;
            s.batch_destination = None;
        }
    }
    if let Some(i) = remove {
        let list = if watches { &mut s.settings.saved.collections } else { &mut s.settings.saved.later };
        if i < list.len() {
            list.remove(i);
            s.save_settings();
        }
    }
}

/// The followed artists, when they were last looked at, and what went wrong.
fn artists(s: &mut App, ui: &mut Ui<'_>) {
    let p = pal();
    if s.settings.saved.artists.is_empty() {
        ui.key("artists-empty", |ui| {
            kit::empty(ui, icons::USER_ROUND, "No Followed Artists", "Right-click an artist in the Catalog and choose Follow for New Releases.", |_| {});
        });
        return;
    }
    let (mut check, mut open, mut remove) = (false, None, None);
    let mut intents = Vec::new();
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text("Checked every 6 hours while Flacora is open. New releases wait on the Downloads page.").text_sm().text_color(p.text_muted).w_fill();
        check = kit::button(ui, "artists-check", "Check Now", Some(icons::REFRESH_CW), Variant::Outline).clicked();
    });
    kit::group(ui, |ui| {
        for (i, artist) in s.settings.saved.artists.iter().enumerate() {
            if i > 0 {
                kit::separator(ui);
            }
            ui.key(format!("artist-{i}"), |ui| {
                kit::list_row(ui, |ui| {
                    let image = artist.artwork.as_deref().and_then(|url| s.catalog.artwork(url)).cloned();
                    let cover = art(ui, "artist-artwork", image.as_ref(), icons::USER_ROUND, theme::LEAD, true);
                    if image.is_none()
                        && let Some(url) = &artist.artwork
                    {
                        want_art(ui, &cover, url, i, &mut intents);
                    }
                    let watching = s.watching() == Some(artist.url.as_str());
                    let error = s.catalog.follows.errors.get(&artist.url).filter(|_| !watching);
                    let detail = match error {
                        _ if watching => "Checking…".to_owned(),
                        Some(error) => format!("Could not check: {error}"),
                        None if artist.checked <= 1 => "Waiting to be checked".into(),
                        None => format!("{} releases known · Checked {}", artist.seen.len(), crate::automation::local_time(artist.checked)),
                    };
                    ui.column().w_fill().gap(2).layout_priority(0.5).children(|ui| {
                        ui.text(&artist.name).font_medium().text_color(p.text).truncate();
                        ui.text(detail).text_sm().text_color(if error.is_some() { p.warning } else { p.text_dim }).truncate();
                    });
                    if kit::button(ui, &format!("artist-open-{i}"), "Open", None, Variant::Outline).clicked() {
                        open = Some(artist.url.clone());
                    }
                    if kit::icon_button_tinted(ui, &format!("artist-remove-{i}"), icons::TRASH_2, "Stop Following", p.error).clicked() {
                        remove = Some((artist.name.clone(), artist.url.clone()));
                    }
                });
            });
        }
    });
    apply(s, intents);
    if check {
        s.check_artists_now();
    }
    if let Some(url) = open {
        s.catalog.shelf.open = false;
        s.open_catalog(url, false);
    }
    if let Some((name, url)) = remove {
        s.toggle_follow(&name, &url, None);
    }
}

/// Library coverage of an open collection and its Download Missing, Save and export actions.
pub(super) fn collection(s: &mut App, ui: &mut Ui<'_>, tx: &mut Tx, result: &ResultPage) {
    let p = pal();
    let url = s.catalog.collection_url().unwrap_or_default().to_owned();
    let saved = s.settings.saved.collections.iter().any(|w| w.url == url);
    let library = s.library_url_set();
    let total = result.items.iter().filter(|i| i.kind == Kind::Track).count();
    let count = result
        .items
        .iter()
        .filter(|i| {
            i.kind == Kind::Track
                && (library.contains(&crate::destination::canonical(&i.url))
                    || s.plex.find(&i.url, &i.title, &s.catalog.credit(i)).is_some_and(|found| found.level == crate::plex::Level::Same))
        })
        .count();
    let place = if s.plex.connected() { "Library or Plex" } else { "Library" };
    let label = if result.next.is_some() { format!("{count}/{total} Loaded in {place}") } else { format!("{count}/{total} in {place}") };
    let busy = s.catalog.busy();
    let updates = s.catalog.shelf.updates.clone();
    let (mut missing, mut save, mut export) = (false, false, false);
    ui.key("collection-actions", |ui| {
        ui.column().w_fill().gap(8).p(12).bg(p.group).border(1, p.separator).rounded(theme::RADIUS_GROUP).children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                kit::icon(ui, icons::LIBRARY, 16.0, p.text_muted);
                ui.column().w_fill().gap(4).layout_priority(0.5).children(|ui| {
                    ui.text(&label).text_sm().font_medium().text_color(p.text).truncate();
                    let fraction = if total == 0 { 0.0 } else { count as f32 / total as f32 };
                    ui.row().w_fill().max_w(260).children(|ui| kit::progress(ui, Some(fraction)));
                });
                missing = kit::button_if(
                    ui,
                    "catalog-missing",
                    "Download Missing",
                    Some(icons::DOWNLOAD),
                    Variant::Outline,
                    !(busy || (total == count && result.next.is_none())),
                );
                save = kit::button_if(
                    ui,
                    "catalog-save-list",
                    if saved { "Check for Updates" } else { "Save Collection" },
                    Some(if saved { icons::REFRESH_CW } else { icons::BOOKMARK }),
                    Variant::Outline,
                    !busy,
                );
                if count > 0 {
                    export = kit::button_if(ui, "catalog-export", "M3U8", Some(icons::FILE_UP), Variant::Ghost, result.next.is_none());
                }
            });
            if let Some(message) = &updates {
                ui.key("catalog-added", |ui| kit::status(ui, message, Tone::Accent));
            }
        });
    });
    if missing {
        s.collect_catalog(Action::Missing);
    }
    if save {
        if saved {
            if let Some(i) = s.settings.saved.collections.iter().position(|b| Some(b.url.as_str()) == s.catalog.collection_url()) {
                s.sync_collection(i);
            }
        } else {
            s.collect_catalog(Action::Save);
        }
    }
    if export {
        s.export_catalog_playlist(tx);
    }
}
