//! Keeps downloads going by themselves. A song that fails goes on with the next downloader or
//! service that has the same recording in the wanted quality; if no links to others are known, it is
//! looked up with the resolvers, and then by its name in the catalogs. A server that fails song
//! after song is left alone for a while, one that asks for a break for as long as it says, and what
//! nothing can bring right now is tried again later.

use crate::app::{App, Msg};
use crate::catalog::{Item, ResultPage, csv::Song};
use crate::extensions::{self, Kind};
use crate::jobs::{Job, Status, now, option_values, reset_job_for_retry};
use crate::protocol::Failure;
use crate::runner::JobEvent;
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
/// How long to stay away from a server that asks for it but not for how long, in seconds, for
/// longer each time in a row; and from one whose limit is for the day.
const LIMITS: [u64; 8] = [60, 300, 900, 1800, 3600, 7200, 14_400, 21_600];
const DAILY: u64 = 6 * 3600;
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
    let says = |words: &[&str]| words.iter().any(|words| text.contains(words));
    match (failure.code.as_str(), http_status(&text)) {
        ("rate_limited", _) | (_, Some(429)) => Trouble::Limit(failure.retry_after.or_else(|| break_asked(&text))),
        ("storage" | "missing_extension", _) => Trouble::Local,
        _ if text.starts_with("could not prepare the download folder") => Trouble::Local,
        _ if break_asked(&text).is_some() => Trouble::Limit(break_asked(&text)),
        ("network" | "timeout" | "service_unavailable", _) | (_, Some(408 | 425 | 500..=599)) => Trouble::Outage,
        ("unknown", None) if says(&LIMIT_WORDS) => Trouble::Limit(None),
        ("unknown", None) if says(&OUTAGE_WORDS) => Trouble::Outage,
        ("unknown", None) if says(&LACKING_WORDS) => Trouble::Lacking,
        ("unknown", None) => Trouble::Unknown,
        _ if failure.retryable => Trouble::Outage,
        _ => Trouble::Lacking,
    }
}

const LIMIT_WORDS: [&str; 5] = ["too many requests", "rate limit", "daily limit", "limit reached", "quota"];
const OUTAGE_WORDS: [&str; 9] = [
    "bad gateway", "gateway time", "service unavailable", "temporarily unavailable", "timed out", "connection refused", "connection reset", "error sending request",
    "could not connect",
];
const LACKING_WORDS: [&str; 6] = ["on no other service", "not found", "not_found", "not available", "no results", "no matches"];

/// The seconds in "Try again in 24 hours".
fn break_asked(text: &str) -> Option<u64> {
    let (_, rest) = text.split_once("again in ").or_else(|| text.split_once("again after "))?;
    let mut words = rest.split([' ', '.', ',']).filter(|word| !word.is_empty());
    let number = match words.next()? {
        "a" | "an" | "one" => 1,
        digits => digits.parse::<u64>().ok()?,
    };
    let unit = match words.next()?.trim_end_matches('s') {
        "second" | "sec" => 1,
        "minute" | "min" => 60,
        "hour" | "hr" => 3600,
        "day" => 86_400,
        _ => return None,
    };
    Some(number.saturating_mul(unit).min(7 * 86_400))
}

/// The number in "HTTP 502 Bad Gateway".
fn http_status(text: &str) -> Option<u16> {
    text.match_indices("http ").find_map(|(at, _)| {
        let digits: String = text[at + 5..].chars().take_while(char::is_ascii_digit).collect();
        (digits.len() == 3).then(|| digits.parse().ok()).flatten()
    })
}

/// An extension, and the service it gets a song from; none while it looks for links, and [`NAME`]
/// while it searches a catalog.
type Route = (String, &'static str);

const NAME: &str = "name";

fn route(job: &Job) -> Route {
    (job.extension.manifest.id.clone(), goal(job))
}

fn goal(job: &Job) -> &'static str {
    match job.extension.manifest.kind {
        _ if job.control.by_name => NAME,
        Kind::Downloader => job.service.map_or("", |service| service.key),
        _ => "",
    }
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
    /// How often in a row an extension asked for a break without saying for how long.
    limits: std::collections::BTreeMap<String, usize>,
}

impl Outages {
    fn is_down(&self, extension: &str, service: &str, at: u64) -> bool {
        self.list.iter().any(|outage| outage.until > at && outage.route.0 == extension && outage.route.1 == service)
    }

    /// Whether the server a job would go to is down.
    pub(crate) fn hold(&self, job: &Job) -> bool {
        !self.list.is_empty() && !job.is_lookup() && self.is_down(&job.extension.manifest.id, goal(job), now())
    }

    pub fn down(&self) -> impl Iterator<Item = &Outage> {
        let time = now();
        self.list.iter().filter(move |outage| outage.until > time)
    }

