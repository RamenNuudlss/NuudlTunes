//! Keeps downloads going by themselves. A song that fails goes on with the next downloader or
//! service that has the same recording in the wanted quality. A server that fails song after song is
//! left alone for a while, and what nothing can bring right now is tried again later. A server that
//! asks for fewer requests gets that: its songs wait as long as it says.

use crate::app::App;
use crate::extensions::{self, Kind};
use crate::jobs::{Job, Status, now, option_values, reset_job_for_retry};
use crate::protocol::Failure;
use crate::services::Service;
use crate::store::Installed;

/// How long a song waits after each round in which nothing brought it, in minutes: three days in all.
const WAITS: [u64; 14] = [2, 5, 15, 30, 60, 60, 120, 120, 240, 360, 480, 720, 1020, 1080];
/// How many rounds a song gets that failed for a reason nobody knows.
const DOUBTFUL_ROUNDS: usize = 2;
/// How many songs in a row a server fails before it counts as down, and for how many minutes it
/// is left alone each time.
const DOWN_AFTER: u8 = 3;
const OUTAGES: [u64; 5] = [5, 10, 20, 40, 60];
/// How long to stay away from a server that asks for it but not for how long, in seconds.
const LIMITS: [u64; 5] = [60, 300, 900, 1800, 3600];
/// How many waiting songs look for another way at once, which keeps long queues quick.
const AT_ONCE: usize = 300;

/// What a failure means for the next try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The server wants fewer requests, for so many seconds if it says.
    Limit(Option<u64>),
    /// The server or the way to it is down.
    Outage,
    /// This one does not have the song, or not like this.
    Lacking,
    Unknown,
    /// No other server would help.
    Local,
}

pub fn trouble(failure: &Failure) -> Trouble {
    let text = failure.message.to_ascii_lowercase();
    match (failure.code.as_str(), http_status(&text)) {
        ("rate_limited", _) | (_, Some(429)) => Trouble::Limit(failure.retry_after),
        ("storage" | "missing_extension", _) => Trouble::Local,
        _ if text.starts_with("could not prepare the download folder") => Trouble::Local,
        ("network" | "timeout" | "service_unavailable", _) | (_, Some(408 | 425 | 500..=599)) => Trouble::Outage,
        ("unknown", None) if OUTAGE_WORDS.iter().any(|words| text.contains(words)) => Trouble::Outage,
        ("unknown", None) => Trouble::Unknown,
        _ if failure.retryable => Trouble::Outage,
        _ => Trouble::Lacking,
    }
}

const OUTAGE_WORDS: [&str; 9] = [
    "bad gateway", "gateway time", "service unavailable", "temporarily unavailable", "timed out", "connection refused", "connection reset", "error sending request",
    "could not connect",
];

/// The number in "HTTP 502 Bad Gateway".
fn http_status(text: &str) -> Option<u16> {
    text.match_indices("http ").find_map(|(at, _)| {
        let digits: String = text[at + 5..].chars().take_while(char::is_ascii_digit).collect();
        (digits.len() == 3).then(|| digits.parse().ok()).flatten()
    })
}

