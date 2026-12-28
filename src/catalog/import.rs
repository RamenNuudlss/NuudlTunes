//! Brings a CSV list of songs to Downloads: leaves out what the user has, takes links as they are
//! and searches the catalog for the rest.

use super::csv::{self, Song};
use super::{App, Item, Kind, OwnedProcess, ResultPage, read_page};
use crate::app::Msg;
use crate::compat::{FileDialogOptions, Tx};
use crate::destination::canonical;
use crate::plex::{Index, Level, Track, accepts, search_title};
use crate::protocol;
use crate::runner::JobEvent;
use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 32 * 1024 * 1024;
/// Searches at once; those of an extension that opens a browser run one by one.
const SEARCHES: usize = 3;
/// New songs taken from one list, each of which may need a search and becomes a download.
const MAX_NEW: usize = 10_000;
/// After this many failures in a row the service is not answering, and asking on is no use.
const MAX_FAILURES: usize = 6;
pub const EXTENSIONS: &[&str] = &["csv", "tsv", "txt"];

struct Search {
    row: usize,
    song: Song,
    _process: OwnedProcess,
    page: Option<ResultPage>,
    error: Option<String>,
}

pub struct Import {
    id: u64,
    name: String,
    provider: String,
    total: usize,
    /// Songs in Plex, the Library or the queue, and where.
    owned: Vec<(Song, String)>,
    repeats: usize,
    ready: Vec<(usize, Item)>,
    waiting: VecDeque<(usize, Song)>,
    running: Vec<Search>,
    missing: Vec<(usize, Song)>,
    failures: usize,
    /// Why searching ended early.
    stopped: Option<String>,
}

