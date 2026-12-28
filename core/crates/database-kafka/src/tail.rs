//! TAIL (Swift's `KafkaTail`, `KafkaTopicLogSource`): a topic's new records
//! followed by offset from each partition's leader, a long fetch at a time —
//! never as a consumer group, nothing joined, nothing committed, so nobody's
//! position moves. A record is a log line (`overterm-logs`), its value the
//! message, its offset, key, headers and schema fields the filter searches.
//!
//! [`TopicSource`] is an [`overterm_logs::LogSource`]: each stream reads on
//! connections of its own (the console's commands never wait behind a held
//! fetch), and the source keeps its own place — each partition's next
//! offset — so a stream that dropped is followed again from there: nothing
//! twice, nothing missed. Shown again after it was hidden ([`TopicSource::catch_up`]),
//! a partition far behind skips to its last records, said. Stopping is
//! dropping the stream, which ends its task. Bounded: 500 records a
//! partition a round, a fetch grown for a big batch up to 16 MB and no
//! further, the feed's own bounds after that.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use futures::Stream;
use futures::future::BoxFuture;
use futures::stream::BoxStream;
use overterm_database::console::kafka::{self as text, TailStart};
use overterm_database::kafka_wire::{self as wire, Api, Message, Topic};
use overterm_database::result::DatabaseError;
use overterm_logs::{LogLine, LogSource, inline_level};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::{KafkaDriver, Session, State, To, close_all, compression, failed};

// MARK: The pure parts

/// Records kept from a partition in one fetch.
pub const PER_PARTITION: usize = 500;
/// A partition's fetch size, grown for a record bigger than it up to `LARGEST_FETCH`.
pub const FETCH_BYTES: i32 = 1 << 20;
pub const LARGEST_FETCH: i32 = 16 << 20;
/// How long a leader may hold a fetch while there is nothing new, in milliseconds.
pub const WAIT: i32 = 1000;

/// Where each partition starts: its end (`Latest`), its first kept
/// (`Beginning`), the offset given — within what the partition keeps — or
/// the first at the time asked (ListOffsets' answer; -1, no record that
/// late: its end). A partition whose offsets weren't read is left out.
pub fn positions(
    start: TailStart,
    partitions: &[i32],
    earliest: &BTreeMap<i32, i64>,
    latest: &BTreeMap<i32, i64>,
    at_time: &BTreeMap<i32, i64>,
) -> BTreeMap<i32, i64> {
    let mut out = BTreeMap::new();
    for p in partitions {
        let (Some(&first), Some(&end)) = (earliest.get(p), latest.get(p)) else { continue };
        let at = match start {
            TailStart::Latest => end,
            TailStart::Beginning => first,
            TailStart::Offset(offset) => first.max(offset.min(end)),
            TailStart::Time(_) | TailStart::Ago(_) => {
                let found = at_time.get(p).copied().unwrap_or(-1);
                if found < 0 { end } else { first.max(found.min(end)) }
            }
        };
        out.insert(*p, at);
    }
    out
}

/// Shown again after it was hidden: a partition further behind than the tab
/// would keep moves up to its last `keep` records, those it skips counted.
/// A dropped connection never goes through this: it goes on where it was.
pub fn caught_up(
    positions: &BTreeMap<i32, i64>,
    latest: &BTreeMap<i32, i64>,
    keep: i64,
) -> (BTreeMap<i32, i64>, i64) {
    let mut out = positions.clone();
    let mut skipped = 0;
    for (p, &at) in positions {
        let Some(&end) = latest.get(p) else { continue };
        if end - at > keep {
            out.insert(*p, end - keep);
            skipped += end - keep - at;
        }
    }
    (out, skipped)
}

/// What each partition keeps when caught up: the feed's lines shared, never
/// fewer than each source keeps.
pub fn keep(partitions: usize) -> i64 {
    let each = overterm_logs::feed::KEEP_EACH.max(overterm_logs::feed::KEEP / partitions.max(1));
    i64::try_from(each).unwrap_or(i64::MAX)
}

