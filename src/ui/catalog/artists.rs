//! The Artists page: who is followed for new releases, what came out last, and how the last check
//! went.

use super::*;
use crate::catalog::follow::Artist;

pub(in crate::ui) fn page(s: &mut App, ui: &mut Ui<'_>) {
    let count = s.settings.saved.artists.len();
    let status = (s.loaded && count > 0).then(|| format!("Following {count} Artist{}", if count == 1 { "" } else { "s" }));
    let mut check = false;
    let checking = s.watching().is_some();
    let mut body_acts = Acts::default();
    let mut auto_all = None;
    kit::page(
        ui,
        "artists-page",
        status.as_deref(),
        |ui| {
            let mut all = s.settings.saved.artists.iter().all(|artist| artist.auto);
            ui.text("Auto-Download All").text_sm().text_color(pal().text_muted);
            if kit::keyed(ui, "artists-auto-all", |ui| ui.switch(&mut all, "").aria_label("Download New Releases of All Artists Automatically").response()).changed() {
                auto_all = Some(all);
            }
            check = kit::button_if(ui, "artists-check", if checking { "Checking…" } else { "Check Now" }, Some(icons::REFRESH_CW), Variant::Outline, !checking);
        },
        |ui| {
            if count == 0 {
                empty(ui, &mut body_acts);
            } else {
                list(s, ui, &mut body_acts);
            }
        },
    );
    if let Some(on) = auto_all {
        s.set_auto_download_all(on);
    }
    if let Some((url, on)) = body_acts.auto {
        s.set_auto_download(&url, on);
    }
    if check {
        s.check_artists_now();
    }
    apply(s, body_acts.intents);
    if body_acts.browse {
        s.catalog.shelf.open = false;
        s.show_catalog();
    }
    if body_acts.waiting {
        s.page = Page::Downloads;
    }
    if let Some(url) = body_acts.open {
        s.catalog.shelf.open = false;
        s.open_catalog(url, false);
    }
    if let Some((name, url)) = body_acts.remove {
        s.toggle_follow(&name, &url, None);
    }
}

#[derive(Default)]
struct Acts {
    intents: Vec<Intent>,
    browse: bool,
    waiting: bool,
    auto: Option<(String, bool)>,
    open: Option<String>,
    remove: Option<(String, String)>,
}

fn empty(ui: &mut Ui<'_>, acts: &mut Acts) {
    ui.key("artists-empty", |ui| {
        kit::empty(ui, icons::USER_ROUND, "No Followed Artists", "Right-click an artist in the Catalog and choose Follow for New Releases.", |ui| {
            acts.browse = kit::button(ui, "artists-browse", "Find Artists", Some(icons::SEARCH), Variant::Primary).clicked();
        });
    });
}

fn list(s: &App, ui: &mut Ui<'_>, acts: &mut Acts) {
    let p = pal();
    let waiting = s.later_waiting();
    ui.row().w_fill().min_h(theme::CONTROL).gap(8).items_center().children(|ui| {
        ui.text("Checked every 6 hours while NuudlTunes is open. New releases wait on the Downloads page, or download by themselves with Auto on.").text_sm().text_color(p.text_muted).w_fill();
        if waiting > 0 {
            acts.waiting = kit::button(ui, "artists-waiting", &format!("{waiting} Waiting"), Some(icons::DOWNLOAD), Variant::Outline).clicked();
        }
    });
    let mut artists: Vec<&Artist> = s.settings.saved.artists.iter().collect();
    artists.sort_by_cached_key(|artist| artist.name.to_lowercase());
    kit::group(ui, |ui| {
        for (i, artist) in artists.into_iter().enumerate() {
            if i > 0 {
                kit::separator(ui);
            }
            ui.key(artist.url.as_str(), |ui| kit::list_row(ui, |ui| row(s, ui, i, artist, acts)));
        }
    });
}

fn row(s: &App, ui: &mut Ui<'_>, i: usize, artist: &Artist, acts: &mut Acts) {
    let p = pal();
    let image = artist.artwork.as_deref().and_then(|url| s.catalog.artwork(url)).cloned();
    let cover = art(ui, "artist-artwork", image.as_ref(), icons::USER_ROUND, theme::LEAD, true);
    if image.is_none()
        && let Some(url) = &artist.artwork
    {
        want_art(ui, &cover, url, i, &mut acts.intents);
    }
    let watching = s.watching() == Some(artist.url.as_str());
    let error = s.catalog.follows.errors.get(&artist.url).filter(|_| !watching);
    let detail = match error {
        _ if watching => "Checking…".to_owned(),
        Some(error) => format!("Could not check: {error}"),
        None if artist.checked <= 1 => "Waiting to be checked".into(),
        None => format!("{} releases known · Checked {}", artist.seen.len(), crate::automation::local_time(artist.checked)),
    };
    ui.column().w_fill().min_w(0).gap(2).layout_priority(0.5).children(|ui| {
        ui.text(&artist.name).font_medium().text_color(p.text).truncate();
        ui.text(detail).text_sm().text_color(if error.is_some() { p.warning } else { p.text_dim }).truncate();
    });
    if let Some((name, found)) = &artist.latest {
        let (_, response) = ui.row().max_w(260).children_with_response(|ui| kit::pill(ui, &format!("New: {name}"), Tone::Success));
        kit::tip(ui, &response, format!("{name}, found {}", crate::automation::local_time(*found)));
    }
    let service = s.installed.iter().find(|item| item.manifest.id == artist.provider).map(|item| provider_display_name(&item.manifest.name).to_owned());
    if let Some(service) = service {
        ui.text(service).text_sm().text_color(p.text_muted);
    }
    let mut auto = artist.auto;
    ui.text("Auto").text_sm().text_color(p.text_muted);
    let switch = kit::keyed(ui, format!("artist-auto-{i}"), |ui| ui.switch(&mut auto, "").aria_label(format!("Download New Releases of {} Automatically", artist.name)).response());
    kit::tip(ui, &switch, "Download New Releases Automatically");
    if switch.changed() {
        acts.auto = Some((artist.url.clone(), auto));
    }
    if kit::button(ui, &format!("artist-open-{i}"), "Open", None, Variant::Outline).clicked() {
        acts.open = Some(artist.url.clone());
    }
    if kit::icon_button_tinted(ui, &format!("artist-remove-{i}"), icons::TRASH_2, "Stop Following", p.error).clicked() {
        acts.remove = Some((artist.name.clone(), artist.url.clone()));
    }
}
