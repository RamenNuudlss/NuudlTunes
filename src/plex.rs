//! A read-only link to a Plex music library: its track list is kept on this computer and used to
//! spot songs the user already has before they download again.

mod matching;
mod server;

pub use matching::{Index, Level, Match, Track, accepts, search_title};
pub use server::{Config, Library};

use crate::app::{App, Msg};
use crate::compat::TextEdit;
use crate::jobs::{Job, Status, now};
use crate::store::{self, Paths};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

/// A saved track list older than this is refreshed when NuudlTunes starts.
const STALE_SECONDS: u64 = 6 * 3600;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cache {
    pub updated: u64,
    pub tracks: Vec<Track>,
}

pub enum Event {
    Loaded(Option<(Config, Cache)>, std::collections::BTreeMap<String, crate::catalog::counts::Album>),
    Libraries(u64, Config, Result<Vec<Library>, String>),
    Progress(u64, usize, usize),
    Synced(u64, Config, Result<Cache, String>),
}

/// A catalog track that seems to be in Plex, waiting for the user's word.
#[derive(Clone, Debug)]
pub struct ReviewItem {
    pub url: String,
    pub title: String,
    pub detail: String,
    pub level: Level,
    pub found: String,
    pub include: bool,
}

#[derive(Clone, Debug)]
pub struct Review {
    pub items: Vec<ReviewItem>,
    /// Every track that was asked for, in order.
    pub urls: Vec<String>,
    /// The names of those Plex does not have.
    pub new: Vec<String>,
    /// Queue straight away instead of filling the link box.
    pub quick: bool,
}

#[derive(Default)]
pub struct Plex {
    pub config: Option<Config>,
    pub index: Index,
    pub updated: u64,
    /// The connection dialog is open.
    pub open: bool,
    pub server: TextEdit,
    pub token: TextEdit,
    /// Libraries to choose from, with the connection they were found on.
    pub choices: Option<(Config, Vec<Library>)>,
    pub busy: bool,
    pub progress: Option<(usize, usize)>,
    pub error: Option<String>,
    pub review: Option<Review>,
    /// Links the user chose to download although Plex has them, until they are queued.
    allowed: BTreeSet<String>,
    serial: u64,
    seen: RefCell<HashMap<String, Option<Match>>>,
    covered: RefCell<HashMap<String, Option<Coverage>>>,
}

/// How many tracks of an album Plex has, and how many perhaps in another version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coverage {
    pub same: usize,
    pub close: usize,
    pub total: usize,
}

fn config_path(paths: &Paths) -> PathBuf {
    paths.root.join("plex.json")
}

fn cache_path(paths: &Paths) -> PathBuf {
    paths.root.join("plex-tracks.json")
}

