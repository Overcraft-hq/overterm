//! Buckets and their files, read (Swift's `S3Client`, `GCSClient`,
//! `StorageClient`): S3 and everything that speaks it — each request signed
//! with SigV4, the bucket in the path or the host as the connection says —
//! and Google Cloud Storage's JSON API, signed in as BigQuery is. As a
//! driver it answers no statement: its buckets are its schemas, a bucket's
//! first level its tables, and the page browses them through [`Storage`].
//!
//! Reads only here: listing, a file's head and its bytes, a range at a time.

use std::time::Duration;

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::{BigQueryAuth, Connection, Kind, SslMode};
use overterm_database::driver::{Answer, Driver};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::s3;
use overterm_net::{Net, Request};
use serde_json::{Map, Value};
use zeroize::Zeroizing;

use crate::bigquery::Gcloud;
use crate::http::{AwsCredentials, Http, Place};
use crate::xml;

/// GCS's own API.
pub const GCS_API: &str = "https://storage.googleapis.com";
const GCS_SCOPE: &str = "https://www.googleapis.com/auth/devstorage.read_only";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bucket {
    pub name: String,
    pub created: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub key: String,
    pub size: i64,
    pub modified: Option<String>,
}

/// A prefix's folders and files, and where the next page starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub folders: Vec<String>,
    pub objects: Vec<Object>,
    pub next: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    pub size: i64,
    pub content_type: Option<String>,
    pub modified: Option<String>,
}

/// ListObjectsV2's answer: its folders and files, the page's end (Swift's
/// `S3Client.listing`). The prefix itself — a folder's marker — left out.
pub fn s3_listing(data: &[u8], prefix: &str) -> Listing {
    let Some(tree) = xml::parse(data) else { return Listing::default() };
    let folders = tree.all("CommonPrefixes").filter_map(|it| it.value("Prefix")).collect();
    let objects = tree
        .all("Contents")
        .filter_map(|node| {
            let key = node.value("Key").filter(|it| it != prefix)?;
            let size = node.value("Size").and_then(|it| it.parse().ok()).unwrap_or(0);
            Some(Object { key, size, modified: node.value("LastModified") })
        })
        .collect();
    let next = (tree.value("IsTruncated").as_deref() == Some("true"))
        .then(|| tree.value("NextContinuationToken"))
        .flatten();
    Listing { folders, objects, next }
}

/// ListBuckets' answer.
pub fn s3_buckets(data: &[u8]) -> Vec<Bucket> {
    let Some(tree) = xml::parse(data) else { return Vec::new() };
    let Some(buckets) = tree.child("Buckets") else { return Vec::new() };
    buckets
        .all("Bucket")
        .filter_map(|node| {
            Some(Bucket { name: node.value("Name")?, created: node.value("CreationDate") })
        })
        .collect()
}

/// S3's `<Error><Code>…<Message>…</Error>`, said plainly (Swift's
/// `S3Client.failure`); `region`: the `x-amz-bucket-region` header.
pub fn s3_failure(data: &[u8], status: u16, region: Option<&str>) -> String {
    let tree = xml::parse(data);
    let value = |name: &str| tree.as_ref().and_then(|it| it.value(name));
    let code = value("Code").unwrap_or_default();
    let mut message = value("Message").unwrap_or_else(|| format!("The server answered {status}."));
    if (code == "PermanentRedirect" || code == "AuthorizationHeaderMalformed")
        && let Some(region) = region.map(str::to_owned).or_else(|| value("Region"))
    {
        message = format!("The bucket is in {region} — set the region to it.");
    }
    if code == "SignatureDoesNotMatch" {
        message = "The secret key doesn't match the access key.".into();
    }
    if code == "InvalidAccessKeyId" {
        message = "No such access key.".into();
    }
    if code.is_empty() || message.contains(&code) { message } else { format!("{message} ({code})") }
}

/// GCS's list of objects, as S3's.
pub fn gcs_listing(json: &Map<String, Value>, prefix: &str) -> Listing {
    let folders = json
        .get("prefixes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|it| it.as_str().map(str::to_owned))
        .collect();
    let objects = json
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let key = item.get("name")?.as_str().filter(|it| *it != prefix)?.to_owned();
            let size = item
                .get("size")
                .and_then(Value::as_str)
                .and_then(|it| it.parse().ok())
                .unwrap_or(0);
            let modified = item.get("updated").and_then(Value::as_str).map(str::to_owned);
            Some(Object { key, size, modified })
        })
        .collect();
    let next = json.get("nextPageToken").and_then(Value::as_str).map(str::to_owned);
    Listing { folders, objects, next }
}

