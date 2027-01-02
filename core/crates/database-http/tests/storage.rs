//! A bucket's files over a stand-in S3 on 127.0.0.1: listed, a file's head
//! and a range of it, each request signed with SigV4. No cloud is reached.

mod common;

use common::{Fake, Reply};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::driver::Driver;
use overterm_database_http::storage::Storage;
use overterm_net::Net;
use zeroize::Zeroizing;

const BUCKETS: &str = "<ListAllMyBucketsResult><Buckets><Bucket><Name>logs</Name><CreationDate>2026-01-01T00:00:00.000Z</CreationDate></Bucket></Buckets></ListAllMyBucketsResult>";
const LISTED: &str = "<ListBucketResult><Contents><Key>2026/a.csv</Key><Size>11</Size></Contents><CommonPrefixes><Prefix>2026/12/</Prefix></CommonPrefixes><IsTruncated>false</IsTruncated></ListBucketResult>";

#[test]
fn a_bucket_is_listed_and_a_file_read_signed() {
    let fake = Fake::start(|asked| match (asked.route(), asked.header("Range")) {
        ("/", _) => Reply::text(200, BUCKETS),
        ("/logs", _) => Reply::text(200, LISTED),
        ("/logs/2026/a.csv", Some("bytes=0-0")) => Reply::text(206, "i")
            .header("Content-Range", "bytes 0-0/11")
            .header("Content-Type", "text/csv"),
        ("/logs/2026/a.csv", Some("bytes=0-3")) => Reply::text(206, "id,n"),
        ("/denied", _) => Reply::text(
            403,
            "<Error><Code>SignatureDoesNotMatch</Code><Message>no</Message></Error>",
        ),
        _ => Reply::text(
            404,
            "<Error><Code>NoSuchKey</Code><Message>The key does not exist.</Message></Error>",
        ),
    });
    let mut connection = fake.connection(Kind::S3);
    (connection.user, connection.path_style, connection.location) =
        ("AKIDTEST".into(), true, "eu-west-1".into());
    let net = Net::new().unwrap();
    let storage = Storage::new(
        &net,
        connection,
        Some(Zeroizing::new("made-up-secret".into())),
        None,
        None,
        "http://127.0.0.1:9",
        None,
    );
    let connected = block_on(storage.connect());
    assert!(
        connected.is_ok(),
        "{connected:?} {:?}",
        fake.asked().iter().map(|it| it.path.clone()).collect::<Vec<_>>()
    );
    let signed = fake.last();
    let authorization = signed.header("Authorization").unwrap_or_default();
    assert!(authorization.starts_with("AWS4-HMAC-SHA256 Credential=AKIDTEST/"), "{authorization}");
    assert!(authorization.contains("/eu-west-1/s3/aws4_request"), "{authorization}");
    assert!(!authorization.contains("made-up-secret"), "the secret signs, never travels");
    assert!(signed.header("x-amz-date").is_some());
    assert_eq!(block_on(storage.schemas()).unwrap(), ["logs"]);
    let listing = block_on(storage.list("logs", "2026/", None)).unwrap();
    let asked = fake.last();
    assert_eq!(asked.query("prefix").as_deref(), Some("2026/"));
    assert_eq!(asked.query("delimiter").as_deref(), Some("/"));
    assert_eq!(listing.folders, ["2026/12/"]);
    assert_eq!(listing.objects[0].size, 11);
    let head = block_on(storage.head("logs", "2026/a.csv")).unwrap();
    assert_eq!((head.size, head.content_type.as_deref()), (11, Some("text/csv")));
    assert_eq!(block_on(storage.read("logs", "2026/a.csv", Some((0, 3)))).unwrap(), b"id,n");
    let refused = block_on(storage.list("denied", "", None)).unwrap_err().to_string();
    assert!(refused.contains("doesn't match the access key"), "{refused}");
    let missing = block_on(storage.read("logs", "gone", None)).unwrap_err().to_string();
    assert!(missing.contains("does not exist"), "{missing}");
    assert!(block_on(storage.execute("SELECT 1", 1)).is_err(), "storage runs no SQL");
}

fn s3(fake: &Fake) -> Storage {
    let mut connection = fake.connection(Kind::S3);
    (connection.user, connection.path_style, connection.location) =
        ("AKIDTEST".into(), true, "eu-west-1".into());
    Storage::new(
        &Net::new().unwrap(),
        connection,
        Some(Zeroizing::new("made-up-secret".into())),
        None,
        None,
        "http://127.0.0.1:9",
        None,
    )
}

