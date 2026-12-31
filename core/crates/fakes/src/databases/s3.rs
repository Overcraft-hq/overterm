//! S3, made up: its REST API path-style on 127.0.0.1, as the storage client
//! speaks it — buckets listed and made, ListObjectsV2 with a delimiter, a
//! file's head and bytes, a put (or a server-side copy), DeleteObjects and a
//! delete. Signatures are not checked, and no header is kept: what it keeps is
//! each request's method and path.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use super::http::{self, Answer, Request};
use crate::place;
use crate::serve::{Log, Server};

/// A file: its bytes and its type.
pub type File = (Vec<u8>, String);
/// The buckets, each its files by key.
pub type Buckets = BTreeMap<String, BTreeMap<String, File>>;

/// The made-up server. Dropped, it stops.
pub struct FakeS3 {
    server: Server,
    buckets: Arc<Mutex<Buckets>>,
    asked: Log<(String, String)>,
}

impl FakeS3 {
    /// With the [`seeded`] buckets.
    pub fn start() -> io::Result<FakeS3> {
        FakeS3::with(seeded())
    }

    pub fn with(buckets: Buckets) -> io::Result<FakeS3> {
        let buckets = Arc::new(Mutex::new(buckets));
        let asked = Log::new();
        let (held, log) = (buckets.clone(), asked.clone());
        let server = Server::start(place::on_loopback()?, move |connection| {
            let Ok((request, mut out)) = http::read(connection) else { return };
            log.push((request.method.clone(), request.path().to_owned()));
            let answer = {
                let mut buckets = held.lock().unwrap_or_else(PoisonError::into_inner);
                answer(&mut buckets, &request)
            };
            http::respond(&mut out, request.method == "HEAD", &answer);
        });
        Ok(FakeS3 { server, buckets, asked })
    }

    pub fn port(&self) -> u16 {
        self.server.place().port().unwrap_or_default()
    }

    /// Each request's method and path, in order.
    pub fn asked(&self) -> Vec<(String, String)> {
        self.asked.all()
    }

    /// A file's bytes now.
    pub fn file(&self, bucket: &str, key: &str) -> Option<Vec<u8>> {
        let buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        buckets.get(bucket).and_then(|it| it.get(key)).map(|it| it.0.clone())
    }

    /// The buckets' names now.
    pub fn buckets(&self) -> Vec<String> {
        self.buckets.lock().unwrap_or_else(PoisonError::into_inner).keys().cloned().collect()
    }
}