/// An offset the partition no longer has (OFFSET_OUT_OF_RANGE — deleted by
/// retention while it was read, or the partition made again): before its
/// first kept, from there; else its end.
pub fn out_of_range(at: i64, earliest: i64, latest: i64) -> i64 {
    if at < earliest { earliest } else { latest }
}

/// A record as the tab shows it: PEEK's key and value as text (a registry's
/// JSON, UTF-8, else hex and its size).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub partition: i32,
    pub offset: i64,
    pub timestamp: i64,
    pub key: Option<String>,
    pub value: Option<String>,
    pub headers: Option<String>,
    /// How the registry read it, when it did.
    pub schema: Option<String>,
}

fn one_line(text: &str) -> String {
    if !text.contains(['\n', '\r']) {
        return text.to_string();
    }
    text.replace("\r\n", "⏎").replace(['\n', '\r'], "⏎")
}

/// A partition as the picker names it.
pub fn source(partition: i32) -> String {
    format!("p{partition}")
}

/// A record as a log line: its time, its value as the message (a tombstone
/// said), its offset, key, headers and schema as fields; its partition as
/// the line's source when more than one is followed. A value's line breaks
/// shown as ⏎.
pub fn line(record: &Record, many: bool) -> LogLine {
    let message =
        record.value.as_deref().map_or_else(|| "null (a tombstone)".to_string(), one_line);
    let mut fields = vec![("offset".to_string(), record.offset.to_string())];
    if let Some(key) = &record.key {
        fields.push(("key".into(), one_line(key)));
    }
    if let Some(headers) = &record.headers {
        fields.push(("headers".into(), one_line(headers)));
    }
    if let Some(schema) = &record.schema {
        fields.push(("schema".into(), schema.clone()));
    }
    let stamp = text::stamp(record.timestamp);
    let mut line = LogLine::new(stamp.as_deref(), inline_level(&message), &message);
    line.fields = fields;
    line.source = many.then(|| source(record.partition));
    line
}

/// One round's records as lines, in time order (then partition, then
/// offset): the feed merges them among the rest by time.
pub fn lines(records: &[Record], many: bool) -> Vec<LogLine> {
    let mut sorted: Vec<&Record> = records.iter().collect();
    sorted.sort_by_key(|it| (it.timestamp, it.partition, it.offset));
    sorted.into_iter().map(|it| line(it, many)).collect()
}

/// Whether a tail that failed is followed again: not when the topic is gone,
/// a partition named isn't there, or the broker refused the user — those
/// stay so; anything else (a dropped connection, a leader moving, a timeout)
/// is tried again from where it was.
pub fn retries(message: &str) -> bool {
    const FINAL: [&str; 6] = [
        "No topic",
        "has partitions",
        "Authentication failed",
        "AUTHORIZATION_FAILED",
        "SASL_AUTHENTICATION_FAILED",
        "old message format",
    ];
    !FINAL.iter().any(|it| message.contains(it))
}

/// The header's sentence: the topic, which partitions, from where.
pub fn said(topic: &str, partitions: usize, partition: Option<i32>, start: TailStart) -> String {
    let which = match partition {
        Some(p) => format!("partition {p}"),
        None if partitions == 1 => "its one partition".into(),
        None => format!("all {partitions} partitions"),
    };
    format!(
        "“{topic}”, {which}, {} — read as no consumer group: nobody's offset moves.",
        start.said()
    )
}

/// `Ago` made a time, at `now` (milliseconds since 1970).
pub fn resolved(start: TailStart, now: i64) -> TailStart {
    match start {
        TailStart::Ago(seconds) => TailStart::Time(now - seconds * 1000),
        other => other,
    }
}

/// What one round of fetches brought: the records, each partition's next
/// offset, those it no longer had, whether a leader moved (Metadata asked
/// again), and fetch sizes grown for a big batch.
#[derive(Clone, Debug, Default)]
pub struct Round {
    pub records: Vec<Record>,
    pub next: BTreeMap<i32, i64>,
    pub out_of_range: Vec<i32>,
    pub moved: bool,
    pub sizes: BTreeMap<i32, i32>,
}

