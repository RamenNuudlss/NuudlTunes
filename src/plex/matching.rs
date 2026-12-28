//! Decides whether two descriptions name the same recording. Unsure cases are [`Level::Close`],
//! which the user is asked about.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use unicode_normalization::UnicodeNormalization;

/// How far two lengths of one recording may be apart.
const DURATION_SLACK_MS: u64 = 7_000;
/// Titles an artist uses again and again, which only mean the same track on the same album.
const GENERIC: &[&str] = &["intro", "outro", "interlude", "skit", "untitled", "prelude", "prologue", "epilogue", "overture", "reprise", "finale"];
/// Words in an album's name that say its tracks are other versions.
const VERSIONS: &[&str] = &["live", "unplugged", "acoustic", "instrumental", "instrumentals", "karaoke", "demo", "demos", "remix", "remixes", "remixed"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub title: String,
    /// The album's artist.
    pub artist: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub track_artist: String,
    pub album: String,
    pub duration_ms: u64,
    /// Downloaded by NuudlTunes and not seen in Plex yet.
    #[serde(skip)]
    pub local: bool,
}

impl Track {
    /// "Golden" by HUNTR/X in Plex (KPop Demon Hunters)
    pub fn describe(&self) -> String {
        let artist = if self.track_artist.is_empty() { &self.artist } else { &self.track_artist };
        let place = if self.local { "from an earlier download" } else { "in Plex" };
        let album = if self.album.is_empty() { String::new() } else { format!(" ({})", self.album) };
        format!("\"{}\" by {artist} {place}{album}", self.title)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Perhaps another version: live, a remaster, a remix, another length.
    Close,
    Same,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub level: Level,
    pub track: Track,
}

/// Lower case letters and digits without accents, words one space apart.
fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    let mut push = |c: char, out: &mut String| {
        if c == ' ' {
            gap = true;
            return;
        }
        if std::mem::take(&mut gap) && !out.is_empty() {
            out.push(' ');
        }
        out.push(c);
    };
    for c in text.nfkd().flat_map(char::to_lowercase) {
        match c {
            '\u{300}'..='\u{36f}' | '\'' | '’' | '‘' | '`' => {}
            '&' | '+' => " and ".chars().for_each(|c| push(c, &mut out)),
            '$' => push('s', &mut out),
            c if c.is_alphanumeric() => push(c, &mut out),
            _ => push(' ', &mut out),
        }
    }
    out
}

/// Text to compare that never comes out empty: names of symbols alone stay as they are.
fn key(text: &str) -> String {
    let normal = normalize(text);
    if normal.is_empty() { text.trim().to_lowercase() } else { normal }
}

fn artist_key(text: &str) -> String {
    let key = key(text);
    key.strip_prefix("the ").map(str::to_owned).unwrap_or(key)
}

/// Whether a part of a title says nothing about which version it is.
fn is_note(part: &str) -> bool {
    let part = normalize(part);
    ["feat ", "ft ", "featuring ", "with ", "from "].iter().any(|start| part.starts_with(start))
        || matches!(part.as_str(), "" | "explicit" | "album version" | "original version")
}

/// Cuts "Song feat. Someone" after the song.
fn without_guest(text: &str) -> &str {
    // ASCII lowering keeps byte positions.
    let lower = text.to_ascii_lowercase();
    let end = [" feat. ", " feat ", " ft. ", " ft ", " featuring "].iter().filter_map(|word| lower.find(word)).min();
    &text[..end.unwrap_or(text.len())]
}

/// A title as its song and its version: "Song (2011 Remaster)" is "song" and "2011 remaster".
fn split_title(title: &str) -> (String, String) {
    let (song, versions) = title_parts(title);
    (song, versions.join(" "))
}

/// A title's song and, in order of the alphabet, what else stands in brackets or after dashes.
fn title_parts(title: &str) -> (String, Vec<String>) {
    let mut plain = String::new();
    let mut parts: Vec<String> = Vec::new();
    let mut open: Option<(char, String)> = None;
    for c in title.chars() {
        match (&mut open, c) {
            // A title may start with brackets: "(I Can't Get No) Satisfaction".
            (None, '(' | '[') if !plain.trim().is_empty() => open = Some((if c == '(' { ')' } else { ']' }, String::new())),
            (Some((close, _)), c) if c == *close => parts.extend(open.take().map(|(_, part)| part)),
            (Some((_, part)), c) => part.push(c),
            (None, c) => plain.push(c),
        }
    }
    parts.extend(open.map(|(_, part)| part));
    let mut pieces = plain.split(" - ");
    let song = without_guest(pieces.next().unwrap_or_default()).to_owned();
    parts.extend(pieces.map(str::to_owned));
    let mut versions: Vec<String> = parts.iter().filter(|part| !is_note(part)).map(|part| normalize(without_guest(part))).collect();
    versions.sort();
    (key(&song), versions)
}

