//! The Plex dialogs, by clicking through them.

use super::support::*;
use crate::fixtures;

#[test]
fn ticking_a_track_downloads_it_anyway() {
    let mut harness = harness(fixtures::plex_review);
    harness.advance(std::time::Duration::from_millis(500));
    click_key(&mut harness, "plex-include-0");
    assert!(harness.app.plex.review.as_ref().unwrap().items[0].include);
    assert!(harness.all(cpui_test::Role::Button).iter().any(|button| button.name().is_some_and(|name| name.contains("Continue with 4"))));
    click_key(&mut harness, "plex-review-go");
    assert!(harness.app.plex.review.is_none());
    assert_eq!(harness.app.url.text.split(' ').count(), 4);
}

#[test]
fn cancelling_the_question_keeps_the_selection() {
    let mut harness = harness(fixtures::plex_review);
    harness.advance(std::time::Duration::from_millis(500));
    click_key(&mut harness, "plex-review-cancel");
    assert!(harness.app.plex.review.is_none() && harness.app.url.text.is_empty());
    assert_eq!(harness.app.catalog.selected.len(), 6);
}

#[test]
fn the_library_opens_the_connection_and_checks_the_address() {
    let mut harness = harness(fixtures::library);
    click_key(&mut harness, "plex-connect-open");
    assert!(harness.app.plex.open);
    click_key(&mut harness, "plex-server");
    harness.type_text("http://plex.example.com");
    click_key(&mut harness, "plex-token");
    harness.type_text("secret-token");
    harness.frame();
    assert!(!shows(&harness, "secret-token"));
    click_key(&mut harness, "plex-go");
    assert!(harness.app.plex.error.as_deref().unwrap().contains("https://"));
    click_key(&mut harness, "plex-close");
    assert!(!harness.app.plex.open && harness.app.plex.token.text.is_empty());
}

#[test]
fn a_skipped_download_can_go_on() {
    let mut harness = harness(fixtures::plex_skipped);
    let id = harness.app.jobs[0].id;
    click_key(&mut harness, &format!("despite-plex-{id}"));
    assert!(harness.app.jobs[0].control.plex_allowed);
    assert_eq!(harness.app.jobs[0].status, crate::jobs::Status::Queued);
}

#[test]
fn an_empty_library_can_connect_and_manage_plex() {
    let mut harness = harness(fixtures::library_empty);
    click_key(&mut harness, "empty-connect-plex");
    assert!(harness.app.plex.open);
    click_key(&mut harness, "plex-close");
    fixtures::with_plex(&mut harness.app);
    harness.frame();
    assert!(!has_key(&mut harness, "empty-connect-plex"));
    click_key(&mut harness, "plex-manage");
    assert!(harness.app.plex.open);
}

#[test]
fn the_connect_button_fits_the_smallest_window() {
    let size = crate::ui::theme::MIN_WINDOW;
    for (scene, key) in [(fixtures::library as fn(&mut crate::app::App), "clear-history"), (fixtures::library_empty, "empty-connect-plex")] {
        let mut harness = harness_at(scene, size);
        assert!(key_rect(&mut harness, key).right() <= size.0);
    }
}

#[test]
fn a_right_click_moves_or_selects_what_is_under_it() {
    use crate::app::Page;
    use cpui_test::Role;
    let mut harness = harness_at(fixtures::plex_catalog, (1180.0, 1000.0));
    fn menu(harness: &mut cpui_test::Harness<crate::app::App>, key: &str) {
        let at = key_center(harness, key);
        harness.secondary_click_at(at);
        harness.advance(std::time::Duration::from_millis(500));
    }
    let album = "https://open.spotify.com/album/1";
    menu(&mut harness, "catalog-item-6");
    harness.click(Role::MenuItem, "Select");
    harness.advance(std::time::Duration::from_millis(500));
    assert!(harness.app.catalog.selected.contains(album));
    assert_eq!(harness.app.page, Page::Catalog, "a right click does not open the album");
    // The same menu on the card while it is selected.
    menu(&mut harness, "catalog-item-6");
    harness.click(Role::MenuItem, "Deselect");
    harness.advance(std::time::Duration::from_millis(500));
    assert!(harness.app.catalog.selected.is_empty());
    menu(&mut harness, "catalog-artwork-0");
    harness.click(Role::MenuItem, "Move to Downloads");
    harness.frame();
    assert_eq!(harness.app.page, Page::Downloads);
    assert_eq!(harness.app.url.text.split(' ').count(), 1);
}

#[test]
fn all_albums_can_be_selected_at_once() {
    let mut harness = harness_at(fixtures::plex_catalog, (1180.0, 1000.0));
    click_key(&mut harness, "catalog-select-albums");
    assert_eq!(harness.app.catalog.selected.len(), 1);
    click_key(&mut harness, "catalog-select-albums");
    assert!(harness.app.catalog.selected.is_empty());
}

#[test]
fn artists_are_followed_from_their_menu_and_listed_on_their_page() {
    use cpui_test::Role;
    let mut harness = harness_at(fixtures::catalog_results, (1180.0, 1200.0));
    let at = key_center(&mut harness, "catalog-item-2");
    harness.secondary_click_at(at);
    harness.advance(std::time::Duration::from_millis(500));
    harness.click(Role::MenuItem, "Follow for New Releases");
    harness.frame();
    assert_eq!(harness.app.settings.saved.artists[0].name, "KPop Demon Hunters Cast");
    click_key(&mut harness, "nav-artists");
    assert_eq!(harness.app.page, crate::app::Page::Artists);
    assert!(shows(&harness, "KPop Demon Hunters Cast"));
    click_key(&mut harness, "artist-auto-0");
    assert!(harness.app.settings.saved.artists[0].auto);
    click_key(&mut harness, "artists-auto-all");
    assert!(!harness.app.settings.saved.artists[0].auto);
    click_key(&mut harness, "artist-remove-0");
    assert!(harness.app.settings.saved.artists.is_empty());
    click_key(&mut harness, "artists-browse");
    assert_eq!(harness.app.page, crate::app::Page::Catalog);
}

#[test]
fn escape_closes_the_dialogs_for_good() {
    for scene in [fixtures::plex_connect, fixtures::plex_review] {
        let mut harness = harness(scene);
        harness.advance(std::time::Duration::from_millis(500));
        assert!(harness.app.plex.open || harness.app.plex.review.is_some());
        harness.key(cpui::Key::Escape);
        harness.advance(std::time::Duration::from_millis(500));
        assert!(!harness.app.plex.open && harness.app.plex.review.is_none());
        assert!(!has_key(&mut harness, "plex-close") && !has_key(&mut harness, "plex-review-go"));
    }
}