// MARK: Against the broker

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

impl Session {
    /// The topic as Metadata says now — its partitions' leaders — and the one
    /// partition named, which must be there.
    async fn tail_topic(
        &self,
        state: &mut State,
        name: &str,
        partition: Option<i32>,
    ) -> Result<Topic, DatabaseError> {
        let mut topic = self.topic(state, name).await?;
        let Some(wanted) = partition else { return Ok(topic) };
        let Some(one) = topic.partitions.iter().find(|it| it.index == wanted).cloned() else {
            return Err(DatabaseError::failed(format!(
                "“{name}” has partitions 0–{}; there is no {wanted}.",
                topic.partitions.len().saturating_sub(1)
            )));
        };
        topic.partitions = vec![one];
        Ok(topic)
    }

    /// TAIL in the console: the topic and partition checked; the tab follows it.
    pub(crate) async fn tail_check(
        &self,
        state: &mut State,
        name: &str,
        partition: Option<i32>,
        from: TailStart,
    ) -> Result<overterm_database::result::QueryResult, DatabaseError> {
        let topic = self.tail_topic(state, name, partition).await?;
        Ok(overterm_database::result::QueryResult {
            message: Some(format!(
                "Following {}",
                said(name, topic.partitions.len(), partition, from)
            )),
            ..Default::default()
        })
    }

    /// Each partition's end now, or its first kept.
    async fn tail_ends(
        &self,
        state: &mut State,
        topic: &Topic,
        earliest: bool,
    ) -> Result<BTreeMap<i32, i64>, DatabaseError> {
        let parts = BTreeMap::from([(topic.name.clone(), topic.partitions.clone())]);
        let at = if earliest { wire::EARLIEST } else { wire::LATEST };
        Ok(self.offsets(state, &parts, at).await?.remove(&topic.name).unwrap_or_default())
    }

    /// Where each partition starts: its ends, its first kept, and — from a
    /// time — ListOffsets by that timestamp.
    async fn tail_starts(
        &self,
        state: &mut State,
        topic: &Topic,
        start: TailStart,
    ) -> Result<BTreeMap<i32, i64>, DatabaseError> {
        let latest = self.tail_ends(state, topic, false).await?;
        let earliest = self.tail_ends(state, topic, true).await?;
        let mut at_time = BTreeMap::new();
        if let TailStart::Time(ms) = start {
            let parts = BTreeMap::from([(topic.name.clone(), topic.partitions.clone())]);
            at_time =
                self.offsets(state, &parts, ms).await?.remove(&topic.name).unwrap_or_default();
        }
        let indexes: Vec<i32> = topic.partitions.iter().map(|it| it.index).collect();
        Ok(positions(start, &indexes, &earliest, &latest, &at_time))
    }