/// The names in an artist line: every credit in full, and the people in it.
#[derive(Default)]
struct Names {
    whole: BTreeSet<String>,
    pieces: BTreeSet<String>,
}

impl Names {
    fn read<'a>(lines: impl IntoIterator<Item = &'a str>) -> Self {
        let mut names = Self::default();
        for line in lines.into_iter().filter(|line| !line.trim().is_empty()) {
            names.whole.insert(artist_key(line));
            let lower = line.to_lowercase();
            let mut rest = vec![lower.as_str()];
            for cut in [",", ";", "&", "+", " feat. ", " feat ", " ft. ", " featuring ", " x ", " and ", " with ", " / "] {
                rest = rest.into_iter().flat_map(|part| part.split(cut)).collect();
            }
            names.pieces.extend(rest.into_iter().filter(|part| !part.trim().is_empty()).map(artist_key));
        }
        names
    }

    /// Same when one side's full credit is on the other; close when only a person is shared.
    fn compare(&self, other: &Self) -> Option<Level> {
        if self.whole.iter().any(|name| other.whole.contains(name) || other.pieces.contains(name)) || other.whole.iter().any(|name| self.pieces.contains(name)) {
            Some(Level::Same)
        } else {
            self.pieces.iter().any(|name| other.pieces.contains(name)).then_some(Level::Close)
        }
    }
}

/// The parts of a catalog line such as "HUNTR/X · KPop Demon Hunters".
fn segments(line: &str) -> Vec<&str> {
    line.split(['·', '•', '|']).map(str::trim).filter(|part| !part.is_empty()).collect()
}

fn versions(album: &str) -> BTreeSet<&'static str> {
    let normal = normalize(album);
    normal.split(' ').filter_map(|word| VERSIONS.iter().find(|version| **version == word).copied()).collect()
}

/// Tracks by the song in their title.
#[derive(Default)]
pub struct Index {
    tracks: Vec<Track>,
    songs: HashMap<String, Vec<usize>>,
    albums: HashMap<(String, String), Vec<usize>>,
}

impl Index {
    pub fn new(tracks: Vec<Track>) -> Self {
        let mut index = Self::default();
        for track in tracks {
            index.add(track);
        }
        index
    }

    pub fn add(&mut self, track: Track) {
        let at = self.tracks.len();
        self.songs.entry(split_title(&track.title).0).or_default().push(at);
        if !track.album.is_empty() && !track.local {
            self.albums.entry(split_title(&track.album)).or_default().push(at);
        }
        self.tracks.push(track);
    }

    pub fn len(&self) -> usize {
        self.tracks.iter().filter(|track| !track.local).count()
    }

    pub(super) fn take_local(&mut self) -> Vec<Track> {
        std::mem::take(&mut self.tracks).into_iter().filter(|track| track.local).collect()
    }

    /// The best match for a track. `artist` may be a catalog line that names the album too, and
    /// an empty `album` or a length of 0 is unknown.
    pub fn find(&self, title: &str, artist: &str, album: &str, duration_ms: u64) -> Option<Match> {
        let (song, version) = split_title(title);
        let candidates = self.songs.get(&song)?;
        let parts: Vec<(&str, Names)> = segments(artist).into_iter().map(|part| (part, Names::read([part]))).collect();
        let mut best: Option<(Level, &Track)> = None;
        for track in candidates.iter().map(|at| &self.tracks[*at]) {
            let names = Names::read([track.artist.as_str(), track.track_artist.as_str()]);
            let Some(credit) = parts.iter().filter_map(|(_, part)| part.compare(&names)).max() else { continue };
            // What is left of the line once the artist is out may be the album.
            let albums: Vec<&str> = std::iter::once(album)
                .chain(parts.iter().filter(|(_, part)| part.compare(&names).is_none()).map(|(text, _)| *text))
                .filter(|text| !text.is_empty())
                .collect();
            let same_album = albums.iter().any(|text| key(text) == key(&track.album));
            // Titles that both say "live" need no album to tell.
            let told = !versions(&version).is_empty() && split_title(&track.title).1 == version;
            let same_kind = same_album || told || albums.iter().flat_map(|text| versions(text)).collect::<BTreeSet<_>>() == versions(&track.album);
            let same_length = duration_ms == 0 || track.duration_ms == 0 || duration_ms.abs_diff(track.duration_ms) <= DURATION_SLACK_MS;
            let same = credit == Level::Same
                && split_title(&track.title).1 == version
                && same_kind
                && same_length
                && (same_album || !GENERIC.contains(&song.as_str()));
            let level = if same { Level::Same } else { Level::Close };
            if best.is_none_or(|(found, _)| level > found) {
                best = Some((level, track));
            }
        }
        best.map(|(level, track)| Match { level, track: track.clone() })
    }

