//! How much of each album on an artist's page is in Plex. The page only names the albums, so their
//! track lists are read in the background, one at a time, and kept on this computer.

use super::{App, Catalog, Item, Kind, follow::is_artist_url};
use crate::destination::canonical;
use crate::jobs::now;
use crate::store::{self, Paths};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

/// Track lists are read again after a month.
const KEEP_SECONDS: u64 = 30 * 86_400;
const MAX_ALBUMS: usize = 8000;
/// How many new lists may wait to be saved.
const UNSAVED: usize = 15;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Album {
    pub read: u64,
    /// Title and artist line of each track.
    pub tracks: Vec<(String, String)>,
}

#[derive(Default)]
pub struct Counts {
    pub albums: BTreeMap<String, Album>,
    waiting: VecDeque<Item>,
    failed: BTreeSet<String>,
    unsaved: usize,
    /// The artists of albums seen on their pages, for when an album is opened.
    artists: BTreeMap<String, String>,
}

impl Counts {
    pub(super) fn forget_waiting(&mut self) {
        self.waiting.clear();
        self.failed.clear();
    }
}

fn path(paths: &Paths) -> PathBuf {
    paths.root.join("album-tracks.json")
}

pub fn load(paths: &Paths) -> BTreeMap<String, Album> {
    let mut albums: BTreeMap<String, Album> = std::fs::read(path(paths)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let time = now();
    albums.retain(|_, album| time.saturating_sub(album.read) < KEEP_SECONDS);
    albums
}

/// Whether a line under a title says no name: "Album", "Single · 2024".
fn is_generic(detail: &str) -> bool {
    detail.split(['·', '•', '|', '-', ',']).map(|part| part.trim().to_lowercase()).all(|part| {
        matches!(part.as_str(), "" | "album" | "albums" | "single" | "ep" | "compilation" | "track" | "song" | "explicit") || part.bytes().all(|b| b.is_ascii_digit())
    })
}

impl Catalog {
    /// The artist whose page, or whose album opened from it, is showing.
    fn page_artist(&self) -> Option<&str> {
        let url = self.collection_url()?;
        if is_artist_url(url) {
            return self.result.as_ref().map(|page| page.title.as_str());
        }
        self.counts.artists.get(&canonical(url)).map(String::as_str)
    }

    pub fn on_artist_page(&self) -> bool {
        self.collection_url().is_some_and(is_artist_url)
    }

    /// The artist line of an item, from its page when it has none of its own.
    pub fn credit(&self, item: &Item) -> String {
        match self.page_artist() {
            Some(artist) if item.kind != Kind::Artist && is_generic(&item.detail) => artist.to_owned(),
            _ => item.detail.clone(),
        }
    }

    /// Remembers whose albums an artist's page listed.
    pub(super) fn note_artist(&mut self) {
        if !self.on_artist_page() {
            return;
        }
        let Some(page) = &self.result else { return };
        for item in page.items.iter().filter(|item| item.kind == Kind::Album) {
            self.counts.artists.insert(canonical(&item.url), page.title.clone());
        }
    }

    /// Whether an album's track list is still to come.
    pub fn count_pending(&self, url: &str) -> bool {
        let key = canonical(url);
        !self.counts.albums.contains_key(&key) && !self.counts.failed.contains(&key)
    }
}

impl App {
    /// Asks for an album's track list, once its card shows.
    pub fn want_count(&mut self, item: Item) {
        if self.link.is_some()
            && self.catalog.count_pending(&item.url)
            && !self.catalog.counts.waiting.iter().any(|waiting| waiting.url == item.url)
            && self.counting() != Some(item.url.as_str())
        {
            let detail = self.catalog.credit(&item);
            self.catalog.counts.waiting.push_back(Item { detail, ..item });
        }
    }

    fn counting(&self) -> Option<&str> {
        self.catalog.gather.as_ref()?.counting()
    }

    /// Reads the next track list when nothing else needs the catalog. Runs with every frame.
    pub fn poll_counts(&mut self) {
        if self.catalog.gather.is_some() || self.catalog.busy() || self.importing > 0 || self.link.is_none() || !self.loaded {
            return;
        }
        let Some(item) = self.catalog.counts.waiting.pop_front() else {
            if self.catalog.counts.unsaved > 0 {
                self.save_counts();
            }
            return;
        };
        let Some(provider) = self.catalog.request.as_ref().map(|request| request.provider.clone()) else { return };
        self.start_count(provider, item);
    }

    pub(super) fn count_failed(&mut self, url: &str) {
        self.catalog.counts.failed.insert(canonical(url));
    }

    pub(super) fn count_read(&mut self, url: &str, tracks: &[Item]) {
        if tracks.is_empty() {
            return self.count_failed(url);
        }
        let counts = &mut self.catalog.counts;
        let tracks = tracks.iter().map(|item| (item.title.clone(), item.detail.clone())).collect();
        let key = canonical(url);
        self.plex.forget_album(&key);
        counts.albums.insert(key, Album { read: now(), tracks });
        while counts.albums.len() > MAX_ALBUMS {
            let Some(oldest) = counts.albums.iter().min_by_key(|(_, album)| album.read).map(|(key, _)| key.clone()) else { break };
            counts.albums.remove(&oldest);
        }
        counts.unsaved += 1;
        if counts.unsaved >= UNSAVED {
            self.save_counts();
        }
    }

    fn save_counts(&mut self) {
        self.catalog.counts.unsaved = 0;
        let (path, albums) = (path(&self.paths), self.catalog.counts.albums.clone());
        // Losing this only means reading the lists again.
        self.background_opt(move || {
            let _ = serde_json::to_vec(&albums).map(|bytes| store::write_atomic(&path, &bytes));
            None
        });
    }

    /// How many of an album's tracks Plex has, once its track list was read.
    pub fn album_coverage(&self, item: &Item) -> Option<crate::plex::Coverage> {
        let key = canonical(&item.url);
        self.catalog.counts.albums.get(&key).and_then(|album| self.plex.coverage(&key, &item.title, &album.tracks))
    }
}
