//! Offers a newer version of NuudlTunes, installs it when asked to and starts it.

use super::{App, Msg};
use crate::compat::Tx;
use crate::jobs::{Status, now};
use crate::updates::{self, Release};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const EVERY_SECONDS: u64 = 6 * 3600;

#[derive(Default)]
pub struct Updater {
    /// Whether the popup is open.
    pub popup: bool,
    pub stage: Stage,
    pub error: Option<String>,
    /// Restart by itself once no download runs.
    pub when_done: bool,
    /// The file to replace; none when this copy cannot update itself.
    pub target: Option<PathBuf>,
    /// A popup that waits until no other dialog is open.
    waiting: bool,
    checked: u64,
}

#[derive(Default)]
pub enum Stage {
    #[default]
    Offered,
    /// With progress from 0 to 1.
    Downloading(f32, Arc<AtomicBool>),
    /// The new version is in place and takes over with the next start.
    Installed,
}

impl App {
    /// Whether the offered release can be installed from here.
    pub fn can_install_update(&self) -> bool {
        self.updater.target.is_some() && self.available_update.as_ref().is_some_and(|release| release.package.is_some())
    }

    pub(super) fn check_app_update(&mut self) {
        self.updater.checked = now();
        // Without a connection the next check tries again; what is already known stays.
        self.background_opt(|| updates::check().ok().map(Msg::UpdateChecked));
    }

    pub fn recheck_app_update(&mut self) {
        if self.checking_app_update || self.link.is_none() {
            return;
        }
        self.checking_app_update = true;
        self.updater.checked = now();
        self.background(|| Msg::ManualUpdateChecked(updates::check()));
    }

    /// Notes what a check found; `asked` is whether the user asked for it.
    pub(super) fn found_update(&mut self, release: Option<Release>, asked: bool) {
        if !matches!(self.updater.stage, Stage::Offered) {
            return;
        }
        let known = self.available_update.as_ref().map(|release| release.version.clone());
        self.available_update = release;
        let Some(release) = &self.available_update else {
            (self.updater.popup, self.updater.waiting) = (false, false);
            return;
        };
        if asked {
            self.updater.popup = true;
        } else if known.as_ref() != Some(&release.version) {
            self.updater.waiting = true;
        }
    }

    pub fn open_update(&mut self) {
        self.updater.popup = self.available_update.is_some();
    }

    /// Closes the popup, which does not come back by itself for this version.
    pub fn close_update(&mut self) {
        (self.updater.popup, self.updater.error) = (false, None);
        if let Some(release) = &self.available_update {
            let version = release.version.to_string();
            if self.settings.update_seen != version {
                self.settings.update_seen = version;
                self.save_settings();
            }
        }
    }

    pub fn install_update(&mut self) {
        let (Some(target), Some(package)) = (self.updater.target.clone(), self.available_update.as_ref().and_then(|release| release.package.clone())) else { return };
        if !matches!(self.updater.stage, Stage::Offered) {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.updater.stage = Stage::Downloading(0.0, stop.clone());
        self.updater.error = None;
        let Some(link) = &self.link else { return };
        let send = link.sender();
        self.background(move || {
            let mut shown = 0;
            Msg::UpdateInstalled(updates::install(&package, &target, &stop, |done| {
                let percent = done * 100 / package.size;
                if percent != shown {
                    shown = percent;
                    send(Msg::UpdateProgress(percent as f32 / 100.0));
                }
            }))
        });
    }

    /// Stops the download; the version that runs stays as it is.
    pub fn cancel_update(&mut self) {
        if let Stage::Downloading(_, stop) = &self.updater.stage {
            stop.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn update_progress(&mut self, progress: f32) {
        if let Stage::Downloading(shown, _) = &mut self.updater.stage {
            *shown = progress;
        }
    }

    pub(super) fn update_installed(&mut self, result: Result<(), String>) {
        let stopped = matches!(&self.updater.stage, Stage::Downloading(_, stop) if stop.load(Ordering::Relaxed));
        match result {
            Ok(()) => {
                self.updater.stage = Stage::Installed;
                // Asked for with the click that started it, unless songs are coming in or the user
                // went on with something else.
                self.updater.when_done = self.updater.popup && self.running_downloads() == 0;
                self.updater.popup = true;
            }
            Err(error) => {
                self.updater.stage = Stage::Offered;
                if !stopped {
                    self.updater.popup = true;
                    self.updater.error = Some(error);
                }
            }
        }
    }

    pub fn running_downloads(&self) -> usize {
        self.jobs.iter().filter(|job| job.status == Status::Running).count()
    }

    /// Whether a restart now would cut nothing short.
    fn quiet(&self) -> bool {
        let queued = !self.queue_paused && self.jobs.iter().any(|job| job.status == Status::Queued);
        self.running_downloads() == 0 && !queued && !self.is_finishing() && self.pending_writes.is_empty() && self.importing == 0
    }

    /// Closes the app and starts the new version. Unfinished work stays in the queue.
    pub fn restart_updated(&mut self, tx: &mut Tx) {
        let Some(target) = self.updater.target.clone() else { return };
        self.updater.when_done = false;
        if let Err(error) = self.save_queue_before_exit() {
            self.updater.popup = true;
            self.updater.error = Some(format!("Could not save the queue: {error}"));
            return;
        }
        self.shell.keep_window(&self.paths);
        // With the popup closed, nobody waits for the new version.
        updates::restart_on_exit(target, self.updater.popup);
        tx.close_window();
    }

    /// Checks now and then, opens a popup that waits and restarts when it is time. Runs with every
    /// frame.
    pub fn poll_update(&mut self, clock: f64, tx: &mut Tx) {
        if self.updater.waiting && self.loaded && !self.shell.opening() && !self.updater.popup && !self.dialog_open() {
            self.updater.waiting = false;
            self.updater.popup = self.available_update.as_ref().is_some_and(|release| release.version.to_string() != self.settings.update_seen);
        }
        if self.updater.when_done && matches!(self.updater.stage, Stage::Installed) && self.quiet() {
            self.restart_updated(tx);
        }
        if self.link.is_none() || !matches!(self.updater.stage, Stage::Offered) {
            return;
        }
        let left = (self.updater.checked + EVERY_SECONDS).saturating_sub(now());
        if left == 0 {
            self.check_app_update();
        } else {
            tx.wake_at(clock + left.clamp(5, 600) as f64);
        }
    }

    /// Whether another dialog would be covered.
    fn dialog_open(&self) -> bool {
        self.confirm_action.is_some() || self.plex.open || self.plex.review.is_some() || self.browse.upgrade.is_some() || self.restore_extensions.is_some() || self.flac_checker.detail.is_some()
    }
}