    /// How many tracks of an album Plex has.
    pub fn album_tracks(&self, title: &str, artist: &str) -> usize {
        let Some(found) = self.albums.get(&split_title(title)) else { return 0 };
        let wanted = Names::read(segments(artist));
        found.iter().filter(|at| Names::read([self.tracks[**at].artist.as_str()]).compare(&wanted) == Some(Level::Same)).count()
    }
}

/// Words that name an edition of a recording rather than another one.
const EDITIONS: &[&str] = &["remaster", "remastered", "digital", "digitally", "mono", "stereo", "single", "album", "version", "edition", "deluxe", "expanded", "anniversary", "bonus", "track", "reissue"];

/// A title without its edition: "Song - 2011 Remaster" is "song", "Song (Live)" stays live.
fn without_edition(title: &str) -> String {
    let (song, version) = split_title(title);
    if is_edition(&version) { song } else { format!("{song} ({version})") }
}

/// Whether the words of a version only name an edition: "2011 remaster", "20th anniversary", "".
fn is_edition(version: &str) -> bool {
    version.split(' ').all(|word| EDITIONS.contains(&word) || word.trim_end_matches(['s', 't', 'h', 'n', 'd', 'r']).bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether a search result is the wanted track: the same, or [`Level::Close`] for another edition
/// of the same recording. `None` for another version, such as a live one, or another song.
pub fn accepts(wanted: &Track, title: &str, line: &str) -> Option<Level> {
    let same = |track: Track, title: &str| Index::new(vec![track]).find(title, line, "", 0).is_some_and(|found| found.level == Level::Same);
    if same(wanted.clone(), title) {
        return Some(Level::Same);
    }
    let plain = Track { title: without_edition(&wanted.title), ..wanted.clone() };
    if same(plain, &without_edition(title)) {
        return Some(Level::Close);
    }
    // Under another name, with the wanted one in brackets: "Ieva's Polka (Ievan Polkka)".
    let (name, version) = split_title(&wanted.title);
    let mut parts = title_parts(title).1;
    let at = parts.iter().position(|part| *part == name && version.is_empty() && versions(part).is_empty() && !is_edition(part))?;
    parts.remove(at);
    (parts.iter().all(|part| is_edition(part)) && same(wanted.clone(), &wanted.title)).then_some(Level::Close)
}

/// A title as it is best searched for, without the guests and films that services write differently.
pub fn search_title(title: &str) -> &str {
    let lower = title.to_ascii_lowercase();
    let end = [" (feat", " [feat", " (ft", " [ft", " (with ", " [with ", " - from ", " (from ", " [from "].iter().filter_map(|word| lower.find(word)).min();
    without_guest(title[..end.unwrap_or(title.len())].trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artist: &str, album: &str) -> Track {
        Track { title: title.into(), artist: artist.into(), album: album.into(), duration_ms: 200_000, ..Track::default() }
    }

    fn level(have: Track, title: &str, line: &str, album: &str, duration: u64) -> Option<Level> {
        Index::new(vec![have]).find(title, line, album, duration).map(|found| found.level)
    }

    #[test]
    fn spelling_guests_and_credits_do_not_hide_a_song() {
        for (have, title, line) in [
            (track("Golden", "HUNTR/X", "KPop Demon Hunters"), "Golden", "HUNTR/X, EJAE, AUDREY NUNA"),
            (track("Halo", "Beyoncé", "I Am"), "HALO", "Beyonce"),
            (track("Don’t Stop", "The Beatles", "One"), "Don't Stop", "Beatles · One"),
            (track("Praise the Lord (Da Shine)", "A$AP Rocky", "Testing"), "Praise The Lord (Da Shine) (feat. Skepta)", "ASAP Rocky"),
            (track("Stay", "Post Malone", "B"), "Stay feat. Someone", "Post Malone"),
            (track("September", "Earth, Wind & Fire", "Best"), "September", "Earth, Wind & Fire"),
            (track("(I Can't Get No) Satisfaction", "The Rolling Stones", "Hot"), "(I Can’t Get No) Satisfaction", "The Rolling Stones"),
            (track("夜に駆ける", "YOASOBI", "THE BOOK"), "夜に駆ける", "YOASOBI"),
            (track("???", "Someone", "A"), "???", "Someone"),
        ] {
            assert_eq!(level(have, title, line, "", 0), Some(Level::Same), "{title}");
        }
    }

    #[test]
    fn a_compilation_track_is_found_by_its_own_artist() {
        let have = Track { track_artist: "Toto".into(), ..track("Africa", "Various Artists", "80s Hits") };
        assert_eq!(level(have, "Africa", "Toto", "", 0), Some(Level::Same));
    }

    #[test]
    fn other_versions_are_only_close() {
        for (have, title, line, album, duration) in [
            (track("Song", "Band", "A"), "Song (2011 Remaster)", "Band", "", 0),
            (track("Song - Remastered 2011", "Band", "A"), "Song", "Band", "", 0),
            (track("Song", "Band", "A"), "Song - Live at Wembley", "Band", "", 0),
            (track("Song", "Band", "Live at Wembley"), "Song", "Band", "", 0),
            (track("Song", "Band", "A"), "Song", "Band · Unplugged", "", 0),
            (track("Song", "Band", "A"), "Song", "Band", "A", 260_000),
            (track("Style", "Taylor Swift", "1989"), "Style (Taylor's Version)", "Taylor Swift", "", 0),
            (track("Intro", "Band", "First"), "Intro", "Band · Second", "", 0),
        ] {
            assert_eq!(level(have, title, line, album, duration), Some(Level::Close), "{title} / {line}");
        }
        assert_eq!(level(track("Intro", "Band", "First"), "Intro", "Band · First", "", 0), Some(Level::Same));
        assert_eq!(level(track("Song", "Band", "Live"), "Song", "Band", "Live", 0), Some(Level::Same));
    }

    #[test]
    fn a_search_result_may_be_another_edition_but_no_other_version() {
        let wanted = track("Song", "Band; Guest", "Album");
        for (title, line, found) in [
            ("Song", "Band · Album", Some(Level::Same)),
            ("Song (feat. Guest)", "Song · Band", Some(Level::Same)),
            ("Song - Remastered 2011", "Band", Some(Level::Close)),
            ("Song (20th Anniversary Edition)", "Band", Some(Level::Close)),
            ("Song (Live)", "Band", None),
            ("Song (Acoustic Version)", "Band", None),
            ("Song", "Band · Live at Wembley", None),
            ("Song", "Cover Band", None),
            ("Songs", "Band", None),
        ] {
            assert_eq!(accepts(&wanted, title, line), found, "{title} / {line}");
        }
        assert_eq!(accepts(&track("Song - 2011 Remaster", "Band", ""), "Song", "Band"), Some(Level::Close));
        let polka = track("Ievan Polkka", "Loituma", "");
        for (title, line, found) in [
            ("Ieva's Polka (Ievan Polkka)", "Loituma", Some(Level::Close)),
            ("Ieva's Polka (Ievan Polkka) (1996 Version)", "Loituma", Some(Level::Close)),
            ("Ieva's Polka (Ievan Polkka) [Radio Mix]", "Loituma", None),
            ("Ieva's Polka (Ievan Polkka)", "Someone Else", None),
        ] {
            assert_eq!(accepts(&polka, title, line), found, "{title} / {line}");
        }
        assert_eq!(accepts(&track("Live", "Band", ""), "Song (Live)", "Band"), None);
        assert_eq!(accepts(&track("Song (Live)", "Band", ""), "Song", "Band"), None);
        assert_eq!((search_title("Song - From 'Film' Original Motion Picture Soundtrack"), search_title("Song (From \"Film\")"), search_title("Song from Home")), ("Song", "Song", "Song from Home"));
        // As Spotify exports write it, and as others do.
        let film = track("Song - From 'Film' Original Motion Picture Soundtrack", "One Actor;Another Actor", "");
        for (title, line) in [("Song (From \"Film\")", "One Actor, Another Actor"), ("Song", "One Actor · Film (The Movie Soundtrack)")] {
            assert_eq!(accepts(&film, title, line), Some(Level::Same), "{title} / {line}");
        }
        assert_eq!((search_title("Song (feat. A) [Live]"), search_title("Song ft. B"), search_title("(Intro) Song")), ("Song", "Song", "(Intro) Song"));
    }

    #[test]
    fn other_songs_and_artists_do_not_match() {
        for (title, line) in [("Hurt", "Johnny Cash"), ("Hurting", "Nine Inch Nails"), ("Hurt", "")] {
            assert_eq!(level(track("Hurt", "Nine Inch Nails", "The Downward Spiral"), title, line, "", 0), None, "{title} / {line}");
        }
    }

    #[test]
    fn the_same_recording_wins_over_another_version() {
        let index = Index::new(vec![track("Song (Live)", "Band", "B"), track("Song", "Band", "A")]);
        assert_eq!(index.find("Song", "Band", "", 0).unwrap().track.album, "A");
        assert_eq!((index.album_tracks("A", "Band"), index.album_tracks("A", "Other")), (1, 0));
    }
}
