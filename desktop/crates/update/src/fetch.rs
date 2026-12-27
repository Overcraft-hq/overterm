//! GitHub asked over `overterm-net`: the preview's releases, a release's small
//! files, and a file downloaded beside where it goes, checked, and only then
//! given its name (docs/rust.md, Updates).
//!
//! Its futures do the network on `Net`'s threads but write the file where
//! they are polled: await them off the interface's thread.

use std::fmt;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use overterm_net::{Address, Cancel, Limits, Net, Request, Stream};
use sha2::{Digest, Sha256};

use crate::channel::{self, Asset, Published};
use crate::verify::Refusal;

/// The most of a release's list or its sums kept.
const SMALL: usize = 4 << 20;
/// The largest file downloaded: an AppImage is a few hundred megabytes.
pub const LARGEST: u64 = 2 << 30;
/// Redirects followed: GitHub sends a download to its storage once.
const REDIRECTS: usize = 5;

/// Where a request goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    /// With its query.
    pub path: String,
}

impl Location {
    /// An absolute `http(s)://host[:port]/path` address; none for anything
    /// else, one with a user and password too.
    pub fn parse(url: &str) -> Option<Location> {
        let (tls, rest) = match url.strip_prefix("https://") {
            Some(rest) => (true, rest),
            None => (false, url.strip_prefix("http://")?),
        };
        let (authority, path) = match rest.find(['/', '?', '#']) {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, "/"),
        };
        let path = path.split('#').next().unwrap_or("/");
        let path = if path.starts_with('/') { path.to_owned() } else { format!("/{path}") };
        if authority.is_empty() || authority.contains(['@', '[', ']', ' ', '\\']) {
            return None;
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().ok()?),
            None => (authority, if tls { 443 } else { 80 }),
        };
        if host.is_empty() {
            return None;
        }
        Some(Location { tls, host: host.to_ascii_lowercase(), port, path })
    }

    fn is_loopback(&self) -> bool {
        self.host == "127.0.0.1" || self.host == "localhost"
    }
}

/// Why a request didn't give what was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The network's own: unreachable, timed out, broken.
    Net(String),
    /// Given up by the caller.
    Cancelled,
    /// The server answered something else than 200.
    Status {
        status: u16,
    },
    /// Sent on to an address that isn't followed: not https, or not one.
    Refused(String),
    TooManyRedirects,
    /// The answer isn't what it should be.
    Unreadable(String),
    /// Bigger than [`LARGEST`].
    TooLarge,
    /// The file couldn't be written where it goes.
    Disk(String),
    /// What the check refused.
    Check(Refusal),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Net(it) => write!(f, "GitHub couldn't be reached: {it}"),
            Failure::Cancelled => f.write_str("cancelled"),
            Failure::Status { status } => write!(f, "GitHub answered {status}"),
            Failure::Refused(it) => {
                write!(f, "the download was sent somewhere it isn't followed: {it}")
            }
            Failure::TooManyRedirects => f.write_str("the download was sent on too many times"),
            Failure::Unreadable(it) => write!(f, "GitHub's answer couldn't be read: {it}"),
            Failure::TooLarge => f.write_str("the file is larger than an update can be"),
            Failure::Disk(it) => write!(f, "the file couldn't be written: {it}"),
            Failure::Check(refusal) => f.write_str(&refusal.said()),
        }
    }
}

impl From<overterm_net::Error> for Failure {
    fn from(error: overterm_net::Error) -> Failure {
        match error {
            overterm_net::Error::Cancelled => Failure::Cancelled,
            error => Failure::Net(error.to_string()),
        }
    }
}

/// What asks GitHub.
#[derive(Clone)]
pub struct Client {
    net: Net,
    api: Location,
    /// Plain HTTP to this computer is followed: the tests' server.
    loopback: bool,
}

impl Client {
    /// GitHub's API, over TLS.
    pub fn github(net: Net) -> Client {
        Client {
            net,
            api: Location {
                tls: true,
                host: "api.github.com".to_owned(),
                port: 443,
                path: "/".to_owned(),
            },
            loopback: false,
        }
    }

    /// A server on this computer at `port`, over plain HTTP: a test's.
    pub fn local(net: Net, port: u16) -> Client {
        Client {
            net,
            api: Location { tls: false, host: "127.0.0.1".to_owned(), port, path: "/".to_owned() },
            loopback: true,
        }
    }

