//! A release found, its file downloaded and checked, against a server of the
//! test's own on 127.0.0.1 — never GitHub.

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use overterm_net::{Cancel, Net};
use overterm_update::fetch::{Client, Failure};
use overterm_update::install;
use overterm_update::offer::{self, Found, Offer};
use overterm_update::target::{Arch, Kind};
use overterm_update::verify::{PublicKey, Refusal};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use sha2::{Digest, Sha256};

/// What the server answers at a path.
#[derive(Clone)]
enum Answer {
    Body(Vec<u8>),
    Redirect(String),
    /// Says `declared` bytes, sends `body`, and closes.
    CutShort {
        declared: usize,
        body: Vec<u8>,
    },
    Status(u16),
    /// Says `declared` bytes, sends a few, and waits holding the connection.
    Stalls {
        declared: usize,
    },
}

struct Server {
    port: u16,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// Listening on a port of its own, answering what `routes` makes of it.
    fn start(routes: impl FnOnce(u16) -> HashMap<String, Answer>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("its address").port();
        let routes = routes(port);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let (routes, log) = (routes.clone(), log.clone());
                thread::spawn(move || serve(stream, &routes, &log));
            }
        });
        Server { port, asked }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("the log").clone()
    }
}

fn serve(mut stream: TcpStream, routes: &HashMap<String, Answer>, log: &Mutex<Vec<String>>) {
    let mut reader = BufReader::new(stream.try_clone().expect("a clone"));
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let path = line.split(' ').nth(1).unwrap_or("").to_owned();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
            break;
        }
    }
    log.lock().expect("the log").push(path.clone());
    let head = |status: &str, extra: &str, length: usize| {
        format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n{extra}\r\n")
    };
    let _ = match routes.get(&path).cloned().unwrap_or(Answer::Status(404)) {
        Answer::Body(body) => stream
            .write_all(head("200 OK", "", body.len()).as_bytes())
            .and_then(|()| stream.write_all(&body)),
        Answer::Redirect(to) => {
            stream.write_all(head("302 Found", &format!("Location: {to}\r\n"), 0).as_bytes())
        }
        Answer::CutShort { declared, body } => stream
            .write_all(head("200 OK", "", declared).as_bytes())
            .and_then(|()| stream.write_all(&body)),
        Answer::Status(status) => stream.write_all(head(&format!("{status} No"), "", 0).as_bytes()),
        Answer::Stalls { declared } => {
            let _ = stream.write_all(head("200 OK", "", declared).as_bytes());
            let _ = stream.write_all(b"the");
            let _ = stream.flush();
            thread::sleep(std::time::Duration::from_secs(20));
            Ok(())
        }
    };
    let _ = stream.flush();
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|it| format!("{it:02x}")).collect()
}

fn key() -> (Ed25519KeyPair, PublicKey) {
    let document = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).expect("a key");
    let pair = Ed25519KeyPair::from_pkcs8(document.as_ref()).expect("its pair");
    let public = PublicKey::from_base64(&STANDARD.encode(pair.public_key().as_ref()))
        .expect("its public half");
    (pair, public)
}

const SETUP: &str = "Overterm-3.0.0-preview.2-x64-setup.exe";
const APPIMAGE: &str = "Overterm-3.0.0-preview.2-x86_64.AppImage";

/// A release laid out as the workflow publishes one: the files at `/dl/…`,
/// each sent on to `/files/…` as GitHub sends a download to its storage.
struct Release {
    files: Vec<(&'static str, Vec<u8>)>,
    signer: Option<Ed25519KeyPair>,
    /// What `/files/<name>` serves instead of the file, by name.
    served: HashMap<&'static str, Answer>,
    /// GitHub's digest said of a file, by name.
    digests: HashMap<&'static str, String>,
    releases: Option<Answer>,
}

impl Release {
    fn new(signer: Ed25519KeyPair) -> Release {
        Release {
            files: vec![
                (SETUP, b"the new installer".to_vec()),
                (APPIMAGE, b"the new appimage".to_vec()),
            ],
            signer: Some(signer),
            served: HashMap::new(),
            digests: HashMap::new(),
            releases: None,
        }
    }

