//! Which quality downloads ask for: one choice for new ones, which each track in the queue can
//! change. It is translated into the options of whichever extension ends up with the track.

use crate::app::App;
use crate::extensions::{AudioQuality, Kind, Manifest, url_host};
use crate::jobs::{Job, Status, option_values, reset_job_for_retry};
use crate::services::Service;
use crate::store::Installed;

/// What can be asked for. `None` leaves it to the options set for each extension.
pub const CHOICES: [Option<AudioQuality>; 4] = [Some(AudioQuality::Best), Some(AudioQuality::Hires), Some(AudioQuality::Cd), None];

pub fn label(goal: Option<AudioQuality>) -> &'static str {
    match goal {
        Some(AudioQuality::Best) => "Best Available",
        Some(AudioQuality::Hires) => "Hi-Res Only",
        Some(AudioQuality::Cd) => "CD",
        None => "By Extension",
    }
}

pub fn help(goal: Option<AudioQuality>) -> &'static str {
    match goal {
        Some(AudioQuality::Best) => "24-bit where there is one, else CD",
        Some(AudioQuality::Hires) => "24-bit, or the track fails",
        Some(AudioQuality::Cd) => "16-bit, for smaller files",
        None => "As set on the Extensions page",
    }
}

/// The options of one extension that ask for a quality, and what its file is checked against.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub picks: Vec<usize>,
    pub quality: Option<AudioQuality>,
    pub allow_lower: bool,
}

/// Whether an option is about quality, so the choice here takes its place.
pub fn is_quality(option: &crate::extensions::ExtOption) -> bool {
    option.choices.iter().any(|choice| choice.audio_quality.is_some() || choice.allow_lower_quality)
}

/// The one quality an extension has for a service, if it declares only one.
fn fixed(manifest: &Manifest, service: Option<&str>) -> Option<AudioQuality> {
    let by_service = service.and_then(|service| manifest.quality_by_service.iter().find(|(name, _)| name.eq_ignore_ascii_case(service)));
    by_service.map(|(_, quality)| *quality).or(manifest.audio_quality.filter(|_| !manifest.options.iter().any(is_quality)))
}

/// Whether the extension can bring 24-bit files.
fn reaches_hires(manifest: &Manifest, service: Option<&str>) -> bool {
    let high = |quality: AudioQuality| quality != AudioQuality::Cd;
    match fixed(manifest, service) {
        Some(quality) => high(quality),
        None => manifest.options.iter().flat_map(|option| &option.choices).any(|choice| choice.audio_quality.is_some_and(high)),
    }
}

/// Sets the options in `picks` that ask `manifest` for `goal`, or says that it cannot.
fn plan(manifest: &Manifest, mut picks: Vec<usize>, service: Option<&str>, goal: Option<AudioQuality>) -> Result<Plan, String> {
    let Some(goal) = goal else {
        let (quality, allow_lower) = manifest.requested_audio_quality(&picks, service);
        return Ok(Plan { picks, quality, allow_lower });
    };
    let missing = || {
        let what = if goal == AudioQuality::Cd { "CD" } else { "Hi-Res" };
        format!("{} has no {what} quality for this track. Change the track's quality or use another extension.", manifest.name)
    };
    let quality = Some(goal);
    let allow_lower = goal == AudioQuality::Best;
    if let Some(only) = fixed(manifest, service) {
        let fits = match goal {
            AudioQuality::Best => true,
            AudioQuality::Hires => only != AudioQuality::Cd,
            AudioQuality::Cd => only == AudioQuality::Cd,
        };
        return if fits { Ok(Plan { picks, quality, allow_lower }) } else { Err(missing()) };
    }
    let mut told = false;
    for (index, option) in manifest.options.iter().enumerate() {
        let find = |wanted: AudioQuality| option.choices.iter().position(|choice| choice.audio_quality == Some(wanted));
        if option.choices.iter().any(|choice| choice.audio_quality.is_some()) {
            told = true;
            picks[index] = match goal {
                AudioQuality::Best => find(AudioQuality::Best).or_else(|| find(AudioQuality::Hires)).or_else(|| find(AudioQuality::Cd)),
                AudioQuality::Hires => find(AudioQuality::Hires).or_else(|| find(AudioQuality::Best)),
                AudioQuality::Cd => find(AudioQuality::Cd),
            }
            .ok_or_else(missing)?;
        }
        if option.choices.iter().any(|choice| choice.allow_lower_quality)
            && let Some(at) = option.choices.iter().position(|choice| choice.allow_lower_quality == allow_lower)
        {
            picks[index] = at;
        }
    }
    // An extension that says nothing about quality may bring either; only Hi-Res Only is a demand
    // that its file must meet.
    Ok(Plan { picks, quality: quality.filter(|_| told || goal != AudioQuality::Cd), allow_lower })
}

