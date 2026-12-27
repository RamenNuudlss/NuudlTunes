//! Reads lists of songs from CSV files, as playlist exporters and spreadsheets write them.

use super::valid_url;

/// More rows than this are split by hand: each may need a search of its own.
const MAX_ROWS: usize = 10_000;
const NO_HEADER: &str = "The first row must name the columns, such as Title and Artist.";

const TITLES: &[&str] = &["track name", "track title", "song title", "song name", "title", "track", "song", "name"];
const ARTISTS: &[&str] = &["artist name s", "artist names", "artist name", "track artist", "artists", "artist", "album artist", "album artist name s"];
const ALBUMS: &[&str] = &["album name", "album title", "album"];
const LINKS: &[&str] = &["track uri", "track url", "track link", "spotify track uri", "spotify track url", "spotify uri", "spotify url", "spotify track id", "spotify id", "uri", "url", "link"];
const LENGTHS: &[&str] = &["track duration ms", "duration ms", "length ms"];

/// One row: a song, or a whole album when it has no title.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub link: Option<String>,
}

impl Song {
    /// "Golden · HUNTR/X", or the link alone.
    pub fn describe(&self) -> String {
        let title = if self.title.is_empty() { &self.album } else { &self.title };
        let parts: Vec<&str> = [title.as_str(), &self.artist].into_iter().filter(|part| !part.is_empty()).collect();
        if parts.is_empty() { self.link.clone().unwrap_or_default() } else { parts.join(" · ") }
    }
}

/// The songs of a file, in its order.
pub fn read(bytes: &[u8]) -> Result<Vec<Song>, String> {
    let text = decode(bytes);
    let rows = split(&text, delimiter(&text));
    // Some exports put a line of their own above the names of the columns.
    let header = rows.iter().take(5).position(|row| {
        let names: Vec<String> = row.iter().map(|name| plain(name)).collect();
        let has = |known: &[&str]| names.iter().any(|name| known.contains(&name.as_str()));
        has(LINKS) || has(ARTISTS) && (has(TITLES) || has(ALBUMS))
    });
    let songs: Vec<Song> = match header {
        Some(at) => {
            let names: Vec<String> = rows[at].iter().map(|name| plain(name)).collect();
            let find = |known: &[&str]| known.iter().filter_map(|name| names.iter().position(|found| found == name)).collect::<Vec<usize>>();
            let (titles, artists, albums, links, lengths) = (find(TITLES), find(ARTISTS), find(ALBUMS), find(LINKS), find(LENGTHS));
            rows[at + 1..]
                .iter()
                .map(|row| {
                    let first = |columns: &[usize]| columns.iter().filter_map(|at| row.get(*at)).map(|cell| cell.trim()).find(|cell| !cell.is_empty()).unwrap_or_default().to_owned();
                    Song {
                        title: first(&titles),
                        artist: first(&artists),
                        album: first(&albums),
                        duration_ms: first(&lengths).parse().unwrap_or_default(),
                        link: links.iter().find_map(|at| link(row.get(*at)?, names[*at].contains("spotify"))),
                    }
                })
                .collect()
        }
        // A plain list of links needs no names.
        None => rows.iter().filter_map(|row| Some(Song { link: Some(row.iter().find_map(|cell| link(cell, false))?), ..Song::default() })).collect(),
    };
    let songs: Vec<Song> = songs.into_iter().filter(|song| *song != Song::default()).collect();
    if songs.is_empty() {
        return Err(if header.is_some() { "There are no songs in this file.".into() } else { NO_HEADER.into() });
    }
    if songs.len() > MAX_ROWS {
        return Err(format!("This file has {} songs. Split it into files of up to {MAX_ROWS}.", songs.len()));
    }
    Ok(songs)
}

/// Songs as a file that [`read`] takes again.
pub fn write(songs: &[Song]) -> String {
    let mut out = String::from("Title,Artist,Album,Link\n");
    for song in songs {
        for (at, cell) in [song.title.as_str(), &song.artist, &song.album, song.link.as_deref().unwrap_or_default()].into_iter().enumerate() {
            if at > 0 {
                out.push(',');
            }
            crate::library::write_csv_field(&mut out, cell);
        }
        out.push('\n');
    }
    out
}

/// Text of a file as spreadsheets save it: UTF-8, UTF-16 with a mark, or Western European.
fn decode(bytes: &[u8]) -> String {
    let wide = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| read(*pair)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => {
            let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
            std::str::from_utf8(bytes).map_or_else(|_| bytes.iter().map(|byte| char::from(*byte)).collect(), str::to_owned)
        }
    }
}

/// What separates the cells: whichever of the usual marks the first lines have most of.
fn delimiter(text: &str) -> char {
    let count = |mark: char| {
        let mut quoted = false;
        text.lines().take(5).flat_map(str::chars).filter(|c| {
            quoted ^= *c == '"';
            !quoted && *c == mark
        }).count()
    };
    // The first of equals, so a list of one column is a comma's.
    [',', ';', '\t'].into_iter().rev().max_by_key(|mark| count(*mark)).unwrap_or(',')
}

