//! A client's session, and the stream on which it hears that its tools changed.

use std::time::Duration;

use bytes::Bytes;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::keys::{self, NoKey};
use crate::protocol;

/// How many sessions a pane holds, the oldest let go.
const OF_A_PANE: usize = 8;

/// Events that wait for a client that doesn't take them. More, and it is gone
/// as far as the bridge goes.
const WAITING: usize = 8;

/// When a connection is cut, whatever goes on in it. `None`: it isn't.
pub(crate) type Cut = watch::Sender<Option<Instant>>;

/// The sending end of a stream. Dropped, the stream ends.
struct Stream {
    events: mpsc::Sender<Bytes>,
    cut: Cut,
}

impl Drop for Stream {
    fn drop(&mut self) {
        // A client that reads hears the end; one that doesn't is cut.
        self.cut.send_replace(Some(Instant::now() + Duration::from_secs(1)));
    }
}

struct Session {
    id: String,
    /// The list that its agent has read last, and the one it was told of.
    listed: Option<u64>,
    told: Option<u64>,
    stream: Option<Stream>,
}

/// One pane's sessions, the oldest first.
#[derive(Default)]
pub(crate) struct Sessions(Vec<Session>);

impl Sessions {
    pub(crate) fn open(&mut self) -> Result<String, NoKey> {
        let id = keys::random(16)?.to_string();
        if self.0.len() >= OF_A_PANE {
            self.0.remove(0);
        }
        self.0.push(Session { id: id.clone(), listed: None, told: None, stream: None });
        Ok(id)
    }

    pub(crate) fn has(&self, id: &str) -> bool {
        self.0.iter().any(|session| session.id == id)
    }

    /// Whether there was one.
    pub(crate) fn close(&mut self, id: &str) -> bool {
        let before = self.0.len();
        self.0.retain(|session| session.id != id);
        self.0.len() < before
    }

    /// The session's stream, its older one ended: no event is told twice.
    pub(crate) fn stream(&mut self, id: &str, cut: Cut) -> Option<mpsc::Receiver<Bytes>> {
        let session = self.0.iter_mut().find(|session| session.id == id)?;
        let (events, received) = mpsc::channel(WAITING);
        session.stream = Some(Stream { events, cut });
        Some(received)
    }

    pub(crate) fn has_a_stream(&self) -> bool {
        self.0
            .iter()
            .any(|session| session.stream.as_ref().is_some_and(|stream| !stream.events.is_closed()))
    }

    /// The session's agent has read `list`.
    pub(crate) fn listed(&mut self, id: &str, list: u64) {
        if let Some(session) = self.0.iter_mut().find(|session| session.id == id) {
            session.listed = Some(list);
            session.told = None;
        }
    }

    /// `list` is what the pane is given now: who has read another is told, once
    /// for each.
    pub(crate) fn tell(&mut self, list: u64) {
        for session in &mut self.0 {
            let (Some(listed), Some(stream)) = (session.listed, &session.stream) else { continue };
            if listed == list {
                // It has what there is: a later change is news again.
                session.told = None;
                continue;
            }
            if session.told == Some(list) {
                continue;
            }
            let event = Bytes::from(protocol::event(&protocol::list_changed()));
            match stream.events.try_send(event) {
                Ok(()) => session.told = Some(list),
                // It will ask for a new stream, and hears then.
                Err(_) => session.stream = None,
            }
        }
    }
}
