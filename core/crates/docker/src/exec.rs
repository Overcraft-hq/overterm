//! A command run in a container, and its files: listed through `exec` (the
//! `archive` endpoint hands a folder over as its whole tree), a path's kind
//! asked without reading it, a file read and written through a tar archive,
//! and what changed since it started. Swift's `DockerAPI` exec, `list`,
//! `stat`, `readEntry`, `write` and `changes`.

use std::collections::BTreeMap;

use overterm_net::{Cancel, Method, Request};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::engine::{DockerError, Engine, versioned_path};
use crate::files;
use crate::frames::{LogDemuxer, Stream};
use crate::tar::{self, PathStat};

/// What a command in a container said, when it ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i64,
    /// Why the output stops short: past the limit.
    pub cut: Option<String>,
    /// Still running when it was no longer read: its exit code isn't known.
    pub running: bool,
}

/// What changed in a container's filesystem since it started.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Change {
    #[serde(rename = "Path")]
    pub path: String,
    /// 0 modified, 1 added, 2 deleted.
    #[serde(rename = "Kind")]
    pub kind: i64,
}

impl Change {
    /// The mark a list shows beside it.
    pub fn mark(&self) -> &'static str {
        match self.kind {
            1 => "A",
            2 => "D",
            _ => "C",
        }
    }
}

/// What a listing's failure says: a missing shell is said plainly.
pub fn listing_problem(result: &ExecResult) -> String {
    if matches!(result.exit_code, 126 | 127) {
        return "This image has no shell: its folders can't be listed.".into();
    }
    result.stderr.trim().to_owned()
}

fn query(path: &str) -> BTreeMap<String, String> {
    BTreeMap::from([("path".to_owned(), path.to_owned())])
}

impl Engine {
    /// A command in a running container, no TTY and no input, its output back
    /// when it ends — or once `limit` bytes have come. `reading` for one that
    /// changes nothing (a listing), which a read-only engine runs too.
    pub async fn exec(
        &self,
        id: &str,
        command: &[String],
        limit: Option<usize>,
        reading: bool,
    ) -> Result<ExecResult, DockerError> {
        #[derive(Deserialize)]
        struct Created {
            #[serde(rename = "Id")]
            id: String,
        }
        #[derive(Deserialize)]
        struct Inspect {
            #[serde(rename = "ExitCode")]
            exit_code: Option<i64>,
            #[serde(rename = "Running")]
            running: Option<bool>,
        }
        let create =
            json!({"AttachStdout": true, "AttachStderr": true, "Tty": false, "Cmd": command});
        let path = format!("/containers/{id}/exec");
        let made = self.send_reading(Method::POST, &path, create.to_string(), reading).await?;
        let made: Created = serde_json::from_slice(&made.body)
            .map_err(|error| DockerError::new(0, format!("Docker's exec didn't read: {error}")))?;
        let start = json!({"Detach": false, "Tty": false}).to_string().into_bytes();
        let path =
            versioned_path(&self.version(), &format!("/exec/{}/start", made.id), &BTreeMap::new());
        let request =
            Request::new(Method::POST, path).header("Content-Type", "application/json").body(start);
        let cancel = Cancel::new();
        let mut stream = self.transport().stream(request, &cancel).await?;
        if !(200..300).contains(&stream.status) {
            return Err(DockerError::new(stream.status, "Docker didn't start the command."));
        }
        let mut result = ExecResult::default();
        let (mut demuxer, mut read) = (LogDemuxer::new(true), 0);
        while let Some(Ok(chunk)) = stream.next().await {
            read += chunk.len();
            for piece in demuxer.feed(&chunk) {
                match piece.stream {
                    Stream::Stderr => result.stderr += &piece.text,
                    _ => result.stdout += &piece.text,
                }
            }
            if let Some(limit) = limit
                && read >= limit
            {
                result.cut =
                    Some(format!("output cut at {}", crate::bytes::string(limit as i64, true)));
                break;
            }
        }
        cancel.cancel();
        let inspect: Inspect =
            self.get(&format!("/exec/{}/json", made.id), &BTreeMap::new(), None).await?;
        result.exit_code = inspect.exit_code.unwrap_or(0);
        result.running = inspect.running == Some(true);
        Ok(result)
    }

    /// A folder's entries (`files`), through `exec`: a read, on a read-only
    /// engine too.
    pub async fn list_folder(
        &self,
        id: &str,
        folder: &str,
    ) -> Result<Vec<files::Entry>, DockerError> {
        let result = self.exec(id, &files::command(folder), None, true).await?;
        if result.exit_code != 0 {
            return Err(DockerError::new(0, listing_problem(&result)));
        }
        Ok(files::parse(&result.stdout))
    }

    /// What a path is, without reading it.
    pub async fn path_stat(&self, id: &str, path: &str) -> Result<PathStat, DockerError> {
        let archive = format!("/containers/{id}/archive");
        let response = match self.send(Method::HEAD, &archive, &query(path), None, None).await {
            // A HEAD's answer has no body to say why: a 404 is the path.
            Err(error) if error.status == 404 => {
                return Err(DockerError::new(404, format!("{path} isn't there.")));
            }
            other => other?,
        };
        let header = response.header("X-Docker-Container-Path-Stat");
        header.and_then(PathStat::parse).ok_or_else(|| {
            DockerError::new(response.status, format!("{path}: Docker said nothing about it."))
        })
    }

    /// A file as the archive has it: its contents and its owner.
    pub async fn read_entry(&self, id: &str, file: &str) -> Result<tar::Entry, DockerError> {
        let archive = format!("/containers/{id}/archive");
        let response = self.send(Method::GET, &archive, &query(file), None, None).await?;
        let entries = tar::entries(&response.body);
        let found = entries.into_iter().find(|it| it.header.kind == tar::Kind::File);
        found.ok_or_else(|| DockerError::new(0, format!("{file} isn't a file.")))
    }

    /// An archive unpacked into `folder`: what a copy into a container sends.
    pub async fn put_archive(
        &self,
        id: &str,
        folder: &str,
        archive: Vec<u8>,
    ) -> Result<(), DockerError> {
        self.check_write_now()?;
        let path =
            versioned_path(&self.version(), &format!("/containers/{id}/archive"), &query(folder));
        let request = Request::new(Method::PUT, path)
            .header("Content-Type", "application/x-tar")
            .body(archive);
        let response = self.transport().send(request, &Cancel::new()).await?;
        if !(200..300).contains(&response.status) {
            return Err(DockerError::new(response.status, response.error_message()));
        }
        Ok(())
    }

    /// What changed in its filesystem since it started; the engine answers
    /// `null` for none.
    pub async fn changes(&self, id: &str) -> Result<Vec<Change>, DockerError> {
        let path = format!("/containers/{id}/changes");
        let value: Value = self.get(&path, &BTreeMap::new(), None).await?;
        if value.is_null() {
            return Ok(Vec::new());
        }
        serde_json::from_value(value)
            .map_err(|error| DockerError::new(0, format!("Docker's changes didn't read: {error}")))
    }
}
