//! A bucket's files in a storage connection's console, over a stand-in S3
//! on 127.0.0.1 that keeps what is written to it. No cloud is reached.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use gpui::TestAppContext;
use overterm_database::connection::{Connection, Kind, SslMode};
use overterm_database::store::SecretKind;
use overterm_platform::secrets::Secret;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::Stage;

/// The stand-in's buckets: each key's bytes and type.
pub(super) type Buckets = BTreeMap<String, BTreeMap<String, (Vec<u8>, String)>>;

/// What the stand-in heard: each request's method, path and body.
pub(super) type Heard = Arc<Mutex<Vec<(String, String, String)>>>;

/// The stand-in's port, the heads it heard, its requests, its buckets.
pub(super) type StandIn = (u16, Arc<Mutex<Vec<String>>>, Heard, Arc<Mutex<Buckets>>);

fn decoded(text: &str) -> String {
    overterm_database::s3::decode(text).unwrap_or_else(|| text.to_owned())
}

fn pairs(query: &str) -> BTreeMap<String, String> {
    query
        .split('&')
        .filter(|it| !it.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decoded(name), decoded(value))
        })
        .collect()
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

type Answered = (u16, Vec<(String, String)>, Vec<u8>);

fn missing() -> Answered {
    let body = "<Error><Code>NoSuchKey</Code><Message>No such key.</Message></Error>";
    (404, Vec::new(), body.as_bytes().to_vec())
}

fn ok(body: &str) -> Answered {
    (200, Vec::new(), body.as_bytes().to_vec())
}

fn listed(
    files: &BTreeMap<String, (Vec<u8>, String)>,
    query: &BTreeMap<String, String>,
) -> Answered {
    let prefix = query.get("prefix").cloned().unwrap_or_default();
    let delimited = query.contains_key("delimiter");
    let mut folders = std::collections::BTreeSet::new();
    let mut contents = String::new();
    for (name, (bytes, _)) in files {
        let Some(rest) = name.strip_prefix(&prefix) else { continue };
        match rest.find('/') {
            Some(at) if delimited && !rest.is_empty() => {
                folders.insert(format!("{prefix}{}", &rest[..=at]));
            }
            _ => contents.push_str(&format!(
                "<Contents><Key>{}</Key><Size>{}</Size></Contents>",
                xml(name),
                bytes.len()
            )),
        }
    }
    let folders: String = folders
        .iter()
        .map(|it| format!("<CommonPrefixes><Prefix>{}</Prefix></CommonPrefixes>", xml(it)))
        .collect();
    ok(&format!(
        "<ListBucketResult>{contents}{folders}<IsTruncated>false</IsTruncated></ListBucketResult>"
    ))
}

