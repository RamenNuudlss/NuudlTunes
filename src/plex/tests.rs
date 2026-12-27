//! The whole path against a small stand-in for a Plex server, and what the queue does with it.

use super::*;
use crate::fixtures;
use crate::runner::JobEvent;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TOKEN: &str = "right-token";

/// Serves two music libraries, one with `total` tracks, and records the request lines.
fn serve(total: usize) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok).take_while(|line| !line.is_empty());
            let Some(first) = lines.next() else { continue };
            let headers: Vec<String> = lines.collect();
            let allowed = headers.iter().any(|line| line.eq_ignore_ascii_case(&format!("x-plex-token: {TOKEN}")));
            let number = |name: &str| first.split(['?', '&', ' ']).find_map(|part| part.strip_prefix(name)?.strip_prefix('=')?.parse::<usize>().ok()).unwrap_or(0);
            let body = if first.contains("/library/sections/3/all") {
                let (start, size) = (number("X-Plex-Container-Start"), number("X-Plex-Container-Size"));
                let tracks: Vec<_> = (start..total.min(start + size))
                    .map(|i| serde_json::json!({"title": format!("Song {i}"), "grandparentTitle": "Band", "parentTitle": "Album", "duration": 180_000, "ratingKey": "1"}))
                    .collect();
                serde_json::json!({"MediaContainer": {"size": tracks.len(), "totalSize": total, "Metadata": tracks}})
            } else {
                serde_json::json!({"MediaContainer": {"Directory": [
                    {"key": "1", "title": "Movies", "type": "movie"}, {"key": "3", "title": "Music", "type": "artist"}, {"key": "7", "title": "Scores", "type": "artist"}]}})
            }
            .to_string();
            seen.lock().unwrap().push(first);
            let status = if allowed { "200 OK" } else { "401 Unauthorized" };
            let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    (address, requests)
}

fn app() -> (App, tempfile::TempDir) {
    let home = tempfile::tempdir().unwrap();
    let mut app = fixtures::app();
    app.paths = Paths { root: home.path().into() };
    app.link = Some(crate::app::Link::new(Arc::new(|| {})));
    (app, home)
}

fn wait(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while app.plex.busy {
        assert!(Instant::now() < deadline, "Plex never answered");
        app.drain_with(5.0, &mut crate::compat::Tx::new());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn connecting_reads_every_page_and_disconnecting_forgets_it() {
    let (address, requests) = serve(2300);
    let (mut app, _home) = app();
    app.open_plex();
    app.plex.server = TextEdit::new(&address);
    app.plex.token = TextEdit::new("wrong");
    app.connect_plex();
    wait(&mut app);
    assert_eq!(app.plex.error.as_deref(), Some("Plex did not accept the token."));

    app.plex.token = TextEdit::new(TOKEN);
    app.connect_plex();
    wait(&mut app);
    let names: Vec<_> = app.plex.choices.as_ref().unwrap().1.iter().map(|library| library.title.as_str()).collect();
    assert_eq!(names, ["Music", "Scores"], "only music libraries are offered");
    app.choose_plex_library(0);
    wait(&mut app);
    assert_eq!(app.plex.index.len(), 2300);
    assert!(app.plex.index.find("Song 2299", "Band", "", 0).is_some());
    assert!(!app.plex.open && app.plex.token.text.is_empty());
    assert!(requests.lock().unwrap().iter().all(|line| line.starts_with("GET ") && !line.contains(TOKEN)), "reads only, with no token in the address");

    let (config, cache) = load(&app.paths).unwrap();
    assert_eq!((config.token.as_str(), cache.tracks.len()), (TOKEN, 2300));
    assert!(!format!("{config:?}").contains(TOKEN));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(config_path(&app.paths)).unwrap().permissions().mode() & 0o077, 0, "only the user can read the token");
    }

    app.disconnect_plex();
    assert!(!app.plex.connected() && load(&app.paths).is_none());
}

#[test]
fn a_saved_token_never_goes_to_another_server() {
    let (address, requests) = serve(1);
    let (mut app, _home) = app();
    fixtures::with_plex(&mut app);
    app.open_plex();
    app.plex.server = TextEdit::new(&address);
    app.connect_plex();
    assert_eq!(app.plex.error.as_deref(), Some("Enter your Plex token."));
    assert!(!app.plex.busy && requests.lock().unwrap().is_empty());
}

