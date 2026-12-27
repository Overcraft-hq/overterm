//! Log lines as a Logs tab shows them — one source's (a container's), or
//! several merged by time (a compose project's services).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::line::LogLine;
use crate::stamp::sortable;

/// The lines a feed keeps at most.
pub const KEEP: usize = 5000;
/// What each source keeps past `KEEP`, whatever the others write.
pub const KEEP_EACH: usize = 1000;
/// The most text kept, in bytes (`LogLine::bytes`): 5,000 lines of a service
/// that logs its requests' bodies are hundreds of megabytes.
pub const KEEP_BYTES: usize = 16 << 20;
/// How often what the followers bring goes in: a busy pod writes hundreds of
/// pieces a second, and each drawn by itself kept the interface busy while
/// the next ones piled up behind it.
pub const PACE: Duration = Duration::from_millis(80);

/// A log's lines, bounded by `KEEP`, `KEEP_EACH` and `KEEP_BYTES`. Each line
/// has an id for as long as it is kept: a view draws only what came and takes
/// out only what went; `revision` bumped, it draws it all.
///
/// The pacing has no clock of its own: whoever owns the feed passes the time
/// in, and `take` says when to call `flush`.
#[derive(Debug, Default)]
pub struct LogFeed {
    lines: Vec<LogLine>,
    ids: Vec<u64>,
    revision: u64,
    prepended: u64,
    next_id: u64,
    /// `lines`' text, in bytes.
    bytes: usize,
    pending: Vec<(Vec<LogLine>, bool)>,
    /// A flush is asked for: `take` said when.
    due: bool,
    flushed: Option<Instant>,
}

impl LogFeed {
    pub fn new() -> LogFeed {
        LogFeed::default()
    }

    pub fn lines(&self) -> &[LogLine] {
        &self.lines
    }

    /// Each line's id, in `lines`' order.
    pub fn ids(&self) -> &[u64] {
        &self.ids
    }

    /// Bumped when every line is to be drawn again.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Bumped when older lines went in before the rest (`prepend`,
    /// `insert_older`): a view keeps the line read where it was.
    pub fn prepended(&self) -> u64 {
        self.prepended
    }

    /// A follower's lines: in at once after a quiet moment — `None` —, else
    /// with the others' at the next `PACE`: then the first `take` of the wait
    /// answers how long until `flush` is to be called, and the others `None`.
    pub fn take(&mut self, added: Vec<LogLine>, merging: bool, now: Instant) -> Option<Duration> {
        if added.is_empty() {
            return None;
        }
        self.pending.push((added, merging));
        if self.due {
            return None;
        }
        let since = self.flushed.map_or(PACE, |flushed| now.saturating_duration_since(flushed));
        if since >= PACE {
            self.flush(now);
            return None;
        }
        self.due = true;
        Some(PACE - since)
    }

    /// Whether lines taken are waiting for `flush`.
    pub fn is_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// What was taken and isn't in yet, in now: merged by time when any of
    /// it was taken merging, else in the order taken.
    pub fn flush(&mut self, now: Instant) {
        self.due = false;
        if self.pending.is_empty() {
            return;
        }
        self.flushed = Some(now);
        let taken = std::mem::take(&mut self.pending);
        if taken.iter().any(|(_, merging)| *merging) {
            let mut taken = taken.into_iter();
            let first = taken.next().map(|(lines, _)| lines).unwrap_or_default();
            let all = taken.fold(first, |all, (lines, _)| merged(&all, &lines));
            self.merge(all);
        } else {
            self.append(taken.into_iter().flat_map(|(lines, _)| lines).collect());
        }
    }

    /// Lines in the order they came: after the ones there.
    pub fn append(&mut self, added: Vec<LogLine>) {
        if added.is_empty() {
            return;
        }
        let ids = self.new_ids(added.len());
        let mut lines = std::mem::take(&mut self.lines);
        let mut all_ids = std::mem::take(&mut self.ids);
        let added_bytes: usize = added.iter().map(LogLine::bytes).sum();
        lines.extend(added);
        all_ids.extend(ids);
        self.put(lines, all_ids, added_bytes);
    }

