//! Requests to the Plex server. They only read, and the token travels in a header, never in a URL.

use super::Track;
use reqwest::{StatusCode, Url, blocking::Client};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::Read;
use std::net::IpAddr;
use std::time::Duration;

const PAGE: usize = 1000;
const MAX_TRACKS: usize = 1_000_000;
const MAX_BYTES: u64 = 64 << 20;
/// Plex's number for tracks.
const TRACK_TYPE: &str = "10";

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub server: String,
    pub token: String,
    pub library: Library,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config").field("server", &self.server).field("token", &"[hidden]").field("library", &self.library).finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub key: String,
    pub title: String,
}

#[derive(Deserialize)]
struct Answer<T> {
    #[serde(rename = "MediaContainer")]
    container: T,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Sections {
    #[serde(rename = "Directory")]
    directories: Vec<Section>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Section {
    key: String,
    title: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Page {
    total_size: Option<usize>,
    #[serde(rename = "Metadata")]
    metadata: Vec<Metadata>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Metadata {
    title: String,
    grandparent_title: String,
    parent_title: String,
    /// The track's own artist, when it is not the album's.
    original_title: String,
    duration: u64,
}

/// Whether `host` is on the user's own network, where Plex usually has no HTTPS.
fn is_local(host: &str) -> bool {
    match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            let [a, b, ..] = ip.octets();
            ip.is_private() || ip.is_loopback() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00 || (ip.segments()[0] & 0xffc0) == 0xfe80,
        Err(_) => !host.contains('.') || [".local", ".lan", ".home", ".internal", ".localdomain", ".home.arpa"].iter().any(|end| host.ends_with(end)),
    }
}

/// The server's address as requests use it: "192.168.1.5" becomes "http://192.168.1.5:32400".
pub fn address(typed: &str) -> Result<String, String> {
    const INVALID: &str = "Enter the server's address, such as 192.168.1.5:32400.";
    let typed = typed.trim();
    if typed.is_empty() {
        return Err(INVALID.into());
    }
    let mut url = if typed.contains("://") {
        Url::parse(typed)
    } else {
        Url::parse(&format!("http://{typed}")).and_then(|url| {
            if url.host_str().is_some_and(is_local) { Ok(url) } else { Url::parse(&format!("https://{typed}")) }
        })
    }
    .map_err(|_| INVALID)?;
    let host = url.host_str().ok_or(INVALID)?.to_owned();
    match url.scheme() {
        "https" => {}
        "http" if is_local(&host) => {
            // `port()` hides an explicit :80, which a proxy at home may use.
            if url.port().is_none() && !typed.trim_end_matches('/').ends_with(":80") {
                url.set_port(Some(32400)).map_err(|()| INVALID)?;
            }
        }
        "http" => return Err("Use https:// for a server outside your home network, so your Plex token stays private.".into()),
        _ => return Err(INVALID.into()),
    }
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    if url.path().starts_with("/web") {
        url.set_path("");
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn client(config: &Config) -> Result<Client, String> {
    let mut builder = Client::builder()
        .user_agent(concat!("NuudlTunes/", env!("CARGO_PKG_VERSION")))
        // A redirect could carry the token to another server.
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60));
    if Url::parse(&config.server).is_ok_and(|url| url.host_str().is_some_and(is_local)) {
        builder = builder.no_proxy();
    }
    builder.build().map_err(|e| e.to_string())
}

fn get<T: DeserializeOwned>(client: &Client, config: &Config, path: &str, query: &[(&str, String)]) -> Result<T, String> {
    let mut token = reqwest::header::HeaderValue::from_str(&config.token).map_err(|_| "The Plex token has characters it cannot have.")?;
    token.set_sensitive(true);
    let response = client
        .get(format!("{}{path}", config.server))
        .query(query)
        .header("X-Plex-Token", token)
        .header("X-Plex-Client-Identifier", "nuudltunes-plex-library")
        .header("X-Plex-Product", "NuudlTunes")
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                "The Plex server took too long to answer."
            } else {
                "Could not reach the Plex server. Check its address and that it is running."
            }
        })?;
    match response.status() {
        status if status.is_success() => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err("Plex did not accept the token.".into()),
        StatusCode::NOT_FOUND => return Err("Plex did not find that library. Connect again and choose it.".into()),
        status => return Err(format!("The Plex server answered with HTTP {}.", status.as_u16())),
    }
    let mut bytes = Vec::new();
    response.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|_| "The Plex server's answer was cut off.")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("The Plex server's answer was too large.".into());
    }
    serde_json::from_slice::<Answer<T>>(&bytes).map(|answer| answer.container).map_err(|_| "That address did not answer like a Plex server.".into())
}

/// The server's music libraries.
pub fn libraries(config: &Config) -> Result<Vec<Library>, String> {
    let sections: Sections = get(&client(config)?, config, "/library/sections", &[])?;
    Ok(sections.directories.into_iter().filter(|section| section.kind == "artist").map(|section| Library { key: section.key, title: section.title }).collect())
}

/// Every track of the chosen library, a page at a time.
pub fn tracks(config: &Config, progress: impl Fn(usize, usize)) -> Result<Vec<Track>, String> {
    if config.library.key.is_empty() || !config.library.key.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Choose a Plex music library.".into());
    }
    let client = client(config)?;
    let path = format!("/library/sections/{}/all", config.library.key);
    let mut tracks = Vec::new();
    let mut start = 0;
    loop {
        let query = [
            ("type", TRACK_TYPE.to_owned()),
            ("X-Plex-Container-Start", start.to_string()),
            ("X-Plex-Container-Size", PAGE.to_string()),
        ];
        let page: Page = get(&client, config, &path, &query)?;
        let count = page.metadata.len();
        start += count;
        tracks.extend(page.metadata.into_iter().filter(|item| !item.title.trim().is_empty()).map(|item| Track {
            title: item.title,
            artist: item.grandparent_title,
            track_artist: item.original_title,
            album: item.parent_title,
            duration_ms: item.duration,
            local: false,
        }));
        // Without a total, the server ignored the paging and sent everything.
        let total = page.total_size.unwrap_or(start);
        progress(start, total);
        if start >= total {
            return Ok(tracks);
        }
        if count == 0 {
            return Err("Plex sent only part of the library. Try again.".into());
        }
        if start >= MAX_TRACKS {
            return Err("This Plex library is too large.".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::address;

    #[test]
    fn addresses_are_completed_and_tokens_stay_off_open_networks() {
        for (typed, expected) in [
            ("192.168.4.25", "http://192.168.4.25:32400"),
            (" http://nas:32400/web/index.html#!/ ", "http://nas:32400"),
            ("tower.local:4000", "http://tower.local:4000"),
            ("http://nas:80", "http://nas"),
            ("plex.example.com", "https://plex.example.com"),
            ("https://example.com/plex/", "https://example.com/plex"),
            ("100.101.2.3", "http://100.101.2.3:32400"),
        ] {
            assert_eq!(address(typed).as_deref(), Ok(expected), "{typed}");
        }
        for typed in ["", "http://plex.example.com", "http://8.8.8.8:32400", "ftp://nas"] {
            assert!(address(typed).is_err(), "{typed}");
        }
    }
}
