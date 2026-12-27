//! Collects every track of chosen albums, playlists and artists in the background, for Downloads.

use super::follow::Watch;
use super::{App, Item, Kind, MAX_CATALOG_ITEMS, OwnedProcess, ResultPage, read_page};
use crate::app::Msg;
use crate::plex::{Index, Level, Track};
use crate::runner::JobEvent;
use crate::{destination::canonical, protocol};
use std::collections::{BTreeSet, VecDeque};

const MAX_COLLECTIONS: usize = 1000;

/// Something to open, or a track to take as it is.
struct Source {
    item: Item,
    /// Who the tracks are by, when they do not say themselves.
    artist: String,
}

/// The tracks that came from one source.
struct Group {
    /// The album's name; empty for playlists and single tracks.
    album: String,
    tracks: Vec<Item>,
}

struct Open {
    source: Source,
    items: Vec<Item>,
    /// Albums that others made and the artist only appears on.
    guests: BTreeSet<String>,
    cursors: BTreeSet<String>,
    /// Stops the extension when collecting is cancelled.
    _process: OwnedProcess,
    page: Option<ResultPage>,
    error: Option<String>,
}

pub struct Gather {
    id: u64,
    /// Set while looking for a followed artist's new releases instead of collecting for Downloads.
    pub(super) watch: Option<Watch>,
    /// Set while only reading an album's track list, to its link.
    count: Option<String>,
    /// Track lists read on the way.
    lists: Vec<(String, Vec<Item>)>,
    provider: String,
    title: String,
    waiting: VecDeque<Source>,
    open: Option<Open>,
    seen: BTreeSet<String>,
    groups: Vec<Group>,
    done: usize,
    pub(super) failed: Vec<String>,
}