impl App {
    /// Whether nothing is asked for that a CD-only extension lacks, or this one has more.
    pub(crate) fn quality_favours(&self, item: &Installed, service: Option<&'static Service>) -> bool {
        matches!(self.settings.quality, None | Some(AudioQuality::Cd)) || self.brings_hires(item, service)
    }

    /// Whether the extension can bring 24-bit files now.
    fn brings_hires(&self, item: &Installed, service: Option<&'static Service>) -> bool {
        let id = &item.manifest.id;
        reaches_hires(&item.manifest, service.map(|service| service.name)) && !self.provider_cooling_down(id) && !matches!(self.extension_status.get(id), Some(crate::store::ExtensionStatus::Offline(_)))
    }

    fn quality_plan(&self, manifest: &Manifest, service: Option<&'static Service>, goal: Option<AudioQuality>) -> Result<Plan, String> {
        let picks = manifest.options.iter().map(|option| self.pick_index(&manifest.id, option)).collect();
        plan(manifest, picks, service.map(|service| service.name), goal)
    }

    /// The options for another extension that is to take over a track with a quality of its own.
    pub(crate) fn picks_for_goal(&self, manifest: &Manifest, service: Option<&'static Service>, goal: AudioQuality) -> Option<Vec<usize>> {
        self.quality_plan(manifest, service, Some(goal)).ok().map(|plan| plan.picks)
    }

    /// The extension that gets a link of `host` in the wanted quality: `chosen` where it can, else
    /// another one for the same service.
    fn downloader_for_quality(&self, host: &str, chosen: &Installed, service: Option<&'static Service>, goal: Option<AudioQuality>) -> Result<(Installed, Plan), String> {
        let name = service.map(|service| service.name);
        let own = self.quality_plan(&chosen.manifest, service, goal);
        let wanted = self.settings.preferred.get(&self.service_key(host)) == Some(&chosen.manifest.id);
        // The best there is may be with an extension that nobody chose against.
        let settles = goal == Some(AudioQuality::Best) && !wanted && !reaches_hires(&chosen.manifest, name);
        if own.is_ok() && !settles {
            return own.map(|plan| (chosen.clone(), plan));
        }
        let other = self.candidates_for(host).into_iter()
            .filter(|item| item.manifest.id != chosen.manifest.id && (goal == Some(AudioQuality::Cd) || self.brings_hires(item, service)))
            .find_map(|item| Some((item.clone(), self.quality_plan(&item.manifest, service, goal).ok()?)));
        match other {
            Some(found) => Ok(found),
            None => own.map(|plan| (chosen.clone(), plan)),
        }
    }

    /// Whether a downloader for `host` can bring the wanted quality.
    pub(crate) fn can_bring_quality(&self, host: &str, chosen: &Installed, service: Option<&'static Service>, goal: Option<AudioQuality>) -> bool {
        self.downloader_for_quality(host, chosen, service, goal).is_ok()
    }

    /// Points a job at the wanted quality. One that still looks for its service only notes it.
    pub(crate) fn aim(&self, job: &mut Job, goal: Option<AudioQuality>) -> Result<(), String> {
        if job.extension.manifest.kind == Kind::Downloader {
            let host = url_host(&job.url).unwrap_or_default();
            let (extension, plan) = self.downloader_for_quality(&host, &job.extension, job.service, goal)?;
            if extension.manifest.id != job.extension.manifest.id {
                job.log.push(format!("Using {} for {}", extension.manifest.name, label(goal)));
            }
            job.option_values = option_values(&extension.manifest, &plan.picks);
            job.picks = plan.picks;
            (job.control.quality, job.control.allow_lower_quality) = (plan.quality, plan.allow_lower);
            job.extension = extension;
        }
        job.control.goal = goal;
        Ok(())
    }

    /// The same for a new job, which fails where that is impossible, so its quality can be changed.
    pub(crate) fn aim_or_fail(&self, job: &mut Job, goal: Option<AudioQuality>) {
        if let Err(error) = self.aim(job, goal) {
            job.control.goal = goal;
            job.status = Status::Failed(error);
        }
    }