/// The saved connection and its track list, if there is one.
pub fn load(paths: &Paths) -> Option<(Config, Cache)> {
    let config = serde_json::from_slice(&std::fs::read(config_path(paths)).ok()?).ok()?;
    let cache = std::fs::read(cache_path(paths)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    Some((config, cache))
}

fn save(paths: &Paths, config: &Config, cache: &Cache) -> Result<(), String> {
    let json = |value: serde_json::Result<Vec<u8>>| value.map_err(|e| e.to_string());
    store::write_atomic(&cache_path(paths), &json(serde_json::to_vec(cache))?)?;
    store::write_atomic(&config_path(paths), &json(serde_json::to_vec(config))?)
}

impl Plex {
    pub fn connected(&self) -> bool {
        self.config.is_some()
    }

    pub(crate) fn set_tracks(&mut self, cache: Cache) {
        // What was downloaded since stays known until Plex has it too.
        let mut recent = self.index.take_local();
        self.updated = cache.updated;
        self.index = Index::new(cache.tracks);
        recent.retain(|track| self.index.find(&track.title, &track.artist, &track.album, track.duration_ms).is_none());
        for track in recent {
            self.index.add(track);
        }
        self.forget_matches();
    }

    /// Whether Plex has a catalog track. `detail` is the line under its title: the artist, and
    /// sometimes the album.
    pub fn find(&self, url: &str, title: &str, detail: &str) -> Option<Match> {
        if !self.connected() {
            return None;
        }
        if let Some(known) = self.seen.borrow().get(url) {
            return known.clone();
        }
        let found = self.index.find(title, detail, "", 0);
        self.seen.borrow_mut().insert(url.to_owned(), found.clone());
        found
    }

    /// What the song is there, when it is for sure.
    pub fn owned(&self, title: &str, artist: &str, album: &str, duration_ms: u64) -> Option<String> {
        let found = self.connected().then(|| self.index.find(title, artist, album, duration_ms)).flatten()?;
        (found.level == Level::Same).then(|| found.track.describe())
    }

    fn forget_matches(&self) {
        self.seen.borrow_mut().clear();
        self.covered.borrow_mut().clear();
    }

    pub(crate) fn forget_album(&self, key: &str) {
        self.covered.borrow_mut().remove(key);
    }

    /// How much of the album kept as `key` Plex has. None when no track says who it is by.
    pub fn coverage(&self, key: &str, album: &str, tracks: &[(String, String)]) -> Option<Coverage> {
        if !self.connected() {
            return None;
        }
        if let Some(known) = self.covered.borrow().get(key) {
            return *known;
        }
        let found = tracks.iter().any(|(_, artist)| !artist.trim().is_empty()).then(|| {
            let levels: Vec<_> = tracks.iter().filter_map(|(title, artist)| self.index.find(title, artist, album, 0)).map(|found| found.level).collect();
            let same = levels.iter().filter(|level| **level == Level::Same).count();
            Coverage { same, close: levels.len() - same, total: tracks.len() }
        });
        self.covered.borrow_mut().insert(key.to_owned(), found);
        found
    }

    pub fn album_tracks(&self, title: &str, detail: &str) -> usize {
        if self.connected() { self.index.album_tracks(title, detail) } else { 0 }
    }

    pub(crate) fn allow(&mut self, url: &str) {
        self.allowed.insert(crate::destination::canonical(url));
    }

    fn allows(&self, url: &str) -> bool {
        self.allowed.contains(&crate::destination::canonical(url))
    }

    /// Whether the user approved this link; asking uses the approval up.
    pub(crate) fn take_allowed(&mut self, url: &str) -> bool {
        self.allowed.remove(&crate::destination::canonical(url))
    }

    /// Remembers a finished download, which Plex may not have scanned yet.
    pub(crate) fn remember(&mut self, job: &Job) {
        if let (true, Some(title), Some(artist)) = (self.connected(), &job.title, &job.artist) {
            self.index.add(Track {
                title: title.clone(),
                artist: artist.clone(),
                album: job.album.clone().unwrap_or_default(),
                duration_ms: job.control.recording.duration_ms.unwrap_or_default(),
                local: true,
                ..Track::default()
            });
            self.forget_matches();
        }
    }
}

impl App {
    pub(crate) fn load_plex(&self) {
        let paths = self.paths.clone();
        self.background(move || Msg::Plex(Box::new(Event::Loaded(load(&paths), crate::catalog::counts::load(&paths)))));
    }

    pub fn open_plex(&mut self) {
        let plex = &mut self.plex;
        plex.open = true;
        plex.error = None;
        plex.choices = None;
        plex.token = TextEdit::default();
        plex.server = TextEdit::new(plex.config.as_ref().map_or("", |config| config.server.as_str()));
    }

    pub fn close_plex(&mut self) {
        self.plex.open = false;
        self.plex.token = TextEdit::default();
        self.plex.choices = None;
    }

    /// Looks for music libraries on the server typed into the dialog.
    pub fn connect_plex(&mut self) {
        if self.plex.busy {
            return;
        }
        self.plex.error = None;
        self.plex.choices = None;
        let server = match server::address(&self.plex.server.text) {
            Ok(server) => server,
            Err(error) => {
                self.plex.error = Some(error);
                return;
            }
        };
        let mut token = self.plex.token.text.trim().to_owned();
        // The saved token only ever goes to the server it was entered for.
        if token.is_empty() && let Some(config) = self.plex.config.as_ref().filter(|config| config.server == server) {
            token = config.token.clone();
        }
        if token.is_empty() {
            self.plex.error = Some("Enter your Plex token.".into());
            return;
        }
        let config = Config { server, token, ..Config::default() };
        let serial = self.start_plex();
        self.background(move || {
            let found = server::libraries(&config);
            Msg::Plex(Box::new(Event::Libraries(serial, config, found)))
        });
    }

    fn start_plex(&mut self) -> u64 {
        self.plex.serial += 1;
        self.plex.busy = self.link.is_some();
        self.plex.progress = None;
        self.plex.serial
    }

    pub fn choose_plex_library(&mut self, index: usize) {
        let Some((mut config, libraries)) = self.plex.choices.take() else { return };
        let Some(library) = libraries.into_iter().nth(index) else { return };
        config.library = library;
        self.sync_plex(config);
    }

    pub fn refresh_plex(&mut self) {
        if !self.plex.busy && let Some(config) = self.plex.config.clone() {
            self.sync_plex(config);
        }
    }

    fn sync_plex(&mut self, config: Config) {
        let serial = self.start_plex();
        let Some(link) = &self.link else { return };
        let send = link.sender();
        std::thread::spawn(move || {
            let progress = send.clone();
            let tracks = server::tracks(&config, |done, total| progress(Msg::Plex(Box::new(Event::Progress(serial, done, total)))));
            let result = tracks.map(|tracks| Cache { updated: now(), tracks });
            send(Msg::Plex(Box::new(Event::Synced(serial, config, result))));
        });
    }

    pub fn disconnect_plex(&mut self) {
        let serial = self.plex.serial + 1;
        self.plex = Plex { serial, ..Plex::default() };
        for path in [config_path(&self.paths), cache_path(&self.paths)] {
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                self.error(format!("Could not remove {}: {error}", path.display()));
                return;
            }
        }
        self.success("Disconnected from Plex. The saved token and track list were removed.");
    }

    pub(crate) fn plex_event(&mut self, event: Event) {
        match event {
            Event::Loaded(saved, albums) => {
                // Lists read since the start are newer.
                for (key, album) in albums {
                    self.catalog.counts.albums.entry(key).or_insert(album);
                }
                let Some((config, cache)) = saved else { return };
                if self.plex.connected() || self.plex.busy {
                    return;
                }
                let stale = now().saturating_sub(cache.updated) > STALE_SECONDS;
                self.plex.config = Some(config);
                self.plex.set_tracks(cache);
                if stale {
                    self.refresh_plex();
                }
            }
            Event::Libraries(serial, config, result) if serial == self.plex.serial => {
                self.plex.busy = false;
                match result {
                    Ok(libraries) if libraries.is_empty() => self.plex.error = Some("This server has no music library.".into()),
                    Ok(libraries) => {
                        let only = libraries.len() == 1;
                        self.plex.choices = Some((config, libraries));
                        if only {
                            self.choose_plex_library(0);
                        }
                    }
                    Err(error) => self.plex.error = Some(error),
                }
            }
            Event::Progress(serial, done, total) if serial == self.plex.serial => self.plex.progress = Some((done, total)),
            Event::Synced(serial, config, result) if serial == self.plex.serial => {
                self.plex.busy = false;
                self.plex.progress = None;
                match result {
                    Ok(cache) => {
                        if let Err(error) = save(&self.paths, &config, &cache) {
                            self.error(format!("Could not save the Plex connection: {error}"));
                        }
                        let message = format!("Plex is up to date: {} tracks in {}.", cache.tracks.len(), config.library.title);
                        self.plex.config = Some(config);
                        self.plex.error = None;
                        self.plex.set_tracks(cache);
                        self.close_plex();
                        self.success(message);
                    }
                    Err(error) => {
                        if !self.plex.open {
                            self.warn(format!("Could not refresh Plex, so the last track list is used. {error}"));
                        }
                        self.plex.error = Some(error);
                    }
                }
            }
            _ => {}
        }
    }

    /// Asks about the tracks Plex already has. False when there is nothing to ask.
    pub(crate) fn ask_about_plex(&mut self, tracks: &[crate::catalog::Item], quick: bool) -> bool {
        let items: Vec<ReviewItem> = tracks
            .iter()
            .filter(|item| !self.plex.allows(&item.url))
            .filter_map(|item| {
                let found = self.plex.find(&item.url, &item.title, &item.detail)?;
                Some(ReviewItem {
                    url: item.url.clone(),
                    title: item.title.clone(),
                    detail: item.detail.clone(),
                    level: found.level,
                    found: found.track.describe(),
                    include: false,
                })
            })
            .collect();
        if items.is_empty() {
            return false;
        }
        let known: BTreeSet<&str> = items.iter().map(|item| item.url.as_str()).collect();
        let new = tracks.iter().filter(|item| !known.contains(item.url.as_str())).map(|item| item.title.clone()).collect();
        self.plex.review = Some(Review { new, urls: tracks.iter().map(|item| item.url.clone()).collect(), items, quick });
        true
    }

    /// Goes on with the tracks Plex does not have and those ticked in the dialog.
    pub fn finish_plex_review(&mut self) {
        let Some(review) = self.plex.review.take() else { return };
        let (included, skipped): (Vec<_>, Vec<_>) = review.items.into_iter().partition(|item| item.include);
        for item in &included {
            self.plex.allow(&item.url);
        }
        if review.quick {
            for item in included {
                self.quick_queue_catalog_track(item.url, item.title);
            }
            return;
        }
        let left_out: BTreeSet<String> = skipped.into_iter().map(|item| item.url).collect();
        self.fill_downloads(review.urls.into_iter().filter(|url| !left_out.contains(url)).collect());
        if !left_out.is_empty() {
            self.success(format!("Skipped {} track{} you already have.", left_out.len(), if left_out.len() == 1 { "" } else { "s" }));
        }
    }

    /// What to say about a job whose song Plex has, unless the user wants it anyway.
    fn plex_objection(&self, job: &Job) -> Option<String> {
        if !self.plex.connected() || job.is_lookup() || job.control.plex_allowed {
            return None;
        }
        let album = job.album.as_deref().unwrap_or_default();
        let duration = job.control.recording.duration_ms.unwrap_or_default();
        let found = self.plex.index.find(job.title.as_deref()?, job.artist.as_deref()?, album, duration)?;
        Some(match found.level {
            Level::Same => format!("You already have {}.", found.track.describe()),
            Level::Close => format!("This may be another version of {}.", found.track.describe()),
        })
    }

    /// Skips a waiting download that is already known to be in Plex, such as a retried one.
    pub(crate) fn skip_if_in_plex(&mut self, index: usize) -> bool {
        let Some(message) = self.plex_objection(&self.jobs[index]) else { return false };
        let job = &mut self.jobs[index];
        job.log.push(format!("Not started: {message}"));
        job.control.plex_skip = Some(message);
        job.status = Status::Cancelled;
        true
    }

    /// Stops a download whose metadata just showed that Plex has the song. Pasted links have no
    /// title until then.
    pub(crate) fn stop_if_in_plex(&mut self, index: usize) {
        if self.jobs[index].cancelling || self.jobs[index].status != Status::Running {
            return;
        }
        let Some(message) = self.plex_objection(&self.jobs[index]) else { return };
        let job = &mut self.jobs[index];
        job.log.push(format!("Stopped before downloading: {message}"));
        job.control.plex_skip = Some(message);
        job.cancelling = true;
        if let Some(handle) = job.handle.take() {
            handle.cancel();
        }
    }

    pub fn download_despite_plex(&mut self, job_id: u64) {
        if let Some(job) = self.jobs.iter_mut().find(|job| job.id == job_id) {
            job.control.plex_allowed = true;
            job.control.plex_skip = None;
        }
        self.retry_job(job_id);
    }
}

#[cfg(test)]
mod tests;