/// `logs` with a folder of a JSON file and a log, and an empty `assets`.
pub fn seeded() -> Buckets {
    let mut buckets = Buckets::new();
    let logs = buckets.entry("logs".into()).or_default();
    logs.insert(
        "2026/orders.json".into(),
        (br#"{"order":7,"total":12.5}"#.to_vec(), "application/json".into()),
    );
    logs.insert(
        "2026/app.log".into(),
        (b"started\nlistening on 8080\n".to_vec(), "text/plain".into()),
    );
    logs.insert("readme.txt".into(), (b"the shop's logs".to_vec(), "text/plain".into()));
    buckets.entry("assets".into()).or_default();
    buckets
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn ok(body: &str) -> Answer {
    Answer::of(200, "application/xml", body.as_bytes().to_vec())
}

fn missing(code: &str) -> Answer {
    let body = format!("<Error><Code>{code}</Code><Message>Not here.</Message></Error>");
    Answer::of(404, "application/xml", body.into_bytes())
}

fn listed(files: &BTreeMap<String, File>, request: &Request) -> Answer {
    let prefix = request.get("prefix").unwrap_or_default();
    let delimited = request.get("delimiter").is_some_and(|it| !it.is_empty());
    let mut folders = BTreeSet::new();
    let mut contents = String::new();
    for (name, (bytes, _)) in files {
        let Some(rest) = name.strip_prefix(&prefix) else { continue };
        match rest.find('/') {
            Some(at) if delimited => {
                folders.insert(format!("{prefix}{}", &rest[..=at]));
            }
            _ => contents.push_str(&format!(
                "<Contents><Key>{}</Key><Size>{}</Size><LastModified>2026-12-01T10:00:00.000Z</LastModified></Contents>",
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
        "<ListBucketResult><Prefix>{}</Prefix>{contents}{folders}<IsTruncated>false</IsTruncated></ListBucketResult>",
        xml(&prefix)
    ))
}

/// S3 as the client asks it, over `buckets`.
fn answer(buckets: &mut Buckets, request: &Request) -> Answer {
    let path = request.path().trim_start_matches('/');
    let (bucket, key) = path.split_once('/').unwrap_or((path, ""));
    let (bucket, key) = (http::decoded(bucket), http::decoded(key));
    match (request.method.as_str(), bucket.as_str(), key.as_str()) {
        ("GET", "", _) => {
            let names: String = buckets
                .keys()
                .map(|it| {
                    format!(
                        "<Bucket><Name>{}</Name><CreationDate>2026-12-01T10:00:00.000Z</CreationDate></Bucket>",
                        xml(it)
                    )
                })
                .collect();
            ok(&format!(
                "<ListAllMyBucketsResult><Buckets>{names}</Buckets></ListAllMyBucketsResult>"
            ))
        }
        ("PUT", _, "") => {
            buckets.entry(bucket).or_default();
            ok("")
        }
        ("GET" | "HEAD", _, "") => match buckets.get(&bucket) {
            Some(files) => listed(files, request),
            None => missing("NoSuchBucket"),
        },
        ("POST", _, "") if request.target.contains("delete") => {
            let text = String::from_utf8_lossy(&request.body).into_owned();
            let files = buckets.entry(bucket).or_default();
            for part in text.split("<Key>").skip(1) {
                let name = part.split("</Key>").next().unwrap_or_default();
                files.remove(&name.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"));
            }
            ok("<DeleteResult></DeleteResult>")
        }
        ("GET" | "HEAD", _, _) => match buckets.get(&bucket).and_then(|it| it.get(&key)) {
            Some((bytes, kind)) => {
                let bytes = ranged(bytes, request.header("range"));
                let mut answer = Answer::of(200, kind.clone(), bytes);
                answer
                    .headers
                    .push(("Last-Modified".into(), "Tue, 01 Dec 2026 10:00:00 GMT".into()));
                answer.headers.push(("ETag".into(), "\"made-up\"".into()));
                answer
            }
            None => missing("NoSuchKey"),
        },
        ("PUT", _, _) => {
            let copied = request.header("x-amz-copy-source").map(|source| {
                let source = http::decoded(source.trim_start_matches('/'));
                let (from, name) = source.split_once('/').unwrap_or((&source, ""));
                buckets.get(from).and_then(|it| it.get(name)).cloned()
            });
            let file = match copied {
                Some(Some(file)) => file,
                Some(None) => return missing("NoSuchKey"),
                None => {
                    let kind = request.header("content-type").unwrap_or("binary/octet-stream");
                    (request.body.clone(), kind.to_owned())
                }
            };
            buckets.entry(bucket).or_default().insert(key, file);
            ok("<CopyObjectResult></CopyObjectResult>")
        }
        ("DELETE", _, _) => {
            buckets.entry(bucket).or_default().remove(&key);
            Answer::of(204, "application/xml", Vec::new())
        }
        _ => missing("NoSuchKey"),
    }
}

/// `bytes=a-b`'s part, else all of it.
fn ranged(bytes: &[u8], range: Option<&str>) -> Vec<u8> {
    let Some((from, to)) = range.and_then(|it| it.strip_prefix("bytes=")?.split_once('-')) else {
        return bytes.to_vec();
    };
    let from: usize = from.parse().unwrap_or(0).min(bytes.len());
    let to: usize = to.parse().map_or(bytes.len(), |it: usize| (it + 1).min(bytes.len()));
    bytes[from..to.max(from)].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write as _};

    fn get(port: u16, target: &str) -> String {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET {target} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        answer
    }

    #[test]
    fn buckets_folders_and_files_are_listed_and_read() {
        let s3 = FakeS3::start().unwrap();
        assert!(get(s3.port(), "/").contains("<Name>assets</Name><CreationDate>"));
        let top = get(s3.port(), "/logs?list-type=2&delimiter=%2F&prefix=");
        assert!(top.contains("<Prefix>2026/</Prefix>") && top.contains("<Key>readme.txt</Key>"));
        assert!(!top.contains("<Key>2026/app.log</Key>"), "{top}");
        let folder = get(s3.port(), "/logs?list-type=2&delimiter=%2F&prefix=2026%2F");
        assert!(folder.contains("<Key>2026/app.log</Key>"), "{folder}");
        assert!(get(s3.port(), "/logs/2026/app.log").ends_with("started\nlistening on 8080\n"));
        assert!(get(s3.port(), "/logs/nothing").starts_with("HTTP/1.1 404"));
        assert_eq!(s3.asked()[0], ("GET".to_owned(), "/".to_owned()));
        assert_eq!(ranged(b"abcdef", Some("bytes=1-2")), b"bc");
    }
}