/// S3 as the client asks it, over `buckets`.
fn answer(
    buckets: &Mutex<Buckets>,
    method: &str,
    target: &str,
    head: &str,
    body: &[u8],
) -> Answered {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query = pairs(query);
    let path = path.trim_start_matches('/');
    let (bucket, key) = path.split_once('/').unwrap_or((path, ""));
    let (bucket, key) = (decoded(bucket), decoded(key));
    let mut buckets = buckets.lock().unwrap();
    match (method, bucket.as_str(), key.as_str()) {
        ("GET", "", _) => {
            let names: String =
                buckets.keys().map(|it| format!("<Bucket><Name>{it}</Name></Bucket>")).collect();
            ok(&format!(
                "<ListAllMyBucketsResult><Buckets>{names}</Buckets></ListAllMyBucketsResult>"
            ))
        }
        ("PUT", _, "") => {
            buckets.entry(bucket).or_default();
            ok("")
        }
        ("GET", _, "") => match buckets.get(&bucket) {
            Some(files) => listed(files, &query),
            None => missing(),
        },
        ("HEAD", _, _) => match buckets.get(&bucket).and_then(|it| it.get(&key)) {
            Some(_) => (200, Vec::new(), Vec::new()),
            None => (404, Vec::new(), Vec::new()),
        },
        ("GET", _, _) => match buckets.get(&bucket).and_then(|it| it.get(&key)) {
            Some((bytes, kind)) => {
                (200, vec![("Content-Type".to_owned(), kind.clone())], bytes.clone())
            }
            None => missing(),
        },
        ("PUT", _, _) => {
            let copied = header(head, "x-amz-copy-source").map(|source| {
                let source = decoded(source.trim_start_matches('/'));
                let (from, name) = source.split_once('/').unwrap_or((&source, ""));
                buckets.get(from).and_then(|it| it.get(name)).cloned()
            });
            let file = match copied {
                Some(Some(file)) => file,
                Some(None) => return missing(),
                None => {
                    let kind = header(head, "content-type").unwrap_or("binary/octet-stream");
                    (body.to_vec(), kind.to_owned())
                }
            };
            buckets.entry(bucket).or_default().insert(key, file);
            ok("<CopyObjectResult></CopyObjectResult>")
        }
        ("POST", _, "") if query.contains_key("delete") => {
            let text = String::from_utf8_lossy(body);
            let files = buckets.entry(bucket).or_default();
            for part in text.split("<Key>").skip(1) {
                let name = part.split("</Key>").next().unwrap_or_default();
                files.remove(&name.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"));
            }
            ok("<DeleteResult></DeleteResult>")
        }
        ("DELETE", _, _) => {
            buckets.entry(bucket).or_default().remove(&key);
            (204, Vec::new(), Vec::new())
        }
        _ => missing(),
    }
}

/// An S3 stand-in on 127.0.0.1, the bucket `logs` holding `2026/a.json`;
/// the heads it heard.
pub(super) fn standin(runtime: &tokio::runtime::Runtime) -> (u16, Arc<Mutex<Vec<String>>>) {
    let (port, heads, _, _) = standin_with(runtime);
    (port, heads)
}

/// The stand-in; what it heard — heads, then method, path and body — and its buckets.
pub(super) fn standin_with(runtime: &tokio::runtime::Runtime) -> StandIn {
    let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).expect("a port");
    let port = listener.local_addr().unwrap().port();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let requests: Heard = Arc::default();
    let mut seeded = Buckets::new();
    seeded
        .entry("logs".into())
        .or_default()
        .insert("2026/a.json".into(), (br#"{"b":1,"a":2}"#.to_vec(), "application/json".into()));
    let buckets = Arc::new(Mutex::new(seeded));
    let (seen, asked, held) = (heard.clone(), requests.clone(), buckets.clone());
    runtime.spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let (seen, asked, held) = (seen.clone(), asked.clone(), held.clone());
            tokio::spawn(async move {
                let mut buffer = Vec::new();
                let mut chunk = vec![0u8; 65536];
                loop {
                    if let Some(end) = buffer.windows(4).position(|it| it == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buffer[..end]).into_owned();
                        let length: usize = header(&head, "content-length")
                            .and_then(|it| it.parse().ok())
                            .unwrap_or(0);
                        if buffer.len() >= end + 4 + length {
                            let body: Vec<u8> = buffer[end + 4..end + 4 + length].to_vec();
                            buffer.drain(..end + 4 + length);
                            let mut words = head.split(' ');
                            let method = words.next().unwrap_or_default().to_owned();
                            let path = words.next().unwrap_or_default().to_owned();
                            seen.lock().unwrap().push(head.clone());
                            let said = String::from_utf8_lossy(&body).into_owned();
                            asked.lock().unwrap().push((method.clone(), path.clone(), said));
                            let (status, headers, body) =
                                answer(&held, &method, &path, &head, &body);
                            let length = if method == "HEAD" { 0 } else { body.len() };
                            let mut reply =
                                format!("HTTP/1.1 {status} X\r\nContent-Length: {length}\r\n");
                            if !headers.iter().any(|(it, _)| it == "Content-Type") {
                                reply.push_str("Content-Type: application/xml\r\n");
                            }
                            for (name, value) in headers {
                                reply.push_str(&format!("{name}: {value}\r\n"));
                            }
                            reply.push_str("\r\n");
                            let mut bytes = reply.into_bytes();
                            if method != "HEAD" {
                                bytes.extend_from_slice(&body);
                            }
                            if socket.write_all(&bytes).await.is_err() {
                                return;
                            }
                            continue;
                        }
                    }
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(read) => buffer.extend_from_slice(&chunk[..read]),
                    }
                }
            });
        }
    });
    (port, heard, requests, buckets)
}

