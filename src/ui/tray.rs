//! Keeps NuudlTunes going with its window out of the way: the icon in the tray, what its menu does,
//! and a second launch, which brings the window back.

use super::close_request;
use crate::app::{App, ConfirmAction};
use crate::jobs::Status;
use cpui::{AppControl, Waker, Window};
use cpui_desktop::{Acquired, SingleInstance, TrayEvent, TrayItem, TrayMenu};
use std::hash::{DefaultHasher, Hash, Hasher};

const OPEN: &str = "open";
const PAUSE: &str = "pause";
const QUIT: &str = "quit";

/// The icon in the tray.
pub(super) struct Tray {
    /// Tests have none.
    icon: Option<cpui_desktop::Tray>,
    look: Option<Look>,
}

/// What the icon tells and offers.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    status: String,
    /// Whether the queue is paused, while there is anything left in it.
    paused: Option<bool>,
}

impl Tray {
    fn new(waker: Waker) -> Result<Tray, String> {
        #[cfg(test)]
        if let Some(place) = tests::PLACE.get() {
            return if place { Ok(Tray { icon: None, look: None }) } else { Err("no place".into()) };
        }
        let logo = cpui::Bitmap::from_png(crate::LOGO).map_err(|error| error.to_string())?;
        let icon = cpui_desktop::Tray::new("nuudltunes", &logo).map_err(|error| error.to_string())?;
        icon.wake_with(waker);
        Ok(Tray { icon: Some(icon), look: None })
    }

    fn show(&mut self, look: Look) {
        if self.look.as_ref() == Some(&look) {
            return;
        }
        if let Some(icon) = &self.icon {
            icon.set_tooltip(&format!("NuudlTunes: {}", look.status));
            let pause = if look.paused == Some(true) { "Resume Queue" } else { "Pause Queue" };
            icon.set_menu(
                &TrayMenu::new()
                    .item(TrayItem::new("status", &look.status).disabled(true))
                    .separator()
                    .item(TrayItem::new(OPEN, "Open NuudlTunes"))
                    .item(TrayItem::new(PAUSE, pause).disabled(look.paused.is_none()))
                    .separator()
                    .item(TrayItem::new(QUIT, "Quit")),
            );
        }
        self.look = Some(look);
    }
}

impl Look {
    fn of(s: &App) -> Look {
        let (mut done, mut left, mut choosing, mut failed) = (0, 0, 0, 0);
        for job in s.downloads() {
            match job.status {
                Status::Done => done += 1,
                Status::Queued | Status::Running | Status::WaitingRetry => left += 1,
                // Resuming the queue takes these up again.
                Status::Interrupted if s.queue_paused => left += 1,
                Status::Choosing => choosing += 1,
                Status::Failed(_) | Status::Interrupted => failed += 1,
                Status::Cancelled => {}
            }
        }
        let total = done + left + choosing + failed;
        let mut status = match (left, choosing) {
            (0, 0) if total == 0 => "No downloads".to_owned(),
            (0, 0) => "Queue finished".to_owned(),
            (0, 1) => "1 download waits for your choice".to_owned(),
            (0, n) => format!("{n} downloads wait for your choice"),
            (left, _) if s.automation.start.is_some() => format!("Scheduled, {left} left"),
            (left, _) if s.queue_paused => format!("Paused, {left} left"),
            _ => format!("{done} of {total} done"),
        };
        if failed > 0 {
            status.push_str(&format!(", {failed} failed"));
        }
        Look { status, paused: (left > 0).then_some(s.queue_paused) }
    }
}

/// Closes the window or hides it, as the user chose. Returns whether it may close.
pub(super) fn close_requested(s: &mut App) -> bool {
    if s.settings.background && s.shell.tray.is_some() {
        hide(s);
        return false;
    }
    close_request(s)
}

/// Has the window hidden, with the app's next update.
pub(super) fn hide(s: &mut App) {
    s.shell.keep_window(&s.paths);
    s.shell.hide = true;
    wake(s);
}

/// Has the app's update run soon, where the tray is seen to.
pub(super) fn wake(s: &App) {
    if let Some(waker) = &s.waker {
        waker();
    }
}