    /// One round: a fetch to each leader for its partitions from their
    /// positions — the last asked held by its leader up to `WAIT` while
    /// there is nothing new, the others answering at once, so a round takes
    /// about a second however many leaders there are —, at most
    /// `PER_PARTITION` records a partition, decoded as PEEK decodes them.
    async fn tail_round(
        &self,
        state: &mut State,
        topic: &Topic,
        positions: &BTreeMap<i32, i64>,
        sizes: &BTreeMap<i32, i32>,
    ) -> Result<Round, DatabaseError> {
        let mut round = Round { next: positions.clone(), sizes: sizes.clone(), ..Round::default() };
        let mut by_leader: BTreeMap<i32, Vec<(i32, i64)>> = BTreeMap::new();
        for p in &topic.partitions {
            let Some(&at) = positions.get(&p.index) else { continue };
            if p.leader < 0 {
                round.moved = true;
                continue;
            }
            by_leader.entry(p.leader).or_default().push((p.index, at));
        }
        let leaders = by_leader.len();
        let mut answers = Vec::new();
        for (i, (leader, asks)) in by_leader.into_iter().enumerate() {
            let bytes = asks
                .iter()
                .map(|(p, _)| sizes.get(p).copied().unwrap_or(FETCH_BYTES))
                .max()
                .unwrap_or(FETCH_BYTES);
            let count = i32::try_from(asks.len().max(1)).unwrap_or(1);
            let max_bytes = bytes.max(bytes.saturating_mul(count).min(8 << 20));
            let wait = if i + 1 == leaders { WAIT } else { 0 };
            let up_to = topic.id.is_none().then_some(wire::LAST_FETCH_BY_NAME);
            let (body, version) = self
                .call(
                    state,
                    Api::Fetch,
                    up_to,
                    |v| {
                        wire::fetch_request(
                            v,
                            &topic.name,
                            topic.id.as_deref(),
                            &asks,
                            max_bytes,
                            wait,
                        )
                    },
                    To::Broker(leader),
                )
                .await?;
            answers.extend(wire::fetch(&body, version).map_err(failed)?);
        }
        let mut messages: Vec<Message> = Vec::new();
        for answer in answers {
            let Some(&at) = positions.get(&answer.partition) else { continue };
            match answer.error {
                0 => {}
                1 => {
                    round.out_of_range.push(answer.partition);
                    continue;
                }
                // The leader moved, or isn't there yet: Metadata asked again.
                3 | 5 | 6 | 100 => {
                    round.moved = true;
                    continue;
                }
                code => {
                    return Err(DatabaseError::failed(format!(
                        "partition {}: {}",
                        answer.partition,
                        wire::error(code)
                    )));
                }
            }
            let (read, next) =
                wire::messages(&answer.records, at, PER_PARTITION, &mut compression::inflate)
                    .map_err(failed)?;
            let Some(next) = next else {
                // Nothing whole: a batch bigger than asked for — a bigger fetch next time.
                if !answer.records.is_empty() {
                    let size = sizes.get(&answer.partition).copied().unwrap_or(FETCH_BYTES);
                    if size >= LARGEST_FETCH {
                        return Err(DatabaseError::failed(format!(
                            "partition {}: a batch at offset {at} is bigger than 16 MB — not read here.",
                            answer.partition
                        )));
                    }
                    round.sizes.insert(answer.partition, size * 4);
                }
                continue;
            };
            for mut message in read.into_iter().filter(|it| it.offset >= at) {
                message.partition = answer.partition;
                messages.push(message);
            }
            round.next.insert(answer.partition, at.max(next));
        }
        let decoded = match &self.config.registry {
            Some(registry) => registry.values(&messages).await,
            None => vec![crate::schema::Values::default(); messages.len()],
        };
        round.records = messages
            .iter()
            .zip(decoded)
            .map(|(m, read)| {
                let headers: Vec<String> = m
                    .headers
                    .iter()
                    .map(|h| {
                        let value = text::text(h.value.as_deref(), None, 200)
                            .unwrap_or_else(|| "null".into());
                        format!("{}={value}", h.key)
                    })
                    .collect();
                Record {
                    partition: m.partition,
                    offset: m.offset,
                    timestamp: m.timestamp,
                    key: read.key.or_else(|| text::text(m.key.as_deref(), None, 2000)),
                    value: read
                        .value
                        .or_else(|| text::text(m.value.as_deref(), Some(m.value_size), 20_000)),
                    headers: (!headers.is_empty()).then(|| headers.join(", ")),
                    schema: read.said,
                }
            })
            .collect();
        Ok(round)
    }
}

// MARK: The source

/// Where a tail is, as its tab says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    Starting,
    Following,
    /// It failed and is tried again from where it was.
    Reconnecting(String),
    /// Not followed any more, and why.
    Ended(String),
}

/// What a tail tells its tab, from the stream's task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TailEvent {
    Reading(Reading),
    /// The partitions followed, once a stream knows them.
    Partitions(Vec<i32>),
    /// What it says besides: a partition skipped ahead, records retention took.
    Note(String),
}

/// What the tab is told by.
pub type Tell = Arc<dyn Fn(TailEvent) + Send + Sync>;

/// Where it is, across the stream's task and the follower.
#[derive(Default)]
struct Place {
    positions: Option<BTreeMap<i32, i64>>,
    failure: Option<String>,
    catching_up: bool,
    backoff: Option<Duration>,
}