    fn new_ids(&mut self, count: usize) -> Vec<u64> {
        let start = self.next_id;
        self.next_id += count as u64;
        (start..self.next_id).collect()
    }

    /// The lines and their ids, what is past the caps out of both.
    fn put(&mut self, mut all: Vec<LogLine>, mut all_ids: Vec<u64>, added_bytes: usize) {
        self.bytes += added_bytes;
        if let Some(kept) = kept(&all, KEEP, KEEP_EACH) {
            for (line, keep) in all.iter().zip(&kept) {
                if !keep {
                    self.bytes -= line.bytes();
                }
            }
            let mut flags = kept.iter();
            all_ids.retain(|_| *flags.next().unwrap_or(&false));
            let mut flags = kept.iter();
            all.retain(|_| *flags.next().unwrap_or(&false));
        }
        let mut over = 0;
        while self.bytes > KEEP_BYTES && over + 1 < all.len() {
            self.bytes -= all[over].bytes();
            over += 1;
        }
        if over > 0 {
            all.drain(..over);
            all_ids.drain(..over);
        }
        self.ids = all_ids;
        self.lines = all;
    }

    /// Lines from one of several streams, in time order among the rest: at
    /// the end when they are the newest (the usual case), else among the last
    /// ones — only the lines newer than them are looked at.
    pub fn merge(&mut self, added: Vec<LogLine>) {
        if added.is_empty() {
            return;
        }
        let first = added[0].timestamp.as_deref().map(sortable).unwrap_or_default();
        let mut from = self.lines.len();
        while from > 0 && sortable(self.lines[from - 1].timestamp.as_deref().unwrap_or("")) > first
        {
            from -= 1;
        }
        if from == self.lines.len() {
            return self.append(added);
        }
        let fresh = self.new_ids(added.len());
        let added_bytes = added.iter().map(LogLine::bytes).sum();
        let order = order(&self.lines[from..], &added);
        let tail = self.lines.len() - from;
        let mut lines = std::mem::take(&mut self.lines);
        let mut ids = std::mem::take(&mut self.ids);
        let old_tail: Vec<LogLine> = lines.drain(from..).collect();
        let old_ids: Vec<u64> = ids.drain(from..).collect();
        for index in order {
            if index < tail {
                lines.push(old_tail[index].clone());
                ids.push(old_ids[index]);
            } else {
                lines.push(added[index - tail].clone());
                ids.push(fresh[index - tail]);
            }
        }
        self.put(lines, ids, added_bytes);
    }

    /// Older lines, before the ones there — asked for again with a larger
    /// tail (a pod's log has no offset). Only as many as `KEEP` has room for,
    /// the newest of them. What was taken goes in first.
    pub fn prepend(&mut self, older: Vec<LogLine>, now: Instant) {
        self.flush(now);
        let room = KEEP.saturating_sub(self.lines.len());
        if older.is_empty() || room == 0 {
            return;
        }
        let older: Vec<LogLine> = older[older.len().saturating_sub(room)..].to_vec();
        self.revision += 1;
        self.prepended += 1;
        let mut ids = self.new_ids(older.len());
        let added_bytes = older.iter().map(LogLine::bytes).sum();
        let mut lines = older;
        lines.append(&mut self.lines);
        ids.append(&mut self.ids);
        self.put(lines, ids, added_bytes);
    }

    /// Older lines of several sources, each older than its own source's
    /// first line but perhaps newer than another's (a quiet service's first
    /// line is hours before a chatty one's): merged in by time, in time order
    /// themselves. Only as many as `KEEP` has room for, the newest of them.
    pub fn insert_older(&mut self, older: Vec<LogLine>, now: Instant) {
        self.flush(now);
        let room = KEEP.saturating_sub(self.lines.len());
        if older.is_empty() || room == 0 {
            return;
        }
        let older: Vec<LogLine> = older[older.len().saturating_sub(room)..].to_vec();
        let fresh = self.new_ids(older.len());
        let order = order(&older, &self.lines);
        self.revision += 1;
        self.prepended += 1;
        let added_bytes = older.iter().map(LogLine::bytes).sum();
        let count = older.len();
        let mut lines = Vec::with_capacity(order.len());
        let mut ids = Vec::with_capacity(order.len());
        for index in order {
            if index < count {
                lines.push(older[index].clone());
                ids.push(fresh[index]);
            } else {
                lines.push(self.lines[index - count].clone());
                ids.push(self.ids[index - count]);
            }
        }
        self.put(lines, ids, added_bytes);
    }