    fn allowed(&self, location: &Location) -> Result<(), Failure> {
        if location.tls || (self.loopback && location.is_loopback()) {
            Ok(())
        } else {
            Err(Failure::Refused(format!("http://{}", location.host)))
        }
    }

    fn transport(&self, location: &Location, limits: Limits) -> overterm_net::Transport {
        let address = if location.tls {
            Address::Tls { host: location.host.clone(), port: location.port }
        } else {
            Address::Tcp { host: location.host.clone(), port: location.port }
        };
        self.net.transport(address, location.host.clone()).limits(limits)
    }

    fn request(path: &str) -> Request {
        // GitHub refuses a request without a User-Agent.
        Request::get(path)
            .header("User-Agent", "Overterm")
            .header("Accept", "application/vnd.github+json, application/octet-stream")
            .header("X-GitHub-Api-Version", "2022-11-28")
    }

    /// An answer's headers and body as it comes, the redirects followed.
    async fn open(&self, mut location: Location, cancel: &Cancel) -> Result<Opened, Failure> {
        let limits = Limits { body: SMALL, timeout: Duration::from_secs(30) };
        for _ in 0..=REDIRECTS {
            self.allowed(&location)?;
            let linked = Linked::new(cancel);
            let stream = self
                .transport(&location, limits)
                .stream(Self::request(&location.path), &linked.cancel)
                .await?;
            match stream.status {
                200 => return Ok(Opened { stream, _linked: linked }),
                301 | 302 | 303 | 307 | 308 => {
                    let header = stream
                        .headers
                        .iter()
                        .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                        .map(|(_, value)| value.clone())
                        .ok_or_else(|| Failure::Refused("a redirect to nowhere".to_owned()))?;
                    location = follow(&location, &header)?;
                }
                status => return Err(Failure::Status { status }),
            }
        }
        Err(Failure::TooManyRedirects)
    }

    /// A whole small answer at `location`.
    async fn small(&self, location: Location, cancel: &Cancel) -> Result<Vec<u8>, Failure> {
        let Opened { mut stream, _linked } = self.open(location, cancel).await?;
        let mut body = Vec::new();
        while let Some(chunk) = stream.next().await {
            body.extend_from_slice(&chunk?);
            if body.len() > SMALL {
                return Err(Failure::TooLarge);
            }
        }
        // A stream given up ends as if it were whole.
        if cancel.is_cancelled() {
            return Err(Failure::Cancelled);
        }
        Ok(body)
    }

    /// The preview's published releases (`channel::parse_releases`).
    pub async fn releases(&self, cancel: &Cancel) -> Result<Vec<Published>, Failure> {
        let location = Location { path: channel::releases_path(), ..self.api.clone() };
        let body = self.small(location, cancel).await?;
        channel::parse_releases(&body).map_err(|it| Failure::Unreadable(it.to_string()))
    }

    /// One of a release's small files, as bytes: its sums, their signature.
    pub async fn asset_bytes(&self, asset: &Asset, cancel: &Cancel) -> Result<Vec<u8>, Failure> {
        let location = Location::parse(&asset.url)
            .ok_or_else(|| Failure::Refused(format!("{} has no address", asset.name)))?;
        self.small(location, cancel).await
    }

    /// `asset` downloaded into `folder` under its own name, once its bytes
    /// are `size` long and hash to `sha256`. Until then it is a hidden file
    /// beside, deleted on any failure or cancel, so a file of that name already
    /// there — the running AppImage among them — stays as it was.
    pub async fn download(
        &self,
        asset: &Asset,
        sha256: &str,
        folder: &Path,
        cancel: &Cancel,
    ) -> Result<PathBuf, Failure> {
        let name = file_name(&asset.name)?;
        if asset.size > LARGEST {
            return Err(Failure::TooLarge);
        }
        let location = Location::parse(&asset.url)
            .ok_or_else(|| Failure::Refused(format!("{name} has no address")))?;
        let mut part = tempfile::Builder::new()
            .prefix(".overterm-update-")
            .suffix(".part")
            .tempfile_in(folder)
            .map_err(|it| Failure::Disk(it.to_string()))?;
        let Opened { mut stream, _linked } = self.open(location, cancel).await?;
        let mut hasher = Sha256::new();
        let mut written: u64 = 0;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            written += chunk.len() as u64;
            if written > asset.size {
                return Err(Failure::Check(Refusal::WrongSize {
                    name: name.to_owned(),
                    expected: asset.size,
                    found: written,
                }));
            }
            hasher.update(&chunk);
            part.write_all(&chunk).map_err(|it| Failure::Disk(it.to_string()))?;
        }
        if cancel.is_cancelled() {
            return Err(Failure::Cancelled);
        }
        if written != asset.size {
            return Err(Failure::Check(Refusal::WrongSize {
                name: name.to_owned(),
                expected: asset.size,
                found: written,
            }));
        }
        let found: String = hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        if found != sha256 {
            return Err(Failure::Check(Refusal::Mismatched { name: name.to_owned(), found }));
        }
        part.as_file().sync_all().map_err(|it| Failure::Disk(it.to_string()))?;
        let path = folder.join(name);
        part.persist(&path).map_err(|it| Failure::Disk(it.error.to_string()))?;
        Ok(path)
    }
}