impl Gather {
    /// One in progress with nothing behind it, for a scene.
    pub fn sample() -> Self {
        let item = Item { kind: Kind::Album, title: "Sample Album".into(), detail: String::new(), url: "https://example.com/album/1".into(), artwork: None };
        Self {
            id: 0,
            watch: None,
            count: None,
            lists: Vec::new(),
            provider: "deezer-web".into(),
            title: "Sample Artist".into(),
            waiting: (0..9).map(|_| Source { item: item.clone(), artist: String::new() }).collect(),
            open: None,
            seen: BTreeSet::new(),
            groups: vec![Group { album: "Sample Album".into(), tracks: vec![item; 41] }],
            done: 3,
            failed: Vec::new(),
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// The name of the first release that had tracks.
    pub(super) fn first_release(&self) -> Option<String> {
        let group = self.groups.first()?;
        if group.album.is_empty() { group.tracks.first().map(|item| item.title.clone()) } else { Some(group.album.clone()) }
    }

    /// The album whose track list alone is being read, which happens unseen.
    pub(super) fn counting(&self) -> Option<&str> {
        self.count.as_deref()
    }

    /// Whether the user asked for this, so its progress shows.
    pub fn asked_for(&self) -> bool {
        self.watch.is_none() && self.count.is_none()
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn progress(&self) -> String {
        let tracks: usize = self.groups.iter().map(|group| group.tracks.len()).sum();
        let total = self.done + self.waiting.len() + usize::from(self.open.is_some());
        format!("{} of {total} opened · {tracks} track{} so far", self.done, if tracks == 1 { "" } else { "s" })
    }

    fn add(&mut self, album: String, tracks: Vec<Item>) {
        if !tracks.is_empty() {
            self.groups.push(Group { album, tracks });
        }
    }

    /// Sorts what a source had into tracks and more to open.
    fn take(&mut self, open: Open) {
        let Open { source, items, guests, .. } = open;
        let artist = if source.item.kind == Kind::Artist { source.item.title.clone() } else { source.artist };
        let (mut tracks, others): (Vec<_>, Vec<_>) = items.into_iter().partition(|item| item.kind == Kind::Track);
        for track in tracks.iter_mut().filter(|track| track.detail.trim().is_empty()) {
            track.detail.clone_from(&artist);
        }
        // An album's page often shows its cover once.
        for track in tracks.iter_mut().filter(|track| track.artwork.is_none() && source.item.kind == Kind::Album) {
            track.artwork.clone_from(&source.item.artwork);
        }
        if source.item.kind != Kind::Artist {
            if let Some(watch) = &mut self.watch {
                watch.read.insert(canonical(&source.item.url));
            }
            if source.item.kind == Kind::Album {
                self.lists.push((source.item.url.clone(), tracks.clone()));
            }
            self.add(if source.item.kind == Kind::Album { source.item.title } else { String::new() }, tracks);
            return;
        }
        let mut albums: Vec<_> = others.into_iter().filter(|item| item.kind == Kind::Album && !guests.contains(&item.url)).collect();
        // An artist's popular tracks are on the albums too.
        if !albums.is_empty() {
            tracks.clear();
        }
        if let Some(watch) = &mut self.watch {
            if albums.is_empty() {
                tracks = watch.new_releases(tracks);
                watch.read.extend(tracks.iter().map(|item| canonical(&item.url)));
            } else {
                albums = watch.new_releases(albums);
            }
        }
        self.add(String::new(), tracks);
        for item in albums {
            if self.seen.len() < MAX_COLLECTIONS && self.seen.insert(canonical(&item.url)) {
                self.waiting.push_back(Source { item, artist: artist.clone() });
            }
        }
    }

    /// Every track once, and how many repeats were left out. Of a song on several releases, the
    /// one on the largest stays.
    pub(super) fn tracks(&self, known: &BTreeSet<String>) -> (Vec<Item>, usize) {
        let mut order: Vec<usize> = (0..self.groups.len()).collect();
        order.sort_by_key(|at| std::cmp::Reverse(self.groups[*at].tracks.len()));
        let mut index = Index::default();
        let mut links = known.clone();
        let mut kept: Vec<Vec<Item>> = self.groups.iter().map(|_| Vec::new()).collect();
        let mut repeats = 0;
        for at in order {
            let group = &self.groups[at];
            for item in &group.tracks {
                let repeat = index.find(&item.title, &item.detail, &group.album, 0).is_some_and(|found| found.level == Level::Same);
                if links.insert(canonical(&item.url)) && !repeat {
                    kept[at].push(item.clone());
                } else {
                    repeats += 1;
                }
            }
            // Only now, so an album may have two tracks of one name.
            for item in &kept[at] {
                let artist = item.detail.split(['·', '•', '|']).next().unwrap_or_default().trim();
                index.add(Track { title: item.title.clone(), artist: artist.into(), album: group.album.clone(), ..Track::default() });
            }
        }
        (kept.into_iter().flatten().collect(), repeats)
    }
}

/// The albums of an artist's page that only stand under headings such as "Appears On".
fn guests(page: &ResultPage) -> BTreeSet<String> {
    let guest = |title: &str| {
        let title = title.to_lowercase();
        ["appears on", "featured on", "featuring", "related", "fans also"].iter().any(|word| title.contains(word))
    };
    let (theirs, own): (Vec<_>, Vec<_>) = page.sections.iter().partition(|section| guest(&section.title));
    let own: BTreeSet<&String> = own.into_iter().flat_map(|section| &section.urls).collect();
    theirs.into_iter().flat_map(|section| &section.urls).filter(|url| !own.contains(url)).cloned().collect()
}

impl App {
    /// Moves the catalog items `picked` to Downloads. Albums, playlists and artists are opened
    /// first to find their tracks.
    pub fn move_to_downloads(&mut self, mut picked: Vec<Item>) {
        for item in &mut picked {
            item.detail = self.catalog.credit(item);
        }
        if picked.is_empty() {
            return;
        }
        if picked.iter().all(|item| item.kind == Kind::Track) {
            self.send_tracks(picked);
            return;
        }
        self.stop_watching();
        if self.catalog.gather.is_some() {
            self.warn("Still collecting the last tracks. Wait for them or cancel first.");
            return;
        }
        if self.wait_for_import() {
            return;
        }
        let Some(provider) = self.catalog.request.as_ref().map(|request| request.provider.clone()).or_else(|| self.chosen_catalog_provider().map(|p| p.manifest.id.clone())) else {
            self.warn("The catalog extension is unavailable.");
            return;
        };
        let title = if let [only] = picked.as_slice() { only.title.clone() } else { format!("{} Selected Items", picked.len()) };
        self.catalog.selected.clear();
        self.start_gather(provider, title, picked, None);
    }

    pub(super) fn start_gather(&mut self, provider: String, title: String, picked: Vec<Item>, watch: Option<Watch>) {
        self.catalog.serial += 1;
        let mut gather = Gather {
            id: self.catalog.serial,
            watch,
            count: None,
            lists: Vec::new(),
            provider,
            title,
            waiting: VecDeque::new(),
            open: None,
            seen: BTreeSet::new(),
            groups: Vec::new(),
            done: 0,
            failed: Vec::new(),
        };
        for item in picked {
            if item.kind == Kind::Track {
                gather.add(String::new(), vec![item]);
            } else if gather.seen.insert(canonical(&item.url)) {
                gather.waiting.push_back(Source { artist: item.detail.clone(), item });
            }
        }
        self.catalog.gather = Some(gather);
        self.gather_next();
    }

    /// Reads the track list of one album, for [`App::album_coverage`].
    pub(super) fn start_count(&mut self, provider: String, item: Item) {
        let url = item.url.clone();
        self.start_gather(provider, item.title.clone(), vec![item], None);
        if let Some(gather) = &mut self.catalog.gather {
            gather.count = Some(url);
        }
    }

    pub fn cancel_gather(&mut self) {
        self.catalog.gather = None;
    }

    fn gather_next(&mut self) {
        let Some(gather) = &mut self.catalog.gather else { return };
        let Some(source) = gather.waiting.pop_front() else { return self.finish_gather() };
        self.gather_page(source, Vec::new(), BTreeSet::new(), BTreeSet::new(), None);
    }

    fn gather_page(&mut self, source: Source, items: Vec<Item>, guests: BTreeSet<String>, cursors: BTreeSet<String>, cursor: Option<String>) {
        let Some(gather) = &self.catalog.gather else { return };
        let process = self.run_catalog(&gather.provider, vec!["--browse".into(), source.item.url.clone()], cursor.as_deref(), {
            let id = gather.id;
            move |event| Msg::Gather(id, event)
        });
        match process {
            Ok(process) => {
                if let Some(gather) = &mut self.catalog.gather {
                    gather.open = Some(Open { source, items, guests, cursors, _process: OwnedProcess(process), page: None, error: None });
                }
            }
            Err(error) => {
                match self.catalog.gather.take().and_then(|gather| gather.watch) {
                    Some(watch) => self.postpone(&watch.url, error),
                    None => self.error(error),
                }
            }
        }
    }

    pub(crate) fn gather_event(&mut self, id: u64, event: JobEvent) {
        let Some(gather) = self.catalog.gather.as_mut().filter(|gather| gather.id == id) else { return };
        let Some(open) = &mut gather.open else { return };
        let exit = match event {
            JobEvent::Line(line) => {
                if let Some(page) = read_page(&line) {
                    open.page = Some(page);
                } else if let Some(error) = protocol::error_line(&line) {
                    open.error = Some(error);
                }
                return;
            }
            JobEvent::Exit(exit) => exit,
        };
        let Some(mut open) = gather.open.take() else { return };
        let page = open.page.take().filter(|_| matches!(exit, Ok(0)));
        let Some(page) = page else {
            gather.done += 1;
            let reason = open.error.take().map(|error| format!(" ({error})")).unwrap_or_default();
            gather.failed.push(format!("{}{reason}", open.source.item.title));
            // The tracks of earlier pages are left out too: half an album looks like a whole one.
            return self.gather_next();
        };
        open.guests.extend(guests(&page));
        open.items.extend(page.items);
        let next = page.next.filter(|next| !next.is_empty() && open.items.len() < MAX_CATALOG_ITEMS && open.cursors.insert(next.clone()));
        if next.is_some() {
            return self.gather_page(open.source, open.items, open.guests, open.cursors, next);
        }
        gather.done += 1;
        gather.take(open);
        for (url, tracks) in std::mem::take(&mut gather.lists) {
            self.count_read(&url, &tracks);
        }
        self.gather_next();
    }

    /// Links that are in the Library or the queue.
    pub(super) fn known_tracks(&self) -> BTreeSet<String> {
        self.library_url_set().into_iter().chain(self.jobs.iter().filter(|job| !job.is_finished()).map(|job| canonical(&job.original_url))).collect()
    }

    fn finish_gather(&mut self) {
        let Some(mut gather) = self.catalog.gather.take() else { return };
        if let Some(url) = gather.counting() {
            if !gather.failed.is_empty() {
                self.count_failed(url);
            }
            return;
        }
        if let Some(watch) = gather.watch.take() {
            return self.finish_watch(&gather, watch);
        }
        let (tracks, repeats) = gather.tracks(&self.known_tracks());
        let count = tracks.len();
        if let Some(first) = gather.failed.first() {
            let more = if gather.failed.len() > 1 { format!(" and {} more", gather.failed.len() - 1) } else { String::new() };
            self.warn(format!("Could not open {first}{more}, so those tracks are missing."));
        }
        if tracks.is_empty() {
            if gather.failed.is_empty() {
                self.success(if repeats > 0 { "Those tracks are all in the Library or queue." } else { "There were no tracks to download." });
            }
            return;
        }
        self.send_tracks(tracks);
        let left_out = if repeats > 0 { format!(" Left out {repeats} repeat{}.", if repeats == 1 { "" } else { "s" }) } else { String::new() };
        self.success(format!("Found {count} track{} in {}.{left_out}", if count == 1 { "" } else { "s" }, gather.title));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use crate::runner::JobHandle;
    use serde_json::json;

    fn item(kind: Kind, title: &str, detail: &str, id: &str) -> Item {
        Item { kind, title: title.into(), detail: detail.into(), url: format!("https://open.spotify.com/{}/{id}", kind.label().to_lowercase()), artwork: None }
    }

    fn json_item(kind: &str, title: &str, id: &str) -> serde_json::Value {
        json!({ "kind": kind, "title": title, "url": format!("https://open.spotify.com/{kind}/{id}") })
    }

    /// An app collecting `picked`, which opens pages when [`answer`] speaks for the extension.
    fn collecting(picked: Vec<Item>) -> (App, tempfile::TempDir) {
        let home = tempfile::tempdir().unwrap();
        let mut app = App::default();
        fixtures::catalog_batch(&mut app);
        app.paths.root = home.path().into();
        app.catalog.selected.clear();
        app.link = Some(crate::app::Link::new(std::sync::Arc::new(|| {})));
        for extension in &mut app.installed {
            extension.dir = home.path().join(&extension.manifest.id);
            extension.manifest.executable.insert(crate::extensions::platform().into(), "none".into());
        }
        app.move_to_downloads(picked);
        (app, home)
    }

    fn opened(app: &App) -> Option<&str> {
        Some(app.catalog.gather.as_ref()?.open.as_ref()?.source.item.title.as_str())
    }

    fn answer(app: &mut App, page: serde_json::Value) {
        let id = app.catalog.gather.as_ref().unwrap().id;
        app.gather_event(id, JobEvent::Line(format!("{}{}", protocol::PREFIX, json!({ "event": "catalog", "page": page }))));
        app.gather_event(id, JobEvent::Exit(Ok(0)));
    }

    fn ids(app: &App) -> Vec<&str> {
        app.url.text.split_whitespace().filter_map(|url| url.rsplit('/').next()).collect()
    }

    #[test]
    fn an_album_goes_to_downloads_with_all_its_pages() {
        let (mut app, _home) = collecting(vec![item(Kind::Album, "Album", "Band", "a")]);
        answer(&mut app, json!({ "title": "Album", "items": [json_item("track", "One", "1")], "next": "2" }));
        assert!(app.url.text.is_empty(), "nothing moves before the album is whole");
        answer(&mut app, json!({ "title": "Album", "items": [json_item("track", "Two", "2")], "next": null }));
        assert_eq!(ids(&app), ["1", "2"]);
        assert!(app.page == crate::app::Page::Downloads && app.catalog.gather.is_none());
    }

    #[test]
    fn an_artist_brings_every_album_once_and_no_guest_albums() {
        let (mut app, _home) = collecting(vec![item(Kind::Artist, "Band", "", "b")]);
        answer(&mut app, json!({
            "title": "Band", "next": null,
            "items": [json_item("track", "Hit", "hit"), json_item("album", "Hit", "single"), json_item("album", "Album", "a"), json_item("album", "Live in Rome", "l"), json_item("album", "Others", "o")],
            "sections": [
                { "title": "Singles", "urls": ["https://open.spotify.com/album/single"] },
                { "title": "Albums", "urls": ["https://open.spotify.com/album/a", "https://open.spotify.com/album/l"] },
                { "title": "Appears On", "urls": ["https://open.spotify.com/album/o"] }],
        }));
        assert_eq!(opened(&app), Some("Hit"));
        answer(&mut app, json!({ "title": "Hit", "items": [json_item("track", "Hit", "h1")], "next": null }));
        answer(&mut app, json!({ "title": "Album", "items": [json_item("track", "Hit", "h2"), json_item("track", "Deep Cut", "d")], "next": null }));
        assert_eq!(opened(&app), Some("Live in Rome"));
        answer(&mut app, json!({ "title": "Live in Rome", "items": [json_item("track", "Hit", "h3")], "next": null }));
        assert_eq!(ids(&app), ["h2", "d", "h3"], "the single repeats the album; the live version does not");
    }

    #[test]
    fn a_failed_album_does_not_stop_the_others() {
        let (mut app, _home) = collecting(vec![item(Kind::Album, "Gone", "Band", "g"), item(Kind::Track, "Alone", "Band", "t"), item(Kind::Album, "Album", "Band", "a")]);
        let id = app.catalog.gather.as_ref().unwrap().id;
        app.gather_event(id, JobEvent::Exit(Ok(1)));
        answer(&mut app, json!({ "title": "Album", "items": [json_item("track", "One", "1")], "next": null }));
        assert_eq!(ids(&app), ["t", "1"]);
    }

    #[test]
    fn collected_tracks_are_checked_against_plex() {
        let (mut app, _home) = collecting(vec![item(Kind::Album, "Sample Album", "Sample Artist", "a")]);
        fixtures::with_plex(&mut app);
        answer(&mut app, json!({ "title": "Sample Album", "items": [json_item("track", "Sample Track 2", "2"), json_item("track", "New", "n")], "next": null }));
        assert_eq!(app.plex.review.as_ref().unwrap().items.len(), 1);
        assert_eq!(app.plex.review.as_ref().unwrap().new, ["New"]);
        app.finish_plex_review();
        assert_eq!(ids(&app), ["n"]);
    }

    #[test]
    fn collected_tracks_are_queued_by_name_and_start_after_an_old_pause() {
        let mut album = item(Kind::Album, "Album", "Band", "a");
        album.artwork = Some("https://example.com/cover.jpg".into());
        let (mut app, _home) = collecting(vec![album]);
        answer(&mut app, json!({ "title": "Album", "items": [json_item("track", "One", "1")], "next": null }));
        // Left over from a queue that is empty by now.
        app.queue_paused = true;
        app.link = None;
        app.enqueue();
        let job = &app.jobs[0];
        assert_eq!((job.title.as_deref(), job.artist.as_deref(), job.artwork.as_deref()), (Some("One"), Some("Band"), Some("https://example.com/cover.jpg")));
        assert!(!app.queue_paused && app.next_startable() == Some(0), "nothing holds it back unseen");

        // A pause over waiting downloads is the user's, and is said.
        app.queue_paused = true;
        app.url = crate::compat::TextEdit::new("https://open.spotify.com/track/2");
        app.enqueue();
        assert!(app.queue_paused && app.next_startable().is_none() && app.jobs[1].title.is_none());
        assert!(app.notice.as_ref().unwrap().message.starts_with("The queue is paused."));
    }

    /// Has a followed artist's page show `albums`, whose tracks are named after them.
    fn look(app: &mut App, albums: &[&str]) {
        app.catalog.follows = Default::default();
        app.settings.saved.artists[0].checked = app.settings.saved.artists[0].checked.min(1);
        app.poll_artists(0.0, &mut crate::compat::Tx::new());
        assert_eq!(app.watching(), Some("https://open.spotify.com/artist/b"));
        let items: Vec<_> = albums.iter().map(|id| json_item("album", id, id)).collect();
        answer(app, json!({ "title": "Band", "items": items, "next": null }));
        while let Some(title) = opened(app).map(str::to_owned) {
            answer(app, json!({ "title": title, "items": [json_item("track", &title, &format!("t-{title}"))], "next": null }));
        }
    }

    fn waiting(app: &App) -> Vec<&str> {
        app.settings.saved.later.iter().filter_map(|item| item.url.rsplit('/').next()).collect()
    }

    #[test]
    fn a_followed_artist_brings_only_new_releases() {
        let (mut app, _home) = collecting(Vec::new());
        app.toggle_follow("Band", "https://open.spotify.com/artist/b", None);
        look(&mut app, &["Old", "Older"]);
        assert!(waiting(&app).is_empty() && app.settings.saved.artists[0].seen.len() == 2, "what is out already is only noted");
        look(&mut app, &["Old", "Older"]);
        assert!(waiting(&app).is_empty());
        look(&mut app, &["Fresh", "Old", "Older"]);
        assert_eq!(waiting(&app), ["t-Fresh"]);
        assert_eq!(app.settings.saved.artists[0].latest.as_ref().unwrap().0, "Fresh");
        assert!(app.url.text.is_empty() && app.jobs.is_empty(), "it waits for the user");
        look(&mut app, &["Fresh", "Old", "Older"]);
        assert_eq!(waiting(&app).len(), 1, "a release comes once");
        app.poll_artists(0.0, &mut crate::compat::Tx::new());
        assert!(app.watching().is_none(), "the next look is hours away");
        app.toggle_follow("Band", "https://open.spotify.com/artist/b", None);
        assert!(app.settings.saved.artists.is_empty());
    }

    #[test]
    fn automatic_downloads_queue_new_releases_and_leave_doubts_waiting() {
        let (mut app, _home) = collecting(Vec::new());
        fixtures::with_plex(&mut app);
        // Holds the queue, so nothing really runs.
        app.automation.start = Some(u64::MAX);
        app.url = crate::compat::TextEdit::new("https://tidal.com/track/1");
        app.set_auto_download_all(true);
        app.toggle_follow("Sample Artist", "https://open.spotify.com/artist/b", None);
        assert!(app.settings.saved.artists[0].auto);
        look(&mut app, &["Old"]);
        // The second is live in Plex and the third is there already.
        look(&mut app, &["Fresh", "Sample Track 3", "Sample Track 2", "Old"]);
        let queued: Vec<_> = app.jobs.iter().map(|job| job.original_url.as_str()).collect();
        assert_eq!(queued, ["https://open.spotify.com/track/t-Fresh"]);
        assert_eq!(waiting(&app), ["t-Sample Track 3"]);
        assert_eq!((app.jobs[0].title.as_deref(), app.jobs[0].artist.as_deref()), (Some("Fresh"), Some("Sample Artist")));
        assert_eq!(app.url.text, "https://tidal.com/track/1", "what the user was typing stays");
        app.set_auto_download("https://open.spotify.com/artist/b", false);
        look(&mut app, &["Newer", "Fresh", "Sample Track 3", "Sample Track 2", "Old"]);
        assert_eq!((app.jobs.len(), waiting(&app).len()), (1, 2));
    }

    #[test]
    fn new_releases_in_plex_and_sudden_floods_are_left_out() {
        let (mut app, _home) = collecting(Vec::new());
        fixtures::with_plex(&mut app);
        app.toggle_follow("Sample Artist", "https://open.spotify.com/artist/b", None);
        look(&mut app, &["Old"]);
        look(&mut app, &["Sample Track 2", "Old"]);
        assert!(waiting(&app).is_empty());
        let many: Vec<String> = (0..40).map(|i| format!("Album {i}")).collect();
        look(&mut app, &many.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(waiting(&app).is_empty() && app.settings.saved.artists[0].seen.len() == 42);
    }

    #[test]
    fn a_release_that_fails_comes_with_the_next_look_and_the_user_goes_first() {
        let (mut app, _home) = collecting(Vec::new());
        app.toggle_follow("Band", "https://open.spotify.com/artist/b", None);
        look(&mut app, &["Old"]);
        app.settings.saved.artists[0].checked = 1;
        app.catalog.follows = Default::default();
        app.poll_artists(0.0, &mut crate::compat::Tx::new());
        answer(&mut app, json!({ "title": "Band", "items": [json_item("album", "Fresh", "Fresh"), json_item("album", "Old", "Old")], "next": null }));
        let id = app.catalog.gather.as_ref().unwrap().id;
        app.gather_event(id, JobEvent::Exit(Ok(1)));
        assert!(waiting(&app).is_empty());
        app.settings.saved.artists[0].checked = 1;
        app.catalog.follows = Default::default();
        app.poll_artists(0.0, &mut crate::compat::Tx::new());
        app.move_to_downloads(vec![item(Kind::Album, "Wanted", "Band", "w")]);
        assert!(app.watching().is_none() && opened(&app) == Some("Wanted"));
        app.cancel_gather();
        look(&mut app, &["Fresh", "Old"]);
        assert_eq!(waiting(&app), ["t-Fresh"]);
    }

    /// The app on an artist's page that names its albums only "Album", as Spotify's does.
    fn on_artist_page() -> (App, tempfile::TempDir) {
        let (mut app, home) = collecting(Vec::new());
        fixtures::with_plex(&mut app);
        app.catalog.fixture_collection("https://open.spotify.com/artist/b");
        app.catalog.result = Some(serde_json::from_value(json!({ "title": "Sample Artist", "next": null, "items": [
            json_item("album", "Sample Album", "a"), { "kind": "album", "title": "New Album", "detail": "Album", "url": "https://open.spotify.com/album/n" }] })).unwrap());
        app.catalog.note_artist();
        (app, home)
    }

    #[test]
    fn albums_on_an_artist_page_say_how_much_of_them_is_in_plex() {
        let (mut app, _home) = on_artist_page();
        let albums = app.catalog.result.as_ref().unwrap().items.clone();
        for album in &albums {
            assert_eq!(app.catalog.credit(album), "Sample Artist");
            app.want_count(album.clone());
            app.want_count(album.clone());
        }
        app.poll_counts();
        assert_eq!(opened(&app), Some("Sample Album"));
        assert!(!app.catalog.gather.as_ref().unwrap().asked_for(), "it is not shown as something the user started");
        answer(&mut app, json!({ "title": "Sample Album", "items": [json_item("track", "Sample Track 2", "2"), json_item("track", "Sample Track 5", "5")], "next": null }));
        app.poll_counts();
        answer(&mut app, json!({ "title": "New Album", "items": [json_item("track", "Sample Track 2", "2"), json_item("track", "Sample Track 3", "3"), json_item("track", "New", "n")], "next": null }));
        let of = |album: &Item| app.album_coverage(album).map(|found| (found.same, found.close, found.total));
        assert_eq!((of(&albums[0]), of(&albums[1])), (Some((2, 0, 2)), Some((1, 1, 3))));
        assert!(app.url.text.is_empty() && app.catalog.gather.is_none());
        app.want_count(albums[0].clone());
        app.poll_counts();
        assert!(app.catalog.gather.is_none(), "a list is read once");
    }

    #[test]
    fn counting_gives_way_and_does_not_repeat_failures() {
        let (mut app, _home) = on_artist_page();
        let album = app.catalog.result.as_ref().unwrap().items[0].clone();
        app.want_count(album.clone());
        app.poll_counts();
        app.move_to_downloads(vec![album.clone()]);
        assert!(app.catalog.gather.as_ref().unwrap().asked_for());
        // The tracks name no artist; the page does.
        answer(&mut app, json!({ "title": "Sample Album", "items": [json_item("track", "Sample Track 2", "2")], "next": null }));
        assert!(app.plex.review.is_some());
        let other = app.catalog.result.as_ref().unwrap().items[1].clone();
        app.want_count(other.clone());
        app.poll_counts();
        let id = app.catalog.gather.as_ref().unwrap().id;
        app.gather_event(id, JobEvent::Exit(Ok(1)));
        app.want_count(other);
        app.poll_counts();
        assert!(app.catalog.gather.is_none());
    }

    #[test]
    fn cancelling_stops_the_extension_and_moves_nothing() {
        let (mut app, _home) = collecting(vec![item(Kind::Album, "Album", "Band", "a")]);
        let handle = JobHandle::detached();
        app.catalog.gather.as_mut().unwrap().open.as_mut().unwrap()._process = OwnedProcess(handle.clone());
        app.cancel_gather();
        assert!(handle.is_cancelled() && app.url.text.is_empty());
    }
}
