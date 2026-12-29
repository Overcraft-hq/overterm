//! A gRPC stream the editor holds open (Swift's `GRPCStreamSession`,
//! API-G13): a server stream's replies listed as they come; a client or
//! bidi stream's messages sent one at a time from the request's message
//! boxes, until the person finishes sending (half-close) or cancels. Memory
//! only, the last [`LIMIT`] lines, never logged; closed when its request
//! closes or is called again. The call itself is the core's
//! (`overterm_api_script::grpc::Call`); this is its transcript. Pure but for
//! the call it holds.

use std::sync::{Arc, mpsc};
use std::time::Instant;

use overterm_api::protobuf::{self, Registry, Value};
use overterm_api_script::grpc::{Call, CallEvent, status_name};

pub use crate::socket::{Entry, Kind, LIMIT};

/// Whether a method of `kind` is held open in the editor, not called once
/// and shown whole.
pub fn is_streaming(kind: &str) -> bool {
    matches!(kind, "server-streaming" | "client-streaming" | "bidi-streaming")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Connecting,
    /// Open both ways: messages may be sent.
    Open,
    /// Half-closed: the server's answer awaited.
    Receiving,
    /// Over: how, in a few words.
    Ended(String),
}

/// What the call's writer is asked, in order: a message sent is written
/// before the half-close that follows it.
pub enum Write {
    Send(Vec<u8>),
    Finish,
}

/// What the call's threads tell the page.
pub enum News {
    /// Opened: the call (for its cancel), its writer, schema and method.
    Opened {
        call: Arc<Call>,
        writes: mpsc::Sender<Write>,
        registry: Arc<Registry>,
        method: protobuf::Method,
    },
    Event(CallEvent),
    /// A message the call couldn't take: why.
    NotSent(String),
}

pub struct Stream {
    pub state: State,
    pub transcript: Vec<Entry>,
    /// How many earlier lines the transcript let go of.
    pub dropped: usize,
    pub method: String,
    /// The method's kind: "server-streaming", "client-streaming", "bidi-streaming".
    pub kind: String,
    pub headers: Vec<String>,
    pub trailers: Vec<String>,
    pub status: Option<i64>,
    pub sent: usize,
    pub received: usize,
    /// Which call is the one going on: a late event of one ended before is
    /// not this one's.
    pub generation: u64,
    call: Option<Arc<Call>>,
    writes: Option<mpsc::Sender<Write>>,
    registry: Option<Arc<Registry>>,
    input: String,
    output: String,
    client_streams: bool,
    started: Instant,
    next_id: usize,
}

impl Default for Stream {
    fn default() -> Self {
        Stream {
            state: State::Idle,
            transcript: Vec::new(),
            dropped: 0,
            method: String::new(),
            kind: String::new(),
            headers: Vec::new(),
            trailers: Vec::new(),
            status: None,
            sent: 0,
            received: 0,
            generation: 0,
            call: None,
            writes: None,
            registry: None,
            input: String::new(),
            output: String::new(),
            client_streams: false,
            started: Instant::now(),
            next_id: 0,
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(call) = self.call.take() {
            call.cancel();
        }
    }
}

impl Stream {
    pub fn is_active(&self) -> bool {
        matches!(self.state, State::Connecting | State::Open | State::Receiving)
    }

    /// Whether the person can send the next message now.
    pub fn can_send(&self) -> bool {
        self.state == State::Open && self.client_streams
    }

    /// A call of `method` at `address` begins: the transcript starts again.
    /// Its generation, which its news must carry.
    pub fn connecting(&mut self, method: &str, address: &str) -> u64 {
        self.end();
        self.generation += 1;
        self.transcript.clear();
        self.dropped = 0;
        self.next_id = 0;
        self.sent = 0;
        self.received = 0;
        self.headers.clear();
        self.trailers.clear();
        self.status = None;
        self.method = method.to_owned();
        self.kind.clear();
        self.started = Instant::now();
        self.state = State::Connecting;
        self.append(Kind::Event, format!("Calling {method} at {address}"), None);
        self.generation
    }

    /// What the call's threads told, for `generation`. A method that takes
    /// one message is sent `first` and half-closed at once.
    pub fn took(&mut self, generation: u64, news: News, first: Option<&Value>) {
        if generation != self.generation {
            if let News::Opened { call, .. } = news {
                call.cancel();
            }
            return;
        }
        match news {
            News::Opened { call, writes, registry, method } => {
                if !self.is_active() {
                    return call.cancel();
                }
                self.input = method.input.clone();
                self.output = method.output.clone();
                self.client_streams = method.client_streaming;
                self.kind = method.kind().to_owned();
                self.call = Some(call);
                self.writes = Some(writes);
                self.registry = Some(registry);
                self.state = State::Open;
                let said = if self.client_streams {
                    "Open — send each message, then Finish Sending"
                } else {
                    "Open"
                };
                self.append(Kind::Event, said.into(), None);
                if !self.client_streams {
                    let empty = Value::Object(Vec::new());
                    self.sending(first.unwrap_or(&empty), true);
                    self.finish();
                }
            }
            News::Event(event) => self.event(event),
            News::NotSent(why) if self.is_active() => {
                self.append(Kind::Error, format!("Not sent: {why}"), None);
            }
            News::NotSent(_) => {}
        }
    }