/// A topic's records followed (Swift's `KafkaTopicLogSource`).
pub struct TopicSource {
    session: Arc<Session>,
    runtime: Handle,
    topic: String,
    partition: Option<i32>,
    start: TailStart,
    place: Arc<Mutex<Place>>,
    tell: Tell,
    resumes: AtomicUsize,
    /// The first wait after a failure, doubled each time up to `max_retry_delay`.
    pub retry_delay: Duration,
    pub max_retry_delay: Duration,
}

impl KafkaDriver {
    /// A tail of `topic` (of one partition) from `start`, its streams on
    /// connections of their own made like this driver's — the same address,
    /// password and registry, whose schemas are kept once.
    pub fn tail(
        &self,
        topic: &str,
        partition: Option<i32>,
        start: TailStart,
        tell: Tell,
    ) -> TopicSource {
        TopicSource {
            session: Arc::new(self.session()),
            runtime: self.runtime.clone(),
            topic: topic.to_string(),
            partition,
            start,
            place: Arc::default(),
            tell,
            resumes: AtomicUsize::new(0),
            retry_delay: Duration::from_millis(300),
            max_retry_delay: Duration::from_secs(5),
        }
    }
}

impl TopicSource {
    /// Each partition's next offset, as read so far.
    pub fn positions(&self) -> Option<BTreeMap<i32, i64>> {
        self.place.lock().unwrap_or_else(std::sync::PoisonError::into_inner).positions.clone()
    }

    /// The next stream starts by catching up — shown again after hidden.
    pub fn catch_up(&self) {
        let mut place = self.place.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        place.catching_up = place.positions.is_some();
    }

    /// Followed again this many times after a failure.
    pub fn resumes(&self) -> usize {
        self.resumes.load(Ordering::Relaxed)
    }

    /// The tab's sentence.
    pub fn said(&self, partitions: usize) -> String {
        said(&self.topic, partitions.max(1), self.partition, self.start)
    }
}

fn lock(place: &Mutex<Place>) -> std::sync::MutexGuard<'_, Place> {
    place.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The lines a stream sends; dropped, its task ends.
struct Lines {
    receiver: mpsc::Receiver<Vec<LogLine>>,
    task: JoinHandle<()>,
}

impl Stream for Lines {
    type Item = Vec<LogLine>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.receiver.poll_recv(context)
    }
}

