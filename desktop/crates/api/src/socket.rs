//! A WebSocket request's socket while its request is open (Swift's
//! `APIWebSocketSession`): how it stands and what went over it — in memory
//! only, the last [`LIMIT`] lines, never logged. The socket itself is the
//! core's (`overterm_api_script::websocket`); this is its transcript. Pure but
//! for the socket it holds.

use std::sync::Arc;
use std::time::Instant;

use overterm_api::response::{format, format_size};
use overterm_api_script::websocket::{Event, Socket};

/// The most the transcript keeps; earlier lines go, and it says so.
pub const LIMIT: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sent,
    Received,
    /// What happened to the socket.
    Event,
    Error,
}

/// One line of the transcript, its time in milliseconds after Connect.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Its place in the session's transcript, from 0 — never reused, so a
    /// transcript cut at its front keeps its ids.
    pub id: usize,
    pub kind: Kind,
    pub text: String,
    /// A binary frame's size; `None` for text.
    pub bytes: Option<usize>,
    pub at: f64,
}

impl Entry {
    /// As the transcript shows it: JSON indented, a binary frame said.
    pub fn shown(&self) -> String {
        if let Some(bytes) = self.bytes {
            let size = format!("Binary, {}", format_size(bytes));
            return if self.text.is_empty() { size } else { format!("{size}: {}", self.text) };
        }
        let message = matches!(self.kind, Kind::Sent | Kind::Received);
        let first = self.text.trim_start().chars().next();
        if !message || self.text.len() > 64 << 10 || !matches!(first, Some('{' | '[')) {
            return self.text.clone();
        }
        let (shown, _, is_json) = format(self.text.as_bytes());
        if is_json { shown } else { self.text.clone() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Connecting,
    Open,
    /// Ended: how, in a few words.
    Closed(String),
}

pub struct Session {
    pub state: State,
    pub transcript: Vec<Entry>,
    /// How many earlier lines the transcript let go of.
    pub dropped: usize,
    pub address: Option<String>,
    pub subprotocol: Option<String>,
    pub handshake: Vec<String>,
    pub sent: usize,
    pub received: usize,
    /// Which connection is the one going on: a late event of one closed
    /// before is not this one's.
    pub generation: u64,
    socket: Option<Arc<Socket>>,
    started: Instant,
    next_id: usize,
}

impl Default for Session {
    fn default() -> Self {
        Session {
            state: State::Idle,
            transcript: Vec::new(),
            dropped: 0,
            address: None,
            subprotocol: None,
            handshake: Vec::new(),
            sent: 0,
            received: 0,
            generation: 0,
            socket: None,
            started: Instant::now(),
            next_id: 0,
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(socket) = self.socket.take() {
            socket.close();
        }
    }
}

impl Session {
    pub fn is_open(&self) -> bool {
        self.state == State::Open
    }

    /// Connecting or open: Connect reads Disconnect.
    pub fn is_active(&self) -> bool {
        matches!(self.state, State::Open | State::Connecting)
    }

    /// A new connection to `address` begins: the transcript starts again.
    /// Its generation, which its events must carry.
    pub fn connecting(&mut self, address: &str) -> u64 {
        if let Some(socket) = self.socket.take() {
            socket.close();
        }
        self.generation += 1;
        self.transcript.clear();
        self.dropped = 0;
        self.next_id = 0;
        self.sent = 0;
        self.received = 0;
        self.handshake.clear();
        self.subprotocol = None;
        self.started = Instant::now();
        self.address = Some(address.to_owned());
        self.state = State::Connecting;
        self.append(Kind::Event, format!("Connecting to {address}"), None);
        self.generation
    }

    /// The socket the handshake made, for `generation`; one come too late
    /// (disconnected meanwhile) is closed.
    pub fn opened(&mut self, generation: u64, socket: Arc<Socket>) {
        if generation == self.generation && self.is_active() {
            self.socket = Some(socket);
        } else {
            socket.close();
        }
    }

    /// What the socket told.
    pub fn took(&mut self, generation: u64, event: Event) {
        if generation != self.generation {
            return;
        }
        match event {
            Event::Opened { subprotocol, status, headers } => {
                self.state = State::Open;
                let said = match &subprotocol {
                    Some(it) => format!("Connected · subprotocol {it}"),
                    None => "Connected".to_owned(),
                };
                self.subprotocol = subprotocol;
                self.handshake = std::iter::once(format!("HTTP {status}")).chain(headers).collect();
                self.append(Kind::Event, said, None);
            }
            Event::Received { text, bytes } => {
                self.received += 1;
                self.append(Kind::Received, text, bytes);
            }
            Event::Closed { code, reason } => {
                let said = if reason.is_empty() {
                    format!("Closed · {code}")
                } else {
                    format!("Closed · {code} {reason}")
                };
                self.state = State::Closed(said.clone());
                self.append(Kind::Event, said, None);
                self.socket = None;
            }
            Event::Failed(message) => self.fail(message),
        }
    }

    /// Never opened, or broken: why, in the transcript and the status line.
    pub fn fail(&mut self, message: String) {
        self.state = State::Closed(message.clone());
        self.append(Kind::Error, message, None);
        self.socket = None;
    }

    /// Something to say that changes nothing of the socket.
    pub fn note(&mut self, message: String) {
        self.append(Kind::Error, message, None);
    }

    /// `text` taken to be sent: the socket to send it with, and the
    /// generation a failure must still be this one's to be said.
    pub fn sending(&mut self, text: &str) -> Option<(Arc<Socket>, u64)> {
        let socket = self.socket.clone().filter(|_| self.is_open())?;
        self.sent += 1;
        self.append(Kind::Sent, text.to_owned(), None);
        Some((socket, self.generation))
    }

    /// Closes it, normally (1000); the transcript stays.
    pub fn disconnect(&mut self) -> Option<Arc<Socket>> {
        if !self.is_active() {
            return None;
        }
        let socket = self.socket.take();
        self.generation += 1;
        self.state = State::Closed("Disconnected".into());
        self.append(Kind::Event, "Disconnected".into(), None);
        socket
    }

    pub fn clear(&mut self) {
        self.transcript.clear();
        self.dropped = 0;
    }

    /// The status line's words.
    pub fn status(&self) -> String {
        match &self.state {
            State::Idle => "Not connected".into(),
            State::Connecting => {
                format!("Connecting to {}…", self.address.clone().unwrap_or_default())
            }
            State::Open => {
                let address = self.address.clone().unwrap_or_default();
                match &self.subprotocol {
                    Some(it) => format!("Connected to {address} · {it}"),
                    None => format!("Connected to {address}"),
                }
            }
            State::Closed(how) => how.clone(),
        }
    }

    fn append(&mut self, kind: Kind, text: String, bytes: Option<usize>) {
        let at = self.started.elapsed().as_secs_f64() * 1000.0;
        self.transcript.push(Entry { id: self.next_id, kind, text, bytes, at });
        self.next_id += 1;
        if self.transcript.len() > LIMIT {
            let over = self.transcript.len() - LIMIT;
            self.transcript.drain(..over);
            self.dropped += over;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_transcript_keeps_its_last_lines_and_their_ids() {
        let mut session = Session::default();
        let generation = session.connecting("ws://h/x");
        session.took(
            generation,
            Event::Opened { subprotocol: Some("chat".into()), status: 101, headers: vec![] },
        );
        assert_eq!(session.status(), "Connected to ws://h/x · chat");
        for at in 0..LIMIT + 5 {
            session.took(generation, Event::Received { text: at.to_string(), bytes: None });
        }
        assert_eq!(session.transcript.len(), LIMIT);
        assert_eq!(session.dropped, 7, "Connecting, Connected and five messages");
        assert_eq!(session.transcript[0].id, 7);
        assert_eq!(session.received, LIMIT + 5);
        // A late event of an earlier connection is not this one's.
        session.took(generation - 1, Event::Closed { code: 1000, reason: String::new() });
        assert!(session.is_open());
        session.took(generation, Event::Closed { code: 4000, reason: "done".into() });
        assert_eq!(session.state, State::Closed("Closed · 4000 done".into()));
    }

    #[test]
    fn a_line_shows_json_indented_and_binary_said() {
        let line =
            |kind, text: &str, bytes| Entry { id: 0, kind, text: text.into(), bytes, at: 0.0 };
        assert_eq!(line(Kind::Received, "{\"a\":1}", None).shown(), "{\n  \"a\": 1\n}");
        assert_eq!(line(Kind::Event, "{\"a\":1}", None).shown(), "{\"a\":1}");
        assert_eq!(line(Kind::Received, "{not json", None).shown(), "{not json");
        assert_eq!(line(Kind::Received, "", Some(2)).shown(), "Binary, 2 bytes");
    }
}
