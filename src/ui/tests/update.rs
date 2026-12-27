//! The popup that offers a newer version, by clicking through it.

use super::support::*;
use crate::app::{App, Msg, Stage};
use crate::fixtures;
use crate::jobs::Status;
use cpui::Key;
use cpui_test::{Harness, Role};
use std::sync::atomic::Ordering;
use std::time::Duration;

fn apply(harness: &mut Harness<App>, message: Msg) {
    harness.app.apply(message);
    harness.frame();
}

fn release(minor: u64) -> crate::updates::Release {
    crate::updates::sample(&semver::Version::new(90, minor, 0), "## New\n- **Faster** search")
}

fn popup(harness: &mut Harness<App>) -> bool {
    harness.advance(Duration::from_millis(600));
    let open = harness.app.updater.popup;
    assert_eq!(open, has_key(harness, "update-later") || has_key(harness, "update-restart") || has_key(harness, "update-hide"));
    open
}

#[test]
fn a_new_version_shows_a_popup_once_and_a_button_until_it_is_installed() {
    let mut harness = harness(fixtures::home);
    apply(&mut harness, Msg::UpdateChecked(None));
    assert!(!popup(&mut harness) && !has_key(&mut harness, "status-update"));

    apply(&mut harness, Msg::UpdateChecked(Some(release(1))));
    assert!(popup(&mut harness));
    assert!(harness.find(Role::Dialog, "NuudlTunes 90.1.0 Is Out").is_some());
    assert!(shows(&harness, "Faster search"));
    click_key(&mut harness, "update-later");
    assert!(!popup(&mut harness) && has_key(&mut harness, "status-update"));
    // The same one again, as the next check and the next start find it.
    apply(&mut harness, Msg::UpdateChecked(Some(release(1))));
    assert!(!popup(&mut harness));
    harness.app.available_update = None;
    apply(&mut harness, Msg::UpdateChecked(Some(release(1))));
    assert!(!popup(&mut harness) && has_key(&mut harness, "status-update"));

    apply(&mut harness, Msg::UpdateChecked(Some(release(2))));
    assert!(popup(&mut harness), "a newer one is news again");
    harness.key(Key::Escape);
    assert!(!popup(&mut harness));
    click_key(&mut harness, "status-update");
    assert!(popup(&mut harness), "the button brings it back");
}

#[test]
fn the_popup_waits_for_other_dialogs_but_not_when_asked_for() {
    let mut harness = harness(fixtures::plex_connect);
    apply(&mut harness, Msg::UpdateChecked(Some(release(1))));
    assert!(!popup(&mut harness));
    harness.app.close_plex();
    assert!(popup(&mut harness));

    click_key(&mut harness, "update-later");
    apply(&mut harness, Msg::ManualUpdateChecked(Ok(Some(release(1)))));
    assert!(popup(&mut harness), "the user looked for it");
}

#[test]
fn updating_downloads_then_restarts_or_waits_for_running_songs() {
    let mut harness = harness(fixtures::update_available);
    harness.advance(Duration::from_millis(600));
    for job in &mut harness.app.jobs {
        job.status = Status::Done;
    }
    click_key(&mut harness, "update-install");
    assert!(matches!(harness.app.updater.stage, Stage::Downloading(..)));
    apply(&mut harness, Msg::UpdateProgress(0.5));
    assert!(shows(&harness, "Downloading… 50%"));
    click_key(&mut harness, "update-hide");
    assert!(harness.find(Role::Button, "Updating… 50%").is_some(), "the status bar goes on telling");
    apply(&mut harness, Msg::UpdateInstalled(Ok(())));
    assert!(popup(&mut harness) && !harness.app.updater.when_done, "nothing restarts behind the user's back");
    assert!(has_key(&mut harness, "update-restart"));
    click_key(&mut harness, "update-later");
    assert!(harness.find(Role::Button, "Restart to Update").is_some());

    // With a song coming in, the user chooses.
    let mut harness = super::support::harness(fixtures::update_available);
    harness.advance(Duration::from_millis(600));
    assert!(harness.app.running_downloads() > 0);
    click_key(&mut harness, "update-install");
    apply(&mut harness, Msg::UpdateInstalled(Ok(())));
    assert!(popup(&mut harness) && !harness.app.updater.when_done);
    click_key(&mut harness, "update-when-done");
    assert!(harness.app.updater.when_done && !popup(&mut harness));
}

#[test]
fn a_failed_update_says_why_and_a_cancelled_one_does_not() {
    let mut harness = harness(fixtures::update_available);
    harness.advance(Duration::from_millis(600));
    click_key(&mut harness, "update-install");
    apply(&mut harness, Msg::UpdateInstalled(Err("The download failed: no connection.".into())));
    assert!(shows(&harness, "The download failed: no connection.") && has_key(&mut harness, "update-install"));

    click_key(&mut harness, "update-install");
    assert!(!shows(&harness, "no connection"));
    let Stage::Downloading(_, stop) = &harness.app.updater.stage else { panic!() };
    let stop = stop.clone();
    click_key(&mut harness, "update-cancel");
    assert!(stop.load(Ordering::Relaxed));
    apply(&mut harness, Msg::UpdateInstalled(Err("The download failed: cancelled.".into())));
    assert!(!shows(&harness, "cancelled") && has_key(&mut harness, "update-install"));
}

#[test]
fn a_copy_that_cannot_update_itself_leads_to_the_release() {
    let mut harness = harness(fixtures::update_available);
    harness.app.updater.target = None;
    harness.advance(Duration::from_millis(600));
    assert!(!has_key(&mut harness, "update-install"));
    opened();
    click_key(&mut harness, "update-page");
    assert_eq!(opened(), [harness.app.available_update.as_ref().unwrap().url.to_string()]);
}