impl Drop for Lines {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// One stream: the topic read, where to start (or go on from), then fetch
/// rounds until the stream is dropped or a round fails.
async fn read(
    session: &Session,
    state: &mut State,
    source: (&str, Option<i32>, TailStart),
    place: &Mutex<Place>,
    tell: &Tell,
    sender: &mpsc::Sender<Vec<LogLine>>,
) -> Result<(), DatabaseError> {
    let (name, partition, start) = source;
    session.connect(state).await?;
    let mut topic = session.tail_topic(state, name, partition).await?;
    let kept = lock(place).positions.clone();
    let mut positions = if let Some(kept) = kept {
        let mut positions = kept;
        // A partition met for the first time (the topic grew): from its end.
        let fresh: Vec<i32> = topic
            .partitions
            .iter()
            .map(|it| it.index)
            .filter(|it| !positions.contains_key(it))
            .collect();
        if !fresh.is_empty() {
            let ends = session.tail_ends(state, &topic, false).await?;
            for p in fresh {
                if let Some(&end) = ends.get(&p) {
                    positions.insert(p, end);
                }
            }
        }
        let catching_up = std::mem::take(&mut lock(place).catching_up);
        if catching_up {
            let ends = session.tail_ends(state, &topic, false).await?;
            let (caught, skipped) = caught_up(&positions, &ends, keep(positions.len()));
            positions = caught;
            if skipped > 0 {
                tell(TailEvent::Note(format!(
                    "{skipped} records came while it wasn't shown — skipped to the newest."
                )));
            }
        }
        positions
    } else {
        session.tail_starts(state, &topic, resolved(start, now_ms())).await?
    };
    lock(place).positions = Some(positions.clone());
    let many = topic.partitions.len() > 1;
    let mut indexes: Vec<i32> = topic.partitions.iter().map(|it| it.index).collect();
    indexes.sort_unstable();
    tell(TailEvent::Partitions(indexes));
    tell(TailEvent::Reading(Reading::Following));
    let mut sizes = BTreeMap::new();
    while !sender.is_closed() {
        let round = session.tail_round(state, &topic, &positions, &sizes).await?;
        positions = round.next;
        sizes = round.sizes;
        if !round.out_of_range.is_empty() {
            let first = session.tail_ends(state, &topic, true).await?;
            let ends = session.tail_ends(state, &topic, false).await?;
            for p in round.out_of_range {
                let (Some(&at), Some(&earliest), Some(&end)) =
                    (positions.get(&p), first.get(&p), ends.get(&p))
                else {
                    continue;
                };
                let to = out_of_range(at, earliest, end);
                positions.insert(p, to);
                tell(TailEvent::Note(format!(
                    "Partition {p} no longer has offset {at} (retention?) — from {to}."
                )));
            }
        }
        {
            let mut place = lock(place);
            place.positions = Some(positions.clone());
            place.backoff = None;
        }
        if !round.records.is_empty() && sender.send(lines(&round.records, many)).await.is_err() {
            return Ok(());
        }
        if round.moved {
            tokio::time::sleep(Duration::from_millis(200)).await;
            topic = session.tail_topic(state, name, partition).await?;
        }
    }
    Ok(())
}

impl LogSource for TopicSource {
    fn follow(
        &self,
        _tail: usize,
        _after: Option<String>,
    ) -> BoxFuture<'_, Option<BoxStream<'static, Vec<LogLine>>>> {
        lock(&self.place).failure = None;
        let (sender, receiver) = mpsc::channel(4);
        let (session, place, tell) = (self.session.clone(), self.place.clone(), self.tell.clone());
        let source = (self.topic.clone(), self.partition, self.start);
        let task = self.runtime.spawn(async move {
            let mut state = State::default();
            let outcome =
                read(&session, &mut state, (&source.0, source.1, source.2), &place, &tell, &sender)
                    .await;
            if let Err(error) = outcome {
                lock(&place).failure = Some(error.to_string());
            }
            close_all(&mut state).await;
        });
        let stream: BoxStream<'static, Vec<LogLine>> = Box::pin(Lines { receiver, task });
        Box::pin(async move { Some(stream) })
    }

    /// A stream ended: followed again from where it was, waiting longer each
    /// time, unless the topic is gone or the broker refused.
    fn follows_again(&self) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let (reason, delay) = {
                let mut place = lock(&self.place);
                let reason =
                    place.failure.clone().unwrap_or_else(|| "The connection closed.".into());
                let delay = place.backoff.unwrap_or(self.retry_delay);
                place.backoff = Some((delay * 2).min(self.max_retry_delay));
                (reason, delay)
            };
            if !retries(&reason) {
                (self.tell)(TailEvent::Reading(Reading::Ended(reason)));
                return false;
            }
            (self.tell)(TailEvent::Reading(Reading::Reconnecting(reason)));
            // Slept on the driver's runtime: the follower may be polled anywhere.
            let _ = self.runtime.spawn(tokio::time::sleep(delay)).await;
            self.resumes.fetch_add(1, Ordering::Relaxed);
            (self.tell)(TailEvent::Reading(Reading::Starting));
            true
        })
    }

    fn resumes_itself(&self) -> bool {
        true
    }
}