/// Cells by row. Quoted cells may hold delimiters, line ends and doubled quotes.
fn split(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            '\r' | '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                if row.iter().any(|cell| !cell.trim().is_empty()) {
                    rows.push(std::mem::take(&mut row));
                }
                row.clear();
            }
            c if c == delimiter && !quoted => row.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    row.push(cell);
    if row.iter().any(|cell| !cell.trim().is_empty()) {
        rows.push(row);
    }
    rows
}

/// A column's name in lower case words: "Artist Name(s)" is "artist name s".
fn plain(name: &str) -> String {
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The web address in a cell. `spotify` is whether its column holds bare Spotify ids.
fn link(cell: &str, spotify: bool) -> Option<String> {
    let cell = cell.trim();
    let is_id = |id: &str| id.len() == 22 && id.bytes().all(|byte| byte.is_ascii_alphanumeric());
    let id = cell.strip_prefix("spotify:track:").or(spotify.then_some(cell)).filter(|id| is_id(id));
    if let Some(id) = id {
        return Some(format!("https://open.spotify.com/track/{id}"));
    }
    valid_url(cell).filter(|_| !cell.contains(char::is_whitespace)).map(|url| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, artist: &str, album: &str, link: Option<&str>) -> Song {
        Song { title: title.into(), artist: artist.into(), album: album.into(), link: link.map(str::to_owned), duration_ms: 0 }
    }

    const ID: &str = "1BxfuPKGuaTgP7aM0Bbdwr";

    #[test]
    fn reads_what_playlist_exporters_write() {
        let url = format!("https://open.spotify.com/track/{ID}");
        let exportify = format!("\u{feff}\"Track URI\",\"Track Name\",\"Artist URI(s)\",\"Artist Name(s)\",\"Album Name\",\"Album Artist Name(s)\",\"Track Duration (ms)\"\r\n\"spotify:track:{ID}\",\"Golden, Pt. \"\"2\"\"\",\"spotify:artist:x\",\"HUNTR/X;EJAE\",\"KPop\",\"Various\",\"194000\"\r\n\"spotify:local:a:b:c:1\",\"Mine\",\"\",\"Me\",\"\",\"\",\"0\"\r\n");
        assert_eq!(read(exportify.as_bytes()).unwrap(), [Song { duration_ms: 194_000, ..song("Golden, Pt. \"2\"", "HUNTR/X;EJAE", "KPop", Some(&url)) }, song("Mine", "Me", "", None)]);

        let tune_my_music = format!("Track name,Artist name,Album,Playlist name,Type,ISRC,Spotify - id\nGolden,HUNTR/X,KPop,My List,Playlist,QZ1,{ID}\n");
        assert_eq!(read(tune_my_music.as_bytes()).unwrap(), [song("Golden", "HUNTR/X", "KPop", Some(&url))]);

        let shazam = "Shazam Library\nIndex,TagTime,Title,Artist,URL,TrackKey\n1,2026-01-01,\"Halo\",\"Beyoncé\",https://www.shazam.com/track/1/halo,1\n";
        assert_eq!(read(shazam.as_bytes()).unwrap(), [song("Halo", "Beyoncé", "", Some("https://www.shazam.com/track/1/halo"))]);

        let apple: Vec<u8> = [0xFF, 0xFE].into_iter().chain("Name\tArtist\tComposer\tAlbum\rHalo\tBeyoncé\t\tI Am\r".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(read(&apple).unwrap(), [song("Halo", "Beyoncé", "I Am", None)]);
    }

    #[test]
    fn reads_spreadsheets_albums_and_lists_of_links() {
        assert_eq!(read(b"Artist;Title\nBeyonc\xE9;Halo\n;\n").unwrap(), [song("Halo", "Beyoncé", "", None)]);
        assert_eq!(read(b"Artist,Album\nGreen Day,Dookie").unwrap(), [song("", "Green Day", "Dookie", None)]);
        assert_eq!(read(b"https://tidal.com/track/1\nhttps://tidal.com/track/2\n").unwrap(), [song("", "", "", Some("https://tidal.com/track/1")), song("", "", "", Some("https://tidal.com/track/2"))]);
        assert_eq!(read(b"title,artist\n\"Two\nLines\",Band\n").unwrap(), [song("Two\nLines", "Band", "", None)]);
    }

    #[test]
    fn says_what_is_wrong_with_other_files() {
        assert_eq!(read(b"Halo,Beyonce\n"), Err(NO_HEADER.into()));
        assert_eq!(read(b""), Err(NO_HEADER.into()));
        assert_eq!(read(b"Title,Artist\n,\n"), Err("There are no songs in this file.".into()));
        let many = format!("Title,Artist\n{}", "a,b\n".repeat(MAX_ROWS + 1));
        assert!(read(many.as_bytes()).unwrap_err().contains("Split it"));
        assert!(link("http://tidal.com/track/1", false).is_none() && link("file:///etc/passwd", false).is_none());
    }

    #[test]
    fn what_is_written_reads_back() {
        let songs = [song("A, \"B\"", "Band", "", None), song("", "", "", Some("https://tidal.com/track/1")), song("", "Band", "Album", None)];
        assert_eq!(read(write(&songs).as_bytes()).unwrap(), songs);
    }
}