/// An S3 connection to the stand-in at `port`, its made-up secret saved.
pub(super) fn files(port: u16) -> Connection {
    let mut files = Connection::new("1", "Files", Kind::S3);
    (files.host, files.port, files.ssl_mode) =
        ("127.0.0.1".into(), Some(i64::from(port)), SslMode::Disable);
    (files.user, files.path_style) = ("AKIDTEST".into(), true);
    files
}

/// A stage over `connections`, the first one's made-up secret saved.
pub(super) fn stage_with_secret(connections: Vec<Connection>, cx: &mut TestAppContext) -> Stage {
    let first = connections[0].clone();
    let mut stage = Stage::new(connections, cx);
    let secret = Secret::from("made-up-secret".to_owned());
    stage.cx.update(|_, cx| {
        stage.hub.read(cx).store().save(first, &[(SecretKind::Password, Some(&secret))]).unwrap();
    });
    stage
}

#[gpui::test]
fn a_buckets_folders_and_a_file_are_shown(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, heard) = standin(&runtime);
    let mut stage = stage_with_secret(vec![files(port)], cx);
    let console = stage.console("1");
    let view = stage.cx.update(|_, cx| console.read(cx).storage.clone().expect("the files' view"));
    let listed = |stage: &mut Stage| stage.cx.update(|_, cx| view.read(cx).listing.folders.clone());
    stage.until("the bucket's first level", |it| listed(it) == ["2026/"]);
    stage.press("folder 2026/");
    stage.until("the folder", |it| it.cx.update(|_, cx| view.read(cx).listing.objects.len() == 1));
    stage.press("file 2026/a.json");
    stage.until("shown", |it| {
        it.cx.update(|_, cx| {
            matches!(view.read(cx).file, Some((_, crate::storage::Shown::Text { .. })))
        })
    });
    let text = stage.cx.update(|_, cx| match &view.read(cx).file {
        Some((_, crate::storage::Shown::Text { text, .. })) => text.clone(),
        _ => String::new(),
    });
    assert!(text.contains("\"a\" : 2"), "JSON laid out: {text}");
    let heads = heard.lock().unwrap().clone();
    assert!(heads.iter().all(|it| it.contains("AWS4-HMAC-SHA256")), "every request signed");
    assert!(!heads.iter().any(|it| it.contains("made-up-secret")), "the secret never travels");
}

fn holds(buckets: &Mutex<Buckets>, key: &str) -> bool {
    buckets.lock().unwrap().get("logs").is_some_and(|it| it.contains_key(key))
}

