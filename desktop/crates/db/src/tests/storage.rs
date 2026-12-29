//! A bucket's files in a storage connection's console, over a stand-in S3
//! on 127.0.0.1, each path answered as the test says. No cloud is reached.

use std::sync::{Arc, Mutex};

use gpui::TestAppContext;
use overterm_database::connection::{Connection, Kind, SslMode};
use overterm_database::store::SecretKind;
use overterm_platform::secrets::Secret;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::Stage;

fn answer(path: &str) -> (u16, &'static str) {
    match path.split('?').next().unwrap_or_default() {
        "/" => (
            200,
            "<ListAllMyBucketsResult><Buckets><Bucket><Name>logs</Name></Bucket></Buckets></ListAllMyBucketsResult>",
        ),
        "/logs" if path.contains("prefix=2026%2F") => (
            200,
            "<ListBucketResult><Contents><Key>2026/a.json</Key><Size>13</Size></Contents><IsTruncated>false</IsTruncated></ListBucketResult>",
        ),
        "/logs" => (
            200,
            "<ListBucketResult><CommonPrefixes><Prefix>2026/</Prefix></CommonPrefixes><IsTruncated>false</IsTruncated></ListBucketResult>",
        ),
        "/logs/2026/a.json" => (200, r#"{"b":1,"a":2}"#),
        _ => (404, "<Error><Code>NoSuchKey</Code><Message>No such key.</Message></Error>"),
    }
}

pub(super) fn standin(runtime: &tokio::runtime::Runtime) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).expect("a port");
    let port = listener.local_addr().unwrap().port();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let seen = heard.clone();
    runtime.spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    if let Some(end) = buffer.windows(4).position(|it| it == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buffer[..end]).into_owned();
                        buffer.drain(..end + 4);
                        let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
                        seen.lock().unwrap().push(head.clone());
                        let (status, body) = answer(&path);
                        let reply = format!(
                            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        );
                        if socket.write_all(reply.as_bytes()).await.is_err() {
                            return;
                        }
                        continue;
                    }
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(read) => buffer.extend_from_slice(&chunk[..read]),
                    }
                }
            });
        }
    });
    (port, heard)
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
