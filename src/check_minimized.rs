//! `--check-minimized`, in development builds: opens the real window, minimizes it and has a queue
//! run to its end meanwhile, then again with the window closed to the tray, and brings it back. The
//! release workflow runs it on Windows, where such a window draws no frames, so nothing headless
//! can tell.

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
    /// The setting is on and the icon comes with the next update.
    Settled,
    Closing,
    Hidden { frames: usize },
    Back(Instant),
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
        // The window draws again, and nothing else may be due that has the update look.
        if matches!(self.phase, Phase::Back(_)) {
            ui.waker().wake();
        }
    }

    fn close_requested(&mut self, window: Window) -> bool {
        self.app.close_requested(window)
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
                app.focus_window(Window::MAIN);
                self.app.jobs.clear();
                self.app.set_background(true);
                self.phase = Phase::Settled;
                app.waker().wake();
            }
            Phase::Settled => {
                if !self.app.settings.background {
                    println!("tray: none here");
                    // The runner's Windows has one, as every Windows has.
                    if cfg!(windows) {
                        std::process::exit(1);
                    }
                    self.phase = Phase::Done;
                    app.quit();
                    return;
                }
                // As the button that closes the window does.
                app.request_close(Window::MAIN);
                self.phase = Phase::Closing;
            }
            Phase::Closing if !app.is_window_visible(Window::MAIN) => {
                self.queue();
                self.phase = Phase::Hidden { frames: self.frames };
                cpui::App::update(&mut self.app, app);
            }
            Phase::Hidden { frames } if self.app.jobs.iter().all(|job| matches!(job.status, Status::Failed(_))) => {
                println!("hidden: {}, frames meanwhile: {}, jobs run: {}", !app.is_window_visible(Window::MAIN), self.frames - frames, self.app.jobs.len());
                // As a second launch does; it is this program without the option.
                match std::env::current_exe().and_then(|path| std::process::Command::new(path).spawn()) {
                    Ok(mut launch) => {
                        std::thread::spawn(move || println!("second launch: {:?}", launch.wait()));
                    }
                    Err(error) => {
                        eprintln!("The second launch did not start: {error}");
                        std::process::exit(1);
                    }
                }
                self.phase = Phase::Back(Instant::now());
            }
            Phase::Back(since) if app.is_window_visible(Window::MAIN) => {
                println!("back after {} ms", since.elapsed().as_millis());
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
        // They are to end, not to be tried for days.
        self.app.settings.keep_trying = false;
        self.app.settings.retry_limit = 0;
        self.app.automation.start = Some(now() + 3);
        for n in 0..JOBS {
            fixtures::job(&mut self.app, "nereus", &format!("https://tidal.com/track/{n}"), Status::Queued);
        }
    }
}

pub fn run() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(90));
        eprintln!("The queue did not finish while the window was away, or the window did not come back.");
        std::process::exit(1);
    });
    let mut app = App::default();
    let Some(claim) = crate::ui::tray::Claim::take() else {
        eprintln!("NuudlTunes runs already.");
        std::process::exit(1);
    };
    claim.hold(&mut app);
    let check = Check { app, frames: 0, phase: Phase::Opening, nudge: Arc::new(AtomicBool::new(true)), nudging: false };
    if let Err(error) = cpui::run(crate::options(), check) {
        eprintln!("The window did not open: {error}");
        std::process::exit(1);
    }
}