#[gpui::test]
fn files_are_uploaded_copied_downloaded_and_deleted_as_asked(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, _, heard, buckets) = standin_with(&runtime);
    let mut stage = stage_with_secret(vec![files(port)], cx);
    let platform = overterm_platform::Platform::isolated(overterm_platform::App::OVERTERM).unwrap();
    stage.cx.update(|_, cx| stage.hub.update(cx, |it, _| it.set_platform(platform.clone())));
    let console = stage.console("1");
    let view = stage.cx.update(|_, cx| console.read(cx).storage.clone().expect("the files' view"));
    stage
        .until("the bucket", |it| it.cx.update(|_, cx| view.read(cx).listing.folders == ["2026/"]));

    let made = stage.folder.path().join("up.txt");
    std::fs::write(&made, "made-up text").unwrap();
    stage.cx.update(|_, cx| view.update(cx, |it, cx| it.upload_paths(vec![made.clone()], cx)));
    stage.until("uploaded", |_| holds(&buckets, "up.txt"));
    stage.until("listed", |it| {
        it.cx.update(|_, cx| view.read(cx).listing.objects.iter().any(|it| it.key == "up.txt"))
    });
    assert!(stage.confirming().is_none(), "off production an upload isn't asked");
    let ended = stage.cx.update(|_, cx| {
        view.read(cx)
            .transfers
            .iter()
            .map(|it| (it.done, it.error.clone(), it.cancelled, it.progress()))
            .collect::<Vec<_>>()
    });
    assert_eq!(ended, [(true, None, false, 1.0)], "its transfer done");

    stage.press("file up.txt");
    stage.press("copy file");
    stage.keys("enter");
    stage.until("copied", |_| holds(&buckets, "up copy.txt"));
    assert!(stage.confirming().is_none(), "nothing was there to replace");

    stage.press("rename file");
    stage.types("up copy.txt");
    stage.keys("enter");
    stage.until("asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert_eq!(asked.title.as_ref(), "Replace “up copy.txt”?");
    stage.press("say no");
    assert!(holds(&buckets, "up.txt"), "a no leaves both");

    let saved = stage.folder.path().join("saved.txt");
    stage.cx.update(|_, cx| {
        view.update(cx, |it, cx| it.download_to("up.txt".into(), saved.clone(), cx))
    });
    stage.until("downloaded", |_| {
        std::fs::read_to_string(&saved).is_ok_and(|it| it == "made-up text")
    });
    stage.until("its transfer done", |it| {
        it.cx.update(|_, cx| view.read(cx).transfers.iter().any(|it| it.done && !it.upward))
    });
    let id = stage.cx.update(|_, cx| view.read(cx).transfers.last().map(|it| it.id).unwrap());
    assert_eq!(id, 2, "the upload, then the download");
    stage.press("reveal transfer 2");
    assert_eq!(platform.openers().revealed(), std::slice::from_ref(&saved), "shown in its folder");

    stage.press("copy link");
    let link = stage.window.update(&mut stage.cx, |it, _, cx| it.copied(cx)).unwrap().unwrap();
    assert!(link.contains("/logs/up.txt?") && link.contains("X-Amz-Signature="), "{link}");

    stage.press("delete file");
    stage.until("a delete is asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert_eq!(asked.title.as_ref(), "Delete “up.txt”?");
    assert!(asked.is_destructive);
    stage.press("say yes");
    stage.until("deleted", |_| !holds(&buckets, "up.txt"));
    assert!(holds(&buckets, "up copy.txt"));
    let posts = heard.lock().unwrap().iter().filter(|it| it.0 == "POST").count();
    assert_eq!(posts, 1, "one DeleteObjects");
}

#[gpui::test]
fn on_production_an_upload_types_its_name_and_read_only_writes_nothing(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, _, _, buckets) = standin_with(&runtime);
    let mut production = files(port);
    production.is_production = true;
    let mut stage = stage_with_secret(vec![production], cx);
    let console = stage.console("1");
    let view = stage.cx.update(|_, cx| console.read(cx).storage.clone().expect("the files' view"));
    stage
        .until("the bucket", |it| it.cx.update(|_, cx| view.read(cx).listing.folders == ["2026/"]));
    let made = stage.folder.path().join("prod.txt");
    std::fs::write(&made, "x").unwrap();
    stage.cx.update(|_, cx| view.update(cx, |it, cx| it.upload_paths(vec![made.clone()], cx)));
    stage.until("asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert_eq!(asked.title.as_ref(), "Upload “prod.txt”?");
    assert_eq!(asked.typed.as_deref(), Some("Files"));
    stage.press("say no");
    assert!(!holds(&buckets, "prod.txt"), "nothing goes without a yes");

    let mut stage_ro = {
        let mut read_only = files(port);
        (read_only.id, read_only.name, read_only.read_only) = ("2".into(), "Shelf".into(), true);
        read_only
    };
    stage_ro.is_production = false;
    let mut other = stage_with_secret(vec![stage_ro], cx);
    let console = other.console("2");
    let view = other.cx.update(|_, cx| console.read(cx).storage.clone().expect("the files' view"));
    other
        .until("the bucket", |it| it.cx.update(|_, cx| view.read(cx).listing.folders == ["2026/"]));
    other.cx.update(|window, _| window.refresh());
    other.cx.run_until_parked();
    assert!(
        other.cx.debug_bounds("upload files").is_none(),
        "a read-only connection offers no write"
    );
}
