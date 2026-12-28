//! Finds newer versions of NuudlTunes on its public GitHub Releases, and installs them in place.

use crate::helpers::Asset;
use reqwest::{StatusCode, Url, blocking::Client, header};
use semver::Version;
use serde::Deserialize;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// The Flacora release this app works like, which extensions are told.
pub const FLACORA_VERSION: &str = "1.1.0";
const LATEST_RELEASE: &str = "https://api.github.com/repos/RamenNuudlss/NuudlTunes/releases/latest";
const RELEASE_PAGE: &str = "https://github.com/RamenNuudlss/NuudlTunes/releases/tag";
const DOWNLOADS: &str = "https://github.com/RamenNuudlss/NuudlTunes/releases/download/";
const MAX_RESPONSE_BYTES: u64 = 1024 * 1024;
const MAX_PACKAGE_BYTES: u64 = 512 * 1024 * 1024;
/// The start of a download's name beside the app, so a later start can clear away one that broke off.
const PARTIAL: &str = ".nuudltunes-update-";

/// The file of a release this system runs, named as `cargo xtask` names it.
const PACKAGE: Option<&str> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some("NuudlTunes-windows-x64.exe")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("NuudlTunes-linux-x64.AppImage")
} else {
    None
};

/// What takes the app's place once it has closed.
static RESTART: Mutex<Option<(PathBuf, bool)>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub url: Url,
    /// What is new, in Markdown.
    pub notes: String,
    /// The file for this system, when the release has one that can be checked.
    pub package: Option<Asset>,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    size: u64,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

pub fn check() -> Result<Option<Release>, String> {
    let client = crate::store::client()?;
    fetch(&client, LATEST_RELEASE)
}

fn fetch(client: &Client, endpoint: &str) -> Result<Option<Release>, String> {
    let response = client.get(endpoint)
        .header(header::ACCEPT, "application/vnd.github+json")
        .send()
        .map_err(|_| "Could not reach GitHub. Try again.".to_owned())?;
    let status = response.status();
    if status == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(format!("GitHub returned HTTP {}. Try again later.", status.as_u16()));
    }
    let mut bytes = Vec::new();
    response.take(MAX_RESPONSE_BYTES + 1).read_to_end(&mut bytes)
        .map_err(|_| "Could not read the GitHub release.".to_owned())?;
    if bytes.len() as u64 > MAX_RESPONSE_BYTES {
        return Err("GitHub's release response was too large.".to_owned());
    }
    let release: GitHubRelease = serde_json::from_slice(&bytes)
        .map_err(|_| "GitHub returned invalid release information.".to_owned())?;
    newer_than(CURRENT_VERSION, release, PACKAGE)
}

/// The release, when it is newer than `installed`, with its file named `package`.
fn newer_than(installed: &str, release: GitHubRelease, package: Option<&str>) -> Result<Option<Release>, String> {
    let tag = release.tag_name.trim();
    let version = Version::parse(tag.strip_prefix(['v', 'V']).unwrap_or(tag))
        .map_err(|_| "GitHub's release tag is not a valid version.".to_owned())?;
    let installed = Version::parse(installed).expect("Cargo package version");
    if !version.cmp_precedence(&installed).is_gt() {
        return Ok(None);
    }
    let mut url = Url::parse(RELEASE_PAGE).expect("GitHub release URL");
    url.path_segments_mut().expect("GitHub release path").push(tag);
    let package = release.assets.into_iter().find(|asset| Some(asset.name.as_str()) == package).and_then(|asset| {
        let sha256 = asset.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let sound = sha256.len() == 64 && sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) && (1..=MAX_PACKAGE_BYTES).contains(&asset.size);
        (sound && asset.browser_download_url.starts_with(DOWNLOADS)).then_some(Asset { name: asset.name, url: asset.browser_download_url, size: asset.size, sha256 })
    });
    Ok(Some(Release { version, url, notes: release.body.unwrap_or_default(), package }))
}

/// A newer release as scenes and tests show it.
pub fn sample(version: &Version, notes: &str) -> Release {
    let mut url = Url::parse(RELEASE_PAGE).expect("GitHub release URL");
    url.path_segments_mut().expect("GitHub release path").push(&format!("v{version}"));
    let name = "NuudlTunes-windows-x64.exe".to_owned();
    let package = Asset { url: format!("{DOWNLOADS}v{version}/{name}"), name, size: 41_000_000, sha256: "0".repeat(64) };
    Release { version: version.clone(), url, notes: notes.to_owned(), package: Some(package) }
}

/// The file the app was started from, when a newer one can take its place.
pub fn target() -> Option<PathBuf> {
    // `cargo run` keeps its own build.
    if cfg!(debug_assertions) || PACKAGE.is_none() {
        return None;
    }
    let path = if cfg!(target_os = "linux") { std::env::var_os("APPIMAGE").map(PathBuf::from)? } else { std::env::current_exe().ok()? };
    path.is_file().then_some(path)
}