    fn start(self) -> Server {
        let sums: String =
            self.files.iter().map(|(name, body)| format!("{}  {name}\n", hex(body))).collect();
        let mut routes = HashMap::new();
        let mut files = self.files.clone();
        files.push(("SHA256SUMS", sums.clone().into_bytes()));
        if let Some(signer) = &self.signer {
            files.push(("SHA256SUMS.sig", signer.sign(sums.as_bytes()).as_ref().to_vec()));
        }
        let mut assets = Vec::new();
        for (name, body) in &files {
            routes.insert(format!("/dl/{name}"), Answer::Redirect(format!("/files/{name}")));
            let served =
                self.served.get(name).cloned().unwrap_or_else(|| Answer::Body(body.clone()));
            routes.insert(format!("/files/{name}"), served);
            assets.push((name.to_string(), body.len()));
        }
        Server::start(|port| {
            let assets: Vec<_> = assets
                .iter()
                .map(|(name, size)| {
                    serde_json::json!({
                        "name": name,
                        "size": size,
                        "browser_download_url": format!("http://127.0.0.1:{port}/dl/{name}"),
                        "digest": self.digests.get(name.as_str()).map(|it| format!("sha256:{it}")),
                    })
                })
                .collect();
            let listing = serde_json::to_vec(&serde_json::json!([
                { "tag_name": "v1.9.0", "prerelease": false, "assets": [] },
                { "tag_name": "preview-v3.0.0-preview.2", "prerelease": true,
                  "html_url": "https://example.invalid/preview-v3.0.0-preview.2", "assets": assets },
                { "tag_name": "preview-v3.0.0-preview.1", "prerelease": true, "assets": [] },
            ]))
            .expect("JSON");
            routes.insert(
                "/repos/Overcraft-hq/overterm/releases?per_page=30".to_owned(),
                self.releases.clone().unwrap_or(Answer::Body(listing)),
            );
            routes
        })
    }
}

fn client(server: &Server) -> Client {
    Client::local(Net::new().expect("the network's threads"), server.port)
}

fn offer_of(client: &Client, kind: Kind) -> Offer {
    let releases = futures::executor::block_on(client.releases(&Cancel::new())).expect("the list");
    match offer::find(&releases, "3.0.0-preview.1", kind, Arch::X86_64) {
        Found::Available(offer) => offer,
        other => panic!("{other:?}"),
    }
}

fn fetch(
    client: &Client,
    offer: &Offer,
    key: Option<&PublicKey>,
    folder: &Path,
) -> Result<std::path::PathBuf, Failure> {
    futures::executor::block_on(offer::fetch(client, offer, key, folder, &Cancel::new()))
}

/// What is in `folder`, hidden files too.
fn listed(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .expect("the folder")
        .map(|it| it.expect("an entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_signed_release_is_downloaded_and_named_only_once_checked() {
    let (signer, public) = key();
    let server = Release::new(signer).start();
    let client = client(&server);
    let offer = offer_of(&client, Kind::Setup);
    assert_eq!(offer.release.version, "3.0.0-preview.2");
    assert_eq!(offer.asset.name, SETUP);
    let folder = tempfile::tempdir().expect("a folder");
    let file = fetch(&client, &offer, Some(&public), folder.path()).expect("checked");
    assert_eq!(file, folder.path().join(SETUP));
    assert_eq!(std::fs::read(&file).expect("the file"), b"the new installer");
    assert_eq!(listed(folder.path()), [SETUP], "nothing left beside it");
    assert!(server.asked().contains(&format!("/files/{SETUP}")), "the redirect followed");
}

#[test]
fn bytes_that_arent_the_signed_ones_are_deleted() {
    let (signer, public) = key();
    let mut release = Release::new(signer);
    release.served.insert(SETUP, Answer::Body(b"an old installer!".to_vec()));
    let server = release.start();
    let client = client(&server);
    let offer = offer_of(&client, Kind::Setup);
    let folder = tempfile::tempdir().expect("a folder");
    let failure = fetch(&client, &offer, Some(&public), folder.path()).expect_err("refused");
    assert!(matches!(failure, Failure::Check(Refusal::Mismatched { .. })), "{failure:?}");
    assert!(listed(folder.path()).is_empty(), "{:?}", listed(folder.path()));
}

#[test]
fn another_keys_signature_downloads_nothing() {
    let (signer, _) = key();
    let (_, other) = key();
    let server = Release::new(signer).start();
    let client = client(&server);
    let offer = offer_of(&client, Kind::Setup);
    let folder = tempfile::tempdir().expect("a folder");
    let failure = fetch(&client, &offer, Some(&other), folder.path()).expect_err("refused");
    assert_eq!(failure, Failure::Check(Refusal::BadSignature));
    assert!(!server.asked().iter().any(|it| it.contains(SETUP)), "{:?}", server.asked());
    assert!(listed(folder.path()).is_empty());
}

#[test]
fn an_unsigned_release_or_a_build_without_a_key_downloads_nothing() {
    let (signer, public) = key();
    let mut release = Release::new(signer);
    release.signer = None;
    let server = release.start();
    let client = client(&server);
    let offer = offer_of(&client, Kind::Setup);
    let folder = tempfile::tempdir().expect("a folder");
    assert_eq!(
        fetch(&client, &offer, Some(&public), folder.path()),
        Err(Failure::Check(Refusal::Unsigned))
    );
    assert_eq!(fetch(&client, &offer, None, folder.path()), Err(Failure::Check(Refusal::NoKey)));
    assert!(!server.asked().iter().any(|it| it.contains(SETUP) || it.contains("SHA256SUMS")));
}

#[test]
fn githubs_digest_has_to_agree_with_the_signed_sum() {
    let (signer, public) = key();
    let mut release = Release::new(signer);
    release.digests.insert(SETUP, "ab".repeat(32));
    let server = release.start();
    let client = client(&server);
    let offer = offer_of(&client, Kind::Setup);
    let folder = tempfile::tempdir().expect("a folder");
    assert_eq!(
        fetch(&client, &offer, Some(&public), folder.path()),
        Err(Failure::Check(Refusal::DigestDisagrees { name: SETUP.to_owned() }))
    );
}

#[test]
fn a_download_cut_short_leaves_the_file_there_as_it_was() {
    let (signer, public) = key();
    let mut release = Release::new(signer);
    release.served.insert(
        APPIMAGE,
        Answer::CutShort { declared: b"the new appimage".len(), body: b"the new".to_vec() },
    );
    let server = release.start();
    let client = client(&server);
    let offer = offer_of(&client, Kind::AppImage);
    let folder = tempfile::tempdir().expect("a folder");
    let running = folder.path().join(APPIMAGE);
    std::fs::write(&running, b"the old appimage").expect("the old one");
    let failure = fetch(&client, &offer, Some(&public), folder.path()).expect_err("cut short");
    assert!(
        matches!(failure, Failure::Net(_) | Failure::Check(Refusal::WrongSize { .. })),
        "{failure:?}"
    );
    assert_eq!(std::fs::read(&running).expect("the old one"), b"the old appimage");
    assert_eq!(listed(folder.path()), [APPIMAGE]);
}

#[test]
fn an_appimage_takes_the_running_ones_place() {
    let (signer, public) = key();
    let server = Release::new(signer).start();
    let client = client(&server);
    let offer = offer_of(&client, Kind::AppImage);
    let folder = tempfile::tempdir().expect("a folder");
    let running = folder.path().join("Overterm.AppImage");
    std::fs::write(&running, b"the old appimage").expect("the old one");
    let into = install::folder(Kind::AppImage, Path::new("/nowhere/Downloads"), Some(&running));
    assert_eq!(into, folder.path());
    let file = fetch(&client, &offer, Some(&public), &into).expect("checked");
    install::replace_appimage(&file, &running).expect("in its place");
    assert_eq!(std::fs::read(&running).expect("the new one"), b"the new appimage");
    assert_eq!(listed(folder.path()), ["Overterm.AppImage"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&running).expect("its mode").permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }
    assert_eq!(
        install::plan(Kind::AppImage, &running),
        install::Plan::Restart { file: running.clone() }
    );
}

#[test]
fn a_failed_replacement_keeps_the_old_appimage() {
    let folder = tempfile::tempdir().expect("a folder");
    let running = folder.path().join("Overterm.AppImage");
    std::fs::write(&running, b"the old appimage").expect("the old one");
    let gone = folder.path().join("not there");
    assert!(install::replace_appimage(&gone, &running).is_err());
    assert_eq!(std::fs::read(&running).expect("the old one"), b"the old appimage");
}

#[test]
fn what_the_server_refuses_is_said() {
    let (signer, _) = key();
    let mut release = Release::new(signer);
    release.releases = Some(Answer::Status(403));
    let server = release.start();
    let failure =
        futures::executor::block_on(client(&server).releases(&Cancel::new())).expect_err("refused");
    assert_eq!(failure, Failure::Status { status: 403 });

    let (signer, _) = key();
    let mut looping = Release::new(signer);
    looping.releases =
        Some(Answer::Redirect("/repos/Overcraft-hq/overterm/releases?per_page=30".to_owned()));
    let server = looping.start();
    let failure =
        futures::executor::block_on(client(&server).releases(&Cancel::new())).expect_err("looping");
    assert_eq!(failure, Failure::TooManyRedirects);
}

#[test]
fn a_newer_release_without_this_computers_file() {
    let (signer, _) = key();
    let server = Release::new(signer).start();
    let releases =
        futures::executor::block_on(client(&server).releases(&Cancel::new())).expect("the list");
    assert!(matches!(
        offer::find(&releases, "3.0.0-preview.1", Kind::Dmg, Arch::Arm64),
        Found::NoFile { .. }
    ));
    assert_eq!(
        offer::find(&releases, "3.0.0-preview.2", Kind::Setup, Arch::X86_64),
        Found::UpToDate
    );
}

#[test]
fn the_persons_cancel_stops_a_download_that_stalls() {
    let (signer, public) = key();
    let mut release = Release::new(signer);
    release.served.insert(SETUP, Answer::Stalls { declared: b"the new installer".len() });
    let server = release.start();
    let client = client(&server);
    let offer = offer_of(&client, Kind::Setup);
    let folder = tempfile::tempdir().expect("a folder");
    let cancel = Cancel::new();
    let giving_up = cancel.clone();
    thread::spawn(move || {
        thread::sleep(std::time::Duration::from_millis(300));
        giving_up.cancel();
    });
    let started = std::time::Instant::now();
    let failure = futures::executor::block_on(offer::fetch(
        &client,
        &offer,
        Some(&public),
        folder.path(),
        &cancel,
    ))
    .expect_err("given up");
    assert_eq!(failure, Failure::Cancelled);
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
    assert!(listed(folder.path()).is_empty(), "{:?}", listed(folder.path()));
}
