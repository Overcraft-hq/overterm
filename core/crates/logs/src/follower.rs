//! One source's log followed into a feed: the last lines, then what comes;
//! followed again after a restart from where it stopped, nothing twice. A
//! container's session has one; a compose project's, one a service.

use futures::StreamExt;
use futures::future::BoxFuture;
use futures::stream::BoxStream;

use crate::line::LogLine;
use crate::stamp::sortable;

/// Where a follower's lines come from — a container's log through the
/// engine, a pod's. It only reads: it opens the stream, and says whether one
/// that ended is worth opening again. Its I/O is its own; this crate has
/// none.
pub trait LogSource: Send + Sync {
    /// The log followed: its last `tail` lines then what comes, or — given
    /// `after`, the newest line's timestamp already in the feed — what was
    /// written from then on. A line or two already shown may come again (the
    /// follower drops them). The stream ends when the log does, or on an
    /// error. `None`: nothing to follow now (no engine).
    fn follow(
        &self,
        tail: usize,
        after: Option<String>,
    ) -> BoxFuture<'_, Option<BoxStream<'static, Vec<LogLine>>>>;

    /// Asked when a stream ended by itself: whether to follow it again — a
    /// container restarted, whose start came before its old stream's end.
    fn follows_again(&self) -> BoxFuture<'_, bool>;

    /// It keeps its own place — a Kafka topic's offsets — so followed again
    /// it brings nothing twice: nothing it brings is dropped by time (a
    /// partition's record may be older than another's already shown).
    fn resumes_itself(&self) -> bool {
        false
    }
}

/// What a follower remembers between streams: the newest line's time, and
/// what it has shown at that time, so a log followed again starts after it.
#[derive(Debug, Clone, Default)]
pub struct FollowState {
    /// The newest line's time, as written.
    last_stamp: Option<String>,
    /// The lines in at `last_stamp`: followed again from that time, a line of
    /// that same time is one already shown only if it says the same — two
    /// lines can share a time, and the second may have come after the stream
    /// dropped.
    at_last_stamp: Vec<LogLine>,
    /// Followed again from a time: until a line past it comes, what comes may
    /// be lines already shown (the source asks from that second).
    resuming: Option<(String, Vec<LogLine>)>,
}

impl FollowState {
    pub fn new() -> FollowState {
        FollowState::default()
    }

    /// A stream is opened: the time to follow from (`None`, its last lines).
    pub fn start(&mut self, resumes_itself: bool) -> Option<String> {
        self.resuming = if resumes_itself {
            None
        } else {
            self.last_stamp.as_deref().map(|stamp| (sortable(stamp), self.at_last_stamp.clone()))
        };
        self.last_stamp.clone()
    }

    /// What of `lines` goes into the feed: followed again from a time, the
    /// lines before it, and those of that time it showed (the same time and
    /// text, once each), are left out; past that time, all of them.
    pub fn take(&mut self, lines: Vec<LogLine>) -> Vec<LogLine> {
        let added = self.unseen(lines);
        self.note_newest(&added);
        added
    }

    fn unseen(&mut self, lines: Vec<LogLine>) -> Vec<LogLine> {
        let Some((stamp, mut shown)) = self.resuming.take() else { return lines };
        let mut resuming = true;
        let mut added = Vec::new();
        for line in lines {
            if resuming {
                let at = sortable(line.timestamp.as_deref().unwrap_or(""));
                if at < stamp {
                    continue;
                }
                if at == stamp {
                    if let Some(index) = shown.iter().position(|seen| *seen == line) {
                        shown.remove(index);
                        continue;
                    }
                } else {
                    resuming = false;
                }
            }
            added.push(line);
        }
        if resuming {
            self.resuming = Some((stamp, shown));
        }
        added
    }

    /// The newest time in, and the lines in at it.
    fn note_newest(&mut self, added: &[LogLine]) {
        let Some(newest) = added.last().and_then(|line| line.timestamp.clone()) else { return };
        let stamp = sortable(&newest);
        let same = added
            .iter()
            .filter(|line| sortable(line.timestamp.as_deref().unwrap_or("")) == stamp)
            .cloned();
        if self.last_stamp.as_deref().map(sortable).as_deref() == Some(stamp.as_str()) {
            self.at_last_stamp.extend(same);
        } else {
            self.at_last_stamp = same.collect();
        }
        self.last_stamp = Some(newest);
    }
}

/// What following tells its owner, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FollowEvent {
    /// A stream is open (`true`), or ended by itself (`false`).
    Following(bool),
    /// Lines for the feed (`LogFeed::take`), none of them shown before.
    Lines(Vec<LogLine>),
}

/// `source` followed: its last `tail` lines, then what comes, each stream
/// that ends by itself followed again while the source says so — from the
/// newest line in `state`, nothing twice. Returns once the source has nothing
/// more to follow. Stopping is dropping the future: its stream is dropped
/// with it, and nothing more is told — the owner says it stopped.
pub async fn follow<S: LogSource + ?Sized>(
    source: &S,
    tail: usize,
    state: &mut FollowState,
    mut tell: impl FnMut(FollowEvent),
) {
    loop {
        let after = state.start(source.resumes_itself());
        let Some(mut stream) = source.follow(tail, after).await else { return };
        tell(FollowEvent::Following(true));
        while let Some(lines) = stream.next().await {
            let added = state.take(lines);
            if !added.is_empty() {
                tell(FollowEvent::Lines(added));
            }
        }
        drop(stream);
        tell(FollowEvent::Following(false));
        if !source.follows_again().await {
            return;
        }
    }
}