    /// Everything out, and what was on its way.
    pub fn clear(&mut self) {
        self.due = false;
        self.pending.clear();
        self.bytes = 0;
        self.ids.clear();
        self.lines.clear();
        self.revision += 1;
    }
}

/// The last `keep` lines, and each source's last `keep_each` before them: in
/// a merged feed a service that logs every request doesn't push out a quiet
/// one's lines, which its picker shows alone. `None` when none go.
pub fn trimmed(lines: &[LogLine], keep: usize, keep_each: usize) -> Option<Vec<LogLine>> {
    let kept = kept(lines, keep, keep_each)?;
    Some(lines.iter().zip(kept).filter(|(_, keep)| *keep).map(|(line, _)| line.clone()).collect())
}

/// Which of them `trimmed` keeps. `None` when all are.
fn kept(lines: &[LogLine], keep: usize, keep_each: usize) -> Option<Vec<bool>> {
    if lines.len() <= keep {
        return None;
    }
    let mut each: HashMap<&str, usize> = HashMap::new();
    let mut kept = vec![false; lines.len()];
    let mut count = 0;
    for index in (0..lines.len()).rev() {
        let source = lines[index].source.as_deref().unwrap_or("");
        let mine = each.get(source).copied().unwrap_or(0);
        if count >= keep && mine >= keep_each {
            continue;
        }
        kept[index] = true;
        count += 1;
        each.insert(source, mine + 1);
    }
    (count < lines.len()).then_some(kept)
}

/// Both in time order, stable for equal times; a line without a time sorts
/// first.
pub fn merged(a: &[LogLine], b: &[LogLine]) -> Vec<LogLine> {
    order(a, b)
        .into_iter()
        .map(|index| if index < a.len() { a[index].clone() } else { b[index - a.len()].clone() })
        .collect()
}

/// `merged`'s order: `a`'s indices, then `b`'s after `a.len()`.
fn order(a: &[LogLine], b: &[LogLine]) -> Vec<usize> {
    let key = |line: &LogLine| sortable(line.timestamp.as_deref().unwrap_or(""));
    let first: Vec<String> = a.iter().map(key).collect();
    let second: Vec<String> = b.iter().map(key).collect();
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if j >= b.len() || (i < a.len() && first[i] <= second[j]) {
            out.push(i);
            i += 1;
        } else {
            out.push(a.len() + j);
            j += 1;
        }
    }
    out
}

/// Lines read and not yet taken: the newest a feed would keep, no more —
/// what a reader thread puts while the interface is busy doesn't pile up.
#[derive(Debug, Default)]
pub struct LogIntake {
    inner: std::sync::Mutex<(Vec<LogLine>, usize)>,
}

impl LogIntake {
    pub fn new() -> LogIntake {
        LogIntake::default()
    }

    pub fn put(&self, added: Vec<LogLine>) {
        let mut inner = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (lines, bytes) = &mut *inner;
        *bytes += added.iter().map(LogLine::bytes).sum::<usize>();
        lines.extend(added);
        // Now and then rather than at each piece: a trim moves them all.
        if lines.len() <= 2 * KEEP && *bytes <= 2 * KEEP_BYTES {
            return;
        }
        let mut from = lines.len().saturating_sub(KEEP);
        *bytes -= lines[..from].iter().map(LogLine::bytes).sum::<usize>();
        while *bytes > KEEP_BYTES && from + 1 < lines.len() {
            *bytes -= lines[from].bytes();
            from += 1;
        }
        lines.drain(..from);
    }

    pub fn take(&self) -> Vec<LogLine> {
        let mut inner = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.1 = 0;
        std::mem::take(&mut inner.0)
    }
}
