//! A container's log as a follower reads it (Swift's `DockerLogSource`): the
//! engine's stream, its frames read and its lines parsed; after a time, from
//! that second (`since` is whole seconds) — the follower drops what it
//! already has. Followed again when it ended by a restart whose start came
//! first.

use std::time::Duration;

use futures::FutureExt as _;
use futures::future::BoxFuture;
use futures::stream::{self, BoxStream, StreamExt as _};
use overterm_logs::{LogLine, LogSource};
use overterm_net::Cancel;

use crate::engine::{Engine, LogOptions};

/// How long after its end a stream's container is asked whether it runs.
const SETTLE: Duration = Duration::from_millis(300);

/// One container's log, through one engine, until `cancel` says stop.
pub struct ContainerLog {
    pub engine: Engine,
    pub id: String,
    /// A TTY's output comes plain, the rest framed; None: the engine is
    /// asked at each stream.
    pub tty: Option<bool>,
    /// Its compose service, in a project's merged logs.
    pub service: Option<String>,
    pub cancel: Cancel,
}

impl LogSource for ContainerLog {
    fn follow(
        &self,
        tail: usize,
        after: Option<String>,
    ) -> BoxFuture<'_, Option<BoxStream<'static, Vec<LogLine>>>> {
        async move {
            if self.cancel.is_cancelled() {
                return None;
            }
            let tty = match self.tty {
                Some(tty) => tty,
                None => {
                    let detail = self.engine.container(&self.id).await.ok();
                    detail.and_then(|it| it["Config"]["Tty"].as_bool()).unwrap_or(false)
                }
            };
            // Stopped while that was read: no stream is opened after all.
            if self.cancel.is_cancelled() {
                return None;
            }
            let since = after.as_deref().and_then(overterm_logs::stamp::seconds);
            let tail = if since.is_some() { 1000 } else { u32::try_from(tail).unwrap_or(u32::MAX) };
            let options = LogOptions { tty, tail, follow: true, since, ..LogOptions::default() };
            // Its own: a stream that ends closes its connection by its
            // cancel, which mustn't stop the follow, nor another's.
            let logs = self.engine.logs(&self.id, &options, &self.cancel.child()).await.ok()?;
            let service = self.service.clone();
            let lines = stream::unfold(logs, move |mut logs| {
                let service = service.clone();
                async move {
                    let chunks = logs.next().await?.ok()?;
                    let lines = chunks
                        .iter()
                        .flat_map(|it| it.lines(true, service.as_deref(), None))
                        .collect::<Vec<_>>();
                    Some((lines, logs))
                }
            });
            Some(lines.boxed())
        }
        .boxed()
    }

    fn follows_again(&self) -> BoxFuture<'_, bool> {
        async move {
            std::thread::sleep(SETTLE);
            if self.cancel.is_cancelled() {
                return false;
            }
            let Ok(detail) = self.engine.container(&self.id).await else { return false };
            detail["State"]["Running"].as_bool() == Some(true)
        }
        .boxed()
    }
}