/// Downloads `package`, checks it and puts it in the place of `target`, which may be running.
pub fn install(package: &Asset, target: &Path, stop: &AtomicBool, progress: impl FnMut(u64)) -> Result<(), String> {
    let client = Client::builder()
        .https_only(true)
        .user_agent(concat!("NuudlTunes/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(60 * 60))
        .build()
        .map_err(|e| e.to_string())?;
    install_with(&client, package, target, stop, progress)
}

fn install_with(client: &Client, package: &Asset, target: &Path, stop: &AtomicBool, progress: impl FnMut(u64)) -> Result<(), String> {
    let folder = target.parent().filter(|folder| !folder.as_os_str().is_empty()).ok_or("The app's folder is unknown.")?;
    // Beside the app, so moving it into place never copies.
    let mut file = tempfile::Builder::new().prefix(PARTIAL).suffix(".part").tempfile_in(folder)
        .map_err(|_| format!("NuudlTunes may not change files in {}. Get the new version from GitHub instead.", folder.display()))?;
    let response = client.get(&package.url).send().and_then(|r| r.error_for_status())
        .map_err(|e| format!("The download failed: {}.", e.without_url()))?;
    crate::helpers::copy_verified(Stoppable { inner: response, stop }, package, file.as_file_mut(), progress)
        .map_err(|e| format!("The download failed: {e}."))?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    // Closed first: Windows moves no open file.
    let path = file.into_temp_path();
    swap(&path, target).map_err(|e| format!("The new version could not be put in place: {e}."))
}

/// Ends a download at the next read after `stop` is set.
struct Stoppable<'a, R> {
    inner: R,
    stop: &'a AtomicBool,
}

impl<R: Read> Read for Stoppable<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(io::Error::other("cancelled"));
        }
        self.inner.read(buffer)
    }
}

/// Moves `new` to `target`. Windows overwrites no running program but lets it be renamed.
fn swap(new: &Path, target: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(new, fs::Permissions::from_mode(0o755))?;
    }
    if !cfg!(windows) {
        return fs::rename(new, target);
    }
    let old = (0..100).map(|n| aside(target, n)).find(|old| !old.exists() || fs::remove_file(old).is_ok())
        .ok_or_else(|| io::Error::other("older versions are still running"))?;
    patiently(|| fs::rename(target, &old))?;
    patiently(|| fs::rename(new, target)).inspect_err(|_| {
        let _ = fs::rename(&old, target);
    })
}

/// Where the running version waits to be deleted.
fn aside(target: &Path, n: usize) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(if n == 0 { ".old".to_owned() } else { format!(".{n}.old") });
    PathBuf::from(name)
}

/// Virus scanners hold a new file for a moment.
fn patiently<T>(mut work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut attempt = 0;
    loop {
        match work() {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && attempt < 6 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(250 * attempt));
            }
            result => return result,
        }
    }
}

/// Deletes what an update left beside the app: the version before it and downloads that broke off.
pub fn clean_up(target: &Path) {
    let (Some(folder), Some(name)) = (target.parent(), target.file_name().map(|name| name.to_string_lossy().into_owned())) else { return };
    let left = |entry: &fs::DirEntry| {
        let found = entry.file_name().to_string_lossy().into_owned();
        found.starts_with(PARTIAL) && found.ends_with(".part") || found.strip_prefix(&name).is_some_and(|rest| rest.starts_with('.') && rest.ends_with(".old"))
    };
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten().filter(left) {
        // The version before may still be closing.
        let _ = patiently(|| fs::remove_file(entry.path()));
    }
}

/// Has a new version that starts with this come to the front, as the user waits for it.
const FRONT: &str = "NUUDLTUNES_FRONT";

/// Starts `app` once this one has closed and let go of its files; in front, if the user `waits`
/// for it and has this one in front.
pub fn restart_on_exit(app: PathBuf, waits: bool) {
    *RESTART.lock().unwrap() = Some((app, waits && may_pass_on_front()));
}

/// Windows lets a new window come up in front only for the program the user is in, or one which
/// that lets do so. It is asked while this window is still there.
fn may_pass_on_front() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
        // SAFETY: takes no pointers.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) != 0 }
    }
    #[cfg(not(windows))]
    true
}

/// Whether the version before asked this one to come to the front.
pub fn comes_to_front() -> bool {
    std::env::var_os(FRONT).is_some()
}