/// An answer being read, and what gives it up with the caller.
struct Opened {
    stream: Stream,
    _linked: Linked,
}

/// A request's own [`Cancel`], given up within a tenth of a second of the
/// caller's: a stream gives its cancel up when it is dropped, so the caller's
/// is never handed to one — the next request would find it given up.
struct Linked {
    cancel: Cancel,
    done: Arc<AtomicBool>,
}

impl Linked {
    fn new(outer: &Cancel) -> Linked {
        let (cancel, done) = (Cancel::new(), Arc::new(AtomicBool::new(false)));
        let (inner, finished, outer) = (cancel.clone(), done.clone(), outer.clone());
        thread::spawn(move || {
            while !finished.load(Ordering::SeqCst) {
                if outer.is_cancelled() {
                    inner.cancel();
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
        });
        Linked { cancel, done }
    }
}

impl Drop for Linked {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
    }
}

/// A file name of the release's that may be written as it is: no folder, not
/// hidden.
fn file_name(name: &str) -> Result<&str, Failure> {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':', '\0']) {
        return Err(Failure::Refused(format!("{name:?} isn't a file's name")));
    }
    Ok(name)
}

/// Where a redirect from `from` to `header` goes: an absolute address, or a
/// path on the same server. Never from https to plain http.
pub fn follow(from: &Location, header: &str) -> Result<Location, Failure> {
    let next = if header.starts_with('/') && !header.starts_with("//") {
        Location { path: header.to_owned(), ..from.clone() }
    } else {
        Location::parse(header).ok_or_else(|| Failure::Refused(header.to_owned()))?
    };
    if from.tls && !next.tls {
        return Err(Failure::Refused(format!("http://{}", next.host)));
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_read() {
        let it = Location::parse("https://github.com/acme/app/releases/download/x/a.deb?b=1#f")
            .expect("one");
        assert_eq!(
            it,
            Location {
                tls: true,
                host: "github.com".into(),
                port: 443,
                path: "/acme/app/releases/download/x/a.deb?b=1".into()
            }
        );
        assert_eq!(Location::parse("http://127.0.0.1:8080").map(|it| it.port), Some(8080));
        assert_eq!(Location::parse("http://127.0.0.1:8080").map(|it| it.path), Some("/".into()));
        assert_eq!(Location::parse("https://user:pw@github.com/x"), None);
        assert_eq!(Location::parse("ftp://github.com/x"), None);
        assert_eq!(Location::parse("https:///x"), None);
        assert_eq!(Location::parse("https://h:99999/x"), None);
    }

    #[test]
    fn redirects_never_down_to_plain_http() {
        let from = Location::parse("https://github.com/a").expect("one");
        assert_eq!(follow(&from, "/b").map(|it| it.path), Ok("/b".into()));
        assert_eq!(
            follow(&from, "https://objects.example/c").map(|it| it.host),
            Ok("objects.example".into())
        );
        assert!(matches!(follow(&from, "http://objects.example/c"), Err(Failure::Refused(_))));
        assert!(matches!(follow(&from, "//objects.example/c"), Err(Failure::Refused(_))));
    }

    #[test]
    fn names_that_are_files() {
        assert!(file_name("Overterm-1-x64-setup.exe").is_ok());
        for bad in ["", ".hidden", "../x", "a/b", "a\\b", "C:x"] {
            assert!(file_name(bad).is_err(), "{bad}");
        }
    }
}