    /// Sets the quality of downloads that are added from now on.
    pub fn set_quality(&mut self, goal: Option<AudioQuality>) {
        self.settings.quality = goal;
        self.save_settings();
    }

    /// Changes the quality of one track in the queue. A transfer that runs starts over.
    pub fn set_job_quality(&mut self, id: u64, goal: Option<AudioQuality>) {
        match self.change_quality(id, goal) {
            Ok(()) => {}
            Err(error) => self.warn(error),
        }
        self.checkpoint_queue();
        self.pump();
    }

    /// Changes the quality of every track that waits, and says how many could not follow.
    pub fn set_queue_quality(&mut self, goal: Option<AudioQuality>) {
        let ids: Vec<u64> = self.waiting_downloads().map(|job| job.id).collect();
        let failed = ids.iter().filter(|id| self.change_quality(**id, goal).is_err()).count();
        let songs = |count: usize| if count == 1 { "1 song".to_owned() } else { format!("{count} songs") };
        let changed = format!("Set {} to {}.", songs(ids.len() - failed), label(goal));
        if failed == 0 {
            self.success(changed);
        } else {
            self.warn(format!("{changed} {} stayed as before, because no extension for their service has that quality.", songs(failed)));
        }
        self.checkpoint_queue();
        self.pump();
    }

    /// Downloads whose quality can change without stopping anything.
    pub fn waiting_downloads(&self) -> impl Iterator<Item = &Job> {
        self.downloads().filter(|job| {
            matches!(job.status, Status::Queued | Status::Choosing | Status::WaitingRetry) || job.is_running() && !job.cancelling && (job.control.by_name || job.extension.manifest.kind == Kind::Resolver)
        })
    }

    fn change_quality(&mut self, id: u64, goal: Option<AudioQuality>) -> Result<(), String> {
        let Some(index) = self.jobs.iter().position(|job| job.id == id && !job.is_lookup() && !job.cancelling && job.status != Status::Done) else { return Ok(()) };
        if self.jobs[index].control.goal == goal && !matches!(self.jobs[index].status, Status::Failed(_)) {
            return Ok(());
        }
        let running = self.jobs[index].is_running() && self.jobs[index].extension.manifest.kind == Kind::Downloader;
        if running && self.jobs[index].handle.is_none() {
            return Err("This song is already being saved.".into());
        }
        // Taken out while the app is asked about extensions.
        let mut job = self.jobs.remove(index);
        let result = if running {
            // Its extension keeps going until it is stopped, so the options change after that.
            self.downloader_for_quality(&url_host(&job.url).unwrap_or_default(), &job.extension, job.service, goal).map(|_| ())
        } else {
            self.aim(&mut job, goal)
        };
        self.jobs.insert(index, job);
        result?;
        let job = &mut self.jobs[index];
        job.log.push(format!("Quality changed to {}", label(goal)));
        // Who does not have it in one quality may have it in another.
        job.control.lacking.clear();
        if running {
            self.cancel_job(id);
            self.jobs[index].control.restart_as = Some(goal);
        } else if !job.is_running() {
            // What was fetched so far has the old quality.
            job.control.checkpoint = None;
            job.options_need_review = false;
            if matches!(job.status, Status::Failed(_)) {
                self.retry_job(id);
            }
        }
        Ok(())
    }

    /// Queues a transfer again that was stopped to change its quality.
    pub(crate) fn restart_in_quality(&mut self, index: usize) {
        let Some(goal) = self.jobs[index].control.restart_as.take() else { return };
        if self.jobs[index].status != Status::Cancelled {
            return;
        }
        let mut job = self.jobs.remove(index);
        job.control.recovery = None;
        job.control.checkpoint = None;
        reset_job_for_retry(&mut job);
        self.aim_or_fail(&mut job, goal);
        self.jobs.insert(index, job);
    }