impl Import {
    /// One under way with nothing behind it, for a scene.
    pub fn sample() -> Self {
        let item = Item { kind: Kind::Track, title: "Sample Track".into(), detail: String::new(), url: "https://example.com/track/1".into(), artwork: None };
        Self {
            id: 0,
            name: "road trip.csv".into(),
            provider: String::new(),
            total: 540,
            owned: vec![(Song::default(), String::new()); 212],
            repeats: 0,
            ready: vec![(0, item); 61],
            waiting: vec![(0, Song::default()); 260].into(),
            running: Vec::new(),
            missing: Vec::new(),
            failures: 0,
            stopped: None,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn progress(&self) -> String {
        let left = self.waiting.len() + self.running.len();
        let mut parts = vec![format!("{} of {} songs checked", self.total - left, self.total), format!("{} found", self.ready.len())];
        if !self.owned.is_empty() {
            parts.push(format!("{} you already have", self.owned.len()));
        }
        parts.join(" · ")
    }
}

/// What came of an import, until the user closes it.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub name: String,
    pub total: usize,
    /// Songs the user has, and where.
    pub owned: Vec<(Song, String)>,
    pub repeats: usize,
    pub found: usize,
    pub missing: Vec<Song>,
    pub stopped: Option<String>,
    /// The list of songs that is open.
    pub open: Option<Listing>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listing {
    Owned,
    Missing,
}

impl Report {
    pub fn describe(&self) -> String {
        let mut parts = vec![format!("{} song{}", self.total, if self.total == 1 { "" } else { "s" })];
        for (count, what) in [(self.found, "found"), (self.owned.len(), "you already have"), (self.repeats, "listed twice"), (self.missing.len(), "not found")] {
            if count > 0 {
                parts.push(format!("{count} {what}"));
            }
        }
        parts.join(" · ")
    }
}

/// Whether a dropped or chosen file may be a list of songs.
pub fn is_list(path: &Path) -> bool {
    path.extension().is_some_and(|found| EXTENSIONS.iter().any(|known| found.eq_ignore_ascii_case(known)))
}

impl App {
    /// Asks for a file and imports it.
    pub fn choose_import(&mut self, tx: &mut Tx) {
        if self.import_running() {
            return;
        }
        let options = FileDialogOptions { title: "Import a List of Songs".into(), ..Default::default() }.filter("CSV Lists", EXTENSIONS);
        tx.open_file(options, |s: &mut App, result, _| match result {
            Ok(Some(path)) => s.import_list(path),
            Err(error) => s.error(error),
            Ok(None) => {}
        });
    }

    fn import_running(&mut self) -> bool {
        let running = self.catalog.import.is_some();
        if running {
            self.warn("Still importing the last list. Wait for it or cancel it first.");
        }
        running
    }

    pub fn import_list(&mut self, path: PathBuf) {
        if self.import_running() {
            return;
        }
        let work = move || {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let read = || {
                let size = std::fs::metadata(&path).map_err(|error| error.to_string())?.len();
                if size > MAX_BYTES {
                    return Err("The file is too large.".to_owned());
                }
                csv::read(&std::fs::read(&path).map_err(|error| error.to_string())?)
            };
            Msg::ImportRead(name, read())
        };
        if self.link.is_some() { self.background(work) } else { self.apply(work()) }
    }

    pub(crate) fn import_read(&mut self, name: String, songs: Result<Vec<Song>, String>) {
        if self.import_running() {
            return;
        }
        let songs = match songs {
            Ok(songs) => songs,
            Err(error) => return self.error(format!("Could not import {name}. {error}")),
        };
        self.catalog.serial += 1;
        let provider = self.chosen_catalog_provider().map(|provider| provider.manifest.id.clone()).unwrap_or_default();
        let mut import = Import {
            id: self.catalog.serial,
            name,
            provider,
            total: songs.len(),
            owned: Vec::new(),
            repeats: 0,
            ready: Vec::new(),
            waiting: VecDeque::new(),
            running: Vec::new(),
            missing: Vec::new(),
            failures: 0,
            stopped: None,
        };
        let known = self.known_tracks();
        let library = self.library_index();
        let (mut links, mut listed, mut albums) = (BTreeSet::new(), Index::default(), BTreeSet::new());
        for (row, mut song) in songs.into_iter().enumerate() {
            // Links to whole albums are no songs.
            song.link = song.link.filter(|link| !super::is_catalog_url(link));
            let link = song.link.as_deref().map(canonical);
            let same = |index: &Index| index.find(&song.title, &song.artist, &song.album, song.duration_ms).is_some_and(|found| found.level == Level::Same);
            let named = !song.title.is_empty() && !song.artist.is_empty();
            let place = if link.as_ref().is_some_and(|link| known.contains(link)) {
                Some("Its link is in the Library or the queue".to_owned())
            } else if !named {
                None
            } else if let Some(track) = self.plex.owned(&song.title, &song.artist, &song.album, song.duration_ms) {
                Some(format!("You have {track}"))
            } else {
                same(&library).then(|| "You have it in the Library".to_owned())
            };
            if let Some(place) = place {
                import.owned.push((song, place));
                continue;
            }
            let repeat = link.is_some_and(|link| !links.insert(link))
                || named && same(&listed)
                || song.title.is_empty() && !song.album.is_empty() && !albums.insert((song.album.to_lowercase(), song.artist.to_lowercase()));
            if repeat {
                import.repeats += 1;
                continue;
            }
            if named {
                listed.add(Track { title: song.title.clone(), artist: song.artist.clone(), album: song.album.clone(), ..Track::default() });
            }
            if import.ready.len() + import.waiting.len() >= MAX_NEW {
                import.stopped = Some(format!("Only the first {MAX_NEW} new songs were taken. Save the missing ones as a CSV and import that next."));
                import.missing.push((row, song));
                continue;
            }
            let direct = song.link.clone().filter(|link| crate::extensions::url_host(link).is_some_and(|host| self.route_download(&host).is_some()));
            if let Some(url) = direct {
                import.ready.push((row, Item { kind: Kind::Track, title: song.title, detail: song.artist, url, artwork: None }));
            } else if song.artist.is_empty() || song.title.is_empty() && song.album.is_empty() {
                import.missing.push((row, song));
            } else {
                import.waiting.push_back((row, song));
            }
        }
        if import.provider.is_empty() && !import.waiting.is_empty() {
            import.stopped = Some("Install a catalog extension to look up songs by name.".into());
            import.missing.extend(import.waiting.drain(..));
        }
        self.catalog.report = None;
        self.catalog.import = Some(import);
        self.import_next();
    }

    /// The Library's songs whose files are there.
    fn library_index(&self) -> Index {
        let mut index = Index::default();
        for entry in self.history.iter().filter(|entry| entry.main_file().and_then(|file| self.library_files.get(file)).is_none_or(|info| info.exists)) {
            index.add(Track { title: entry.title.clone(), artist: entry.artist.clone(), album: entry.album.clone(), ..Track::default() });
        }
        index
    }

    /// Starts searches while there is room for them.
    fn import_next(&mut self) {
        loop {
            let Some(import) = &mut self.catalog.import else { return };
            let provider = import.provider.clone();
            let alone = self.installed.iter().any(|item| item.manifest.id == provider && item.manifest.browser);
            let Some(import) = self.catalog.import.as_mut().filter(|import| import.running.len() < if alone { 1 } else { SEARCHES }) else { return };
            let Some((row, song)) = import.waiting.pop_front() else { return };
            let id = import.id;
            let title = if song.title.is_empty() { &song.album } else { &song.title };
            let artist = song.artist.split([',', ';']).next().unwrap_or_default().trim();
            // A leading dash would read as an option.
            let query: String = format!("{} {artist}", search_title(title)).trim_start_matches(['-', ' ']).chars().take(200).collect();
            match self.run_catalog(&provider, vec!["--search".into(), query], None, move |event| Msg::Import(id, row, event)) {
                Ok(process) => {
                    if let Some(import) = &mut self.catalog.import {
                        import.running.push(Search { row, song, _process: OwnedProcess(process), page: None, error: None });
                    }
                }
                Err(error) => {
                    if let Some(import) = &mut self.catalog.import {
                        import.missing.push((row, song));
                        import.missing.extend(import.waiting.drain(..));
                        import.stopped = Some(error);
                    }
                }
            }
        }
    }

    pub(crate) fn import_event(&mut self, id: u64, row: usize, event: JobEvent) {
        let Some(import) = self.catalog.import.as_mut().filter(|import| import.id == id) else { return };
        let Some(at) = import.running.iter().position(|search| search.row == row) else { return };
        let exit = match event {
            JobEvent::Line(line) => {
                let search = &mut import.running[at];
                if let Some(page) = read_page(&line) {
                    search.page = Some(page);
                } else if let Some(error) = protocol::error_line(&line) {
                    search.error = Some(error);
                }
                return;
            }
            JobEvent::Exit(exit) => exit,
        };
        let search = import.running.remove(at);
        match search.page.filter(|_| matches!(exit, Ok(0))) {
            Some(page) => {
                import.failures = 0;
                match choose(&search.song, page.items) {
                    Some(item) => import.ready.push((row, item)),
                    None => import.missing.push((row, search.song)),
                }
            }
            None => {
                import.failures += 1;
                import.missing.push((row, search.song));
                if import.failures >= MAX_FAILURES {
                    import.stopped = Some(search.error.unwrap_or_else(|| "The catalog stopped answering.".into()));
                    import.missing.extend(import.waiting.drain(..));
                }
            }
        }
        self.import_next();
    }

    /// Hands a finished import on, once nothing else the user started is collecting tracks. Runs
    /// with every frame.
    pub fn poll_import(&mut self) {
        let done = self.catalog.import.as_ref().is_some_and(|import| import.waiting.is_empty() && import.running.is_empty());
        if !done || self.catalog.gather.as_ref().is_some_and(super::gather::Gather::asked_for) || self.importing > 0 {
            return;
        }
        let Some(mut import) = self.catalog.import.take() else { return };
        import.ready.sort_by_key(|(row, _)| *row);
        import.missing.sort_by_key(|(row, _)| *row);
        let items: Vec<Item> = import.ready.into_iter().map(|(_, item)| item).collect();
        self.catalog.report = Some(Report {
            name: import.name.clone(),
            total: import.total,
            owned: import.owned,
            repeats: import.repeats,
            found: items.len(),
            missing: import.missing.into_iter().map(|(_, song)| song).collect(),
            stopped: import.stopped,
            open: None,
        });
        if !items.is_empty() {
            self.stop_watching();
            self.catalog.gather = None;
            self.start_gather(import.provider, import.name, items, None);
        }
    }

    pub fn cancel_import(&mut self) {
        self.catalog.import = None;
    }

    /// Saves the songs that were not found as a list that can be imported again.
    pub fn save_missing(&mut self, tx: &mut Tx) {
        let Some(report) = &self.catalog.report else { return };
        let text = csv::write(&report.missing);
        let stem = Path::new(&report.name).file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let options = FileDialogOptions { title: "Save Missing Songs".into(), file_name: Some(format!("{stem} missing.csv")), ..Default::default() }.filter("CSV", &["csv"]);
        tx.save_file(options, move |s: &mut App, result, _| match result {
            Ok(Some(mut path)) => {
                path.set_extension("csv");
                match crate::store::write_atomic(&path, text.as_bytes()) {
                    Ok(()) => s.success(format!("Saved the missing songs to {}.", path.display())),
                    Err(error) => s.error(format!("Could not save the list: {error}")),
                }
            }
            Err(error) => s.error(error),
            Ok(None) => {}
        });
    }
}

/// The search result that is the song: the exact one, or else another edition such as a remaster.
pub(crate) fn choose(song: &Song, items: Vec<Item>) -> Option<Item> {
    let (kind, title) = if song.title.is_empty() { (Kind::Album, &song.album) } else { (Kind::Track, &song.title) };
    let wanted = Track { title: title.clone(), artist: song.artist.clone(), album: if kind == Kind::Track { song.album.clone() } else { String::new() }, ..Track::default() };
    let mut edition = None;
    for item in items.into_iter().filter(|item| item.kind == kind) {
        match accepts(&wanted, &item.title, &item.detail) {
            Some(Level::Same) => return Some(item),
            Some(Level::Close) if edition.is_none() => edition = Some(item),
            _ => {}
        }
    }
    edition
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use serde_json::json;

    /// An app importing `list`, which searches when [`answer`] speaks for the extension. Its Plex
    /// has "Sample Track 1" to "4" by "Sample Artist".
    fn importing(list: &str) -> (App, tempfile::TempDir) {
        let home = tempfile::tempdir().unwrap();
        let mut app = App::default();
        fixtures::catalog_batch(&mut app);
        fixtures::with_plex(&mut app);
        app.paths.root = home.path().into();
        app.catalog.selected.clear();
        app.link = Some(crate::app::Link::new(std::sync::Arc::new(|| {})));
        for extension in &mut app.installed {
            extension.dir = home.path().join(&extension.manifest.id);
            extension.manifest.executable.insert(crate::extensions::platform().into(), "none".into());
        }
        app.import_read("list.csv".into(), csv::read(list.as_bytes()));
        (app, home)
    }

    fn searching(app: &App) -> Vec<&str> {
        app.catalog.import.iter().flat_map(|import| &import.running).map(|search| search.song.title.as_str()).collect()
    }

    /// Answers the search for `row` with results as (title, artist, id).
    fn answer(app: &mut App, row: usize, results: &[(&str, &str, &str)]) {
        let id = app.catalog.import.as_ref().unwrap().id;
        let items: Vec<_> = results.iter().map(|(title, artist, id)| json!({ "kind": "track", "title": title, "detail": artist, "url": format!("https://open.spotify.com/track/{id}") })).collect();
        let page = json!({ "event": "catalog", "page": { "title": "Search", "items": items, "next": null } });
        app.import_event(id, row, JobEvent::Line(format!("{}{page}", protocol::PREFIX)));
        app.import_event(id, row, JobEvent::Exit(Ok(0)));
    }

    fn ids(app: &App) -> Vec<&str> {
        app.url.text.split_whitespace().filter_map(|url| url.rsplit('/').next()).collect()
    }

    #[test]
    fn a_list_leaves_out_what_is_there_and_searches_for_the_rest() {
        let (mut app, _home) = importing(
            "Title,Artist,Link\nSample Track 2,Sample Artist,\nOne,Band,\nLinked,Band,https://open.spotify.com/track/linked\nTwo,Band,\nOne,Band,\nThree,Band,\nFour,Band,\nNobody,,\n",
        );
        assert_eq!(searching(&app), ["One", "Two", "Three"], "a few at a time");
        answer(&mut app, 3, &[("Two (Live)", "Band", "live"), ("Two - Remastered 2011", "Band", "remaster")]);
        assert_eq!(searching(&app), ["One", "Three", "Four"]);
        app.poll_import();
        assert!(app.url.text.is_empty(), "nothing moves before the list is through");
        answer(&mut app, 1, &[("One", "Tribute Band", "wrong"), ("One", "Band · Album", "one")]);
        answer(&mut app, 5, &[("Three (Live)", "Band", "live3")]);
        answer(&mut app, 6, &[]);
        app.poll_import();
        assert_eq!(ids(&app), ["one", "linked", "remaster"], "in the order of the list");
        let report = app.catalog.report.as_ref().unwrap();
        assert!(report.owned[0].0.title == "Sample Track 2" && report.owned[0].1.starts_with("You have \"Sample Track 2\" by Sample Artist in Plex"));
        assert_eq!(report.missing.iter().map(Song::describe).collect::<Vec<_>>(), ["Three · Band", "Four · Band", "Nobody"]);
        assert_eq!(report.describe(), "8 songs · 3 found · 1 you already have · 1 listed twice · 3 not found");
        assert!(app.catalog.import.is_none() && app.page == crate::app::Page::Downloads);
    }

    #[test]
    fn albums_in_a_list_are_opened_for_their_tracks() {
        let (mut app, _home) = importing("Artist,Album\nBand,Album\nBand,album\n");
        let id = app.catalog.import.as_ref().unwrap().id;
        let page = json!({ "event": "catalog", "page": { "title": "Search", "next": null, "items": [
            { "kind": "track", "title": "Album", "detail": "Band", "url": "https://open.spotify.com/track/t" },
            { "kind": "album", "title": "Album (Deluxe Edition)", "detail": "Band", "url": "https://open.spotify.com/album/a" }] } });
        app.import_event(id, 0, JobEvent::Line(format!("{}{page}", protocol::PREFIX)));
        app.import_event(id, 0, JobEvent::Exit(Ok(0)));
        app.poll_import();
        assert!(app.catalog.gather.as_ref().unwrap().asked_for() && app.url.text.is_empty());
        assert_eq!(app.catalog.report.as_ref().unwrap().repeats, 1);
    }

    #[test]
    fn a_service_that_stops_answering_ends_the_search() {
        let rows: String = (0..20).map(|n| format!("Song {n},Band\n")).collect();
        let (mut app, _home) = importing(&format!("Title,Artist\n{rows}"));
        let id = app.catalog.import.as_ref().unwrap().id;
        for row in 0..MAX_FAILURES + SEARCHES - 1 {
            app.import_event(id, row, JobEvent::Line("Error: Too many requests".into()));
            app.import_event(id, row, JobEvent::Exit(Ok(1)));
        }
        app.poll_import();
        let report = app.catalog.report.as_ref().unwrap();
        assert_eq!((report.missing.len(), report.found, report.stopped.as_deref()), (20, 0, Some("Too many requests")));
        assert_eq!(csv::read(csv::write(&report.missing).as_bytes()).unwrap(), report.missing, "the rest can be imported again");
    }

    #[test]
    fn a_whole_library_is_checked_and_only_new_songs_count() {
        let owned = "Sample Track 2,Sample Artist,\n".repeat(30_000);
        let new: String = (0..MAX_NEW + 5).map(|n| format!("Song {n},Band,https://open.spotify.com/track/{n}\n")).collect();
        let (mut app, _home) = importing(&format!("Title,Artist,Link\n{owned}{new}"));
        app.poll_import();
        let report = app.catalog.report.as_ref().unwrap();
        assert_eq!((report.owned.len(), report.found, report.missing.len()), (30_000, MAX_NEW, 5));
        assert!(report.stopped.as_ref().unwrap().starts_with("Only the first 10000 new songs"));
        assert_eq!(app.url.text.split(' ').count(), MAX_NEW);
    }

    #[test]
    fn cancelling_and_unreadable_files_change_nothing() {
        let (mut app, _home) = importing("Title,Artist\nOne,Band\n");
        app.cancel_import();
        app.poll_import();
        assert!(app.url.text.is_empty() && app.catalog.report.is_none());
        app.import_read("photo.csv".into(), csv::read(b"no,names\n"));
        assert!(app.catalog.import.is_none());
        assert!(app.notice.as_ref().unwrap().message.starts_with("Could not import photo.csv."));
    }
}