impl std::fmt::Debug for TopicSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TopicSource").field("topic", &self.topic).finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(i32, i64)]) -> BTreeMap<i32, i64> {
        pairs.iter().copied().collect()
    }

    #[test]
    fn where_it_starts_and_goes_on() {
        let earliest = map(&[(0, 10), (1, 0), (2, 5)]);
        let latest = map(&[(0, 100), (1, 0), (2, 50)]);
        let none = BTreeMap::new();
        let all = [0, 1, 2];
        assert_eq!(
            positions(TailStart::Latest, &all, &earliest, &latest, &none),
            map(&[(0, 100), (1, 0), (2, 50)])
        );
        assert_eq!(
            positions(TailStart::Beginning, &all, &earliest, &latest, &none),
            map(&[(0, 10), (1, 0), (2, 5)])
        );
        assert_eq!(
            positions(TailStart::Offset(3), &[0], &earliest, &latest, &none),
            map(&[(0, 10)])
        );
        assert_eq!(
            positions(TailStart::Offset(300), &[0], &earliest, &latest, &none),
            map(&[(0, 100)])
        );
        // From a time: ListOffsets' answer; -1 (nothing that late) is the end.
        assert_eq!(
            positions(TailStart::Time(5), &[0, 2], &earliest, &latest, &map(&[(0, 40), (2, -1)])),
            map(&[(0, 40), (2, 50)])
        );
        // A partition whose offsets weren't read is left out.
        assert_eq!(
            positions(TailStart::Latest, &[0, 9], &earliest, &latest, &none),
            map(&[(0, 100)])
        );

        let (caught, skipped) =
            caught_up(&map(&[(0, 0), (1, 990)]), &map(&[(0, 5000), (1, 1000)]), 1000);
        assert_eq!(caught, map(&[(0, 4000), (1, 990)]));
        assert_eq!(skipped, 4000);
        assert_eq!(keep(2), 2500);
        assert_eq!(keep(50), overterm_logs::feed::KEEP_EACH as i64);
        assert_eq!(out_of_range(3, 10, 20), 10);
        assert_eq!(out_of_range(30, 10, 20), 20);
        assert_eq!(resolved(TailStart::Ago(60), 100_000), TailStart::Time(40_000));
        assert_eq!(resolved(TailStart::Beginning, 100_000), TailStart::Beginning);
    }

    #[test]
    fn a_record_as_a_line() {
        assert_eq!(text::stamp(1_796_464_800_007).as_deref(), Some("2026-12-05T10:00:00.007Z"));
        let record = Record {
            partition: 2,
            offset: 41,
            timestamp: 1_796_464_800_000,
            key: Some("order-1".into()),
            value: Some("{\"a\":\n1} ERROR".into()),
            headers: Some("trace=x".into()),
            schema: None,
        };
        let one = line(&record, false);
        assert_eq!(one.source, None);
        assert_eq!(one.message, "{\"a\":⏎1} ERROR");
        assert_eq!(one.level, Some(overterm_logs::Level::Error));
        assert_eq!(
            one.fields.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>(),
            ["offset=41", "key=order-1", "headers=trace=x"]
        );
        assert_eq!(line(&record, true).source.as_deref(), Some("p2"));
        let tombstone = Record { value: None, ..record };
        assert_eq!(line(&tombstone, false).message, "null (a tombstone)");
        // A round's lines in time order across partitions.
        let record = |partition, offset, timestamp, value: &str| Record {
            partition,
            offset,
            timestamp,
            value: Some(value.into()),
            ..Record::default()
        };
        let made = lines(
            &[record(0, 5, 3000, "c"), record(1, 9, 1000, "a"), record(0, 4, 2000, "b")],
            true,
        );
        assert_eq!(made.iter().map(|it| it.message.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    }

    #[test]
    fn what_is_tried_again() {
        assert!(retries("Connection reset by peer"));
        assert!(retries("partition 0: NOT_LEADER_OR_FOLLOWER"));
        assert!(!retries("No topic “x” in this cluster."));
        assert!(!retries(
            "partition 1: TOPIC_AUTHORIZATION_FAILED — this user may not read or write the topic"
        ));
        assert_eq!(
            said("orders", 2, None, TailStart::Beginning),
            "“orders”, all 2 partitions, from the beginning — read as no consumer group: nobody's offset moves."
        );
        assert_eq!(
            said("o", 1, None, TailStart::Latest),
            "“o”, its one partition, from now on — read as no consumer group: nobody's offset moves."
        );
        assert!(
            said("o", 3, Some(1), TailStart::Ago(900))
                .starts_with("“o”, partition 1, from 15 minutes ago")
        );
    }
}