/// Starts the new version, when an update asked for it.
pub fn restart_if_asked() {
    let Some((app, front)) = RESTART.lock().unwrap().take() else { return };
    let mut command = std::process::Command::new(&app);
    // Those of the AppImage that is closing.
    for name in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        command.env_remove(name);
    }
    // It may be this one's own from the last time.
    command.env_remove(FRONT);
    if front {
        command.env(FRONT, "1");
    }
    if let Err(error) = command.spawn() {
        eprintln!("NuudlTunes was updated but could not start again: {error}");
    }
}

/// A line of the release notes.
#[derive(Debug, PartialEq, Eq)]
pub enum Note {
    Heading(String),
    Point(String),
    Text(String),
}

/// The release notes without their Markdown.
pub fn notes(markdown: &str) -> Vec<Note> {
    let mut notes = Vec::new();
    for line in markdown.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("<!--") || line.starts_with("![") || line.contains("Full Changelog") {
            continue;
        }
        notes.push(if line.starts_with('#') {
            Note::Heading(plain(line.trim_start_matches('#')))
        } else if let Some(point) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            Note::Point(plain(point))
        } else {
            Note::Text(plain(line))
        });
        if notes.len() == 60 {
            break;
        }
    }
    notes
}

/// Text without emphasis, code marks and the addresses of links.
fn plain(text: &str) -> String {
    let mut rest = text.trim();
    let mut out = String::new();
    while let Some(start) = rest.find('[') {
        let link = rest[start..].find("](").and_then(|middle| rest[start + middle..].find(')').map(|end| (start + middle, start + middle + end)));
        let Some((middle, end)) = link else { break };
        out.push_str(&rest[..start]);
        out.push_str(&rest[start + 1..middle]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out.replace("**", "").replace('`', "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{io::{BufRead, BufReader, Write}, net::TcpListener, thread};

    fn release(json: serde_json::Value) -> GitHubRelease {
        serde_json::from_value(json).unwrap()
    }

    /// Answers one request with `body`.
    fn serve(status: &'static str, body: Vec<u8>) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            assert!(line.starts_with("GET /file "));
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
            }
            write!(socket, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            // A stopped download hangs up early.
            let _ = socket.write_all(&body);
        });
        (format!("http://{address}/file"), server)
    }

    fn client() -> Client {
        Client::builder().no_proxy().timeout(Duration::from_secs(5)).build().unwrap()
    }

    fn package(url: String, body: &[u8]) -> Asset {
        Asset { name: "NuudlTunes-windows-x64.exe".into(), url, size: body.len() as u64, sha256: format!("{:x}", Sha256::digest(body)) }
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn only_a_newer_version_is_a_release_to_install() {
        let found = |tag: &str| newer_than("1.2.3", release(serde_json::json!({ "tag_name": tag })), None);
        assert_eq!(found("0.0.0"), Ok(None));
        assert_eq!(found("v1.2.3+build"), Ok(None));
        let newer = found("v1.10.0").unwrap().unwrap();
        assert_eq!((newer.version, newer.url.as_str()), (Version::new(1, 10, 0), "https://github.com/RamenNuudlss/NuudlTunes/releases/tag/v1.10.0"));
        assert!(found("latest").is_err());
    }

    #[test]
    fn a_release_offers_only_a_checked_file_of_its_own_for_this_system() {
        const NAME: &str = "NuudlTunes-windows-x64.exe";
        let digest = format!("sha256:{}", "aB".repeat(32));
        let good = serde_json::json!({ "name": NAME, "size": 12, "browser_download_url": format!("{DOWNLOADS}v2.0.0/{NAME}"), "digest": digest });
        let found = |asset: &serde_json::Value| {
            newer_than("1.0.0", release(serde_json::json!({ "tag_name": "v2.0.0", "body": "- Faster", "assets": [asset] })), Some(NAME)).unwrap().unwrap()
        };
        let whole = found(&good);
        assert_eq!(whole.notes, "- Faster");
        assert_eq!(whole.package.unwrap().sha256, "ab".repeat(32));
        for (field, value) in [
            ("name", serde_json::json!("NuudlTunes-linux-x64.AppImage")),
            ("digest", serde_json::Value::Null),
            ("digest", serde_json::json!("sha256:12")),
            ("size", serde_json::json!(0)),
            ("browser_download_url", serde_json::json!("https://example.com/NuudlTunes-windows-x64.exe")),
        ] {
            let mut asset = good.clone();
            asset[field] = value;
            assert_eq!(found(&asset).package, None, "{field}");
        }
    }

    #[test]
    fn reads_github_style_release_responses() {
        let installed = Version::parse(CURRENT_VERSION).unwrap();
        let newer = Version::new(installed.major, installed.minor + 1, 0);
        for (status, body, expected) in [
            ("200 OK", serde_json::json!({ "tag_name": format!("v{newer}"), "body": null, "assets": [] }).to_string(), Ok(Some(Release { package: None, ..sample(&newer, "") }))),
            ("404 Not Found", "{}".into(), Ok(None)),
            ("429 Too Many Requests", "{}".into(), Err("GitHub returned HTTP 429. Try again later.".into())),
        ] {
            let (url, server) = serve(status, body.into_bytes());
            assert_eq!(fetch(&client(), &url), expected);
            server.join().unwrap();
        }
    }

    #[test]
    fn a_checked_download_takes_the_place_of_the_app() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("NuudlTunes-windows-x64.exe");
        fs::write(&target, "old").unwrap();
        fs::write(folder.path().join("song.flac"), "").unwrap();
        fs::write(folder.path().join(format!("{PARTIAL}x.part")), "half").unwrap();

        let body = b"the new version".repeat(9000);
        let (url, server) = serve("200 OK", body.clone());
        let mut done = 0;
        install_with(&client(), &package(url, &body), &target, &AtomicBool::new(false), |n| done = n).unwrap();
        server.join().unwrap();
        assert_eq!((fs::read(&target).unwrap(), done), (body.clone(), body.len() as u64));

        clean_up(&target);
        assert_eq!(names(folder.path()), ["NuudlTunes-windows-x64.exe", "song.flac"], "only the update's own leftovers go");
    }

    #[test]
    fn a_wrong_or_stopped_download_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("NuudlTunes-windows-x64.exe");
        fs::write(&target, "old").unwrap();
        let body = b"the new version".repeat(9000);
        for (sha256, stopped, problem) in [(Some("0".repeat(64)), false, "SHA-256"), (None, true, "cancelled")] {
            let (url, server) = serve("200 OK", body.clone());
            let mut package = package(url, &body);
            package.sha256 = sha256.unwrap_or(package.sha256);
            let error = install_with(&client(), &package, &target, &AtomicBool::new(stopped), |_| {}).unwrap_err();
            server.join().unwrap();
            assert!(error.contains(problem), "{error}");
            assert_eq!((fs::read(&target).unwrap(), names(folder.path()).len()), (b"old".to_vec(), 1));
        }
    }

    /// Windows treats a program that runs unlike other files, so this replaces one.
    #[test]
    fn a_running_program_is_replaced() {
        const WAIT: &str = "NUUDLTUNES_TEST_WAIT";
        if let Some(until) = std::env::var_os(WAIT) {
            while !Path::new(&until).exists() {
                thread::sleep(Duration::from_millis(20));
            }
            return;
        }
        let folder = tempfile::tempdir().unwrap();
        let (target, new, done) = (folder.path().join("app.exe"), folder.path().join("new"), folder.path().join("done"));
        fs::copy(std::env::current_exe().unwrap(), &target).unwrap();
        let test = format!("{}::a_running_program_is_replaced", module_path!().split_once("::").unwrap().1);
        let mut running = std::process::Command::new(&target).args([&test, "--exact"]).env(WAIT, &done).stdout(std::process::Stdio::null()).spawn().unwrap();
        thread::sleep(Duration::from_millis(500));
        assert!(running.try_wait().unwrap().is_none(), "the program runs");
        fs::write(&new, "new").unwrap();
        swap(&new, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        fs::write(&done, "").unwrap();
        assert!(running.wait().unwrap().success(), "it ran on until its own end");
        clean_up(&target);
        assert_eq!(names(folder.path()), ["app.exe", "done"]);
    }

    /// Run after a release is published: it must be one that older versions can install.
    #[test]
    #[ignore = "downloads the latest release"]
    fn the_published_release_can_be_installed() {
        let client = Client::builder().user_agent("NuudlTunes").build().unwrap();
        let mut request = client.get(LATEST_RELEASE);
        // GitHub's own machines share one limit for requests without a token.
        if let Ok(token) = std::env::var("GH_TOKEN") {
            request = request.bearer_auth(token);
        }
        let text = request.send().unwrap().error_for_status().unwrap().text().unwrap();
        let release = newer_than("0.0.1", serde_json::from_str(&text).unwrap(), PACKAGE).unwrap().unwrap();
        assert_eq!(release.version.to_string(), CURRENT_VERSION);
        let package = release.package.expect("a file for this system");
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join(&package.name);
        fs::write(&target, "old").unwrap();
        install(&package, &target, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(fs::metadata(&target).unwrap().len(), package.size);
    }

    #[test]
    fn release_notes_read_as_plain_text() {
        let text = "## New\r\n\r\n- **Faster** search, see [the docs](https://example.com/a)\n* Uses `ffmpeg`\nThanks [all]\n\n**Full Changelog**: https://example.com";
        assert_eq!(notes(text), [
            Note::Heading("New".into()),
            Note::Point("Faster search, see the docs".into()),
            Note::Point("Uses ffmpeg".into()),
            Note::Text("Thanks [all]".into()),
        ]);
    }
}
