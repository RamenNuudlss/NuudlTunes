//! Followed artists: their pages are looked at now and then while NuudlTunes is open, and the tracks
//! of new releases go to Download Later, which waits on the Downloads page.

use super::gather::Gather;
use super::shelf::Bookmark;
use super::{App, Item, Kind};
use crate::compat::Tx;
use crate::destination::canonical;
use crate::jobs::now;
use crate::plex::Level;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const EVERY_SECONDS: u64 = 6 * 3600;
const RETRY_SECONDS: u64 = 1800;
/// Rest between two artists.
const PAUSE_SECONDS: u64 = 3;
/// Nobody releases more at once: the service lists its artists in another way now.
pub(super) const MAX_NEW: usize = 15;
/// More tracks than this wait for the user even with automatic downloads, such as a box set.
const MAX_AUTO: usize = 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Artist {
    pub name: String,
    pub url: String,
    /// The catalog extension to look with.
    pub provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artwork: Option<String>,
    /// Releases that are not new any more.
    pub seen: BTreeSet<String>,
    /// When the artist was last looked at; 0 before the first time, which only notes what there is.
    pub checked: u64,
    /// The newest release found since following, and when.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<(String, u64)>,
    /// Download new releases without asking.
    pub auto: bool,
}

#[derive(Default)]
pub struct Follows {
    retry: BTreeMap<String, u64>,
    pub errors: BTreeMap<String, String>,
    pause: u64,
}

/// What looking at an artist's page found, kept by its [`Gather`].
pub(super) struct Watch {
    pub url: String,
    pub first: bool,
    pub old: BTreeSet<String>,
    /// Every release on the page.
    pub listed: BTreeSet<String>,
    /// The new ones whose tracks were read.
    pub read: BTreeSet<String>,
}

impl Watch {
    /// The releases to open; none the first time and when there are too many to be true.
    pub fn new_releases(&mut self, releases: Vec<Item>) -> Vec<Item> {
        self.listed = releases.iter().map(|item| canonical(&item.url)).collect();
        if self.first || self.too_many() {
            return Vec::new();
        }
        releases.into_iter().filter(|item| !self.old.contains(&canonical(&item.url))).collect()
    }

    fn too_many(&self) -> bool {
        self.listed.difference(&self.old).count() > MAX_NEW
    }
}

/// Whether a link leads to an artist's page.
pub fn is_artist_url(url: &str) -> bool {
    super::valid_url(url).is_some_and(|url| url.path_segments().into_iter().flatten().any(|part| matches!(part, "artist" | "artists" | "interpreter" | "channel")))
}

impl App {
    pub fn follows(&self, url: &str) -> bool {
        let key = canonical(url);
        self.settings.saved.artists.iter().any(|artist| canonical(&artist.url) == key)
    }

    pub fn toggle_follow(&mut self, name: &str, url: &str, artwork: Option<String>) {
        let key = canonical(url);
        let count = self.settings.saved.artists.len();
        self.settings.saved.artists.retain(|artist| canonical(&artist.url) != key);
        if self.settings.saved.artists.len() < count {
            self.stop_watching();
            self.success(format!("Stopped following {name}."));
        } else {
            let provider = self.catalog.request.as_ref().map(|request| request.provider.clone()).or_else(|| self.chosen_catalog_provider().map(|p| p.manifest.id.clone()));
            let Some(provider) = provider else { return self.warn("The catalog extension is unavailable.") };
            self.settings.saved.artists.push(Artist { name: name.into(), url: url.into(), provider, artwork, auto: self.settings.saved.auto_download, ..Artist::default() });
            self.success(format!("Following {name}. See the Artists page for new releases."));
        }
        self.save_settings();
    }

    /// Turns automatic downloads on or off for one artist.
    pub fn set_auto_download(&mut self, url: &str, on: bool) {
        if let Some(artist) = self.settings.saved.artists.iter_mut().find(|artist| artist.url == url) {
            artist.auto = on;
            self.save_settings();
        }
    }

    /// Turns automatic downloads on or off for everyone, and for artists followed later.
    pub fn set_auto_download_all(&mut self, on: bool) {
        self.settings.saved.auto_download = on;
        for artist in &mut self.settings.saved.artists {
            artist.auto = on;
        }
        self.save_settings();
    }

    /// Queues tracks from Download Later without touching the link box. Those no extension takes
    /// stay in the list. Returns how many were queued.
    fn queue_later(&mut self, urls: &[String]) -> usize {
        let before = self.jobs.len();
        let draft = std::mem::replace(&mut self.url, crate::compat::TextEdit::new(urls.join(" ")));
        let (destination, manual) = (self.batch_destination.take(), self.batch_manual.take());
        self.enqueue();
        self.url = draft;
        (self.batch_destination, self.batch_manual) = (destination, manual);
        self.jobs.len().saturating_sub(before)
    }

    /// Looks at every followed artist again, now.
    pub fn check_artists_now(&mut self) {
        for artist in &mut self.settings.saved.artists {
            // Not 0, which would take everything as known.
            artist.checked = artist.checked.min(1);
        }
        self.catalog.follows = Follows::default();
    }