#[test]
fn a_failed_refresh_keeps_the_last_list() {
    let (mut app, _home) = app();
    fixtures::with_plex(&mut app);
    // Nothing listens here.
    app.plex.config.as_mut().unwrap().server = "http://127.0.0.1:1".into();
    app.refresh_plex();
    wait(&mut app);
    assert!(app.plex.error.is_some());
    assert_eq!(app.plex.index.len(), 4);
}

#[test]
fn selected_tracks_in_plex_are_skipped_unless_ticked() {
    let mut app = App::default();
    fixtures::plex_review(&mut app);
    let review = app.plex.review.as_mut().expect("asks first");
    let found: Vec<_> = review.items.iter().map(|item| (item.title.as_str(), item.level)).collect();
    assert_eq!(found, [("Sample Track 2", Level::Same), ("Sample Track 3", Level::Close), ("Sample Track 5", Level::Same)]);
    assert!(app.url.text.is_empty());
    review.items[1].include = true;
    app.finish_plex_review();
    let numbers: Vec<_> = app.url.text.split(' ').map(|url| url.chars().last().unwrap()).collect();
    assert_eq!(numbers, ['1', '3', '4', '6']);
    assert!(app.plex.review.is_none());
}

#[test]
fn nothing_is_asked_without_plex() {
    let mut app = App::default();
    fixtures::catalog_batch(&mut app);
    app.prepare_catalog_tracks();
    assert!(app.plex.review.is_none());
    assert_eq!(app.url.text.split(' ').count(), 50);
}

#[test]
fn a_quick_download_asks_once() {
    let mut app = App::default();
    fixtures::catalog_results(&mut app);
    fixtures::with_plex(&mut app);
    let url = "https://www.deezer.com/track/3412534581";
    app.quick_queue_catalog_track(url.into(), "Golden".into());
    assert!(app.jobs.is_empty());
    app.plex.review.as_mut().unwrap().items[0].include = true;
    app.finish_plex_review();
    assert_eq!(app.jobs.len(), 1);
    assert!(app.jobs[0].control.plex_allowed);
    assert!(!app.plex.allows(url), "the approval was for this download only");
}

#[test]
fn a_pasted_link_stops_once_its_title_is_known() {
    let mut app = App::default();
    fixtures::plex_skipped(&mut app);
    let job = &app.jobs[0];
    assert_eq!(job.status, Status::Cancelled);
    assert!(job.control.plex_skip.as_deref().unwrap().contains("KPop Demon Hunters"));
    let id = job.id;
    app.retry_failed_jobs();
    assert_eq!(app.jobs[0].status, Status::Cancelled, "retrying everything leaves it skipped");

    app.download_despite_plex(id);
    assert_eq!(app.jobs[0].status, Status::Queued);
    app.jobs[0].status = Status::Running;
    app.jobs[0].handle = Some(crate::runner::JobHandle::detached());
    app.jobs[0].title = None;
    app.job_event(id, JobEvent::Line(r#"@flacora {"event":"track","title":"Golden","artist":"HUNTR/X"}"#.into()));
    assert!(!app.jobs[0].cancelling);
}

#[test]
fn a_new_download_counts_until_plex_has_it() {
    let mut app = App::default();
    fixtures::plex_library(&mut app);
    let id = fixtures::job(&mut app, "nereus", "https://tidal.com/track/9", Status::Done);
    let job = app.jobs.iter_mut().find(|job| job.id == id).unwrap();
    (job.title, job.artist) = (Some("Fresh".into()), Some("Band".into()));
    let job = app.jobs.iter().find(|job| job.id == id).unwrap();
    app.plex.remember(job);
    app.plex.set_tracks(Cache::default());
    let found = app.plex.find("https://tidal.com/track/10", "Fresh", "Band").unwrap();
    assert!(found.track.local);
    assert_eq!(app.plex.index.len(), 0);
}

#[test]
fn a_retried_download_is_checked_before_it_starts() {
    let mut app = App::default();
    fixtures::plex_skipped(&mut app);
    let job = &mut app.jobs[0];
    (job.status, job.control.plex_skip) = (Status::Queued, None);
    assert!(app.skip_if_in_plex(0));
    assert!(app.jobs[0].status == Status::Cancelled && app.jobs[0].control.plex_skip.is_some());
    app.jobs[0].control.plex_allowed = true;
    assert!(!app.skip_if_in_plex(0));
}
