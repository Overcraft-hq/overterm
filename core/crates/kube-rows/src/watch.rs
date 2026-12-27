//! A watch's events, one JSON object to a line, however the bytes are cut.

use std::sync::Arc;

use serde::de::{DeserializeSeed, MapAccess};

use crate::json::{self, Given, Key, Take};
use crate::row::Row;
use crate::status::Status;
use crate::table::{Columns, Malformed, Reader, Reading};

/// The longest event. The server's own store takes objects of a megabyte and a
/// half; a line that goes on past this is never held whole.
pub const LONGEST_EVENT: usize = 32 * 1024 * 1024;

/// One event of a watch.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// How far the watch has come with it: where to begin again from.
    pub version: Option<String>,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Added(Row),
    Modified(Row),
    /// The object as it was last.
    Deleted(Row),
    /// Nothing changed. `ends_first_list`: every object there is has been sent,
    /// where the watch began by sending them.
    Bookmark {
        ends_first_list: bool,
    },
    /// The watch is over; most often the version it began from is too old.
    Failed(Status),
}

/// Reads a watch as its bytes come.
///
/// The columns come with the first event only, so they are kept: those of the
/// list the watch goes on from, then the watch's own.
#[derive(Debug)]
pub struct Decoder {
    reader: Reader,
    columns: Arc<Columns>,
    /// The start of a line whose end has not come.
    pending: Vec<u8>,
    broken: Option<Malformed>,
}

impl Decoder {
    pub fn new(reader: Reader, columns: Arc<Columns>) -> Self {
        Self { reader, columns, pending: Vec::new(), broken: None }
    }

    /// The columns as they stand.
    pub fn columns(&self) -> &Arc<Columns> {
        &self.columns
    }

    /// The events that are whole with `bytes`, added to `events`.
    ///
    /// After a line that is no event nothing more is read: a change was missed,
    /// and only the caller can ask for it again, from the last version it has.
    /// The events before that line are in `events` all the same.
    pub fn take(&mut self, mut bytes: &[u8], events: &mut Vec<Event>) -> Result<(), Malformed> {
        while self.broken.is_none() {
            let Some(end) = bytes.iter().position(|b| *b == b'\n') else {
                // Only what is new was looked through, and only it is copied.
                if self.pending.len() + bytes.len() > LONGEST_EVENT {
                    self.broken = Some(Malformed("an event is too long".into()));
                } else {
                    self.pending.extend(bytes);
                }
                break;
            };
            let (line, rest) = bytes.split_at(end);
            bytes = &rest[1..];
            if self.pending.is_empty() {
                self.line(line, events);
            } else {
                let mut pending = std::mem::take(&mut self.pending);
                pending.extend(line);
                self.line(&pending, events);
                // Its room serves the next one, but not one great event's.
                pending.clear();
                pending.shrink_to(64 * 1024);
                self.pending = pending;
            }
        }
        self.standing()
    }

    /// The stream is over. What came last may be an event without its newline;
    /// one cut short is none, and nothing is lost with it: the watch goes on
    /// from the version before it.
    pub fn finish(&mut self, events: &mut Vec<Event>) {
        let last = std::mem::take(&mut self.pending);
        if self.broken.is_none() {
            self.line(&last, events);
            self.broken = None;
        }
    }

    fn standing(&mut self) -> Result<(), Malformed> {
        match &self.broken {
            None => Ok(()),
            Some(broken) => {
                self.pending = Vec::new();
                Err(broken.clone())
            }
        }
    }

    fn line(&mut self, line: &[u8], events: &mut Vec<Event>) {
        let line = line.trim_ascii();
        if line.is_empty() {
            return;
        }
        let read = str::from_utf8(line).map_err(|error| Malformed(error.to_string()));
        if let Err(broken) = read.and_then(|line| self.event(line, events)) {
            self.broken = Some(broken);
        }
    }

    fn event(&mut self, line: &str, events: &mut Vec<Event>) -> Result<(), Malformed> {
        let mut read = Reading::new(&self.reader, self.columns.clone());
        let mut envelope = Envelope { kind: String::new(), has_object: false, reading: &mut read };
        let mut json = serde_json::Deserializer::from_str(line);
        let done = Given(&mut envelope).deserialize(&mut json).and_then(|()| json.end());
        done.map_err(|error| Malformed(format!("an event, column {}", error.column())))?;
        let (kind, has_object) = (envelope.kind, envelope.has_object);
        if kind.is_empty() || !has_object {
            return Err(Malformed("a line without an event".into()));
        }
        if read.is_table() && !read.columns.is_empty() {
            self.columns = read.columns.clone();
        }
        let version = read.metadata.version.clone();
        let what: fn(Row) -> What = match &*kind {
            "ADDED" => What::Added,
            "MODIFIED" => What::Modified,
            "DELETED" => What::Deleted,
            "BOOKMARK" => {
                let what = What::Bookmark { ends_first_list: read.ends_first_list() };
                events.push(Event { version, what });
                return Ok(());
            }
            "ERROR" => {
                events.push(Event { version: None, what: What::Failed(read.status()) });
                return Ok(());
            }
            // One a later server may have.
            _ => return Ok(()),
        };
        let rows = read.table()?.rows;
        events.extend(
            rows.into_iter().map(|row| Event { version: version.clone(), what: what(row) }),
        );
        Ok(())
    }
}

struct Envelope<'r, 'a, 'de> {
    kind: String,
    has_object: bool,
    reading: &'r mut Reading<'a, 'de>,
}

impl<'de> Take<'de> for &mut Envelope<'_, '_, 'de> {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            match &*key {
                "type" => self.kind = json::owned(&mut object, 100)?.unwrap_or_default(),
                "object" => {
                    object.next_value_seed(Given(&mut *self.reading))?;
                    self.has_object = true;
                }
                _ => json::skip(&mut object)?,
            }
        }
        Ok(())
    }
}