    /// Whether an artist is being looked at right now.
    pub fn watching(&self) -> Option<&str> {
        self.catalog.gather.as_ref()?.watch.as_ref().map(|watch| watch.url.as_str())
    }

    /// Makes way for what the user asks for; the artist's turn comes again.
    pub(super) fn stop_watching(&mut self) {
        let Some(gather) = &self.catalog.gather else { return };
        if gather.counting().is_some() {
            self.catalog.gather = None;
        } else if gather.watch.is_some() {
            self.catalog.gather = None;
            self.catalog.follows.pause = now() + 60;
        }
    }

    /// Looks at the next artist whose turn it is. Runs with every frame.
    pub fn poll_artists(&mut self, clock: f64, tx: &mut Tx) {
        if self.link.is_none() || !self.loaded || self.settings.saved.artists.is_empty() || self.catalog.gather.is_some() {
            return;
        }
        let time = now();
        let follows = &self.catalog.follows;
        let due = |artist: &Artist| (artist.checked + EVERY_SECONDS).max(follows.retry.get(&artist.url).copied().unwrap_or(0)).max(follows.pause);
        let Some(next) = self.settings.saved.artists.iter().min_by_key(|artist| (due(artist), artist.checked)) else { return };
        let left = due(next).saturating_sub(time);
        if left > 0 || self.catalog.busy() || self.catalog.import.is_some() || self.importing > 0 {
            tx.wake_at(clock + left.clamp(5, 600) as f64);
            return;
        }
        let artist = next.clone();
        if !self.catalog_providers().any(|provider| provider.manifest.id == artist.provider) {
            self.postpone(&artist.url, "Its catalog extension is missing or off.".into());
            return;
        }
        let item = Item { kind: Kind::Artist, title: artist.name, detail: String::new(), url: artist.url.clone(), artwork: None };
        let watch = Watch { url: artist.url, first: artist.checked == 0, old: artist.seen, listed: BTreeSet::new(), read: BTreeSet::new() };
        self.start_gather(artist.provider, item.title.clone(), vec![item], Some(watch));
    }

    pub(super) fn postpone(&mut self, url: &str, error: String) {
        let follows = &mut self.catalog.follows;
        follows.retry.insert(url.to_owned(), now() + RETRY_SECONDS);
        follows.pause = now() + PAUSE_SECONDS;
        follows.errors.insert(url.to_owned(), error);
    }

    pub(super) fn finish_watch(&mut self, gather: &Gather, watch: Watch) {
        if watch.listed.is_empty() {
            let error = gather.failed.first().cloned().unwrap_or_else(|| "The page listed no releases.".into());
            self.postpone(&watch.url, error);
            return;
        }
        self.catalog.follows.pause = now() + PAUSE_SECONDS;
        self.catalog.follows.errors.remove(&watch.url);
        self.catalog.follows.retry.remove(&watch.url);
        let reset = watch.first || watch.too_many();
        let Some(artist) = self.settings.saved.artists.iter_mut().find(|artist| artist.url == watch.url) else { return };
        artist.checked = now();
        // A release that could not be read stays new, for the next time.
        artist.seen.extend(if reset { watch.listed } else { watch.read });
        let (name, auto) = (artist.name.clone(), artist.auto);
        if !reset && let Some(release) = gather.first_release() {
            artist.latest = Some((release, now()));
        }
        if reset {
            if !watch.first {
                self.warn(format!("{name}'s page looks different now, so nothing was added. Later releases will be."));
            }
            self.save_settings();
            return;
        }
        let known = self.known_tracks().into_iter().chain(self.settings.saved.later.iter().map(|item| canonical(&item.url))).collect();
        let (mut tracks, _) = gather.tracks(&known);
        // Close matches stay in the list, for the user to decide.
        let mut sure = Vec::new();
        tracks.retain(|item| {
            let level = self.plex.find(&item.url, &item.title, &item.detail).map(|found| found.level);
            if level.is_none() {
                sure.push(item.url.clone());
            }
            level != Some(Level::Same)
        });
        let count = tracks.len();
        self.settings.saved.later.extend(tracks.into_iter().map(|item| Bookmark {
            title: format!("{} · {}", item.title, item.detail),
            url: item.url,
            tracks: Vec::new(),
            artwork: item.artwork,
        }));
        self.save_settings();
        if count > 0 {
            let queued = if auto && !sure.is_empty() && sure.len() <= MAX_AUTO { self.queue_later(&sure).min(count) } else { 0 };
            let tracks = |count: usize| format!("{count} track{}", if count == 1 { "" } else { "s" });
            let message = match (queued, count - queued) {
                (0, _) => format!("New from {name}: {} waiting on the Downloads page.", tracks(count)),
                (_, 0) => format!("New from {name}: {} added to the queue.", tracks(queued)),
                (_, left) => format!("New from {name}: {} added to the queue, {left} waiting on the Downloads page.", tracks(queued)),
            };
            self.success(message.clone());
            if !crate::headless() && !cfg!(test) {
                self.background_opt(move || {
                    let _ = notify_rust::Notification::new().summary("NuudlTunes · New Release").body(&message).show();
                    None
                });
            }
        }
    }
}