    fn event(&mut self, event: CallEvent) {
        match event {
            CallEvent::Headers(fields) => {
                self.headers = fields.iter().map(|(n, v)| format!("{n}: {v}")).collect();
            }
            CallEvent::Message(data) => {
                self.received += 1;
                let decoded = self
                    .registry
                    .as_ref()
                    .and_then(|it| protobuf::decode(&data, &self.output, it).ok());
                match decoded {
                    Some(value) => self.append(Kind::Received, value.pretty(), None),
                    None => self.append(Kind::Received, String::new(), Some(data.len())),
                }
            }
            CallEvent::Ended { status, message, trailers } => {
                self.status = Some(status);
                self.trailers = trailers.iter().map(|(n, v)| format!("{n}: {v}")).collect();
                let mut said = status_name(status);
                if !message.is_empty() {
                    said = format!("{said} · {message}");
                }
                self.state = State::Ended(said.clone());
                let kind = if status == 0 { Kind::Event } else { Kind::Error };
                self.append(kind, format!("Ended · {said}"), None);
                self.release();
            }
            CallEvent::Failed(message) => {
                // Cancelled here first: said already.
                if self.state == State::Ended("Cancelled".into()) {
                    return;
                }
                self.fail(message);
            }
        }
    }

    /// Sends one message, encoded by the method's input type; a mistake in
    /// it said in the transcript, nothing sent.
    pub fn send(&mut self, message: &Value) {
        self.sending(message, false);
    }

    fn sending(&mut self, message: &Value, force: bool) {
        if self.state != State::Open || !(self.client_streams || force) {
            return;
        }
        let (Some(writes), Some(registry)) = (self.writes.clone(), self.registry.clone()) else {
            return;
        };
        match protobuf::encode(message, &self.input, &registry) {
            Ok(bytes) => {
                self.sent += 1;
                self.append(Kind::Sent, message.pretty(), None);
                let _ = writes.send(Write::Send(bytes));
            }
            Err(error) => self.append(Kind::Error, format!("Not sent: {error}"), None),
        }
    }

    /// Half-closes: the server may now answer and end the call.
    pub fn finish(&mut self) {
        if self.state != State::Open {
            return;
        }
        let Some(writes) = self.writes.take() else { return };
        let _ = writes.send(Write::Finish);
        self.state = State::Receiving;
        if self.client_streams {
            self.append(Kind::Event, "Finished sending".into(), None);
        }
    }

    /// Ends it now: the stream reset in the core; the transcript stays.
    pub fn cancel(&mut self) {
        if !self.is_active() {
            return;
        }
        self.generation += 1;
        self.end();
        self.state = State::Ended("Cancelled".into());
        self.append(Kind::Event, "Cancelled".into(), None);
    }

    /// Never opened, or broken: why.
    pub fn fail(&mut self, message: String) {
        self.state = State::Ended(message.clone());
        self.append(Kind::Error, message, None);
        self.release();
    }

    /// Something to say that changes nothing of the call.
    pub fn note(&mut self, message: String) {
        self.append(Kind::Error, message, None);
    }

    pub fn clear(&mut self) {
        self.transcript.clear();
        self.dropped = 0;
    }

    /// The status line's words.
    pub fn status_line(&self) -> String {
        match &self.state {
            State::Idle => "Not called".into(),
            State::Connecting => format!("Calling {}…", self.method),
            State::Open if self.client_streams => "Open — sending".into(),
            State::Open => "Open".into(),
            State::Receiving => "Waiting for the server".into(),
            State::Ended(how) => how.clone(),
        }
    }

    /// Said over the transcript when its front was let go.
    pub fn dropped_note(count: usize) -> String {
        let lines = if count == 1 { "line" } else { "lines" };
        format!("{count} earlier {lines} let go — the stream keeps the last {LIMIT}.")
    }

    fn end(&mut self) {
        if let Some(call) = self.call.take() {
            call.cancel();
        }
        self.release();
    }

    fn release(&mut self) {
        self.call = None;
        self.writes = None;
        self.registry = None;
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
    fn a_stream_ended_says_how_and_a_late_event_is_no_ones() {
        let mut stream = Stream::default();
        assert_eq!(stream.status_line(), "Not called");
        let generation = stream.connecting("/test.Echoer/Chat", "grpc://h:1");
        assert_eq!(stream.status_line(), "Calling /test.Echoer/Chat…");
        let ended = || {
            News::Event(CallEvent::Ended {
                status: 5,
                message: "gone".into(),
                trailers: vec![("grpc-status".into(), "5".into())],
            })
        };
        stream.took(generation - 1, ended(), None);
        assert!(stream.is_active());
        stream.took(generation, ended(), None);
        assert_eq!(stream.state, State::Ended("NOT_FOUND · gone".into()));
        assert_eq!(stream.transcript.last().unwrap().kind, Kind::Error);
        assert_eq!(stream.trailers, ["grpc-status: 5"]);
    }

    #[test]
    fn a_cancel_is_said_once() {
        let mut stream = Stream::default();
        let generation = stream.connecting("/m", "a");
        stream.cancel();
        stream.took(generation, News::Event(CallEvent::Failed("Cancelled.".into())), None);
        let texts: Vec<_> = stream.transcript.iter().map(|it| it.text.clone()).collect();
        assert_eq!(texts, ["Calling /m at a", "Cancelled"]);
        assert!(!stream.is_active());
    }

    #[test]
    fn the_dropped_note_counts() {
        assert_eq!(
            Stream::dropped_note(1),
            "1 earlier line let go — the stream keeps the last 1000."
        );
        assert_eq!(
            Stream::dropped_note(3),
            "3 earlier lines let go — the stream keeps the last 1000."
        );
    }
}
