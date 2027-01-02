//! The engine's streams as they come off the socket, in whatever pieces it
//! gives: a container's log, framed or plain, and newline-delimited JSON.

/// Which stream a log chunk came on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stream {
    Stdin = 0,
    Stdout = 1,
    Stderr = 2,
}

impl Stream {
    /// A frame's first byte; one the engine doesn't send is read as stdout.
    pub fn from_byte(byte: u8) -> Stream {
        match byte {
            0 => Stream::Stdin,
            2 => Stream::Stderr,
            _ => Stream::Stdout,
        }
    }

    /// The log's: stdin's (never sent in a log) is read as stdout's.
    pub fn is_stderr(self) -> bool {
        self == Stream::Stderr
    }
}

/// A piece of a log as the engine sends it: its stream and its text (a
/// timestamp first, when asked for). One chunk may hold several lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogChunk {
    pub stream: Stream,
    pub text: String,
}

impl LogChunk {
    /// Its lines, read (`LogLine.lines(of:…)`): split on any newline, each
    /// with its time and level; stdin's read as stdout's.
    pub fn lines(
        &self,
        timestamps: bool,
        source: Option<&str>,
        container: Option<&str>,
    ) -> Vec<overterm_logs::LogLine> {
        let stream = if self.stream.is_stderr() {
            overterm_logs::Stream::Stderr
        } else {
            overterm_logs::Stream::Stdout
        };
        overterm_logs::lines_of(&self.text, stream, timestamps, source, container)
    }
}

/// Docker's log stream for a container without a TTY: frames of an 8-byte
/// header — the stream (0, 1, 2), three zeros, the length big-endian — then
/// that many bytes. A container with a TTY sends its bytes plain. A frame cut
/// in two waits for the rest.
#[derive(Clone, Debug)]
pub struct LogDemuxer {
    framed: bool,
    pending: Vec<u8>,
}

impl LogDemuxer {
    /// `framed` is false for a TTY's plain bytes (`Config.Tty`).
    pub fn new(framed: bool) -> LogDemuxer {
        LogDemuxer { framed, pending: Vec::new() }
    }

    pub fn framed(&self) -> bool {
        self.framed
    }

    pub fn feed(&mut self, data: &[u8]) -> Vec<LogChunk> {
        self.pending.extend_from_slice(data);
        if !self.framed {
            // Up to the last newline out, decoded whole, the rest kept: each
            // piece as its own text cut lines and characters in two.
            let Some(newline) = self.pending.iter().rposition(|&byte| byte == b'\n') else {
                return Vec::new();
            };
            let rest = self.pending.split_off(newline + 1);
            let text = String::from_utf8_lossy(&self.pending).into_owned();
            self.pending = rest;
            return vec![LogChunk { stream: Stream::Stdout, text }];
        }
        let mut chunks = Vec::new();
        let mut offset = 0;
        while self.pending.len() - offset >= 8 {
            let header = &self.pending[offset..offset + 8];
            let length =
                header[4..].iter().fold(0_usize, |sum, &byte| sum << 8 | usize::from(byte));
            if self.pending.len() - offset - 8 < length {
                break;
            }
            let body = &self.pending[offset + 8..offset + 8 + length];
            chunks.push(LogChunk {
                stream: Stream::from_byte(header[0]),
                text: String::from_utf8_lossy(body).into_owned(),
            });
            offset += 8 + length;
        }
        self.pending.drain(..offset);
        chunks
    }

    /// What a TTY's stream ended with after its last newline; a frame cut
    /// short is no line.
    pub fn flush(&mut self) -> Vec<LogChunk> {
        let pending = std::mem::take(&mut self.pending);
        if self.framed || pending.is_empty() {
            return Vec::new();
        }
        vec![LogChunk {
            stream: Stream::Stdout,
            text: String::from_utf8_lossy(&pending).into_owned(),
        }]
    }
}

/// Newline-delimited JSON (events, stats, a pull's progress), fed in pieces:
/// whole lines out, empty ones left out, the last half line kept.
#[derive(Clone, Debug, Default)]
pub struct LineSplitter {
    pending: Vec<u8>,
}

impl LineSplitter {
    pub fn new() -> LineSplitter {
        LineSplitter::default()
    }

    pub fn feed(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        self.pending.extend_from_slice(data);
        let mut lines = Vec::new();
        let mut start = 0;
        while let Some(at) = self.pending[start..].iter().position(|&byte| byte == b'\n') {
            if at > 0 {
                lines.push(self.pending[start..start + at].to_vec());
            }
            start += at + 1;
        }
        self.pending.drain(..start);
        lines
    }

    /// The half line left at the end, if any — emptied: what a stream that
    /// ended without a last newline still said.
    pub fn finish(&mut self) -> Option<Vec<u8>> {
        let pending = std::mem::take(&mut self.pending);
        (!pending.is_empty()).then_some(pending)
    }
}
