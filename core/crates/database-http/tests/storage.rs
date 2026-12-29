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
