//! `--check-opening`, in development builds: starts the app as a user does for the first time and
//! tells how the opening went in the real window. The release workflow runs it on Windows and keeps
//! pictures of the screen.

use crate::app::App;
use crate::ui::intro::Played;
use cpui::{AppControl, Ui, Window};
use std::time::{Duration, Instant};

struct Check {
    app: App,
    began: Instant,
    frames: usize,
    front: Option<bool>,
    ended: Option<Instant>,
}

impl cpui::App for Check {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.app.ui(ui);
        self.frames += 1;
        let at = self.began.elapsed().as_millis();
        let front = ui.window_focused();
        if self.front.replace(front) != Some(front) {
            println!("{at} ms: frame {}, in front: {front}", self.frames);
        }
        if self.ended.is_none() && !self.app.shell.opening() && self.app.loaded {
            println!("{at} ms: the opening ended after {} frames: {:?}", self.frames, self.app.settings.intro);
            self.ended = Some(Instant::now());
        }
        if self.ended.is_some() {
            // Time for a last picture.
            ui.request_repaint_after(Duration::from_millis(200));
            ui.waker().wake();
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        cpui::App::update(&mut self.app, app);
        if self.ended.is_some_and(|ended| ended.elapsed() > Duration::from_secs(1)) {
            app.close_window(Window::MAIN);
            app.quit();
        }
    }
}

pub fn run() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(80));
        eprintln!("The opening never ended.");
        std::process::exit(1);
    });
    let mut app = App::default();
    crate::ui::intro::start(&mut app);
    if !app.shell.opening() {
        eprintln!("The opening did not start.");
        std::process::exit(1);
    }
    let began = Instant::now();
    let check = Check { app, began, frames: 0, front: None, ended: None };
    if let Err(error) = cpui::run(crate::options(), check) {
        eprintln!("The window did not open: {error}");
        std::process::exit(1);
    }
    let settings = crate::store::load_settings(&crate::store::Paths::detect());
    println!("kept as: {:?}", settings.intro);
    if !matches!(settings.intro, Played::Through | Played::Unseen) || began.elapsed() < Duration::from_secs(4) {
        eprintln!("The opening was cut short.");
        std::process::exit(1);
    }
}
