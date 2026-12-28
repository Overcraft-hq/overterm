//! What `simctl` is asked, each one argv and never a shell's line (Swift's
//! `SimulatorControl`): the list, a boot, a screenshot, and what the Device
//! menu does to apps on a booted device.

use std::path::Path;
use std::time::Duration;

use overterm_browser::url::Url;

use crate::text;

/// `simctl list devices --json`, and how long it may take.
pub const LIST: [&str; 4] = ["simctl", "list", "devices", "--json"];
pub const LIST_TIMEOUT: Duration = Duration::from_secs(30);

/// `simctl boot <udid>`; it leaves the device booted.
pub fn boot(udid: &str) -> Vec<String> {
    words(&["simctl", "boot", udid])
}

/// What a boot may exit with and still have done it: 149 and 164 are
/// simctl's "already booted".
pub const BOOT_SUCCESS: [i32; 3] = [0, 149, 164];
pub const BOOT_TIMEOUT: Duration = Duration::from_secs(60);

/// The picture's kind: a BMP for the polled frames (simctl spends most of a
/// PNG's time encoding it, and the pane cuts the frame down anyway), a PNG
/// for the camera button's and an agent's screenshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    Bmp,
    Png,
}

impl Picture {
    pub fn extension(self) -> &'static str {
        match self {
            Picture::Bmp => "bmp",
            Picture::Png => "png",
        }
    }
}

/// `simctl io <udid> screenshot --type bmp|png <file>`: the device's own
/// framebuffer, no window and no screen recording.
pub fn screenshot(udid: &str, picture: Picture, file: &Path) -> Vec<String> {
    let mut arguments = words(&["simctl", "io", udid, "screenshot", "--type", picture.extension()]);
    arguments.push(file.to_string_lossy().into_owned());
    arguments
}

pub const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(20);

/// `simctl ui <udid> appearance light|dark`: Features ▸ Toggle Appearance.
pub fn appearance(udid: &str, dark: bool) -> Vec<String> {
    words(&["simctl", "ui", udid, "appearance", if dark { "dark" } else { "light" }])
}

pub const APPEARANCE_TIMEOUT: Duration = Duration::from_secs(20);

/// What the Device menu does to apps on a booted device, each one `simctl`
/// line: what works whether or not the device takes taps from the pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verb {
    OpenUrl(String),
    /// An app bundle's path.
    Install(String),
    Launch(String),
    Terminate(String),
}

impl Verb {
    /// `simctl`'s arguments for it on `udid`.
    pub fn arguments(&self, udid: &str) -> Vec<String> {
        match self {
            Verb::OpenUrl(url) => words(&["simctl", "openurl", udid, url]),
            Verb::Install(app) => words(&["simctl", "install", udid, &file_path(app)]),
            Verb::Launch(bundle) => words(&["simctl", "launch", udid, bundle]),
            Verb::Terminate(bundle) => words(&["simctl", "terminate", udid, bundle]),
        }
    }

    /// What the note line says when `simctl` refused it.
    pub fn failure(&self) -> String {
        match self {
            Verb::OpenUrl(_) => "Couldn't open the address".to_owned(),
            Verb::Install(app) => format!("Couldn't install {}", last_component(app)),
            Verb::Launch(bundle) => format!("Couldn't launch {bundle}"),
            Verb::Terminate(bundle) => format!("Couldn't terminate {bundle}"),
        }
    }
}

/// How long a verb may take.
pub const VERB_TIMEOUT: Duration = Duration::from_secs(120);

/// A path as `URL(fileURLWithPath:).path` says it: no slash at its end.
fn file_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() && path.starts_with('/') { "/".to_owned() } else { trimmed.to_owned() }
}

/// `lastPathComponent`.
fn last_component(path: &str) -> String {
    let path = file_path(path);
    if path == "/" {
        return path;
    }
    path.rsplit('/').next().unwrap_or(&path).to_owned()
}

/// An address a person typed, as one `openurl` takes: a URL with a scheme
/// as it is, a bare host (`localhost:3000`) as http. None for nothing or for
/// what can't be one.
pub fn openable_url(typed: &str) -> Option<String> {
    let text = text::trimmed(typed);
    if text.is_empty() || text.contains(' ') {
        return None;
    }
    if let Some(url) = parse(text)
        && url.scheme().is_some_and(|it| !it.is_empty())
        && text.contains(':')
    {
        // `localhost:3000` reads as the scheme "localhost": a host, not a scheme.
        if url.encoded_host().is_none() {
            let path = url.path();
            let port = path.split('/').find(|it| !it.is_empty());
            if let Some(port) = port
                && (port.parse::<i64>().is_ok() || text.starts_with("localhost:"))
            {
                return parse(&format!("http://{text}")).map(|it| it.as_str().to_owned());
            }
        }
        return Some(url.as_str().to_owned());
    }
    // `http://:3000` has a host to Foundation, an empty one.
    parse(&format!("http://{text}"))
        .filter(|it| it.encoded_host().is_some())
        .map(|it| it.as_str().to_owned())
}

/// `URL(string:)`, which also refuses a host whose `%` begins no escape
/// (`http://%zz`).
fn parse(text: &str) -> Option<Url> {
    let url = Url::parse(text)?;
    let host = url.encoded_host().unwrap_or("").as_bytes();
    let escaped = host.iter().enumerate().all(|(at, byte)| {
        *byte != b'%'
            || host.get(at + 1..at + 3).is_some_and(|it| it.iter().all(u8::is_ascii_hexdigit))
    });
    escaped.then_some(url)
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|it| (*it).to_owned()).collect()
}