/// Runs with every update of an app that has started.
pub(super) fn update(s: &mut App, app: &mut AppControl<'_>) {
    if s.shell.hidden && app.is_window_visible(Window::MAIN) {
        // Wayland lets no app hide its window.
        s.shell.hidden = false;
        app.minimize_window(Window::MAIN);
    }
    if std::mem::take(&mut s.shell.front) {
        show(s, app, None);
    }
    if std::mem::take(&mut s.shell.hide) {
        s.shell.hidden = true;
        sync(s, app);
        if s.shell.tray.is_some() {
            app.hide_window(Window::MAIN);
            // Tells whether it did.
            app.waker().wake();
        } else {
            s.shell.hidden = false;
        }
    }
    let events: Vec<_> = s.shell.tray.iter().filter_map(|tray| tray.icon.as_ref()).flat_map(cpui_desktop::Tray::events).collect();
    for event in events {
        picked(s, app, event);
    }
    if let Some(instance) = &s.shell.instance {
        instance.wake_with(app.waker());
        let launch = instance.activations().last();
        if let Some(launch) = launch {
            if s.shell.hidden {
                // To the user, this starts NuudlTunes.
                super::intro::started(s);
            }
            show(s, app, launch.activation_token());
        }
    }
    sync(s, app);
}

/// Has the icon there while it is of use, telling how the queue stands.
fn sync(s: &mut App, app: &AppControl<'_>) {
    if !s.settings.background && !s.shell.hidden {
        s.shell.tray = None;
        return;
    }
    if s.shell.tray.is_none() {
        match Tray::new(app.waker()) {
            Ok(tray) => s.shell.tray = Some(tray),
            Err(error) => {
                eprintln!("No icon in the tray: {error}");
                if s.settings.background {
                    s.set_background(false);
                }
                s.error("NuudlTunes can't run in the background here: this desktop has no tray for its icon.");
                return;
            }
        }
    }
    let look = Look::of(s);
    if let Some(tray) = &mut s.shell.tray {
        tray.show(look);
    }
}

fn picked(s: &mut App, app: &mut AppControl<'_>, event: TrayEvent) {
    match event {
        TrayEvent::Clicked => show(s, app, None),
        TrayEvent::Menu(id) => match id.as_str() {
            OPEN => show(s, app, None),
            PAUSE => s.toggle_queue_pause(),
            QUIT => quit(s, app),
            _ => {}
        },
        _ => {}
    }
}

/// Brings the window back to the front.
fn show(s: &mut App, app: &mut AppControl<'_>, token: Option<&str>) {
    s.shell.hidden = false;
    app.focus_window_with_token(Window::MAIN, token);
}

/// Ends the app. Downloads stay in the queue; what would be lost brings the window back to ask.
fn quit(s: &mut App, app: &mut AppControl<'_>) {
    if s.queue_error.is_none() && s.pending_writes.is_empty() && !s.is_finishing() {
        match s.save_queue_before_exit() {
            Ok(()) => {
                s.shell.keep_window(&s.paths);
                app.quit();
                return;
            }
            Err(error) => s.queue_error = Some(error),
        }
    }
    s.confirm_action = Some(ConfirmAction::Exit);
    show(s, app, None);
}

/// The place of the one running NuudlTunes, unless the system could not tell.
pub struct Claim(Option<SingleInstance>);

impl Claim {
    /// Takes the place, or has the NuudlTunes that runs come to the front and returns `None`.
    pub fn take() -> Option<Claim> {
        let mut name = "io.github.ramennuudlss.nuudltunes".to_owned();
        // Another data folder is another NuudlTunes.
        if let Some(home) = std::env::var_os("NUUDLTUNES_HOME").filter(|home| !home.is_empty()) {
            let mut hasher = DefaultHasher::new();
            home.hash(&mut hasher);
            name.push_str(&format!(".{:016x}", hasher.finish()));
        }
        match SingleInstance::acquire(&name) {
            Ok(Acquired::Held(instance)) => Some(Claim(Some(instance))),
            Ok(Acquired::Forwarded) => None,
            Err(error) => {
                // The lock on the queue still keeps two from sharing it.
                eprintln!("Another NuudlTunes may be running: {error}");
                Some(Claim(None))
            }
        }
    }