/// An extension, and the service it gets a song from; none while it looks for links.
type Route = (String, &'static str);

fn route(job: &Job) -> Route {
    let service = match job.extension.manifest.kind {
        Kind::Downloader => job.service.map_or("", |service| service.key),
        _ => "",
    };
    (job.extension.manifest.id.clone(), service)
}

fn key((extension, service): &Route) -> String {
    format!("{extension}|{service}")
}

/// A server that fails.
#[derive(Clone, Debug)]
pub struct Outage {
    route: Route,
    pub extension: String,
    pub service: Option<&'static Service>,
    /// The songs it failed in a row.
    failures: u8,
    /// How often it was left alone since it last worked, and until when it is now.
    times: usize,
    pub until: u64,
}

/// The servers that fail now.
#[derive(Default)]
pub struct Outages {
    list: Vec<Outage>,
    /// Changes with what is down, so that a song without another way looks for one only then.
    version: u32,
    /// Whether songs are left that did not look yet.
    unasked: bool,
}

impl Outages {
    fn is_down(&self, extension: &str, service: &str) -> bool {
        let time = now();
        self.list.iter().any(|outage| outage.until > time && outage.route.0 == extension && outage.route.1 == service)
    }

    /// Whether the server a job would go to is down.
    pub(crate) fn hold(&self, job: &Job) -> bool {
        !self.list.is_empty() && !job.is_lookup() && {
            let service = if job.extension.manifest.kind == Kind::Downloader { job.service.map_or("", |service| service.key) } else { "" };
            self.is_down(&job.extension.manifest.id, service)
        }
    }

    pub fn down(&self) -> impl Iterator<Item = &Outage> {
        let time = now();
        self.list.iter().filter(move |outage| outage.until > time)
    }

    fn failed(&mut self, job: &Job) {
        let time = now();
        let route = route(job);
        let at = self.list.iter().position(|outage| outage.route == route).unwrap_or_else(|| {
            let service = job.service.filter(|_| !route.1.is_empty());
            self.list.push(Outage { route, extension: job.extension.manifest.name.clone(), service, failures: 0, times: 0, until: 0 });
            self.list.len() - 1
        });
        let outage = &mut self.list[at];
        outage.failures = outage.failures.saturating_add(1);
        // After a rest, one failure shows that it is still down.
        if outage.until <= time && (outage.failures >= DOWN_AFTER || outage.times > 0) {
            outage.until = time + OUTAGES[outage.times.min(OUTAGES.len() - 1)] * 60;
            outage.times += 1;
            self.version += 1;
        }
    }

    /// Has the server of a job be down, for a picture.
    pub fn show(&mut self, job: &Job) {
        for _ in 0..DOWN_AFTER {
            self.failed(job);
        }
    }

    pub(crate) fn answered(&mut self, job: &Job) {
        let route = route(job);
        let before = self.list.len();
        self.list.retain(|outage| outage.route != route);
        if self.list.len() != before {
            self.version += 1;
        }
    }

    /// Ends the rests that are over, and tells whether any was.
    fn end_due(&mut self, time: u64) -> bool {
        let mut ended = false;
        for outage in self.list.iter_mut().filter(|outage| outage.until > 0 && outage.until <= time) {
            outage.until = 0;
            ended = true;
        }
        self.version += u32::from(ended);
        ended
    }

    pub(crate) fn next_end(&self) -> Option<u64> {
        self.list.iter().map(|outage| outage.until).filter(|until| *until > 0).min()
    }
}

/// Another way to get a song.
struct Way {
    extension: Installed,
    /// Where it downloads from and with which options; none for a look at where else the song is.
    source: Option<(&'static Service, String, Vec<usize>)>,
}

impl App {
    /// Goes on after a failure: elsewhere now, or again later. Returns false if there is nothing
    /// left to try, and the job stays failed.
    pub(crate) fn keep_going(&mut self, index: usize, failure: &Failure) -> bool {
        let trouble = trouble(failure);
        let route = key(&route(&self.jobs[index]));
        let control = &mut self.jobs[index].control;
        if !matches!(trouble, Trouble::Limit(_)) && !control.routes_tried.contains(&route) {
            control.routes_tried.push(route);
        }
        match trouble {
            Trouble::Local => return false,
            Trouble::Limit(asked) => {
                if control.rounds as usize >= WAITS.len() {
                    return false;
                }
                let wait = asked.unwrap_or(LIMITS[usize::from(control.rounds).min(LIMITS.len() - 1)]).max(1);
                control.rounds += 1;
                let id = self.jobs[index].extension.manifest.id.clone();
                let until = now().saturating_add(wait);
                self.provider_cooldowns.entry(id).and_modify(|other| *other = (*other).max(until)).or_insert(until);
                self.wait_until(index, until, &failure.message);
                return true;
            }
            Trouble::Outage => {
                control.outage = true;
                self.outages.failed(&self.jobs[index]);
            }
            Trouble::Unknown => control.doubtful = true,
            Trouble::Lacking => self.outages.answered(&self.jobs[index]),
        }
        if let Some(way) = self.next_way(index, true) {
            self.go(index, way, &failure.message);
            return true;
        }
        self.wait_a_round(index, &failure.message)
    }

    /// Has a song whose extension cannot run go elsewhere, if there is another way.
    pub(crate) fn go_elsewhere(&mut self, index: usize, reason: &str) -> bool {
        if !self.settings.keep_trying || self.jobs[index].is_lookup() {
            return false;
        }
        let route = key(&route(&self.jobs[index]));
        self.jobs[index].control.routes_tried.push(route);
        let way = self.next_way(index, true);
        way.map(|way| self.go(index, way, reason)).is_some()
    }

    /// The best way that was not tried in this round. With `now`, only through servers that are up.
    fn next_way(&self, index: usize, now: bool) -> Option<Way> {
        let job = &self.jobs[index];
        let open = |extension: &Installed, service: &'static str| {
            let id = &extension.manifest.id;
            !job.control.routes_tried.contains(&key(&(id.clone(), service)))
                && !(now && (self.provider_cooling_down(id) || self.outages.is_down(id, service)))
        };
        let downloads = job.extension.manifest.kind == Kind::Downloader;
        let mut sources: Vec<(&'static Service, String)> = Vec::new();
        let mut add = |url: &str| {
            if let Some(service) = extensions::url_host(url).and_then(|host| self.detect_service(&host))
                && !sources.iter().any(|(known, _)| known.key == service.key)
            {
                sources.push((service, url.to_owned()));
            }
        };
        if downloads {
            add(&job.url);
        }
        // Links that may be to different recordings are for the user to tell apart.
        if !job.control.ambiguous {
            for choice in self.download_choices(&job.links) {
                add(&choice.url);
            }
        }
        add(&job.original_url);
        let wanted: Vec<&str> = job.batch_service.map(|service| service.key).into_iter().chain(job.control.destinations.iter().map(String::as_str)).collect();
        // Stable, so the others keep their order: where it is now, then the best extension first.
        sources.sort_by_key(|(service, _)| wanted.iter().position(|key| *key == service.key).unwrap_or(wanted.len()));
        for (service, url) in sources {
            let Some(host) = extensions::url_host(&url) else { continue };
            let chosen = self.selected_for(&host).map(|item| item.manifest.id.clone());
            let mut candidates = self.candidates_for(&host);
            candidates.sort_by_key(|item| Some(&item.manifest.id) != chosen.as_ref());
            for extension in candidates.into_iter().filter(|item| open(item, service.key)) {
                if let Some(picks) = self.picks_like_before(index, extension, service) {
                    return Some(Way { extension: extension.clone(), source: Some((service, url, picks)) });
                }
            }
        }
        // Looks for links once a round, if there are none yet.
        if downloads && (!job.links.is_empty() || job.control.searched) {
            return None;
        }
        let host = extensions::url_host(&job.original_url)?;
        let preferred = self.settings.preferred.get(crate::app::RESOLVER_KEY);
        let mut resolvers = self.resolvers_for(&host);
        resolvers.sort_by_key(|item| Some(&item.manifest.id) != preferred);
        let extension = resolvers.into_iter().find(|item| open(item, ""))?.clone();
        Some(Way { extension, source: None })
    }

    /// The options for `extension` to bring the quality the song was to have.
    fn picks_like_before(&self, index: usize, extension: &Installed, service: &'static Service) -> Option<Vec<usize>> {
        let control = &self.jobs[index].control;
        if control.goal.is_none() && control.quality.is_none() {
            let manifest = &extension.manifest;
            return Some(manifest.options.iter().map(|option| self.pick_index(&manifest.id, option)).collect());
        }
        self.compatible_downloader_picks_for(index, &extension.manifest, Some(service))
    }

    fn go(&mut self, index: usize, way: Way, reason: &str) {
        let job = &mut self.jobs[index];
        let before = match job.service.filter(|_| job.extension.manifest.kind == Kind::Downloader) {
            Some(service) => format!("{} with {}", service.name, job.extension.manifest.name),
            None => job.extension.manifest.name.clone(),
        };
        let reason = reason.trim_end_matches('.');
        match way.source {
            Some((service, url, picks)) => {
                job.log.push(format!("{before}: {reason}. Trying {} with {}.", service.name, way.extension.manifest.name));
                if job.extension.manifest.kind != Kind::Downloader {
                    job.resolved = Some((job.extension.manifest.name.clone(), job.service));
                }
                job.service = Some(service);
                job.url = url;
                job.option_values = option_values(&way.extension.manifest, &picks);
                job.picks = picks;
                job.extension = way.extension;
                if job.control.quality.is_none() && job.control.goal.is_none() {
                    (job.control.quality, job.control.allow_lower_quality) = job.extension.manifest.requested_audio_quality(&job.picks, Some(service.name));
                }
            }
            None => {
                job.log.push(format!("{before}: {reason}. Looking for the song on other services with {}.", way.extension.manifest.name));
                job.control.searched = true;
                job.resolved = None;
                job.url = job.original_url.clone();
                job.picks = way.extension.manifest.options.iter().map(|option| option.default_index()).collect();
                job.option_values = option_values(&way.extension.manifest, &job.picks);
                job.extension = way.extension;
                job.links.clear();
                let service = extensions::url_host(&job.url).and_then(|host| self.detect_service(&host));
                self.jobs[index].service = service;
            }
        }
        let job = &mut self.jobs[index];
        clear_transfer(job);
        job.control.retry_at = None;
        job.status = Status::Queued;
    }

    /// Puts a song off until everything may be tried again, for longer each time.
    fn wait_a_round(&mut self, index: usize, reason: &str) -> bool {
        let control = &mut self.jobs[index].control;
        let rounds = if control.outage { WAITS.len() } else if control.doubtful { DOUBTFUL_ROUNDS } else { 0 };
        let Some(wait) = WAITS[..rounds].get(usize::from(control.rounds)) else { return false };
        control.rounds += 1;
        (control.outage, control.doubtful, control.searched) = (false, false, false);
        control.routes_tried.clear();
        // Begins again with the way the user would have it.
        if let Some(way) = self.next_way(index, false) {
            self.go(index, way, reason);
        }
        self.wait_until(index, now() + wait * 60, reason);
        true
    }

    fn wait_until(&mut self, index: usize, until: u64, reason: &str) {
        let job = &mut self.jobs[index];
        clear_transfer(job);
        job.log.push(format!("{} Trying again in {}.", sentence(reason), span(until.saturating_sub(now()))));
        job.control.retry_at = Some(until);
        job.status = Status::WaitingRetry;
    }

    /// Picks a service for resolved links by itself, where the user left that to the app or the
    /// song is on its way past servers that failed. True if the choice is made.
    pub(crate) fn choose_by_itself(&mut self, index: usize) -> bool {
        let control = &self.jobs[index].control;
        let may = self.jobs[index].batch_service.is_some() || !control.destinations.is_empty() || !control.routes_tried.is_empty();
        if !self.settings.keep_trying || control.ambiguous || !may {
            return false;
        }
        if let Some(way) = self.next_way(index, true).filter(|way| way.source.is_some()) {
            self.jobs[index].choices.clear();
            self.go(index, way, "found the song");
            return true;
        }
        // Where it is to be had there is a server down, or one that failed just now.
        self.jobs[index].control.outage |= self.next_way(index, false).is_some_and(|way| way.source.is_some());
        self.jobs[index].control.outage && self.wait_a_round(index, "no server that has the song is answering")
    }

    /// Finds another way for a song whose server is down. True if one was found.
    pub(crate) fn steer(&mut self) -> bool {
        self.outages.unasked = false;
        if !self.settings.keep_trying || self.outages.down().next().is_none() {
            return false;
        }
        let version = self.outages.version;
        let mut asked = 0;
        for index in 0..self.jobs.len() {
            let job = &self.jobs[index];
            if job.status != Status::Queued || job.steered == version || !self.outages.hold(job) {
                continue;
            }
            if asked == AT_ONCE {
                self.outages.unasked = true;
                return false;
            }
            asked += 1;
            if let Some(way) = self.next_way(index, true) {
                self.go(index, way, "is not answering");
                return true;
            }
            self.jobs[index].steered = version;
        }
        false
    }

    /// Whether songs are left that could look for another way right now.
    pub(crate) fn may_steer(&self) -> bool {
        self.outages.unasked
    }

    /// Ends what is over. Returns whether songs may start again.
    pub(crate) fn end_outages(&mut self, time: u64) -> bool {
        self.outages.end_due(time)
    }

    /// How many songs wait for a server, and when the next one is tried again.
    pub fn waiting_for_servers(&self) -> (usize, Option<u64>) {
        let mut songs = 0;
        let mut next = self.outages.next_end();
        for job in self.downloads() {
            match job.status {
                Status::Queued if self.outages.hold(job) => songs += 1,
                Status::WaitingRetry => {
                    songs += 1;
                    next = next.into_iter().chain(job.control.retry_at).min();
                }
                _ => {}
            }
        }
        (songs, next)
    }

    /// Tries everything again that waits for a server, except where that asked for the wait.
    pub fn try_now(&mut self) {
        self.outages.list.clear();
        self.outages.version += 1;
        for job in self.jobs.iter_mut().filter(|job| job.status == Status::WaitingRetry) {
            if !job.control.failure.as_ref().is_some_and(|failure| matches!(trouble(failure), Trouble::Limit(_))) {
                job.status = Status::Queued;
                job.control.retry_at = None;
            }
        }
        self.pump();
    }

    /// Queues songs again that failed because a server was down, as before this kept trying.
    pub(crate) fn pick_up_failures(&mut self) {
        for job in &mut self.jobs {
            let outage = matches!(job.status, Status::Failed(_)) && job.control.failure.as_ref().is_some_and(|failure| matches!(trouble(failure), Trouble::Outage | Trouble::Limit(_)));
            if outage && !job.is_lookup() && job.control.recovery.is_none() && job.control.rounds == 0 && !job.options_need_review {
                reset_job_for_retry(job);
            }
        }
    }

    /// Goes on after a finished file turned out not to be the song that was asked for.
    pub(crate) fn replace_bad_file(&mut self, index: usize, failure: &Failure) -> bool {
        if !self.settings.keep_trying || !matches!(failure.code.as_str(), "recording_mismatch" | "quality_unavailable" | "invalid_output") {
            return false;
        }
        let kept = self.jobs[index].control.recovery.take();
        if !self.keep_going(index, failure) {
            // The last one stays, for the user to look at.
            self.jobs[index].control.recovery = kept;
            return false;
        }
        let own = |folder: &std::path::PathBuf| folder.file_name().is_some_and(|name| name.to_string_lossy().starts_with(crate::output::STAGING));
        if let Some(folder) = kept.and_then(|kept| kept.directory).filter(own) {
            self.background_opt(move || {
                let _ = std::fs::remove_dir_all(folder);
                None
            });
        }
        true
    }
}

fn clear_transfer(job: &mut Job) {
    job.control.checkpoint = None;
    job.saved.clear();
    job.fallback_saved.clear();
    job.staging = None;
    job.progress = None;
    job.stage = None;
    job.quality = None;
}

fn sentence(text: &str) -> String {
    format!("{}.", text.trim_end_matches('.'))
}

/// "45 seconds", "12 minutes" or "2 hours", as short as fits a list.
pub fn span(seconds: u64) -> String {
    match seconds {
        0..=89 => format!("{seconds} s"),
        90..=5399 => format!("{} min", seconds.div_ceil(60)),
        _ => format!("{} h", (seconds + 1800) / 3600),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::AudioQuality;
    use crate::fixtures::{self, job};
    use std::collections::BTreeMap;

    const GATEWAY: &str = "Audio asset failed (HTTP 502 Bad Gateway)";

    fn failure(message: &str) -> Failure {
        Failure::new("unknown", message)
    }

    fn app() -> App {
        let mut app = fixtures::app();
        app.settings.keep_trying = true;
        app
    }

    /// Songs from Spotify, which Odesli found on Tidal, Qobuz and Deezer, and which are on Tidal now.
    fn songs(app: &mut App, count: u64) {
        let tidal = crate::services::by_name("tidal").unwrap();
        for n in 0..count {
            job(app, "nereus", &format!("https://tidal.com/track/{n}"), Status::Queued);
            let job = app.jobs.last_mut().unwrap();
            job.original_url = format!("https://open.spotify.com/track/{n}");
            job.service = Some(tidal);
            job.batch_service = Some(tidal);
            job.control.goal = Some(AudioQuality::Cd);
            job.links = [("Tidal", "https://tidal.com/track/"), ("Qobuz", "https://open.qobuz.com/track/"), ("Deezer", "https://www.deezer.com/track/")]
                .map(|(service, url)| (service.to_owned(), format!("{url}{n}"))).into();
        }
    }

    fn fail(app: &mut App, index: usize, failure: Failure) {
        app.jobs[index].status = Status::Running;
        crate::workflow::begin_attempt(&mut app.jobs[index]);
        app.handle_job_failure(index, failure);
    }

    /// Lets time go by.
    fn pass(app: &mut App, seconds: u64) {
        for outage in &mut app.outages.list {
            outage.until = outage.until.saturating_sub(seconds).max(u64::from(outage.until > 0));
        }
        for until in app.provider_cooldowns.values_mut() {
            *until -= seconds;
        }
        for job in &mut app.jobs {
            job.control.retry_at = job.control.retry_at.map(|at| at - seconds);
        }
        app.promote_due_retries(now());
    }

    /// Runs whatever may start until nothing does. `answer` stands for the servers. Returns how
    /// often each was asked.
    fn run(app: &mut App, asked: &mut BTreeMap<String, usize>, answer: impl Fn(&str, u64) -> Option<Failure>) {
        loop {
            let Some(index) = app.next_startable() else {
                if app.steer() {
                    continue;
                }
                return;
            };
            app.jobs[index].status = Status::Running;
            crate::workflow::begin_attempt(&mut app.jobs[index]);
            let route = key(&route(&app.jobs[index]));
            *asked.entry(route.clone()).or_default() += 1;
            match answer(&route, app.jobs[index].id) {
                Some(failure) => app.handle_job_failure(index, failure),
                None => {
                    app.jobs[index].status = Status::Done;
                    app.outages.answered(&app.jobs[index].clone_route());
                }
            }
        }
    }

    impl Job {
        /// A job on the same server, to tell it apart from the one in the queue.
        fn clone_route(&self) -> Job {
            let mut other = Job::queued(self.id, self.url.clone(), self.service, self.extension.clone(), self.picks.clone(), &crate::store::Settings::default());
            other.service = self.service;
            other
        }
    }

    fn count(app: &App, status: &Status) -> usize {
        app.jobs.iter().filter(|job| job.status == *status).count()
    }

    #[test]
    fn failures_are_told_apart() {
        for (code, message, expected) in [
            ("unknown", GATEWAY, Trouble::Outage),
            ("unknown", "HTTP 503", Trouble::Outage),
            ("network", "Disconnected", Trouble::Outage),
            ("unknown", "The request timed out", Trouble::Outage),
            ("unknown", "Too many requests (HTTP 429)", Trouble::Limit(None)),
            ("rate_limited", "Wait", Trouble::Limit(None)),
            ("not_found", "Track unavailable", Trouble::Lacking),
            ("unknown", "Asset failed (HTTP 404 Not Found)", Trouble::Lacking),
            ("authentication", "Sign in required", Trouble::Lacking),
            ("unknown", "Something went wrong", Trouble::Unknown),
            ("storage", "The disk is full", Trouble::Local),
            ("unknown", "Could not prepare the download folder: denied", Trouble::Local),
        ] {
            assert_eq!(trouble(&Failure::new(code, message)), expected, "{message}");
        }
    }

    #[test]
    fn a_song_goes_on_with_the_next_downloader_then_service_in_the_same_quality() {
        let mut app = app();
        songs(&mut app, 1);
        fail(&mut app, 0, failure(GATEWAY));
        let on = |app: &App| (app.jobs[0].extension.manifest.id.clone(), app.jobs[0].service.unwrap().key);
        assert_eq!(on(&app), ("apollo".into(), "tidal"));
        fail(&mut app, 0, failure(GATEWAY));
        let job = &app.jobs[0];
        assert_eq!(job.status, Status::Queued);
        assert_ne!(job.service.unwrap().key, "tidal");
        assert_eq!(job.control.goal, Some(AudioQuality::Cd));
        assert!(job.log.iter().any(|line| line.contains("502") && line.contains("Trying")), "{:?}", job.log);
        assert!(job.url.contains("qobuz.com") || job.url.contains("deezer.com"));
    }

    #[test]
    fn what_nothing_brings_now_waits_for_longer_each_time_and_starts_with_the_first_choice() {
        let mut app = app();
        songs(&mut app, 1);
        let mut waits = Vec::new();
        for _ in 0..4 {
            let mut asked = BTreeMap::new();
            run(&mut app, &mut asked, |_, _| Some(failure(GATEWAY)));
            assert_eq!(app.jobs[0].status, Status::WaitingRetry);
            assert_eq!(app.jobs[0].service.unwrap().key, "tidal");
            let wait = app.jobs[0].control.retry_at.unwrap() - now();
            waits.push(wait.div_ceil(60));
            // The rests of the servers are over by then.
            pass(&mut app, 4000);
        }
        assert_eq!(waits, [2, 5, 15, 30]);
    }

    #[test]
    fn a_server_that_is_down_is_not_asked_for_every_song() {
        let mut app = app();
        songs(&mut app, 100);
        let mut asked = BTreeMap::new();
        run(&mut app, &mut asked, |route, _| route.contains("tidal").then(|| failure(GATEWAY)));
        assert_eq!(count(&app, &Status::Done), 100, "all came from elsewhere");
        assert_eq!(asked["nereus|tidal"], usize::from(DOWN_AFTER), "{asked:?}");
        assert!(app.outages.down().next().is_some());
    }

    #[test]
    fn songs_wait_out_a_night_in_which_nothing_works() {
        let mut app = app();
        songs(&mut app, 60);
        let mut asked = BTreeMap::new();
        for _ in 0..8 * 60 {
            run(&mut app, &mut asked, |_, _| Some(failure(GATEWAY)));
            pass(&mut app, 60);
        }
        assert!(!app.jobs.iter().any(|job| matches!(job.status, Status::Failed(_))), "nothing needs the user");
        assert_eq!(count(&app, &Status::Done), 0);
        assert!(asked.values().all(|times| *times < 60), "the servers are left alone: {asked:?}");
        for _ in 0..12 * 60 {
            run(&mut app, &mut asked, |_, _| None);
            pass(&mut app, 60);
        }
        assert_eq!(count(&app, &Status::Done), 60);
    }

    #[test]
    fn a_limit_is_kept_and_not_dodged() {
        let mut app = app();
        songs(&mut app, 5);
        let mut limit = Failure::new("rate_limited", "Slow down");
        limit.retry_after = Some(300);
        fail(&mut app, 0, limit);
        assert_eq!(app.jobs[0].status, Status::WaitingRetry);
        assert_eq!(app.jobs[0].service.unwrap().key, "tidal");
        assert!(app.next_startable().is_none() && !app.steer(), "the other songs for it wait too");
        app.try_now();
        assert_eq!(app.jobs[0].status, Status::WaitingRetry, "nor does the button skip it");
        pass(&mut app, 301);
        assert_eq!(app.jobs[0].status, Status::Queued);
        assert!(app.next_startable().is_some());
    }

    #[test]
    fn a_song_nobody_has_fails_for_good() {
        let mut app = app();
        songs(&mut app, 1);
        let mut asked = BTreeMap::new();
        run(&mut app, &mut asked, |_, _| Some(Failure::new("not_found", "Not here")));
        assert!(matches!(app.jobs[0].status, Status::Failed(_)));
        assert!(asked.len() >= 3 && asked.values().all(|times| *times == 1), "each was asked once: {asked:?}");
    }

    #[test]
    fn reasons_nobody_knows_are_not_repeated_for_days() {
        let mut app = app();
        songs(&mut app, 1);
        let mut asked = BTreeMap::new();
        for _ in 0..200 {
            run(&mut app, &mut asked, |_, _| Some(failure("Something went wrong")));
            pass(&mut app, 60);
        }
        assert!(matches!(app.jobs[0].status, Status::Failed(_)));
        assert_eq!(asked["nereus|tidal"], 1 + DOUBTFUL_ROUNDS);
    }

    #[test]
    fn local_problems_stop_at_once() {
        let mut app = app();
        songs(&mut app, 1);
        fail(&mut app, 0, Failure::new("storage", "The disk is full"));
        assert!(matches!(app.jobs[0].status, Status::Failed(_)));
    }

    #[test]
    fn links_that_may_be_to_other_recordings_are_not_followed() {
        let mut app = app();
        songs(&mut app, 1);
        app.jobs[0].control.ambiguous = true;
        fail(&mut app, 0, failure(GATEWAY));
        fail(&mut app, 0, failure(GATEWAY));
        assert_eq!(app.jobs[0].status, Status::WaitingRetry);
        assert_eq!(app.jobs[0].service.unwrap().key, "tidal");
    }

    #[test]
    fn a_link_without_others_is_looked_up_and_comes_back_to_its_own_service() {
        let mut app = app();
        job(&mut app, "nereus", "https://tidal.com/track/1", Status::Queued);
        app.jobs[0].links.clear();
        fail(&mut app, 0, failure(GATEWAY));
        fail(&mut app, 0, failure(GATEWAY));
        assert_eq!((app.jobs[0].extension.manifest.kind, &app.jobs[0].status), (Kind::Resolver, &Status::Queued));
        assert_eq!(app.jobs[0].url, "https://tidal.com/track/1");
        fail(&mut app, 0, Failure::new("no_usable_links", "Found on no other service"));
        assert_eq!(app.jobs[0].status, Status::WaitingRetry);
        assert_eq!((app.jobs[0].extension.manifest.kind, app.jobs[0].service.unwrap().key), (Kind::Downloader, "tidal"));
    }

    #[test]
    fn links_found_on_the_way_are_chosen_from_without_asking() {
        let mut app = app();
        job(&mut app, "nereus", "https://tidal.com/track/1", Status::Queued);
        app.jobs[0].links.clear();
        fail(&mut app, 0, failure(GATEWAY));
        fail(&mut app, 0, failure(GATEWAY));
        app.jobs[0].links = vec![("Tidal".into(), "https://tidal.com/track/1".into()), ("Deezer".into(), "https://www.deezer.com/track/2".into())];
        app.jobs[0].status = Status::Choosing;
        assert!(app.choose_by_itself(0));
        assert_eq!(app.jobs[0].service.unwrap().key, "deezer");
        assert_eq!(app.jobs[0].status, Status::Queued);
    }

    /// A file is checked against the recording either way, but one without the number of it passes.
    #[test]
    fn the_first_choice_after_resolving_is_as_without_this() {
        let resolved = |keep_trying: bool| {
            let mut app = app();
            app.settings.keep_trying = keep_trying;
            app.settings.destination_services = vec!["deezer".into(), "tidal".into()];
            app.url = crate::compat::TextEdit::new("https://open.spotify.com/track/a");
            app.enqueue();
            let id = app.jobs[0].id;
            app.jobs[0].status = Status::Running;
            app.jobs[0].handle = Some(crate::runner::JobHandle::detached());
            for line in [
                r#"@flacora {"event":"recording","isrc":"USAAA2500001","duration_ms":200000}"#,
                r#"@flacora {"event":"links","links":{"Tidal":"https://tidal.com/track/1","Deezer":"https://www.deezer.com/track/2"}}"#,
            ] {
                app.job_event(id, crate::runner::JobEvent::Line(line.into()));
            }
            app.job_event(id, crate::runner::JobEvent::Exit(Ok(0)));
            let job = &app.jobs[0];
            (job.status.clone(), job.service.map(|service| service.key), job.url.clone(), job.extension.manifest.id.clone(), job.option_values.clone(), job.resolved.clone(), job.control.recording.clone())
        };
        assert_eq!(resolved(true), resolved(false));
        assert_eq!(resolved(true).1, Some("deezer"));
    }

    #[test]
    fn asking_each_time_still_asks() {
        let mut app = app();
        fixtures::choose(&mut app);
        app.settings.keep_trying = true;
        app.jobs[0].batch_service = None;
        app.jobs[0].control.destinations.clear();
        app.jobs[0].status = Status::Choosing;
        assert!(!app.choose_by_itself(0));
        assert_eq!(app.jobs[0].status, Status::Choosing);
    }

    #[test]
    fn earlier_failures_of_a_server_are_picked_up_and_others_are_not() {
        let mut app = app();
        songs(&mut app, 3);
        for (job, failure) in app.jobs.iter_mut().zip([failure(GATEWAY), Failure::new("not_found", "Not here"), Failure::new("storage", "The disk is full")]) {
            job.status = Status::Failed(failure.message.clone());
            job.control.failure = Some(failure);
        }
        app.pick_up_failures();
        assert_eq!(app.jobs[0].status, Status::Queued);
        assert_eq!(count(&app, &Status::Queued), 1);
        // One that was given up after three days stays.
        app.jobs[0].status = Status::Failed(GATEWAY.into());
        app.jobs[0].control.failure = Some(failure(GATEWAY));
        app.jobs[0].control.rounds = 14;
        app.pick_up_failures();
        assert!(matches!(app.jobs[0].status, Status::Failed(_)));
    }

    #[test]
    fn a_long_queue_finds_other_ways_in_parts() {
        let mut app = app();
        app.installed.retain(|item| item.manifest.id == "nereus");
        songs(&mut app, 2 * AT_ONCE as u64);
        for job in &mut app.jobs {
            job.links.clear();
            job.control.searched = true;
        }
        let sample = app.jobs[0].clone_route();
        app.outages.show(&sample);
        assert!(!app.steer() && app.may_steer());
        assert!(!app.steer() && !app.may_steer(), "all have looked");
        assert_eq!(app.waiting_for_servers().0, 2 * AT_ONCE);
    }

    #[test]
    fn times_are_short() {
        assert_eq!([45, 280, 5400, 14_400].map(span), ["45 s", "5 min", "2 h", "4 h"]);
    }

    /// The whole way, with extensions that run: Tidal's servers answer 502 and Qobuz delivers.
    #[cfg(unix)]
    #[test]
    fn files_arrive_from_another_service_while_a_server_is_down() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let audio = concat!(env!("CARGO_MANIFEST_DIR"), "/src/fixtures/tone-1s.flac");
        let script = format!(
            "#!/bin/sh\nfor word in \"$@\"; do case \"$word\" in https://*) url=$word;; {}/*) out=$word;; esac; done\n\
             case \"$url\" in *tidal*) echo '@flacora {{\"event\":\"error\",\"message\":\"{GATEWAY}\"}}'; exit 1;; esac\n\
             name=$(basename \"$url\"); cp '{audio}' \"$out/$name.flac\"\n\
             echo \"@flacora {{\\\"event\\\":\\\"saved\\\",\\\"path\\\":\\\"$out/$name.flac\\\"}}\"\n",
            temp.path().display()
        );
        let mut app = app();
        app.paths.root = temp.path().join("data");
        app.settings.output = temp.path().join("Music");
        app.settings.max_concurrent_jobs = 2;
        app.history.clear();
        app.library_files.clear();
        app.link = Some(crate::app::Link::new(std::sync::Arc::new(|| {})));
        for extension in &mut app.installed {
            extension.dir = app.paths.root.join(&extension.manifest.id);
            std::fs::create_dir_all(&extension.dir).unwrap();
            let program = extension.dir.join("run.sh");
            std::fs::write(&program, &script).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            extension.manifest.executable.insert(extensions::platform().into(), "run.sh".into());
        }
        app.restore_queue(crate::queue::load(&app.paths).unwrap());
        songs(&mut app, 12);
        for job in &mut app.jobs {
            job.output = app.settings.output.clone();
        }
        app.pump();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let mut tx = crate::compat::Tx::new();
        while !app.jobs.iter().all(Job::is_finished) {
            assert!(std::time::Instant::now() < end, "{:?}", app.jobs.iter().map(|job| (&job.status, &job.log)).collect::<Vec<_>>());
            app.drain_with(10.0, &mut tx);
            app.poll_workflow(10.0, &mut tx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(count(&app, &Status::Done), 12, "{:?}", app.jobs.iter().map(|job| (&job.status, &job.log)).collect::<Vec<_>>());
        let files = std::fs::read_dir(&app.settings.output).unwrap().flatten().filter(|file| file.path().extension().is_some_and(|end| end == "flac")).count();
        assert_eq!(files, 12);
        let failed = app.jobs.iter().flat_map(|job| &job.control.attempts).filter(|attempt| attempt.result == "failed").count();
        assert!(failed <= 2 * (usize::from(DOWN_AFTER) + 1), "the server was left alone: {failed}");
        assert!(app.history.iter().all(|entry| entry.service != "Tidal"));
    }
}