    fn failed(&mut self, job: &Job) {
        let time = now();
        let route = route(job);
        let at = self.list.iter().position(|outage| outage.route == route).unwrap_or_else(|| {
            let service = job.service.filter(|service| route.1 == service.key);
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
        self.limits.remove(&route.0);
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
    step: Step,
}

enum Step {
    /// Downloads it from there, with these options.
    Download(&'static Service, String, Vec<usize>),
    /// Finds out where else it is.
    Links,
    /// Searches the catalog of a service for it.
    Name,
}

/// A search for a song by its name, which a job waits for.
pub(crate) struct NameSearch {
    job: u64,
    catalog: String,
    page: Option<ResultPage>,
    error: Option<String>,
}

impl App {
    /// Goes on after a failure: elsewhere now, or again later. Returns false if there is nothing
    /// left to try, and the job stays failed.
    pub(crate) fn keep_going(&mut self, index: usize, failure: &Failure) -> bool {
        let trouble = trouble(failure);
        let route = key(&route(&self.jobs[index]));
        let control = &mut self.jobs[index].control;
        match trouble {
            Trouble::Local => {
                control.given_up = true;
                return false;
            }
            Trouble::Limit(asked) => {
                let id = self.jobs[index].extension.manifest.id.clone();
                let daily = failure.message.to_ascii_lowercase().contains("daily").then_some(DAILY);
                let wait = asked.or(daily).unwrap_or_else(|| {
                    let times = self.outages.limits.entry(id.clone()).or_default();
                    // Several at once ask for the same break.
                    if !self.provider_cooldowns.get(&id).is_some_and(|until| *until > now()) {
                        *times += 1;
                    }
                    LIMITS[(*times).clamp(1, LIMITS.len()) - 1]
                });
                let until = now().saturating_add(wait.max(1));
                self.provider_cooldowns.entry(id).and_modify(|other| *other = (*other).max(until)).or_insert(until);
                self.outages.version += 1;
            }
            Trouble::Outage => {
                control.outage = true;
                control.routes_tried.push(route);
                self.outages.failed(&self.jobs[index]);
            }
            Trouble::Unknown => {
                control.doubtful = true;
                control.routes_tried.push(route);
            }
            Trouble::Lacking => {
                control.lacking.push(route);
                self.outages.answered(&self.jobs[index]);
            }
        }
        if let Some(way) = self.next_way(index, Some(now())) {
            self.go(index, way, &failure.message);
            return true;
        }
        if self.wait(index, &failure.message) {
            return true;
        }
        self.jobs[index].control.given_up = true;
        self.tell_all(index);
        false
    }

    /// Has a song whose extension cannot run go elsewhere, if there is another way.
    pub(crate) fn go_elsewhere(&mut self, index: usize, reason: &str) -> bool {
        if !self.settings.keep_trying || self.jobs[index].is_lookup() {
            return false;
        }
        let route = key(&route(&self.jobs[index]));
        self.jobs[index].control.routes_tried.push(route);
        let way = self.next_way(index, Some(now()));
        way.map(|way| self.go(index, way, reason)).is_some()
    }

    /// Whether a server is left alone at a time, because it is down or asked for it.
    fn resting(&self, extension: &str, goal: &str, at: u64) -> bool {
        self.provider_cooldowns.get(extension).is_some_and(|until| *until > at) || self.outages.is_down(extension, goal, at)
    }

    fn held(&self, job: &Job) -> bool {
        self.resting(&job.extension.manifest.id, goal(job), now())
    }

    /// The best way that was not tried in this round, `at` a time only through servers that are not
    /// left alone then.
    fn next_way(&self, index: usize, at: Option<u64>) -> Option<Way> {
        let job = &self.jobs[index];
        let open = |extension: &Installed, goal: &'static str| {
            let route = key(&(extension.manifest.id.clone(), goal));
            !job.control.routes_tried.contains(&route) && !job.control.lacking.contains(&route) && !at.is_some_and(|at| self.resting(&extension.manifest.id, goal, at))
        };
        let mut sources: Vec<(&'static Service, String)> = Vec::new();
        let mut add = |url: &str| {
            if let Some(service) = extensions::url_host(url).and_then(|host| self.detect_service(&host))
                && !sources.iter().any(|(known, _)| known.key == service.key)
            {
                sources.push((service, url.to_owned()));
            }
        };
        if job.extension.manifest.kind == Kind::Downloader {
            add(&job.url);
        }
        // Links that may be to different recordings are for the user to tell apart.
        if !job.control.ambiguous {
            for choice in self.download_choices(&job.links) {
                add(&choice.url);
            }
        }
        add(&job.original_url);
        // Stable, so the others keep their order: where it is now, then the best extension first.
        let wanted = wanted(job);
        let rank = |service: &Service| wanted.iter().position(|key| *key == service.key).unwrap_or(wanted.len());
        sources.sort_by_key(|(service, _)| rank(service));
        for (service, url) in &sources {
            if let Some((extension, picks)) = self.downloader(index, service, url, |item| open(item, service.key)) {
                return Some(Way { extension, step: Step::Download(service, url.clone(), picks) });
            }
        }
        if job.links.is_empty() {
            let host = extensions::url_host(&job.original_url)?;
            let preferred = self.settings.preferred.get(crate::app::RESOLVER_KEY);
            let mut resolvers = self.resolvers_for(&host);
            resolvers.sort_by_key(|item| Some(&item.manifest.id) != preferred);
            if let Some(extension) = resolvers.into_iter().find(|item| open(item, "")) {
                return Some(Way { extension: extension.clone(), step: Step::Links });
            }
        }
        // Where no link leads: by its name, in the catalogs of services it could come from.
        if job.control.ambiguous || job.title.as_deref().is_none_or(str::is_empty) || job.artist.as_deref().is_none_or(str::is_empty) {
            return None;
        }
        let mut catalogs: Vec<_> = self.catalog_providers().filter_map(|item| {
            let service = self.detect_service(item.manifest.hosts.first()?)?;
            (item.executable().is_some() && !sources.iter().any(|(known, _)| known.key == service.key)).then_some((service, item))
        }).collect();
        catalogs.sort_by_key(|(service, _)| (rank(service), crate::services::SERVICES.iter().position(|known| known.key == service.key)));
        catalogs.into_iter()
            .find(|(service, item)| open(item, NAME) && self.downloader(index, service, &format!("https://{}/", item.manifest.hosts[0]), |_| true).is_some())
            .map(|(_, item)| Way { extension: item.clone(), step: Step::Name })
    }

    /// The first downloader for a link that is `open` and brings the wanted quality.
    fn downloader(&self, index: usize, service: &'static Service, url: &str, open: impl Fn(&Installed) -> bool) -> Option<(Installed, Vec<usize>)> {
        let host = extensions::url_host(url)?;
        let chosen = self.selected_for(&host).map(|item| item.manifest.id.clone());
        let mut candidates = self.candidates_for(&host);
        candidates.sort_by_key(|item| Some(&item.manifest.id) != chosen.as_ref());
        candidates.into_iter().filter(|item| open(item)).find_map(|item| Some((item.clone(), self.picks_like_before(index, item, service)?)))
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
        let job = &self.jobs[index];
        let before = match job.service.filter(|_| job.extension.manifest.kind == Kind::Downloader) {
            Some(service) => format!("{} with {}", service.name, job.extension.manifest.name),
            None => job.extension.manifest.name.clone(),
        };
        let name = &way.extension.manifest.name;
        let next = match &way.step {
            Step::Download(service, ..) => format!("Trying {} with {name}.", service.name),
            Step::Links => format!("Looking for the song on other services with {name}."),
            Step::Name => format!("Searching for it by name with {name}."),
        };
        let line = format!("{before}: {}. {next}", reason.trim_end_matches('.'));
        self.jobs[index].log.push(line);
        self.set_out(index, way);
    }

    fn set_out(&mut self, index: usize, way: Way) {
        let home = extensions::url_host(&self.jobs[index].original_url).and_then(|host| self.detect_service(&host));
        let job = &mut self.jobs[index];
        let found_by = (job.extension.manifest.kind != Kind::Downloader).then(|| job.extension.manifest.name.clone());
        job.control.by_name = matches!(way.step, Step::Name);
        match way.step {
            Step::Download(service, url, picks) => {
                if let Some(name) = found_by {
                    job.resolved = Some((name, home));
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
            Step::Links | Step::Name => {
                job.resolved = None;
                job.service = home;
                job.url = job.original_url.clone();
                job.picks = way.extension.manifest.options.iter().map(|option| option.default_index()).collect();
                job.option_values = option_values(&way.extension.manifest, &job.picks);
                job.extension = way.extension;
            }
        }
        clear_transfer(job);
        job.control.retry_at = None;
        job.status = Status::Queued;
    }

    /// Has a song start with its first choice, as after the user asked for it again.
    pub(crate) fn begin_again(&mut self, index: usize) {
        if self.jobs[index].is_lookup() || self.jobs[index].status != Status::Queued {
            return;
        }
        if let Some(way) = self.next_way(index, Some(now())).or_else(|| self.next_way(index, None)) {
            self.set_out(index, way);
        }
    }

    /// Puts a song off until something may bring it: another round, for later each time, or the end
    /// of the rest of a server that was not asked yet.
    fn wait(&mut self, index: usize, reason: &str) -> bool {
        let control = &self.jobs[index].control;
        let round = usize::from(control.rounds);
        let rounds = if control.outage { WAITS.len() } else if control.doubtful { DOUBTFUL_ROUNDS } else { 0 };
        if let Some(minutes) = WAITS[..rounds].get(round) {
            let control = &mut self.jobs[index].control;
            control.rounds += 1;
            (control.outage, control.doubtful) = (false, false);
            control.routes_tried.clear();
            self.begin_round(index, now() + minutes * 60, reason);
            return true;
        }
        if round >= WAITS.len() {
            return false;
        }
        let time = now();
        let mut ends: Vec<u64> = self.provider_cooldowns.values().copied().chain(self.outages.list.iter().map(|outage| outage.until)).filter(|end| *end > time).collect();
        ends.sort_unstable();
        let Some(until) = ends.into_iter().find(|end| self.next_way(index, Some(*end)).is_some()) else { return false };
        self.jobs[index].control.rounds += 1;
        self.begin_round(index, until.max(time + 60), reason);
        true
    }

    /// Waits until then, to go on with the best way there is.
    fn begin_round(&mut self, index: usize, until: u64, reason: &str) {
        if let Some(way) = self.next_way(index, Some(until)).or_else(|| self.next_way(index, None)) {
            self.set_out(index, way);
        }
        let job = &mut self.jobs[index];
        clear_transfer(job);
        job.log.push(format!("{} Trying again in {}.", sentence(reason), span(until.saturating_sub(now()))));
        job.control.retry_at = Some(until);
        job.status = Status::WaitingRetry;
    }

    /// Says where a song was looked for, when no one has it.
    fn tell_all(&mut self, index: usize) {
        if !self.jobs[index].nobody_has_it() {
            return;
        }
        let control = &self.jobs[index].control;
        let mut names: Vec<&str> = Vec::new();
        for route in &control.lacking {
            let id = route.split('|').next().unwrap_or_default();
            if let Some(item) = self.installed.iter().find(|item| item.manifest.id == id) && !names.contains(&item.manifest.name.as_str()) {
                names.push(&item.manifest.name);
            }
        }
        let message = format!("At least not in the quality you want. Asked: {}.", names.join(", "));
        let job = &mut self.jobs[index];
        job.status = Status::Failed(message);
    }

    /// Picks a service for resolved links by itself. True if the choice is made.
    pub(crate) fn choose_by_itself(&mut self, index: usize) -> bool {
        let control = &self.jobs[index].control;
        if !self.settings.keep_trying || control.ambiguous || control.asks {
            return false;
        }
        if let Some(way) = self.next_way(index, Some(now())) {
            self.jobs[index].choices.clear();
            let found = if matches!(way.step, Step::Download(..)) { "found the song" } else { "found the song, but not in the quality you want or where it can be had now" };
            self.go(index, way, found);
            return true;
        }
        // Where it is to be had, a server is down or failed just now.
        self.wait(index, "The servers that have the song are not answering")
    }

    /// Whether a job has to wait for the search of another one, as a catalog is asked for one song
    /// at a time.
    pub(crate) fn catalog_busy(&self, job: &Job) -> bool {
        job.control.by_name && self.name_searches.iter().any(|search| search.catalog == job.extension.manifest.id)
    }

    /// Searches a catalog for a song, whose job waits for the answer as for a download.
    pub(crate) fn search_by_name(&mut self, index: usize) {
        let job = &mut self.jobs[index];
        crate::workflow::begin_attempt(job);
        job.status = Status::Running;
        job.stage = Some("Searching by Name".into());
        let (id, provider) = (job.id, job.extension.manifest.id.clone());
        let artist = job.artist.as_deref().unwrap_or_default().split([',', ';']).next().unwrap_or_default().trim();
        // A leading dash would read as an option.
        let query: String = format!("{} {artist}", crate::plex::search_title(job.title.as_deref().unwrap_or_default())).trim_start_matches(['-', ' ']).chars().take(200).collect();
        self.name_searches.push(NameSearch { job: id, catalog: provider.clone(), page: None, error: None });
        match self.run_catalog(&provider, vec!["--search".into(), query], None, move |event| Msg::Named(id, event)) {
            Ok(process) => self.jobs[index].handle = Some(process),
            Err(error) => self.name_event(id, JobEvent::Exit(Err(error))),
        }
    }

    pub(crate) fn name_event(&mut self, id: u64, event: JobEvent) {
        let Some(at) = self.name_searches.iter().position(|search| search.job == id) else { return };
        let exit = match event {
            JobEvent::Line(line) => {
                let search = &mut self.name_searches[at];
                if let Some(page) = crate::catalog::read_page(&line) {
                    search.page = Some(page);
                } else if let Some(error) = crate::protocol::error_line(&line) {
                    search.error = Some(error);
                }
                return;
            }
            JobEvent::Exit(exit) => exit,
        };
        let search = self.name_searches.remove(at);
        let Some(index) = self.jobs.iter().position(|job| job.id == id && job.is_running() && job.control.by_name) else { return };
        let job = &mut self.jobs[index];
        let cancelled = job.cancelling;
        job.handle = None;
        job.cancelling = false;
        job.stage = None;
        if cancelled {
            job.status = Status::Cancelled;
        } else {
            let answer = match (search.page, &exit) {
                (Some(page), Ok(0)) => Ok(page.items),
                _ => Err(search.error.or(exit.err()).unwrap_or_else(|| "The catalog did not answer".into())),
            };
            self.searched_by_name(index, answer);
        }
        self.pump();
    }

    /// Goes on with what a catalog has under the name of a song.
    fn searched_by_name(&mut self, index: usize, answer: Result<Vec<Item>, String>) {
        let job = &mut self.jobs[index];
        let catalog = job.extension.manifest.name.clone();
        let song = Song { title: job.title.clone().unwrap_or_default(), artist: job.artist.clone().unwrap_or_default(), album: job.album.clone().unwrap_or_default(), ..Song::default() };
        let failure = match answer.map(|items| crate::catalog::import::choose(&song, items)) {
            Ok(Some(item)) => {
                let service = extensions::url_host(&item.url).and_then(|host| self.detect_service(&host)).map_or(catalog.clone(), |service| service.name.to_owned());
                let job = &mut self.jobs[index];
                crate::workflow::finish_attempt(job, "done", None);
                job.links.push((service, item.url));
                job.control.lacking.push(key(&route(job)));
                self.outages.answered(&self.jobs[index]);
                if let Some(way) = self.next_way(index, Some(now())) {
                    return self.go(index, way, &format!("found \u{201c}{}\u{201d}", item.title));
                }
                Failure::new("service_unavailable", "The servers that have the song are not answering")
            }
            Ok(None) => Failure::new("not_found", format!("{catalog} has no such song")),
            Err(error) => {
                let failure = Failure::new("unknown", error);
                // Whatever else it says, a catalog that cannot answer is down.
                if matches!(trouble(&failure), Trouble::Limit(_) | Trouble::Lacking) { failure } else { Failure::new("network", failure.message) }
            }
        };
        self.jobs[index].status = Status::Failed(failure.message.clone());
        self.handle_job_failure(index, failure);
    }

    /// Finds another way for a song whose server is down. True if one was found.
    pub(crate) fn steer(&mut self) -> bool {
        self.outages.unasked = false;
        if !self.settings.keep_trying || self.outages.down().next().is_none() && self.provider_cooldowns.is_empty() {
            return false;
        }
        let version = self.outages.version;
        let mut asked = 0;
        for index in 0..self.jobs.len() {
            let job = &self.jobs[index];
            if job.status != Status::Queued || job.is_lookup() || job.steered == version || !self.held(job) {
                continue;
            }
            if asked == AT_ONCE {
                self.outages.unasked = true;
                return false;
            }
            asked += 1;
            let reason = if self.provider_cooling_down(&job.extension.manifest.id) { "asked for a break" } else { "is not answering" };
            if let Some(way) = self.next_way(index, Some(now())) {
                self.go(index, way, reason);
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

    /// Has songs that wait for a server look around again, as something changed.
    pub(crate) fn look_around(&mut self) {
        self.outages.version += 1;
    }

    /// How many songs wait for a server, and when the next one is tried again.
    pub fn waiting_for_servers(&self) -> (usize, Option<u64>) {
        let mut songs = 0;
        let mut next = self.outages.next_end();
        for job in self.downloads() {
            match job.status {
                Status::Queued if self.held(job) => songs += 1,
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

    /// The extensions that songs wait for because they asked for a break.
    pub fn breaks(&self) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        for job in self.downloads().filter(|job| matches!(job.status, Status::Queued | Status::WaitingRetry)) {
            let manifest = &job.extension.manifest;
            if !names.contains(&manifest.name.as_str()) && self.provider_cooling_down(&manifest.id) {
                names.push(&manifest.name);
            }
        }
        names
    }

    /// Queues songs again that failed before this kept trying, or knew all of its ways, and picks a
    /// service for those that wait for one.
    pub(crate) fn pick_up_failures(&mut self) {
        for index in 0..self.jobs.len() {
            let job = &mut self.jobs[index];
            if job.status == Status::Choosing && !job.is_lookup() && !job.choices.is_empty() {
                self.choose_by_itself(index);
                continue;
            }
            let Some(failure) = job.control.failure.clone().filter(|_| matches!(job.status, Status::Failed(_))) else { continue };
            let trouble = trouble(&failure);
            if job.control.given_up || job.is_lookup() || job.control.recovery.is_some() || job.options_need_review || trouble == Trouble::Local {
                continue;
            }
            if trouble == Trouble::Lacking {
                let route = key(&route(job));
                job.control.lacking.push(route);
                if self.next_way(index, None).is_none() {
                    self.jobs[index].control.given_up = true;
                    continue;
                }
            }
            let job = &mut self.jobs[index];
            let lacking = std::mem::take(&mut job.control.lacking);
            reset_job_for_retry(job);
            job.control.lacking = lacking;
            self.begin_again(index);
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

/// The services a song is to come from, best first, as far as the user said.
fn wanted(job: &Job) -> Vec<&str> {
    job.batch_service.map(|service| service.key).into_iter().chain(job.control.destinations.iter().map(String::as_str)).collect()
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
                None if app.jobs[index].control.by_name => {
                    let hit = hit(&app.jobs[index]);
                    app.searched_by_name(index, Ok(vec![hit]));
                }
                None => {
                    app.jobs[index].status = Status::Done;
                    app.outages.answered(&app.jobs[index].clone_route());
                }
            }
        }
    }

    /// What the catalog of a job has for its song, after one that only sounds like it.
    fn hit(job: &Job) -> Item {
        let host = &job.extension.manifest.hosts[0];
        let (kind, title, detail) = (crate::catalog::Kind::Track, job.title.clone().unwrap(), job.artist.clone().unwrap());
        Item { kind, title, detail, url: format!("https://{host}/track/{}", job.id), artwork: None }
    }

    /// Songs from Spotify that Odesli is to find, with Squigly and the catalogs installed too.
    fn spotify(app: &mut App, count: u64) {
        install(app);
        spotify_songs(app, count);
    }

    fn install(app: &mut App) {
        app.installed.extend(["squigly", "tidal-web", "qobuz-web", "deezer-web", "amazon-web", "spotify-web"].map(fixtures::installed));
        for extension in &mut app.installed {
            extension.manifest.executable.insert(extensions::platform().into(), "run".into());
        }
    }

    fn spotify_songs(app: &mut App, count: u64) {
        for n in 0..count {
            job(app, "odesli", &format!("https://open.spotify.com/track/{n}"), Status::Queued);
            let job = app.jobs.last_mut().unwrap();
            (job.title, job.artist) = (Some(format!("Song {n}")), Some("Somebody".into()));
            job.links.clear();
            job.control.goal = Some(AudioQuality::Cd);
        }
    }

    const PAUSED: &str = "New links are paused. Try again in 24 hours.";

    /// Odesli knows no other links and Squigly gives none today.
    fn no_links(route: &str) -> Option<Failure> {
        match route {
            "odesli|" => Some(Failure::new("no_usable_links", "Odesli found this track on no other service")),
            "squigly|" => Some(failure(PAUSED)),
            _ => None,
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
            ("unknown", PAUSED, Trouble::Limit(Some(86_400))),
            ("unknown", "Busy (HTTP 503). Try again in 5 minutes", Trouble::Limit(Some(300))),
            ("unknown", "Please try again in a moment", Trouble::Unknown),
            ("unknown", "Daily limit reached", Trouble::Limit(None)),
            ("no_usable_links", "Odesli found this track on no other service", Trouble::Lacking),
            ("unknown", "Track metadata failed (HTTP 404 Not Found) [not_found]", Trouble::Lacking),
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
        app.installed.retain(|item| item.manifest.id == "nereus");
        songs(&mut app, 5);
        let mut limit = Failure::new("rate_limited", "Slow down");
        limit.retry_after = Some(300);
        fail(&mut app, 0, limit);
        assert_eq!(app.jobs[0].status, Status::WaitingRetry);
        assert_eq!(app.jobs[0].service.unwrap().key, "tidal");
        assert!(app.next_startable().is_none() && !app.steer(), "the other songs for it wait too");
        assert_eq!(app.breaks(), ["Nereus"]);
        app.try_now();
        assert!(app.next_startable().is_none(), "nor does the button skip it");
        pass(&mut app, 301);
        assert_eq!(app.jobs[0].status, Status::Queued);
        assert!(app.next_startable().is_some());
    }

    #[test]
    fn songs_go_on_elsewhere_while_a_server_has_its_break() {
        let mut app = app();
        songs(&mut app, 20);
        let mut asked = BTreeMap::new();
        let mut limit = Failure::new("rate_limited", "Daily limit reached");
        limit.retry_after = Some(6 * 3600);
        run(&mut app, &mut asked, |route, _| route.starts_with("nereus").then(|| limit.clone()));
        assert_eq!(count(&app, &Status::Done), 20);
        assert_eq!(asked["nereus|tidal"], 1, "{asked:?}");
    }

    #[test]
    fn breaks_get_longer_and_songs_outlast_a_day_of_them() {
        let mut app = app();
        songs(&mut app, 30);
        let mut asked = BTreeMap::new();
        for _ in 0..24 * 60 {
            run(&mut app, &mut asked, |_, _| Some(failure("Too many requests (HTTP 429)")));
            pass(&mut app, 60);
        }
        assert!(!app.jobs.iter().any(|job| matches!(job.status, Status::Failed(_))));
        assert!(asked.values().sum::<usize>() < 40, "the servers get their breaks: {asked:?}");
        for _ in 0..6 * 60 {
            run(&mut app, &mut asked, |_, _| None);
            pass(&mut app, 60);
        }
        assert_eq!(count(&app, &Status::Done), 30);
    }

    #[test]
    fn what_no_link_leads_to_is_found_by_its_name() {
        let mut app = app();
        spotify(&mut app, 60);
        let mut asked = BTreeMap::new();
        // Tidal has every other song, and Deezer the rest.
        run(&mut app, &mut asked, |route, id| match route {
            "tidal-web|name" if id % 2 == 0 => Some(Failure::new("not_found", "Tidal has no such song")),
            _ => no_links(route),
        });
        assert_eq!(count(&app, &Status::Done), 60, "{asked:?}");
        assert_eq!(asked["squigly|"], 1, "it asked for a day");
        assert_eq!((asked["tidal-web|name"], asked["deezer-web|name"]), (60, 30));
        assert!(!asked.contains_key("spotify-web|name"), "nothing downloads from there");
        let job = &app.jobs[1];
        assert!(job.url.contains("tidal.com") || job.url.contains("deezer.com"));
        assert_eq!(job.control.goal, Some(AudioQuality::Cd));
        assert!(job.log.iter().any(|line| line.contains("by name")), "{:?}", job.log);
    }

    #[test]
    fn other_songs_in_the_results_are_not_taken() {
        let mut app = app();
        spotify(&mut app, 1);
        let (id, route) = ("tidal-web".to_owned(), "tidal-web|name");
        let mut asked = BTreeMap::new();
        app.jobs[0].control.lacking = vec!["odesli|".into(), "squigly|".into()];
        app.begin_again(0);
        assert_eq!((&app.jobs[0].extension.manifest.id, app.jobs[0].control.by_name), (&id, true));
        crate::workflow::begin_attempt(&mut app.jobs[0]);
        let wrong = Item { title: "Song 0 (Karaoke Version)".into(), detail: "Nobody".into(), ..hit(&app.jobs[0]) };
        app.searched_by_name(0, Ok(vec![wrong]));
        assert_eq!(app.jobs[0].extension.manifest.id, "deezer-web");
        assert!(app.jobs[0].links.is_empty());
        run(&mut app, &mut asked, |_, _| None);
        assert_eq!((&app.jobs[0].status, asked.contains_key(route)), (&Status::Done, false));
    }

    #[test]
    fn a_song_waits_out_the_break_of_a_resolver_if_no_catalog_has_it() {
        let mut app = app();
        spotify(&mut app, 1);
        let mut asked = BTreeMap::new();
        let nowhere = |route: &str| no_links(route).or_else(|| Some(Failure::new("not_found", "No such song")));
        run(&mut app, &mut asked, |route, _| nowhere(route));
        assert_eq!(app.jobs[0].status, Status::WaitingRetry);
        assert_eq!(app.jobs[0].extension.manifest.id, "squigly");
        let wait = app.jobs[0].control.retry_at.unwrap() - now();
        assert!((86_000..=86_400).contains(&wait), "{wait}");
        pass(&mut app, 86_401);
        run(&mut app, &mut asked, |route, _| if route == "squigly|" { Some(Failure::new("no_usable_links", "Nothing")) } else { nowhere(route) });
        let Status::Failed(reason) = &app.jobs[0].status else { panic!("{:?}", app.jobs[0].status) };
        assert!(app.jobs[0].nobody_has_it() && reason.contains("Odesli") && reason.contains("Squigly"), "{reason}");
        assert!(asked.iter().all(|(route, times)| *times == if route == "squigly|" { 2 } else { 1 }), "{asked:?}");
        // It is not asked for again at each start, but the user may.
        app.pick_up_failures();
        assert!(matches!(app.jobs[0].status, Status::Failed(_)));
        let id = app.jobs[0].id;
        app.retry_job(id);
        assert_eq!((&app.jobs[0].status, app.jobs[0].extension.manifest.id.as_str()), (&Status::Queued, "odesli"));
    }

    #[test]
    fn another_quality_gives_a_song_that_nobody_has_all_of_its_ways_again() {
        let mut app = app();
        spotify(&mut app, 1);
        app.installed.retain(|item| item.manifest.id != "squigly");
        let mut asked = BTreeMap::new();
        run(&mut app, &mut asked, |_, _| Some(Failure::new("not_found", "No such song")));
        assert!(app.jobs[0].nobody_has_it());
        let id = app.jobs[0].id;
        app.set_job_quality(id, None);
        assert_eq!(app.jobs[0].status, Status::Queued);
        assert!(app.jobs[0].control.lacking.is_empty() && !app.jobs[0].control.given_up);
        run(&mut app, &mut asked, |route, _| no_links(route));
        assert_eq!(app.jobs[0].status, Status::Done, "{:?}", app.jobs[0].log);
    }

    #[test]
    fn a_catalog_that_is_down_is_left_alone_too() {
        let mut app = app();
        spotify(&mut app, 30);
        let mut asked = BTreeMap::new();
        run(&mut app, &mut asked, |route, _| if route.starts_with("tidal-web") { Some(Failure::new("network", "The catalog request timed out")) } else { no_links(route) });
        assert_eq!(count(&app, &Status::Done), 30);
        assert_eq!(asked["tidal-web|name"], usize::from(DOWN_AFTER), "{asked:?}");
    }

    #[test]
    fn a_catalog_is_asked_for_one_song_at_a_time() {
        let mut app = app();
        spotify(&mut app, 2);
        for index in 0..2 {
            app.jobs[index].control.lacking = vec!["odesli|".into(), "squigly|".into()];
            app.begin_again(index);
        }
        assert_eq!(app.next_startable(), Some(0));
        app.name_searches.push(NameSearch { job: app.jobs[0].id, catalog: "tidal-web".into(), page: None, error: None });
        app.jobs[0].status = Status::Running;
        assert_eq!(app.next_startable(), None);
    }

    /// Those of an evening before the app could do this, as they lie in the queue.
    #[test]
    fn songs_that_no_link_led_to_are_picked_up() {
        let mut app = app();
        spotify(&mut app, 62);
        for job in &mut app.jobs {
            let failure = no_links("odesli|").unwrap();
            job.status = Status::Failed(failure.message.clone());
            job.control.failure = Some(failure);
        }
        app.pick_up_failures();
        assert_eq!(count(&app, &Status::Queued), 62);
        let mut asked = BTreeMap::new();
        run(&mut app, &mut asked, |route, _| no_links(route));
        assert_eq!(count(&app, &Status::Done), 62);
        assert!(!asked.contains_key("odesli|"), "it said what it knows: {asked:?}");
        assert_eq!(asked["squigly|"], 1);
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
    fn a_service_is_picked_unless_the_user_wants_to_or_the_links_may_differ() {
        for (asks, ambiguous) in [(false, false), (true, false), (false, true)] {
            let mut app = app();
            fixtures::choose(&mut app);
            app.settings.keep_trying = true;
            let control = &mut app.jobs[0].control;
            (control.asks, control.ambiguous) = (asks, ambiguous);
            control.destinations.clear();
            app.jobs[0].batch_service = None;
            app.jobs[0].status = Status::Choosing;
            assert_eq!(app.choose_by_itself(0), !asks && !ambiguous);
            assert_eq!(app.jobs[0].status, if asks || ambiguous { Status::Choosing } else { Status::Queued });
        }
    }

    /// Version 1.6 gave up on songs when Squigly had its break.
    #[test]
    fn songs_that_failed_in_the_break_of_a_resolver_are_picked_up() {
        let mut app = app();
        spotify(&mut app, 36);
        let squigly = app.installed.iter().find(|item| item.manifest.id == "squigly").unwrap().clone();
        for (n, job) in app.jobs.iter_mut().enumerate() {
            let failure = failure(if n % 3 == 0 { "Squigly: Rate limit exceeded. Please try again later." } else { "Squigly: New links are paused. Try again in 23 hours." });
            job.extension = squigly.clone();
            job.status = Status::Failed(failure.message.clone());
            job.control.failure = Some(failure);
            job.control.routes_tried = vec!["odesli|".into(), "squigly|".into()];
            job.control.rounds = 2;
        }
        app.pick_up_failures();
        assert_eq!(count(&app, &Status::Queued), 36);
        let mut asked = BTreeMap::new();
        run(&mut app, &mut asked, |route, _| no_links(route));
        assert_eq!(count(&app, &Status::Done), 36, "{asked:?}");
        assert_eq!(asked["squigly|"], 1);
    }

    #[test]
    fn earlier_failures_are_picked_up_unless_nothing_is_left_to_try() {
        let mut app = app();
        songs(&mut app, 3);
        for (job, failure) in app.jobs.iter_mut().zip([failure(GATEWAY), Failure::new("not_found", "Not here"), Failure::new("storage", "The disk is full")]) {
            job.status = Status::Failed(failure.message.clone());
            job.control.failure = Some(failure);
        }
        app.pick_up_failures();
        assert_eq!(app.jobs[0].status, Status::Queued);
        assert_eq!(app.jobs[1].status, Status::Queued);
        assert_ne!(app.jobs[1].extension.manifest.id, "nereus", "that one does not have it");
        assert!(matches!(app.jobs[2].status, Status::Failed(_)));
        // One that was given up after three days stays.
        app.jobs[0].status = Status::Failed(GATEWAY.into());
        app.jobs[0].control.failure = Some(failure(GATEWAY));
        app.jobs[0].control.given_up = true;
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
            job.title = None;
        }
        app.installed.retain(|item| item.manifest.kind != Kind::Resolver);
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

    /// Has extensions that run `script`, with `$id` for which one it is, and waits until all songs
    /// of `add` are through.
    #[cfg(unix)]
    fn really_run(app: &mut App, root: &std::path::Path, script: &str, add: impl FnOnce(&mut App)) {
        use std::os::unix::fs::PermissionsExt;
        app.paths.root = root.join("data");
        app.settings.output = root.join("Music");
        app.settings.max_concurrent_jobs = 2;
        app.history.clear();
        app.library_files.clear();
        app.link = Some(crate::app::Link::new(std::sync::Arc::new(|| {})));
        for extension in &mut app.installed {
            extension.dir = app.paths.root.join(&extension.manifest.id);
            std::fs::create_dir_all(&extension.dir).unwrap();
            let program = extension.dir.join("run.sh");
            std::fs::write(&program, format!("#!/bin/sh\nid={}\n{script}", extension.manifest.id)).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            extension.manifest.executable.insert(extensions::platform().into(), "run.sh".into());
        }
        app.restore_queue(crate::queue::load(&app.paths).unwrap());
        add(app);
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
    }

    #[cfg(unix)]
    fn files(app: &App) -> usize {
        std::fs::read_dir(&app.settings.output).unwrap().flatten().filter(|file| file.path().extension().is_some_and(|end| end == "flac")).count()
    }

    /// The whole way for songs that no link leads to: Odesli knows nothing, Squigly has its break,
    /// and the catalog of Tidal has them.
    #[cfg(unix)]
    #[test]
    fn files_arrive_after_a_search_by_name() {
        let temp = tempfile::tempdir().unwrap();
        let audio = concat!(env!("CARGO_MANIFEST_DIR"), "/src/fixtures/tone-1s.flac");
        let script = format!(
            "for word in \"$@\"; do case \"$word\" in https://*) url=$word;; {root}/*) out=$word;; Song*) query=$word;; esac; done\n\
             echo \"$id $query\" >> '{root}/asked'\n\
             case $id in\n\
             odesli) echo '@flacora {{\"event\":\"links\",\"links\":{{}}}}'; exit 0;;\n\
             squigly) echo '@flacora {{\"event\":\"error\",\"message\":\"{PAUSED}\"}}'; exit 1;;\n\
             tidal-web) n=${{query#Song }}; n=${{n% Somebody}}\n\
             echo \"@flacora {{\\\"event\\\":\\\"catalog\\\",\\\"page\\\":{{\\\"title\\\":\\\"Results\\\",\\\"items\\\":[{{\\\"kind\\\":\\\"track\\\",\\\"title\\\":\\\"Song $n\\\",\\\"detail\\\":\\\"Somebody\\\",\\\"url\\\":\\\"https://tidal.com/track/$n\\\"}}]}}}}\"; exit 0;;\n\
             esac\n\
             name=$(basename \"$url\"); cp '{audio}' \"$out/$name.flac\"\n\
             echo \"@flacora {{\\\"event\\\":\\\"saved\\\",\\\"path\\\":\\\"$out/$name.flac\\\"}}\"\n",
            root = temp.path().display()
        );
        let mut app = app();
        install(&mut app);
        really_run(&mut app, temp.path(), &script, |app| spotify_songs(app, 8));
        assert_eq!(count(&app, &Status::Done), 8, "{:?}", app.jobs.iter().map(|job| (&job.status, &job.log)).collect::<Vec<_>>());
        assert_eq!(files(&app), 8);
        let asked = std::fs::read_to_string(temp.path().join("asked")).unwrap();
        let times = |id: &str| asked.lines().filter(|line| line.split(' ').next() == Some(id)).count();
        assert_eq!((times("odesli"), times("tidal-web")), (8, 8), "{asked}");
        assert!(times("squigly") <= 2, "both that ran at once: {asked}");
        assert!(app.history.iter().all(|entry| entry.service == "Tidal" && entry.title.starts_with("Song")), "{:?}", app.history);
    }

    /// The whole way, with extensions that run: Tidal's servers answer 502 and Qobuz delivers.
    #[cfg(unix)]
    #[test]
    fn files_arrive_from_another_service_while_a_server_is_down() {
        let temp = tempfile::tempdir().unwrap();
        let audio = concat!(env!("CARGO_MANIFEST_DIR"), "/src/fixtures/tone-1s.flac");
        let script = format!(
            "for word in \"$@\"; do case \"$word\" in https://*) url=$word;; {}/*) out=$word;; esac; done\n\
             case \"$url\" in *tidal*) echo '@flacora {{\"event\":\"error\",\"message\":\"{GATEWAY}\"}}'; exit 1;; esac\n\
             name=$(basename \"$url\"); cp '{audio}' \"$out/$name.flac\"\n\
             echo \"@flacora {{\\\"event\\\":\\\"saved\\\",\\\"path\\\":\\\"$out/$name.flac\\\"}}\"\n",
            temp.path().display()
        );
        let mut app = app();
        really_run(&mut app, temp.path(), &script, |app| songs(app, 12));
        assert_eq!(count(&app, &Status::Done), 12, "{:?}", app.jobs.iter().map(|job| (&job.status, &job.log)).collect::<Vec<_>>());
        assert_eq!(files(&app), 12);
        let failed = app.jobs.iter().flat_map(|job| &job.control.attempts).filter(|attempt| attempt.result == "failed").count();
        assert!(failed <= 2 * (usize::from(DOWN_AFTER) + 1), "the server was left alone: {failed}");
        assert!(app.history.iter().all(|entry| entry.service != "Tidal"));
    }
}
