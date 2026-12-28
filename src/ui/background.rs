//! What goes on without the window: downloads, retries, schedules, imports and the player's next
//! track. Windows draws no frames for a minimized or hidden window, so none of it may wait for one.

use super::{Shell, clock};
use crate::app::App;
use crate::compat::{Effect, Tx, Waker};
use cpui::{AppControl, Window};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How much later than the frame that is due the alarm rings, so it does so only when none comes.
const SPARE: Duration = Duration::from_secs(1);

/// Runs before every frame, and alone while there are none.
pub(super) fn work(s: &mut App, now: f64, tx: &mut Tx) {
    s.drain_with(now, tx);
    s.flac_checker.poll();
    s.poll_player(now, tx);
    s.poll_workflow(now, tx);
    s.poll_lookups();
    s.poll_finishing();
    s.poll_automation(now, tx);
    s.poll_counts();
    s.poll_import();
    s.poll_artists(now, tx);
    s.poll_update(now, tx);
}

/// Runs whenever something wakes the app, whether or not its window shows.
pub(super) fn update(s: &mut App, app: &mut AppControl<'_>) {
    if app.windows().is_empty() {
        app.quit();
        return;
    }
    // The first frame sets the app up.
    if !s.shell.started {
        return;
    }
    let now = clock(s);
    let mut tx = Tx::new();
    work(s, now, &mut tx);
    for effect in tx.effects {
        match effect {
            Effect::CloseWindow => app.quit(),
            // Dialogs and the keyboard belong to the window, which has them with its next frame.
            effect => s.shell.effects.push(effect),
        }
    }
    super::tray::update(s, app);
    let unseen = app.is_window_minimized(Window::MAIN) || !app.is_window_visible(Window::MAIN);
    let spare = if unseen { Duration::ZERO } else { SPARE };
    s.shell.ring_at(tx.wake, now, spare);
}

impl Shell {
    /// Wakes the app `at` a time of its clock, `spare` later, instead of when it was asked before.
    fn ring_at(&mut self, at: Option<f64>, now: f64, spare: Duration) {
        if let Some(alarm) = &self.alarm {
            alarm.set(at.map(|at| Instant::now() + Duration::from_secs_f64((at - now).clamp(0.05, 3600.0)) + spare));
        }
    }

    /// The same after a frame, which asks for the next one itself: this is for when the window is
    /// minimized before that.
    pub(super) fn ring_after_frame(&mut self, at: Option<f64>, now: f64) {
        self.ring_at(at, now, SPARE);
    }
}

#[derive(Default)]
struct Ring {
    at: Option<Instant>,
    closed: bool,
}

/// A thread that wakes the app at a time.
pub(super) struct Alarm(Arc<(Mutex<Ring>, Condvar)>);

impl Alarm {
    pub(super) fn new(waker: Waker) -> Self {
        let shared = Arc::new((Mutex::new(Ring::default()), Condvar::new()));
        let own = shared.clone();
        std::thread::spawn(move || {
            let (ring, changed) = &*own;
            let mut state = ring.lock().unwrap();
            while !state.closed {
                state = match state.at.map(|at| at.saturating_duration_since(Instant::now())) {
                    None => changed.wait(state).unwrap(),
                    Some(Duration::ZERO) => {
                        state.at = None;
                        drop(state);
                        waker();
                        ring.lock().unwrap()
                    }
                    Some(left) => changed.wait_timeout(state, left).unwrap().0,
                };
            }
        });
        Self(shared)
    }

    fn set(&self, at: Option<Instant>) {
        self.0.0.lock().unwrap().at = at;
        self.0.1.notify_one();
    }
}

impl Drop for Alarm {
    fn drop(&mut self) {
        self.0.0.lock().unwrap().closed = true;
        self.0.1.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Link, Msg};
    use crate::fixtures;
    use crate::jobs::{Status, now};
    use crate::runner::JobEvent;
    use std::sync::mpsc::channel;

    /// An app past its first frame that gets no more of them. Its extensions fail to start.
    fn minimized() -> (App, tempfile::TempDir) {
        let home = tempfile::tempdir().unwrap();
        let mut app = fixtures::app();
        app.paths.root = home.path().into();
        app.shell.started = true;
        app.link = Some(Link::new(Arc::new(|| {})));
        for extension in &mut app.installed {
            extension.manifest.executable.insert(crate::extensions::platform().into(), "none".into());
        }
        (app, home)
    }

    fn wake(app: &mut App) {
        cpui::doctest::update(|control| cpui::App::update(app, control));
    }

    #[test]
    fn the_queue_goes_on_without_frames() {
        let (mut app, _home) = minimized();
        let first = fixtures::job(&mut app, "nereus", "https://tidal.com/track/1", Status::Running);
        let second = fixtures::job(&mut app, "nereus", "https://tidal.com/track/2", Status::Queued);
        app.settings.retry_limit = 0;
        app.link.as_ref().unwrap().sender()(Msg::Job(first, JobEvent::Exit(Ok(1))));
        wake(&mut app);
        let status = |id: u64| app.jobs.iter().find(|job| job.id == id).unwrap().status.clone();
        assert!(matches!(status(first), Status::Failed(_)), "{:?}", status(first));
        assert_ne!(status(second), Status::Queued, "the next one was started");
    }

    #[test]
    fn a_schedule_starts_without_frames_and_dialogs_wait_for_one() {
        let (mut app, _home) = minimized();
        app.automation.start = Some(now());
        app.background(|| Msg::ImportRead("list.csv".into(), crate::catalog::csv::read(b"Title,Artist,Link\nOne,Band,https://tidal.com/track/1\n")));
        std::thread::sleep(Duration::from_millis(200));
        wake(&mut app);
        assert!(app.automation.start.is_none());
        assert_eq!(app.url.text, "https://tidal.com/track/1");
        assert!(app.shell.effects.iter().all(|effect| !matches!(effect, Effect::CloseWindow)));
    }

    #[test]
    fn the_alarm_wakes_the_app_once_at_the_last_time_asked_for() {
        let (send, rings) = channel();
        let alarm = Alarm::new(Arc::new(move || {
            let _ = send.send(Instant::now());
        }));
        let start = Instant::now();
        alarm.set(Some(start + Duration::from_secs(60)));
        alarm.set(Some(start + Duration::from_millis(80)));
        let rang = rings.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(rang >= start + Duration::from_millis(80));
        assert!(rings.recv_timeout(Duration::from_millis(200)).is_err());
        alarm.set(Some(Instant::now() + Duration::from_millis(50)));
        alarm.set(None);
        assert!(rings.recv_timeout(Duration::from_millis(200)).is_err());
    }
}