    /// Asks for CD quality after an extension had no 24-bit file for a track that takes either.
    pub(crate) fn settle_for_cd(&mut self, index: usize, code: &str) -> bool {
        let job = &self.jobs[index];
        if job.control.goal != Some(AudioQuality::Best) || job.extension.manifest.kind != Kind::Downloader || !matches!(code, "unknown" | "unsupported" | "not_found" | "quality_unavailable") {
            return false;
        }
        let service = job.service.map(|service| service.name);
        if job.extension.manifest.requested_audio_quality(&job.picks, service) != (Some(AudioQuality::Hires), false) {
            return false;
        }
        let Ok(plan) = plan(&job.extension.manifest, job.picks.clone(), service, Some(AudioQuality::Cd)) else { return false };
        let job = &mut self.jobs[index];
        job.log.push(format!("{} had no Hi-Res version; trying CD", job.extension.manifest.name));
        job.option_values = option_values(&job.extension.manifest, &plan.picks);
        job.picks = plan.picks;
        job.control.checkpoint = None;
        job.saved.clear();
        job.fallback_saved.clear();
        job.status = Status::Queued;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::AudioQuality::{Best, Cd, Hires};
    use crate::fixtures::{self, installed};
    use crate::protocol::Failure;
    use crate::runner::{JobEvent, JobHandle};

    const TIDAL: &str = "https://tidal.com/track/1";

    /// The values of the options that ask an extension for a quality.
    fn asks(id: &str, service: &str, goal: AudioQuality) -> Option<(Vec<String>, Option<AudioQuality>, bool)> {
        let manifest = installed(id).manifest;
        let picks = manifest.options.iter().map(crate::extensions::ExtOption::default_index).collect();
        let plan = plan(&manifest, picks, Some(service), Some(goal)).ok()?;
        Some((option_values(&manifest, &plan.picks).into_values().collect(), plan.quality, plan.allow_lower))
    }

    fn some(values: &[&str], quality: Option<AudioQuality>, lower: bool) -> Option<(Vec<String>, Option<AudioQuality>, bool)> {
        Some((values.iter().map(|value| (*value).to_owned()).collect(), quality, lower))
    }

    #[test]
    fn a_quality_becomes_the_options_of_each_extension() {
        // By key: the CD fallback, then the quality.
        assert_eq!(asks("nereus", "Tidal", Best), some(&["cd", "hires"], Some(Best), true));
        assert_eq!(asks("nereus", "Tidal", Hires), some(&["off", "hires"], Some(Hires), false));
        assert_eq!(asks("nereus", "Tidal", Cd), some(&["off", "lossless"], Some(Cd), false));
        assert_eq!(asks("hermes", "Amazon Music", Best), some(&["best"], Some(Best), true));
        assert_eq!(asks("hermes", "Amazon Music", Hires), some(&["best"], Some(Hires), false), "its file is checked");
        assert_eq!(asks("artemis", "Qobuz", Best), some(&["hires"], Some(Best), true));
        // Only CD, only the best of one service, and no word about quality.
        assert_eq!(asks("apollo", "Tidal", Best), some(&[], Some(Best), true));
        assert_eq!(asks("apollo", "Tidal", Hires), None);
        assert_eq!((asks("hera", "Amazon Music", Cd), asks("hera", "Tidal", Cd)), (None, some(&["cd"], Some(Cd), false)));
        assert_eq!((asks("zeus", "Tidal", Hires), asks("zeus", "Tidal", Cd)), (some(&["us"], Some(Hires), false), some(&["us"], None, false)));
    }

    fn added(quality: Option<AudioQuality>, preferred: Option<&str>) -> App {
        let mut app = fixtures::app();
        app.settings.quality = quality;
        if let Some(id) = preferred {
            app.settings.preferred.insert(app.service_key("tidal.com"), id.into());
        }
        app.url = crate::compat::TextEdit::new(TIDAL);
        app.enqueue();
        app
    }

    #[test]
    fn new_downloads_use_the_chosen_quality_and_an_extension_that_has_it() {
        let of = |app: &App| (app.jobs[0].extension.manifest.id.clone(), app.jobs[0].control.quality, app.jobs[0].status.clone());
        assert_eq!(of(&added(None, None)), ("apollo".into(), Some(Cd), Status::Queued), "as before");
        assert_eq!(of(&added(Some(Best), None)), ("nereus".into(), Some(Best), Status::Queued));
        assert_eq!(of(&added(Some(Best), Some("apollo"))), ("apollo".into(), Some(Best), Status::Queued), "the user's own extension stays for what it has");
        assert_eq!(of(&added(Some(Hires), Some("apollo"))), ("nereus".into(), Some(Hires), Status::Queued));
        let mut app = fixtures::app();
        app.installed.retain(|item| item.manifest.id != "nereus");
        app.settings.quality = Some(Hires);
        app.url = crate::compat::TextEdit::new(TIDAL);
        app.enqueue();
        assert!(matches!(&app.jobs[0].status, Status::Failed(error) if error.starts_with("Apollo has no Hi-Res quality")), "{:?}", app.jobs[0].status);
        app.set_job_quality(app.jobs[0].id, Some(Best));
        assert_eq!(app.jobs[0].status, Status::Queued, "another quality starts it");
    }

    #[test]
    fn a_track_that_is_still_looked_up_keeps_its_quality_until_then() {
        let mut app = fixtures::app();
        let id = fixtures::job(&mut app, "odesli", "https://open.spotify.com/track/1", Status::Choosing);
        app.set_job_quality(id, Some(Hires));
        assert_eq!((app.jobs[0].control.goal, app.jobs[0].control.quality), (Some(Hires), None));
        app.jobs[0].links = vec![("Tidal".into(), TIDAL.into())];
        app.jobs[0].choices = app.download_choices(&app.jobs[0].links.clone());
        app.choose(id, 0);
        let job = &app.jobs[0];
        assert_eq!((job.extension.manifest.id.as_str(), job.option_values["quality"].as_str(), job.control.quality), ("nereus", "hires", Some(Hires)));
    }

    #[test]
    fn the_whole_queue_changes_except_what_cannot() {
        let mut app = fixtures::app();
        for (extension, url, status) in [
            ("nereus", TIDAL, Status::Queued),
            ("odesli", "https://open.spotify.com/track/2", Status::Queued),
            ("hades", "https://www.deezer.com/track/3", Status::Queued),
            ("nereus", "https://tidal.com/track/4", Status::Done),
        ] {
            fixtures::job(&mut app, extension, url, status);
        }
        app.set_queue_quality(Some(Hires));
        assert_eq!(app.jobs.iter().map(|job| job.control.goal).collect::<Vec<_>>(), [Some(Hires), Some(Hires), None, None]);
        assert_eq!(app.notice.as_ref().unwrap().message, "Set 2 songs to Hi-Res Only. 1 song stayed as before, because no extension for their service has that quality.");
        app.set_queue_quality(Some(Best));
        assert_eq!(app.jobs[2].control.goal, Some(Best));
        assert_eq!(app.jobs[0].option_values["fallback"], "cd");
    }

    #[test]
    fn a_running_transfer_starts_over_in_the_new_quality() {
        let mut app = fixtures::app();
        let id = fixtures::job(&mut app, "nereus", TIDAL, Status::Running);
        let handle = JobHandle::detached();
        app.jobs[0].handle = Some(handle.clone());
        app.jobs[0].saved = vec!["half.flac".into()];
        app.set_job_quality(id, Some(Hires));
        assert!(handle.is_cancelled() && app.jobs[0].cancelling);
        app.job_event(id, JobEvent::Exit(Ok(1)));
        let job = &app.jobs[0];
        assert_eq!((&job.status, job.control.goal, job.option_values["quality"].as_str()), (&Status::Queued, Some(Hires), "hires"));
        assert!(job.saved.is_empty() && job.control.recovery.is_none());

        // Cancelling it meanwhile wins.
        app.jobs[0].status = Status::Running;
        app.jobs[0].handle = Some(JobHandle::detached());
        app.set_job_quality(id, Some(Cd));
        app.cancel_job(id);
        app.job_event(id, JobEvent::Exit(Ok(1)));
        assert_eq!(app.jobs[0].status, Status::Cancelled);
    }

    #[test]
    fn the_best_available_settles_for_cd_once() {
        let mut app = fixtures::app();
        app.installed.push(installed("artemis"));
        let id = fixtures::job(&mut app, "artemis", "https://open.qobuz.com/track/1", Status::Queued);
        app.settings.preferred.insert(app.service_key("open.qobuz.com"), "artemis".into());
        app.set_job_quality(id, Some(Best));
        assert_eq!(app.jobs[0].option_values["quality"], "hires");
        app.jobs[0].status = Status::Running;
        app.handle_job_failure(0, Failure::new("unknown", "No such format"));
        assert_eq!((&app.jobs[0].status, app.jobs[0].option_values["quality"].as_str(), app.jobs[0].control.goal), (&Status::Queued, "cd", Some(Best)));
        app.jobs[0].status = Status::Running;
        app.handle_job_failure(0, Failure::new("unknown", "No such track"));
        assert!(matches!(app.jobs[0].status, Status::Failed(_)));

        app.set_job_quality(id, Some(Hires));
        app.jobs[0].status = Status::Running;
        app.handle_job_failure(0, Failure::new("unknown", "No such format"));
        assert!(matches!(app.jobs[0].status, Status::Failed(_)), "Hi-Res Only takes nothing less");
    }
}
