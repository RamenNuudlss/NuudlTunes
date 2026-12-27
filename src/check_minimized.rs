//! `--check-minimized`, in development builds: opens the real window, minimizes it and has a queue
//! run to its end meanwhile. The release workflow runs it on Windows, where a minimized window
//! draws no frames, so nothing headless can tell.

use crate::app::App;
use crate::extensions::platform;
use crate::fixtures;
use crate::jobs::{Status, now};
use cpui::{AppControl, Ui, Window};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const JOBS: u64 = 3;

#[derive(PartialEq)]
enum Phase {
    Opening,
    Minimizing(Instant),
    Away { frames: usize },
    Done,
}

struct Check {
    app: App,
    frames: usize,
    phase: Phase,
    /// Whether the check still wakes the app itself. Later the app has to.
    nudge: Arc<AtomicBool>,
    nudging: bool,
}

impl cpui::App for Check {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.frames += 1;
        self.app.ui(ui);
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if !std::mem::replace(&mut self.nudging, true) {
            let (waker, nudge) = (app.waker(), self.nudge.clone());
            std::thread::spawn(move || {
                while nudge.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(200));
                    waker.wake();
                }
            });
        }
        cpui::App::update(&mut self.app, app);
        match self.phase {
            Phase::Opening if self.frames > 2 && self.app.loaded => {
                app.minimize_window(Window::MAIN);
                self.phase = Phase::Minimizing(Instant::now());
            }
            // Only Windows stops drawing, and a bare X server cannot minimize.
            Phase::Minimizing(since) if app.is_window_minimized(Window::MAIN) || !cfg!(windows) && since.elapsed() > Duration::from_secs(1) => {
                self.nudge.store(false, Ordering::Relaxed);
                self.queue();
                self.phase = Phase::Away { frames: self.frames };
                // Hears of the schedule, as from the click that sets one.
                cpui::App::update(&mut self.app, app);
            }
            Phase::Away { frames } if self.app.jobs.iter().all(|job| matches!(job.status, Status::Failed(_))) => {
                println!("minimized: {}, frames meanwhile: {}, jobs run: {}", app.is_window_minimized(Window::MAIN), self.frames - frames, self.app.jobs.len());
                self.phase = Phase::Done;
                app.quit();
            }
            _ => {}
        }
    }
}

impl Check {
    /// Jobs whose extension fails to start, one after the other, from three seconds on.
    fn queue(&mut self) {
        let mut extension = fixtures::installed("nereus");
        extension.dir = self.app.paths.root.clone();
        extension.manifest.executable.insert(platform().into(), "none".into());
        self.app.installed = vec![extension];
        self.app.settings.retry_limit = 0;
        self.app.automation.start = Some(now() + 3);
        for n in 0..JOBS {
            fixtures::job(&mut self.app, "nereus", &format!("https://tidal.com/track/{n}"), Status::Queued);
        }
    }
}

pub fn run() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(60));
        eprintln!("The queue did not finish while the window was minimized.");
        std::process::exit(1);
    });
    let check = Check { app: App::default(), frames: 0, phase: Phase::Opening, nudge: Arc::new(AtomicBool::new(true)), nudging: false };
    if let Err(error) = cpui::run(crate::options(), check) {
        eprintln!("The window did not open: {error}");
        std::process::exit(1);
    }
}