#[test]
fn files_are_written_copied_and_deleted_signed() {
    let fake = Fake::start(|asked| match (asked.method.as_str(), asked.route()) {
        ("PUT", "/new-bucket") => Reply::text(200, ""),
        ("PUT", "/logs/copied.csv")
            if asked.header("x-amz-copy-source") == Some("/logs/a%20b.csv") =>
        {
            Reply::text(200, "<CopyObjectResult><ETag>x</ETag></CopyObjectResult>")
        }
        ("PUT", "/logs/refused.csv") => {
            Reply::text(200, "<Error><Code>AccessDenied</Code><Message>No.</Message></Error>")
        }
        ("PUT", "/logs/up.txt" | "/logs/folder/") => Reply::text(200, ""),
        ("POST", "/logs") => Reply::text(200, "<DeleteResult></DeleteResult>"),
        ("HEAD", "/logs/there.csv") => Reply::text(200, ""),
        ("GET", "/logs/down.txt") => Reply::text(200, "hello, file"),
        ("GET", "/logs") if asked.query("continuation-token").is_none() => Reply::text(
            200,
            "<ListBucketResult><Contents><Key>f/1</Key></Contents><IsTruncated>true</IsTruncated><NextContinuationToken>t2</NextContinuationToken></ListBucketResult>",
        ),
        ("GET", "/logs") => Reply::text(
            200,
            "<ListBucketResult><Contents><Key>f/2</Key></Contents><IsTruncated>false</IsTruncated></ListBucketResult>",
        ),
        _ => Reply::text(404, "<Error><Code>NoSuchKey</Code><Message>Gone.</Message></Error>"),
    });
    let storage = s3(&fake);
    block_on(storage.create_bucket("new-bucket")).unwrap();
    let made = fake.last();
    assert!(
        made.body.contains("<LocationConstraint>eu-west-1</LocationConstraint>"),
        "{}",
        made.body
    );

    block_on(storage.copy("logs", "a b.csv", "logs", "copied.csv")).unwrap();
    let refused = block_on(storage.copy("logs", "a b.csv", "logs", "refused.csv")).unwrap_err();
    assert_eq!(refused.to_string(), "AccessDenied: No.", "a 200 with an error in it");

    block_on(storage.put("logs", "folder/", Vec::new(), Some("application/x-directory"))).unwrap();
    block_on(storage.delete("logs", &["a&b".to_owned(), "c".to_owned()])).unwrap();
    let deleted = fake.last();
    assert_eq!(deleted.path, "/logs?delete=");
    assert!(deleted.header("Content-MD5").is_some());
    assert!(
        deleted
            .body
            .ends_with("<Object><Key>a&amp;b</Key></Object><Object><Key>c</Key></Object></Delete>"),
        "{}",
        deleted.body
    );

    assert!(block_on(storage.exists("logs", "there.csv")).unwrap());
    assert!(!block_on(storage.exists("logs", "gone.csv")).unwrap(), "a 404 is not there");
    assert_eq!(block_on(storage.keys("logs", "f/")).unwrap(), ["f/1", "f/2"], "every page");

    let folder = tempfile::tempdir().unwrap();
    let source = folder.path().join("up.txt");
    std::fs::write(&source, "uploaded bytes").unwrap();
    let told = std::sync::Mutex::new(Vec::new());
    let progress = |it: f64| told.lock().unwrap().push(it);
    block_on(storage.upload(
        "logs",
        "up.txt",
        &source,
        Some("text/plain"),
        &progress,
        &overterm_net::Cancel::new(),
    ))
    .unwrap();
    let uploaded = fake.last();
    assert_eq!(uploaded.body, "uploaded bytes");
    assert_eq!(
        uploaded.header("x-amz-content-sha256"),
        Some(overterm_database::s3::sha256(b"uploaded bytes").as_str()),
        "signed over the file's hash"
    );
    assert_eq!(told.lock().unwrap().last(), Some(&1.0));

    let target = folder.path().join("down.txt");
    block_on(storage.download("logs", "down.txt", &target, &|_| {}, &overterm_net::Cancel::new()))
        .unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "hello, file");
    let missing = folder.path().join("missing.txt");
    let failed = block_on(storage.download(
        "logs",
        "missing.txt",
        &missing,
        &|_| {},
        &overterm_net::Cancel::new(),
    ));
    assert_eq!(failed.unwrap_err().to_string(), "Gone. (NoSuchKey)");
    assert!(!missing.exists(), "nothing left of a failed download");

    let link = storage.link("logs", "a b.csv", 3600.0).unwrap();
    assert!(link.starts_with(&format!("http://127.0.0.1:{}/logs/a%20b.csv?", fake.port)), "{link}");
    assert!(link.contains("X-Amz-Expires=3600") && link.contains("X-Amz-Signature="), "{link}");
    assert!(!link.contains("made-up-secret"));
}