fn gcs_failure(data: &[u8], status: u16) -> String {
    let json: Value = serde_json::from_slice(data).unwrap_or_default();
    json.get("error")
        .and_then(|it| it.get("message"))
        .and_then(Value::as_str)
        .map_or_else(|| format!("Google Cloud Storage answered {status}."), str::to_owned)
}

/// A query's pairs, each escaped as S3 signs them.
fn query(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(name, value)| format!("{}={}", s3::encode(name), s3::encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// A prefix's page as an agent reads it (Swift's `DatabaseMCP.describe(_:bucket:prefix:)`):
/// the place, its folders, its files with their sizes, where the next page starts.
pub fn describe(listing: &Listing, bucket: &str, prefix: &str) -> String {
    let mut lines = vec![format!("{bucket}/{prefix}")];
    lines.extend(listing.folders.iter().map(|it| format!("- {it}")));
    lines.extend(
        listing
            .objects
            .iter()
            .map(|it| format!("- {}  {}", it.key, overterm_database::byte_count::file(it.size))),
    );
    if listing.folders.is_empty() && listing.objects.is_empty() {
        lines.push("(empty)".into());
    }
    if let Some(next) = &listing.next {
        lines.push(format!("More: storage_list with after = {next}"));
    }
    lines.join("\n")
}

/// A key as a path: its `/` kept, each segment escaped.
fn key_path(key: &str) -> String {
    key.split('/').map(s3::encode).collect::<Vec<_>>().join("/")
}

pub struct Storage {
    config: Connection,
    net: Net,
    /// S3's secret key; GCS's service account key.
    secret: Zeroizing<String>,
    aws: Option<AwsCredentials>,
    gcloud: Option<Gcloud>,
    gcs_api: String,
    server_name: Option<String>,
    token: std::sync::Mutex<Option<(Zeroizing<String>, u64)>>,
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |it| it.as_secs())
}

impl Storage {
    /// `secret`: S3's secret key, or GCS's service account key; `aws`: an
    /// AWS profile's credentials, resolved; `gcs_api`: [`GCS_API`] or a
    /// test's server.
    pub fn new(
        net: &Net,
        connection: Connection,
        secret: Option<Zeroizing<String>>,
        aws: Option<AwsCredentials>,
        gcloud: Option<Gcloud>,
        gcs_api: &str,
        server_name: Option<&str>,
    ) -> Storage {
        Storage {
            config: connection,
            net: net.clone(),
            secret: secret.unwrap_or_default(),
            aws,
            gcloud,
            gcs_api: gcs_api.trim_end_matches('/').to_owned(),
            server_name: server_name.map(str::to_owned),
            token: std::sync::Mutex::new(None),
        }
    }

    pub fn connection(&self) -> &Connection {
        &self.config
    }

    /// A file as its tools write it: `s3://bucket/key`, `gs://bucket/key`.
    pub fn path(&self, bucket: &str, key: &str) -> String {
        let scheme = if self.is_gcs() { "gs" } else { "s3" };
        format!("{scheme}://{bucket}/{key}")
    }

    fn is_gcs(&self) -> bool {
        self.config.kind == Kind::Gcs
    }

    // S3.

    fn credentials(&self) -> Result<(AwsCredentials, String), DatabaseError> {
        let credentials = match &self.aws {
            Some(aws) => aws.clone(),
            None if self.secret.is_empty() => {
                return Err(DatabaseError::failed("No secret key — Edit Connection to add it."));
            }
            None => AwsCredentials {
                access_key: self.config.user.clone(),
                secret_key: self.secret.clone(),
                session_token: None,
                region: None,
            },
        };
        let region = Some(self.config.location.trim().to_owned())
            .filter(|it| !it.is_empty())
            .or_else(|| credentials.region.clone())
            .unwrap_or_else(|| "us-east-1".into());
        Ok((credentials, region))
    }

    /// The server a bucket is reached at: its own host, virtual-hosted, or
    /// the endpoint with the bucket in the path.
    fn s3_http(&self, bucket: Option<&str>) -> Result<(Http, String), DatabaseError> {
        let virtual_host = !self.config.path_style && bucket.is_some();
        let mut place = self.config.clone();
        if virtual_host {
            place.host = format!("{}.{}", bucket.unwrap_or_default(), self.config.host.trim());
        }
        let tls = self.config.ssl_mode != SslMode::Disable;
        let at = Place::with(&place, tls, if tls { 443 } else { 80 });
        let http = Http::new(
            &self.net,
            &place,
            at,
            self.server_name.as_deref(),
            Duration::from_secs(120),
        )?;
        let base = match bucket {
            Some(bucket) if !virtual_host => format!("/{}", s3::encode(bucket)),
            _ => String::new(),
        };
        Ok((http, base))
    }

    async fn s3_get(
        &self,
        bucket: Option<&str>,
        key: &str,
        pairs: &[(&str, &str)],
        range: Option<(u64, u64)>,
    ) -> Result<(Vec<u8>, Vec<(String, String)>), DatabaseError> {
        let (credentials, region) = self.credentials()?;
        let (http, base) = self.s3_http(bucket)?;
        // `/bucket/key`, `/bucket`, `/key` on its own host, or `/`.
        let mut path = if key.is_empty() { base } else { format!("{base}/{}", key_path(key)) };
        if path.is_empty() {
            path = "/".into();
        }
        if !pairs.is_empty() {
            path = format!("{path}?{}", query(pairs));
        }
        let mut request = Request::get(path);
        if let Some((from, to)) = range {
            request = request.header("Range", format!("bytes={from}-{to}"));
        }
        let request = credentials.signed(request, http.host_header(), http.tls(), &region, "s3");
        let response = http.send(request).await?;
        if !(200..300).contains(&response.status) {
            let region = response
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("x-amz-bucket-region"))
                .map(|(_, value)| value.as_str());
            return Err(DatabaseError::failed(s3_failure(&response.body, response.status, region)));
        }
        Ok((response.body, response.headers))
    }

    // GCS.

    async fn gcs_token(&self) -> Result<Zeroizing<String>, DatabaseError> {
        if let Some((token, expires)) =
            &*self.token.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
            && *expires > unix_now() + 60
        {
            return Ok(token.clone());
        }
        let fresh = match self.config.big_query_auth {
            BigQueryAuth::ServiceAccount => {
                if self.secret.is_empty() {
                    return Err(DatabaseError::failed(
                        "No service account key — Edit Connection to add it.",
                    ));
                }
                crate::bigquery::trade(&self.net, &self.secret, GCS_SCOPE).await?
            }
            BigQueryAuth::Gcloud => {
                let gcloud = self.gcloud.as_ref().ok_or_else(|| {
                    DatabaseError::failed("gcloud isn't installed — or use a service account key.")
                })?;
                (Zeroizing::new(gcloud.token().await?), unix_now() + 45 * 60)
            }
        };
        *self.token.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(fresh.clone());
        Ok(fresh.0)
    }

    async fn gcs_get(
        &self,
        path: &str,
        range: Option<(u64, u64)>,
    ) -> Result<Vec<u8>, DatabaseError> {
        let token = self.gcs_token().await?;
        let url = s3::Url::parse(&self.gcs_api)
            .ok_or_else(|| DatabaseError::failed("Google Cloud Storage's address isn't one."))?;
        let mut place = Connection::new("", "", Kind::Gcs);
        place.host = url.host.clone();
        let tls = url.scheme == "https";
        place.ssl_mode = if tls { SslMode::VerifyFull } else { SslMode::Disable };
        let at = Place::with(&place, tls, url.port.unwrap_or(if tls { 443 } else { 80 }));
        let http = Http::new(&self.net, &place, at, None, Duration::from_secs(120))?;
        let mut request = Request::get(format!("{}{path}", url.path.trim_end_matches('/')))
            .header("Authorization", format!("Bearer {}", token.as_str()));
        if let Some((from, to)) = range {
            request = request.header("Range", format!("bytes={from}-{to}"));
        }
        let response = http.send(request).await?;
        if !(200..300).contains(&response.status) {
            return Err(DatabaseError::failed(gcs_failure(&response.body, response.status)));
        }
        Ok(response.body)
    }

    fn gcs_json(data: &[u8]) -> Map<String, Value> {
        serde_json::from_slice::<Value>(data)
            .ok()
            .and_then(|it| it.as_object().cloned())
            .unwrap_or_default()
    }

    // Both.

    /// Its buckets; the one it is for first, listed or not — a key may be
    /// allowed one bucket and not the list.
    pub async fn buckets(&self) -> Result<Vec<Bucket>, DatabaseError> {
        let wanted = self.config.database.trim();
        let listed = if self.is_gcs() {
            let path = format!(
                "/storage/v1/b?{}",
                query(&[("project", &self.config.project), ("maxResults", "1000")])
            );
            self.gcs_get(&path, None).await.map(|data| {
                Self::gcs_json(&data)
                    .get("items")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|item| {
                        let name = item.get("name")?.as_str()?.to_owned();
                        let created =
                            item.get("timeCreated").and_then(Value::as_str).map(str::to_owned);
                        Some(Bucket { name, created })
                    })
                    .collect::<Vec<_>>()
            })
        } else {
            self.s3_get(None, "", &[], None).await.map(|(data, _)| s3_buckets(&data))
        };
        let mut buckets = match listed {
            Ok(buckets) => buckets,
            Err(_) if !wanted.is_empty() => Vec::new(),
            Err(error) => return Err(error),
        };
        if !wanted.is_empty() && !buckets.iter().any(|it| it.name == wanted) {
            buckets.insert(0, Bucket { name: wanted.to_owned(), created: None });
        }
        Ok(buckets)
    }

    /// A prefix's folders and files, a page (1000) at a time from `after`.
    pub async fn list(
        &self,
        bucket: &str,
        prefix: &str,
        after: Option<&str>,
    ) -> Result<Listing, DatabaseError> {
        if self.is_gcs() {
            let mut pairs = vec![("delimiter", "/"), ("maxResults", "1000"), ("prefix", prefix)];
            if let Some(after) = after {
                pairs.push(("pageToken", after));
            }
            let path = format!("/storage/v1/b/{}/o?{}", s3::encode(bucket), query(&pairs));
            let data = self.gcs_get(&path, None).await?;
            return Ok(gcs_listing(&Self::gcs_json(&data), prefix));
        }
        let mut pairs =
            vec![("list-type", "2"), ("delimiter", "/"), ("prefix", prefix), ("max-keys", "1000")];
        if let Some(after) = after {
            pairs.push(("continuation-token", after));
        }
        pairs.sort_by_key(|it| it.0);
        let (data, _) = self.s3_get(Some(bucket), "", &pairs, None).await?;
        Ok(s3_listing(&data, prefix))
    }

    /// A file's bytes, `range` inclusive when given.
    pub async fn read(
        &self,
        bucket: &str,
        key: &str,
        range: Option<(u64, u64)>,
    ) -> Result<Vec<u8>, DatabaseError> {
        if self.is_gcs() {
            let path =
                format!("/storage/v1/b/{}/o/{}?alt=media", s3::encode(bucket), s3::encode(key));
            return self.gcs_get(&path, range).await;
        }
        Ok(self.s3_get(Some(bucket), key, &[], range).await?.0)
    }

    /// A file's size and type, without its bytes.
    pub async fn head(&self, bucket: &str, key: &str) -> Result<Metadata, DatabaseError> {
        if self.is_gcs() {
            let path = format!("/storage/v1/b/{}/o/{}", s3::encode(bucket), s3::encode(key));
            let json = Self::gcs_json(&self.gcs_get(&path, None).await?);
            let text = |name: &str| json.get(name).and_then(Value::as_str).map(str::to_owned);
            return Ok(Metadata {
                size: text("size").and_then(|it| it.parse().ok()).unwrap_or(0),
                content_type: text("contentType"),
                modified: text("updated"),
            });
        }
        // A GET of its first byte: its headers say the rest, for a signer
        // that only signs GETs here.
        let (_, headers) = self.s3_get(Some(bucket), key, &[], Some((0, 0))).await?;
        let header = |name: &str| {
            headers
                .iter()
                .find(|(it, _)| it.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        let size = header("content-range")
            .and_then(|it| it.rsplit('/').next().and_then(|it| it.parse().ok()))
            .or_else(|| header("content-length").and_then(|it| it.parse().ok()))
            .unwrap_or(0);
        Ok(Metadata {
            size,
            content_type: header("content-type"),
            modified: header("last-modified"),
        })
    }
}

impl Driver for Storage {
    /// Nothing held open: each request is its own.
    fn close(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async {})
    }

    fn connect(&self) -> Answer<'_, ()> {
        Box::pin(async move {
            let wanted = self.config.database.trim().to_owned();
            if wanted.is_empty() {
                self.buckets().await.map(|_| ())
            } else {
                self.list(&wanted, "", None).await.map(|_| ())
            }
        })
    }

    fn execute<'a>(&'a self, _: &'a str, _: usize) -> Answer<'a, QueryResult> {
        Box::pin(async move {
            Err(DatabaseError::failed("Storage runs no SQL — its files are browsed."))
        })
    }

    /// Its buckets.
    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move { Ok(self.buckets().await?.into_iter().map(|it| it.name).collect()) })
    }

    /// A bucket's first level: its folders, then its files.
    fn tables<'a>(&'a self, bucket: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            let listing = self.list(bucket, "", None).await?;
            let folders = listing.folders.into_iter().map(|name| CatalogTable {
                schema: bucket.to_owned(),
                name,
                is_view: false,
                detail: Some("folder".into()),
            });
            let files = listing.objects.into_iter().map(|it| CatalogTable {
                schema: bucket.to_owned(),
                detail: Some(overterm_database::byte_count::file(it.size)),
                name: it.key,
                is_view: false,
            });
            Ok(folders.chain(files).collect())
        })
    }

    fn columns<'a>(&'a self, _: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s3_answers_read() {
        let data = br#"<ListBucketResult><Prefix>logs/</Prefix><Contents><Key>logs/</Key><Size>0</Size></Contents><Contents><Key>logs/a.txt</Key><Size>12</Size><LastModified>2026-01-02T03:04:05.000Z</LastModified></Contents><CommonPrefixes><Prefix>logs/2026/</Prefix></CommonPrefixes><IsTruncated>true</IsTruncated><NextContinuationToken>t1</NextContinuationToken></ListBucketResult>"#;
        let listing = s3_listing(data, "logs/");
        assert_eq!(listing.folders, ["logs/2026/"]);
        assert_eq!(listing.objects.len(), 1, "the folder's marker left out");
        assert_eq!(listing.objects[0].size, 12);
        assert_eq!(listing.next.as_deref(), Some("t1"));
        let buckets = s3_buckets(b"<ListAllMyBucketsResult><Buckets><Bucket><Name>a</Name></Bucket></Buckets></ListAllMyBucketsResult>");
        assert_eq!(buckets[0].name, "a");
        let failed = b"<Error><Code>SignatureDoesNotMatch</Code><Message>x</Message></Error>";
        assert_eq!(
            s3_failure(failed, 403, None),
            "The secret key doesn't match the access key. (SignatureDoesNotMatch)"
        );
        let moved = b"<Error><Code>PermanentRedirect</Code><Message>m</Message></Error>";
        assert_eq!(
            s3_failure(moved, 301, Some("eu-west-1")),
            "The bucket is in eu-west-1 — set the region to it. (PermanentRedirect)"
        );
        assert_eq!(s3_failure(b"", 500, None), "The server answered 500.");
    }

    #[test]
    fn gcs_answers_read() {
        let json: Value = serde_json::json!({"prefixes": ["a/b/"], "items": [{"name": "a/", "size": "0"}, {"name": "a/c.csv", "size": "34", "updated": "2026-01-01T00:00:00Z"}], "nextPageToken": "n"});
        let listing = gcs_listing(json.as_object().unwrap(), "a/");
        assert_eq!(listing.folders, ["a/b/"]);
        assert_eq!(
            listing.objects,
            [Object {
                key: "a/c.csv".into(),
                size: 34,
                modified: Some("2026-01-01T00:00:00Z".into())
            }]
        );
        assert_eq!(listing.next.as_deref(), Some("n"));
        assert_eq!(gcs_failure(br#"{"error":{"message":"denied"}}"#, 403), "denied");
    }
}