    /// Has `app` keep the place and hear of further launches.
    pub fn hold(self, app: &mut App) {
        app.shell.instance = self.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Link;
    use crate::fixtures::{self, job};
    use std::cell::Cell;
    use std::sync::Arc;

    thread_local! {
        /// Whether this desktop has a tray. The real one is not asked in tests.
        pub(super) static PLACE: Cell<Option<bool>> = const { Cell::new(Some(true)) };
    }

    fn running() -> (App, tempfile::TempDir) {
        let home = tempfile::tempdir().unwrap();
        let mut app = fixtures::app();
        app.paths.root = home.path().into();
        app.shell.started = true;
        app.link = Some(Link::new(Arc::new(|| {})));
        (app, home)
    }

    fn turn(app: &mut App) {
        cpui::doctest::update(|control| cpui::App::update(app, control));
    }

    fn pick(app: &mut App, event: TrayEvent) {
        cpui::doctest::update(|control| picked(app, control, event));
    }

    fn look(app: &App) -> Look {
        app.shell.tray.as_ref().unwrap().look.clone().unwrap()
    }

    #[test]
    fn closing_hides_the_window_only_when_chosen() {
        let (mut app, _home) = running();
        turn(&mut app);
        assert!(app.shell.tray.is_none());
        assert!(close_requested(&mut app));

        app.set_background(true);
        turn(&mut app);
        assert!(app.shell.tray.is_some());
        job(&mut app, "nereus", "https://tidal.com/track/1", Status::Queued);
        assert!(!close_requested(&mut app));
        assert_eq!(app.confirm_action, None, "nothing to ask");
        turn(&mut app);
        assert!(app.shell.hidden);
        pick(&mut app, TrayEvent::Clicked);
        assert!(!app.shell.hidden && app.shell.tray.is_some());
    }

    #[test]
    fn hiding_once_shows_the_icon_until_the_window_is_back() {
        let (mut app, _home) = running();
        hide(&mut app);
        turn(&mut app);
        assert!(app.shell.hidden && app.shell.tray.is_some() && !app.settings.background);
        pick(&mut app, TrayEvent::Menu(OPEN.into()));
        turn(&mut app);
        assert!(!app.shell.hidden && app.shell.tray.is_none());
    }

    #[test]
    fn a_window_that_cannot_hide_is_not_taken_for_hidden() {
        let (mut app, _home) = running();
        app.set_background(true);
        turn(&mut app);
        hide(&mut app);
        turn(&mut app);
        // It still shows, as on Wayland.
        turn(&mut app);
        assert!(!app.shell.hidden && app.shell.tray.is_some());
    }

    #[test]
    fn without_a_tray_the_window_stays() {
        let (mut app, _home) = running();
        PLACE.set(Some(false));
        hide(&mut app);
        turn(&mut app);
        assert!(!app.shell.hidden);
        assert!(app.notice.is_some(), "it says why");
        app.set_background(true);
        turn(&mut app);
        assert!(!app.settings.background, "the setting is off again");
        assert!(close_requested(&mut app), "and closing ends the app");
    }

    #[test]
    fn the_menu_pauses_the_queue_and_tells_how_it_stands() {
        let (mut app, _home) = running();
        app.set_background(true);
        turn(&mut app);
        assert_eq!(look(&app), Look { status: "No downloads".into(), paused: None });
        for (n, status) in [Status::Done, Status::Done, Status::Failed("gone".into()), Status::Running, Status::Queued, Status::Cancelled].into_iter().enumerate() {
            job(&mut app, "nereus", &format!("https://tidal.com/track/{n}"), status);
        }
        turn(&mut app);
        assert_eq!(look(&app), Look { status: "2 of 5 done, 1 failed".into(), paused: Some(false) });
        pick(&mut app, TrayEvent::Menu(PAUSE.into()));
        assert!(app.queue_paused);
        turn(&mut app);
        assert_eq!(look(&app), Look { status: "Paused, 2 left, 1 failed".into(), paused: Some(true) });
        app.queue_paused = false;
        app.jobs.retain(|job| job.status == Status::Done);
        turn(&mut app);
        assert_eq!(look(&app), Look { status: "Queue finished".into(), paused: None });
        app.jobs[0].status = Status::Choosing;
        turn(&mut app);
        assert_eq!(look(&app).status, "1 download waits for your choice");
    }

    #[test]
    fn quitting_from_the_menu_asks_only_when_something_would_be_lost() {
        let (mut app, _home) = running();
        let loaded = crate::queue::load(&app.paths).unwrap();
        app.restore_queue(loaded);
        app.set_background(true);
        hide(&mut app);
        turn(&mut app);
        job(&mut app, "nereus", "https://tidal.com/track/1", Status::Queued);
        pick(&mut app, TrayEvent::Menu(QUIT.into()));
        assert_eq!(app.confirm_action, None, "the download stays in the queue");
        assert!(app.shell.hidden);
        app.queue_error = Some("disk full".into());
        pick(&mut app, TrayEvent::Menu(QUIT.into()));
        assert_eq!(app.confirm_action, Some(ConfirmAction::Exit));
        assert!(!app.shell.hidden, "the window is back to ask");
    }
}
