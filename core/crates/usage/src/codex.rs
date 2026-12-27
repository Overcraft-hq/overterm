//! What Codex writes down: a rollout of each session, with what every answer
//! took and, beside it, the limits that the service told it of.
//!
//! The format is Codex's own (`codex-rs/protocol/src/protocol.rs`,
//! `codex-rs/history/src/rollout_payload.rs`, `codex-rs/rollout` in
//! <https://github.com/openai/codex>), and there are four traps in it:
//!
//! - A `token_count` is written after an answer and again whenever the limits
//!   change, with the same numbers. It is the running total beside them that
//!   tells one from another.
//! - Newer versions write a `token_usage_record` for each answer, before the
//!   `token_count` of the same. From the first of them on only these count.
//! - What was read from a cache and what was written into one are part of the
//!   input.
//! - A session that was forked begins with all that its parent said, dated to the
//!   moment it was forked.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use jiff::{SignedDuration, Timestamp};
use memchr::memmem;
use serde::Deserialize;
use serde_json::Value;

use crate::json::{self, Number, or_default};
use crate::lines::{self, Sizes};
use crate::moment::{self, moment};
use crate::place;
use crate::plain::plain;
use crate::quota::{Meter, Quota, Taken};
use crate::scan::{
    By, Format, Heads, Kind, Known, Listed, Reader, Reply, Said, Spent, Stamp, Work, id,
};
use crate::spending::{Agent, Gathering, Log, Missing, Spending, Unread, Why};
use crate::tokens::Tokens;

/// Codex's folders, and what is known of them.
pub struct Codex {
    homes: Vec<PathBuf>,
    reader: Reader<Rollout>,
    heads: Heads<Head>,
    /// The limits that stand last in a file, by their ids.
    heard: HashMap<PathBuf, (Stamp, Vec<Heard>)>,
}

impl Codex {
    pub fn new(homes: Vec<PathBuf>) -> Self {
        let heads = Heads::new(read_head, |head| head.folder.is_some());
        Self { homes, reader: Reader::new(), heads, heard: HashMap::new() }
    }

    /// Whether there is anything of Codex's here.
    pub fn is_present(&self) -> bool {
        self.homes.iter().any(|home| FOLDERS.iter().any(|(name, _)| home.join(name).is_dir()))
    }

    /// Every answer since then. It takes as long as the disk does the first
    /// time: not for a thread that draws.
    pub fn spending(&mut self, since: Timestamp, now: Timestamp, cancel: &AtomicBool) -> Spending {
        let (mut rollouts, compressed) = self.rollouts();
        rollouts.sort_by(|one, other| (one.made, &one.path).cmp(&(other.made, &other.path)));
        self.heads.forget_all_but(rollouts.iter());
        self.reader.forget_all_but(rollouts.iter());
        self.read(&rollouts, &compressed, since, now, cancel)
    }

    /// Every answer of one session, by its log. `None`: there is no such log. As
    /// with Claude Code's it is read once, and then where it has grown.
    pub fn session(&mut self, log: &Path, now: Timestamp, cancel: &AtomicBool) -> Option<Spending> {
        let log = [Listed::at(log.to_owned())?];
        Some(self.read(&log, &[], Timestamp::UNIX_EPOCH, now, cancel))
    }

    fn read(
        &mut self,
        rollouts: &[Listed],
        compressed: &[Listed],
        since: Timestamp,
        now: Timestamp,
        cancel: &AtomicBool,
    ) -> Spending {
        let mut found = Gathering::new(Agent::Codex, since, now);
        let since = moment::seconds(since);
        let left = self.reader.read_all(rollouts.iter(), since, cancel, |file, known| {
            if known.replies().iter().all(|reply| reply.at < since) {
                return;
            }
            let head = self.heads.of(file);
            found.add(own(known, head).into_iter(), || Log {
                session: head.session.clone(),
                folder: head.folder.clone(),
                path: file.path.clone(),
            });
        });
        // One of an agent that another started has a name of its own: which
        // session it belongs to only its first line says.
        let unread = |why, file: &Listed| Unread { file: file.clone(), why, session: None };
        let unreadable = left.unreadable.into_iter().map(|file| unread(Why::Unreadable, file));
        let compressed = compressed.iter().filter(|file| file.may_reach(since));
        let logs = unreadable.chain(compressed.map(|file| unread(Why::Compressed, file))).collect();
        found.done(self.reader.models(), Missing { is_cancelled: left.is_cancelled, logs })
    }

    /// What is left: Codex's own limits first, and then those that only some
    /// models have. Nothing for someone who pays by the token.
    pub fn quotas(&mut self, now: Timestamp, cancel: &AtomicBool) -> Vec<Quota> {
        let (mut rollouts, _) = self.rollouts();
        rollouts.sort_by_key(|file| std::cmp::Reverse(file.modified()));
        let mut newest: BTreeMap<String, Heard> = BTreeMap::new();
        for file in rollouts.iter().take(FILES) {
            // Nothing in a file is newer than when it was written to.
            if newest.get(OWN).is_some_and(|own| !file.may_reach(moment::seconds(own.taken.at))) {
                break;
            }
            let known = self.heard.get(&file.path);
            if known.is_none_or(|(stamp, _)| *stamp != file.stamp) {
                let forked = self.heads.of(file).forked.map(moment::at);
                match heard(file, forked, now, cancel) {
                    Ok(Some(heard)) => {
                        drop(self.heard.insert(file.path.clone(), (file.stamp, heard)))
                    }
                    Ok(None) => break,
                    Err(_) => {}
                }
            }
            for heard in self.heard.get(&file.path).iter().flat_map(|(_, heard)| heard) {
                let newer = newest.get(&heard.id).is_none_or(|it| it.taken.at < heard.taken.at);
                if newer {
                    newest.insert(heard.id.clone(), heard.clone());
                }
            }
        }
        let there: HashSet<&Path> = rollouts.iter().map(|it| it.path.as_path()).collect();
        self.heard.retain(|path, _| there.contains(path.as_path()));
        let own = newest.remove(OWN);
        own.into_iter().chain(newest.into_values()).map(Heard::quota).collect()
    }

    /// The log of the session that was last at work in `folder`, for a pane that
    /// Codex runs in. Two of them in one folder can't be told apart.
    pub fn newest_in(&mut self, folder: &str) -> Option<PathBuf> {
        let (mut rollouts, _) = self.rollouts();
        rollouts.sort_by_key(|file| std::cmp::Reverse(file.modified()));
        let folder = place::key(folder);
        let is_there = |file: &&Listed| {
            let head = self.heads.of(file);
            head.is_a_persons && head.folder.as_ref().is_some_and(|it| place::key(it) == folder)
        };
        rollouts.iter().take(RECENT).find(is_there).map(|file| file.path.clone())
    }

    pub fn work(&self) -> Work {
        self.reader.work
    }

    /// Every rollout, and those that are compressed.
    fn rollouts(&self) -> (Vec<Listed>, Vec<Listed>) {
        let (mut plain, mut compressed) = (Vec::new(), Vec::new());
        for home in &self.homes {
            for (name, depth) in FOLDERS {
                below(&home.join(name), depth, &mut plain, &mut compressed);
            }
        }
        // One that is written on has been unpacked again.
        let there: HashSet<&Path> = plain.iter().map(|it: &Listed| it.path.as_path()).collect();
        compressed.retain(|file: &Listed| !there.contains(file.path.with_extension("").as_path()));
        (plain, compressed)
    }
}

/// Where the rollouts are, and how deep: a folder for each year, month and day.
const FOLDERS: [(&str, usize); 2] = [("sessions", 4), ("archived_sessions", 1)];

/// The rollouts of a home that Codex can go on with: none that the person put away.
pub(crate) fn conversations(home: &Path) -> Vec<Listed> {
    let mut found = Vec::new();
    let (name, depth) = FOLDERS[0];
    below(&home.join(name), depth, &mut found, &mut Vec::new());
    found
}

/// What the person called his sessions: `/rename` writes a line of its own each
/// time, and the last one holds.
pub(crate) fn names(index: &Path) -> HashMap<String, String> {
    #[derive(Deserialize)]
    struct Named {
        id: String,
        thread_name: String,
    }
    let mut names = HashMap::new();
    if let Ok(file) = File::open(index) {
        // What was read before an error is as good.
        let _ = lines::forwards(file, 16 << 20, |line| {
            if let Some(Named { id, thread_name }) = json::object(line) {
                names.insert(id, thread_name);
            }
            ControlFlow::Continue(())
        });
    }
    names
}

/// Where they are.
pub(crate) fn names_in(home: &Path) -> PathBuf {
    home.join("session_index.jsonl")
}

fn below(folder: &Path, depth: usize, plain: &mut Vec<Listed>, compressed: &mut Vec<Listed>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.starts_with("rollout-") && name.ends_with(".jsonl") {
            plain.extend(Listed::at(path));
        } else if name.starts_with("rollout-") && name.ends_with(".jsonl.zst") {
            compressed.extend(Listed::at(path));
        } else if depth > 1 && name.bytes().all(|byte| byte.is_ascii_digit()) {
            below(&path, depth - 1, plain, compressed);
        }
    }
}

/// What a rollout's first line says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Head {
    /// The one that a person started: the session of an agent that it started
    /// itself is part of it.
    pub session: String,
    pub folder: Option<String>,
    /// A person started it, and no agent.
    pub is_a_persons: bool,
    /// The session that the running total is of: a fork goes on with its
    /// parent's.
    total: String,
    /// When it was forked, in seconds since 1970.
    forked: Option<u32>,
}

/// The first line has all that the model was told before anything else.
const HEAD: u64 = 16 << 20;

pub(crate) fn read_head(path: &Path) -> Head {
    #[derive(Deserialize)]
    struct First {
        #[serde(default)]
        timestamp: String,
        #[serde(default, deserialize_with = "or_default")]
        payload: Meta,
    }
    #[derive(Deserialize, Default)]
    struct Meta {
        #[serde(default)]
        id: Value,
        #[serde(default)]
        session_id: Value,
        #[serde(default)]
        forked_from_id: Value,
        #[serde(default)]
        cwd: Value,
    }
    let mut first: Option<First> = None;
    if let Ok(file) = File::open(path) {
        // What can't be read says nothing, and the file has a name.
        let _ = lines::forwards(file, HEAD, |line| {
            first = json::object(line);
            ControlFlow::Break(())
        });
    }
    let (timestamp, meta) = first.map_or_else(Default::default, |it| (it.timestamp, it.payload));
    let text = |value: &Value| value.as_str().filter(|it| !it.is_empty()).map(str::to_owned);
    let own = text(&meta.id).unwrap_or_else(|| session_in(path));
    let parent = text(&meta.forked_from_id);
    let session = text(&meta.session_id).unwrap_or_else(|| own.clone());
    Head {
        is_a_persons: session == own,
        session,
        folder: text(&meta.cwd).filter(|folder| place::is_whole(folder)),
        forked: parent.as_ref().and_then(|_| moment(&timestamp)).map(moment::seconds),
        total: parent.unwrap_or(own),
    }
}

/// `rollout-2026-11-28T10-00-00-<session>.jsonl`, and with another id behind it
/// when the session was taken back to an earlier point.
fn session_in(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ids = name.get("rollout-2026-11-28T10-00-00-".len()..).unwrap_or(&name);
    ids.split('_').next().unwrap_or(ids).to_owned()
}

/// The answers that are this session's own, the newest first.
fn own(known: &Known, head: &Head) -> Vec<Reply> {
    let replies = known.replies();
    let mut copied = replies.len();
    if let (Some(forked), true) = (head.forked, known.is_whole()) {
        // What was copied was written at once. An answer takes longer.
        let mut until = forked;
        while copied > 0 && replies[copied - 1].at <= until.saturating_add(1) {
            copied -= 1;
            until = until.max(replies[copied].at);
        }
    }
    let of_parent: HashSet<u64> = replies[copied..].iter().map(|reply| reply.id).collect();
    // From here on, towards the newest, each answer has a record of its own.
    let recorded = replies.iter().rposition(|reply| reply.kind == Kind::Reply);
    let is_own = |(place, reply): &(usize, &Reply)| {
        let is_twin = reply.kind == Kind::Counted && recorded.is_some_and(|from| *place < from);
        // The limits changed, and the parent's last numbers were said again.
        !is_twin && !of_parent.contains(&reply.id)
    };
    let own = replies[..copied].iter().enumerate().filter(is_own).map(|(_, reply)| *reply);
    // A running total is a session's, and says nothing beside another's.
    own.map(|reply| match reply.kind {
        Kind::Reply => reply,
        Kind::Counted => reply.with_id(id((&head.total, reply.id))),
    })
    .collect()
}

/// A line of a rollout.
enum Rollout {}

#[derive(Deserialize)]
pub(crate) struct Line<P> {
    #[serde(default)]
    timestamp: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    pub payload: P,
}

impl<P> Line<P> {
    pub fn at(&self) -> Option<Timestamp> {
        moment(&self.timestamp)
    }
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "type", default, deserialize_with = "or_default")]
    kind: String,
    #[serde(default, deserialize_with = "or_default")]
    info: Info,
    #[serde(default, deserialize_with = "or_default")]
    model: String,
    #[serde(default, deserialize_with = "or_default")]
    response_id: String,
    #[serde(default, deserialize_with = "or_default")]
    usage: Usage,
}

#[derive(Deserialize, Default)]
struct Info {
    #[serde(default)]
    total_token_usage: Option<Usage>,
    #[serde(default, deserialize_with = "or_default")]
    last_token_usage: Usage,
}

#[derive(Deserialize, Default)]
pub(crate) struct Usage {
    #[serde(default)]
    input_tokens: Number,
    #[serde(default)]
    cached_input_tokens: Number,
    #[serde(default)]
    cache_write_input_tokens: Number,
    #[serde(default)]
    output_tokens: Number,
    #[serde(default)]
    reasoning_output_tokens: Number,
    #[serde(default)]
    pub total_tokens: Number,
}

impl Usage {
    /// What was thought is in the output already.
    fn tokens(&self) -> Tokens {
        let (read, written) =
            (self.cached_input_tokens.count(), self.cache_write_input_tokens.count());
        Tokens {
            input: self.input_tokens.count().saturating_sub(read + written),
            output: self.output_tokens.count(),
            cache_read: read,
            cache_write_5m: written,
            cache_write_1h: 0,
        }
    }

    fn numbers(&self) -> [u64; 6] {
        [
            self.input_tokens,
            self.cached_input_tokens,
            self.cache_write_input_tokens,
            self.output_tokens,
            self.reasoning_output_tokens,
            self.total_tokens,
        ]
        .map(Number::count)
    }
}

const COUNT: &str = "token_count";
const RECORD: &str = "token_usage_record";
const CONTEXT: &str = "turn_context";

impl Format for Rollout {
    fn said(line: &[u8]) -> Option<Said> {
        // Of what was said and what a tool answered nothing more is looked at.
        let has = |name: &str| memmem::find(line, name.as_bytes()).is_some();
        if !(has(COUNT) || has(RECORD) || has(CONTEXT)) {
            return None;
        }
        let Line { timestamp, kind, payload } = json::object::<Line<Payload>>(line)?;
        if kind == CONTEXT && !payload.model.is_empty() {
            return Some(Said::Model(payload.model));
        }
        let at = moment::seconds(moment(&timestamp)?);
        let spent = match (kind.as_str(), payload.kind.as_str()) {
            (RECORD, _) => {
                let (name, model) = (payload.response_id, payload.model);
                let tokens = payload.usage.tokens();
                Spent {
                    id: if name.is_empty() { id((&timestamp, tokens.total())) } else { id(name) },
                    at,
                    kind: Kind::Reply,
                    model: if model.is_empty() { By::Context } else { By::Model(model) },
                    tokens,
                }
            }
            ("event_msg", COUNT) => Spent {
                id: match &payload.info.total_token_usage {
                    Some(total) => id(total.numbers()),
                    None => id((&timestamp, payload.info.last_token_usage.numbers())),
                },
                at,
                kind: Kind::Counted,
                model: By::Context,
                tokens: payload.info.last_token_usage.tokens(),
            },
            _ => return None,
        };
        // Its own guess of how full the model's memory is has no tokens.
        (spent.tokens.total() > 0).then_some(Said::Spent(spent))
    }
}

/// A pane's session is one of so many that were written to last.
const RECENT: usize = 64;

/// The limits that everybody has.
const OWN: &str = "codex";
/// So many files are looked at for them, the newest first.
const FILES: usize = 32;
/// And so many counts in one of them. With Codex's own found, those of other
/// models are among the last ones or not in use.
const COUNTS: usize = 100;
const COUNTS_WITH_OWN: usize = 40;

/// A fork's beginning is written in less than that, and an answer takes longer.
const COPYING: SignedDuration = SignedDuration::from_secs(5);

/// Limits as they stand in a line.
#[derive(Debug, Clone)]
struct Heard {
    id: String,
    name: Option<String>,
    plan: Option<String>,
    taken: Taken,
    meters: Vec<Meter>,
}

impl Heard {
    fn quota(self) -> Quota {
        let name = (self.id != OWN).then(|| self.name.unwrap_or(self.id));
        let name = name.map(|name| plain(&name).into_owned());
        Quota { name, plan: self.plan, taken: self.taken, meters: self.meters }
    }
}

/// The last limits of each kind that a rollout has. `None`: it was told to stop.
///
/// A fork has its parent's as well, dated to when it was `forked`: they may be
/// weeks old, and the parent's own file knows when they were true.
fn heard(
    file: &Listed,
    forked: Option<Timestamp>,
    now: Timestamp,
    cancel: &AtomicBool,
) -> io::Result<Option<Vec<Heard>>> {
    let copied = forked.and_then(|forked| forked.checked_add(COPYING).ok());
    let written = file.modified().map(moment::at);
    let mut found: Vec<Heard> = Vec::new();
    let mut counts = 0;
    let mut open = File::open(&file.path)?;
    let size = open.metadata()?.len();
    let end = lines::last_end(&mut open, 0..size, Sizes::default())?;
    let ended =
        lines::backwards(&mut open, 0..end, Sizes::default(), cancel, &mut 0, |_, line| {
            if memmem::find(line, COUNT.as_bytes()).is_none() {
                return ControlFlow::Continue(());
            }
            counts += 1;
            if let Some(heard) = limits(line, written, now)
                && copied.is_none_or(|copied| heard.taken.at > copied)
                && found.iter().all(|other| other.id != heard.id)
            {
                found.push(heard);
            }
            let has_own = found.iter().any(|it| it.id == OWN);
            let is_enough = counts >= if has_own { COUNTS_WITH_OWN } else { COUNTS };
            if is_enough { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
        })?;
    Ok((ended != lines::Ended::Cancelled).then_some(found))
}

fn limits(line: &[u8], written: Option<Timestamp>, now: Timestamp) -> Option<Heard> {
    #[derive(Deserialize)]
    struct Limited {
        #[serde(rename = "type", default)]
        kind: String,
        #[serde(default)]
        rate_limits: Value,
    }
    let line: Line<Limited> = json::object(line)?;
    let limits = &line.payload.rate_limits;
    if line.payload.kind != COUNT || !limits.is_object() {
        return None;
    }
    let said = moment(&line.timestamp);
    let taken = Taken::of(said, written, now);
    // The two are named "primary" and "secondary" and change places: early in a
    // session the first may be the week. How long they are says which is which.
    let mut windows: Vec<(i64, Meter)> = ["primary", "secondary"]
        .iter()
        .filter_map(|name| {
            let window = &limits[*name];
            let used = window["used_percent"].as_f64()?;
            let minutes = window["window_minutes"].as_f64().map_or(0, |minutes| minutes as i64);
            // Older versions wrote how long it still ran.
            let left = window["resets_in_seconds"].as_f64().map(|it| it as i64);
            let resets = moment::given(&window["resets_at"])
                .or_else(|| taken.at.checked_add(SignedDuration::from_secs(left?)).ok());
            let length = (minutes > 0).then(|| SignedDuration::from_mins(minutes));
            let meter = Meter::new(window_name(minutes), used, resets, length, taken);
            let is_session = (1..=300).contains(&minutes);
            Some((minutes, meter.of_session(is_session)))
        })
        .collect();
    windows.sort_by_key(|(minutes, _)| *minutes);
    let text = |name: &str| limits[name].as_str().filter(|it| !it.is_empty()).map(str::to_owned);
    let heard = Heard {
        id: text("limit_id").unwrap_or_else(|| OWN.to_owned()),
        name: text("limit_name"),
        plan: text("plan_type"),
        taken,
        meters: windows.into_iter().map(|(_, meter)| meter).collect(),
    };
    (!heard.meters.is_empty()).then_some(heard)
}

fn window_name(minutes: i64) -> String {
    match minutes {
        ..1 => "Limit".to_owned(),
        1..90 => "Hourly".to_owned(),
        90..1440 => format!("{}-hour", minutes / 60),
        1440 => "Daily".to_owned(),
        1441..20_160 => "Weekly".to_owned(),
        _ => "Monthly".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::io::Write;

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    static NEVER: AtomicBool = AtomicBool::new(false);

    /// As a real one is written, with made-up numbers.
    const EVENT: &str = r#"{"timestamp":"2026-08-21T17:05:35.453Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":19239,"cached_input_tokens":11008,"cache_write_input_tokens":0,"output_tokens":338,"reasoning_output_tokens":118,"total_tokens":19577},"last_token_usage":{"input_tokens":1200,"cached_input_tokens":1000,"cache_write_input_tokens":0,"output_tokens":90,"reasoning_output_tokens":40,"total_tokens":1290},"model_context_window":258400},"rate_limits":{"limit_id":"codex","primary":{"used_percent":4.0,"window_minutes":300,"resets_at":1787857752},"secondary":{"used_percent":37.0,"window_minutes":10080,"resets_at":1788277627},"credits":{"has_credits":false},"plan_type":"plus"}}}"#;

    fn time(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn now() -> Timestamp {
        time("2026-10-15T18:00:00Z")
    }

    /// Today at so many seconds after nine.
    fn at(seconds: i64) -> String {
        time("2026-10-15T09:00:00Z")
            .checked_add(SignedDuration::from_secs(seconds))
            .unwrap()
            .to_string()
    }

    fn line(seconds: i64, kind: &str, payload: Value) -> String {
        json!({"timestamp": at(seconds), "type": kind, "payload": payload}).to_string() + "\n"
    }

    fn meta(seconds: i64, id: &str, parent: Option<&str>) -> String {
        line(
            seconds,
            "session_meta",
            json!({"id": id, "forked_from_id": parent, "cwd": "/src/app"}),
        )
    }

    fn model(seconds: i64, model: &str) -> String {
        line(seconds, "turn_context", json!({"cwd": "/src/app", "model": model}))
    }

    /// An answer of so many tokens, with the running total after it.
    fn count(seconds: i64, last: u64, total: u64) -> String {
        let usage =
            |tokens| json!({"input_tokens": tokens, "output_tokens": 0, "total_tokens": tokens});
        let info = json!({"total_token_usage": usage(total), "last_token_usage": usage(last)});
        line(
            seconds,
            "event_msg",
            json!({"type": "token_count", "info": info, "rate_limits": null}),
        )
    }

    fn record(seconds: i64, id: &str, model: Option<&str>, tokens: u64) -> String {
        let usage = json!({"input_tokens": tokens, "output_tokens": 0, "total_tokens": tokens});
        let mut payload = json!({"response_id": id, "usage": usage});
        if let Some(model) = model {
            payload["model"] = model.into();
        }
        line(seconds, "token_usage_record", payload)
    }

    struct Home(TempDir);

    impl Home {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }

        fn write(&self, session: &str, text: &str) -> PathBuf {
            self.put(
                &format!("sessions/2026/10/15/rollout-2026-10-15T09-00-00-{session}.jsonl"),
                text,
            )
        }

        fn put(&self, path: &str, text: &str) -> PathBuf {
            let path = self.0.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut file = OpenOptions::new().append(true).create(true).open(&path).unwrap();
            file.write_all(text.as_bytes()).unwrap();
            path
        }

        fn codex(&self) -> Codex {
            Codex::new(vec![self.0.path().to_owned()])
        }
    }

    fn today(codex: &mut Codex) -> Spending {
        codex.spending(time("2026-10-15T00:00:00Z"), now(), &NEVER)
    }

    fn by_model(spending: &Spending) -> Vec<(String, u64)> {
        let mut all = BTreeMap::new();
        for reply in spending.replies() {
            let model = reply.model.unwrap_or("nobody").to_owned();
            *all.entry(model).or_default() += reply.tokens.total();
        }
        all.into_iter().collect()
    }

    fn total(spending: &Spending) -> u64 {
        spending.tokens().total()
    }

    /// For a tab: its session alone, and read once.
    #[test]
    fn one_session_by_its_log() {
        let home = Home::new();
        let one = [meta(0, "one", None), model(1, "gpt-5.6"), record(2, "a", None, 5)].concat();
        let one = home.write("one", &one);
        home.write("two", &[meta(0, "two", None), record(2, "b", None, 50)].concat());
        let mut codex = home.codex();
        let log = codex.newest_in("/src/app").unwrap();
        assert!(log.to_string_lossy().contains("rollout-"));
        let found = codex.session(&one, now(), &NEVER).unwrap();
        assert_eq!(by_model(&found), [("gpt-5.6".to_owned(), 5)]);
        let before = codex.work();
        assert_eq!(total(&codex.session(&one, now(), &NEVER).unwrap()), 5);
        assert_eq!(codex.work(), before);
        home.write("one", &record(9, "c", None, 7));
        assert_eq!(total(&codex.session(&one, now(), &NEVER).unwrap()), 12);
        assert!(codex.session(&one.with_file_name("no.jsonl"), now(), &NEVER).is_none());
    }

    #[test]
    fn what_a_cache_gave_and_took_is_taken_out_of_the_input() {
        let Some(Said::Spent(found)) = Rollout::said(EVENT.as_bytes()) else { panic!() };
        let tokens = Tokens { input: 200, output: 90, cache_read: 1000, ..Tokens::default() };
        assert_eq!(found.tokens, tokens);
        assert_eq!(found.tokens.total(), 1290, "what the event itself calls the total");
        let written =
            EVENT.replace(r#""cache_write_input_tokens":0"#, r#""cache_write_input_tokens":150"#);
        let Some(Said::Spent(found)) = Rollout::said(written.as_bytes()) else { panic!() };
        assert_eq!(found.tokens, Tokens { input: 50, cache_write_5m: 150, ..tokens });
        assert_eq!(found.tokens.total(), 1290);
    }

    #[test]
    fn numbers_that_are_said_again_were_not_used_again() {
        let home = Home::new();
        let text = [
            meta(0, "a", None),
            model(1, "gpt-5.6-sol"),
            count(5, 100, 100),
            // The limits changed.
            count(6, 100, 100),
            count(9, 50, 150),
            line(10, "response_item", json!({"type": "message", "content": "token_count"})),
            count(11, 50, 150),
            // As much as before, and it is another answer.
            count(15, 50, 200),
        ];
        let path = home.write("a", &text.concat());
        let mut codex = home.codex();
        assert_eq!(by_model(&today(&mut codex)), [("gpt-5.6-sol".to_owned(), 200)]);
        home.write("a", &(count(16, 50, 200) + &count(20, 7, 207)));
        let found = today(&mut codex);
        assert_eq!(total(&found), 207);
        let log = Log { session: "a".to_owned(), folder: Some("/src/app".to_owned()), path };
        assert!(found.replies().all(|reply| *reply.log == log));
    }

    #[test]
    fn each_turn_is_its_own_models() {
        let home = Home::new();
        let text =
            [model(1, "one"), count(5, 1, 1), count(9, 2, 3), model(20, "two"), count(25, 4, 7)];
        home.write("a", &text.concat());
        let mut codex = home.codex();
        let is = |one, two| [("one".to_owned(), one), ("two".to_owned(), two)];
        assert_eq!(by_model(&today(&mut codex)), is(3, 4));
        home.write("a", &(count(30, 8, 15) + &model(40, "one") + &count(45, 16, 31)));
        assert_eq!(by_model(&today(&mut codex)), is(19, 12));
    }

    /// A session that went on after Codex was updated.
    #[test]
    fn from_the_first_record_on_only_the_records_count() {
        let home = Home::new();
        let text = [
            meta(0, "a", None),
            model(1, "old"),
            count(5, 1, 1),
            count(9, 2, 3),
            model(20, "new"),
            record(25, "r1", Some("new"), 4),
            count(25, 4, 7),
            record(30, "r2", Some("other"), 8),
            count(30, 8, 15),
            count(31, 8, 15),
            record(35, "r3", None, 16),
            count(35, 16, 31),
        ];
        home.write("a", &text.concat());
        let mut codex = home.codex();
        let is = |new| [("new".to_owned(), new), ("old".to_owned(), 3), ("other".to_owned(), 8)];
        assert_eq!(by_model(&today(&mut codex)), is(20));
        home.write("a", &(count(36, 16, 31) + &record(40, "r4", None, 32) + &count(40, 32, 63)));
        assert_eq!(by_model(&today(&mut codex)), is(52));
    }

    /// What the parent used was used days ago. Its lines are written again when
    /// it is forked, all at once and with that day's date.
    #[test]
    fn a_fork_has_not_used_what_its_parent_did() {
        let home = Home::new();
        let copied: String = (1..=40).map(|n| count(1000 + n / 20, 10, n as u64 * 10)).collect();
        let text = [
            meta(1000, "b", Some("a")),
            meta(1000, "a", None),
            model(1000, "one"),
            record(1000, "parent", Some("one"), 10).replace("token_usage_record", "none"),
            copied,
            // The limits, with the parent's last numbers.
            count(1009, 10, 400),
            count(1012, 5, 405),
            count(1020, 6, 411),
        ];
        home.write("b", &text.concat());
        let mut codex = home.codex();
        let found = today(&mut codex);
        assert_eq!(total(&found), 11);
        assert!(found.replies().all(|reply| reply.log.session == "b"));
        // Its parent is there too, and the fork goes on with its total.
        home.write(
            "a",
            &[meta(0, "a", None), model(1, "one"), count(5, 10, 400), count(900, 3, 403)].concat(),
        );
        assert_eq!(total(&today(&mut codex)), 24);
    }

    #[test]
    fn a_session_that_is_there_twice_counts_once() {
        let home = Home::new();
        let id = "0199a1b2-0000-7000-8000-000000000001";
        let text = [meta(0, id, None), model(1, "one"), count(5, 1, 1), count(9, 2, 3)].concat();
        home.write(id, &text);
        // Taken back to an earlier point, and put into the archive.
        home.write(
            &format!("{id}_0199a1b2-0000-7000-8000-000000000002"),
            &(text.clone() + &count(20, 4, 7)),
        );
        home.put(&format!("archived_sessions/rollout-2026-10-15T09-00-00-{id}.jsonl"), &text);
        home.put("sessions/2026/10/15/notes.jsonl", &text);
        // Another one that said the same numbers.
        home.write("other", &[meta(0, "other", None), model(1, "one"), count(5, 1, 1)].concat());
        let mut codex = home.codex();
        assert!(codex.is_present());
        assert_eq!(total(&today(&mut codex)), 8);
        assert!(!Home::new().codex().is_present());
    }

    #[test]
    fn a_session_that_does_not_name_itself_has_its_files_name() {
        let session = |name: &str| session_in(Path::new(name));
        let id = "0199a1b2-0000-7000-8000-000000000001";
        assert_eq!(session(&format!("/x/rollout-2026-11-28T10-00-00-{id}.jsonl")), id);
        assert_eq!(session(&format!("/x/rollout-2026-11-28T10-00-00-{id}_{id}.jsonl")), id);
        assert_eq!(session("/x/rollout-ş.jsonl"), "rollout-ş");
        let home = Home::new();
        home.write(id, &(model(1, "one") + &count(5, 1, 1)));
        let mut codex = home.codex();
        let found = today(&mut codex);
        assert_eq!(found.replies().next().unwrap().log.session, id);
    }

    #[test]
    fn what_is_compressed_is_said_to_be_missing() {
        let home = Home::new();
        home.write("a", &(model(1, "one") + &count(5, 1, 1)));
        let name = "sessions/2026/10/15/rollout-2026-10-15T09-00-00";
        home.put(&format!("{name}-b.jsonl.zst"), "(");
        home.put(&format!("{name}-a.jsonl.zst"), "(");
        assert_eq!(today(&mut home.codex()).missing.count(Why::Compressed), 1);
    }

    fn limited(seconds: i64, limits: Value) -> String {
        line(
            seconds,
            "event_msg",
            json!({"type": "token_count", "info": null, "rate_limits": limits}),
        )
    }

    fn window(used: f64, minutes: u64) -> Value {
        json!({"used_percent": used, "window_minutes": minutes, "resets_at": 1_792_200_000})
    }

    fn quotas(home: &Home) -> Vec<Quota> {
        home.codex().quotas(now(), &NEVER)
    }

    fn read(quota: &Quota) -> Vec<(&str, String)> {
        quota.meters.iter().map(|meter| (meter.name.as_str(), meter.reading(now()))).collect()
    }

    #[test]
    fn a_window_is_what_its_length_says() {
        let home = Home::new();
        home.write("a", &(EVENT.to_owned() + "\n"));
        let quota = quotas(&home).remove(0);
        assert_eq!((quota.name.as_deref(), quota.plan.as_deref()), (None, Some("plus")));
        assert_eq!(quota.taken.at, time("2026-08-21T17:05:35.453Z"));
        let then = quota.taken.at;
        let all: Vec<_> = quota
            .meters
            .iter()
            .map(|it| (it.name.as_str(), it.reading(then), it.is_session))
            .collect();
        assert_eq!(all, [("5-hour", "4%".to_owned(), true), ("Weekly", "37%".to_owned(), false)]);
        assert!(quota.is_stale(now()), "both have begun anew since");
        let home = Home::new();
        home.write("a", &limited(0, json!({"primary": window(12.7, 10_080), "secondary": null})));
        assert_eq!(read(&quotas(&home)[0]), [("Weekly", "13%".to_owned())]);
        let names = [60, 300, 1440, 10_080, 43_200, 0].map(window_name);
        assert_eq!(names, ["Hourly", "5-hour", "Daily", "Weekly", "Monthly", "Limit"]);
    }

    #[test]
    fn the_newest_figures_count_and_not_those_of_the_newest_file() {
        let home = Home::new();
        let own = |used| json!({"limit_id": "codex", "primary": window(used, 300)});
        let set = |path: &Path, at: &str| {
            let file = OpenOptions::new().append(true).open(path).unwrap();
            file.set_modified(moment::on_disk(time(at))).unwrap();
        };
        let newer = home.write("a", &(limited(100, own(1.0)) + &limited(500, own(5.0))));
        // Written to later, and only the older figures are in it.
        let later = home.write("b", &(limited(200, own(2.0)) + &count(900, 1, 1)));
        let longest = home.write("c", &limited(50, own(9.0)));
        set(&newer, "2026-10-15T09:08:20Z");
        set(&later, "2026-10-15T09:15:00Z");
        set(&longest, "2026-10-14T09:15:00Z");
        let mut codex = home.codex();
        assert_eq!(read(&codex.quotas(now(), &NEVER)[0]), [("5-hour", "5%".to_owned())]);
        home.write("b", &limited(1000, own(7.0)));
        assert_eq!(read(&codex.quotas(now(), &NEVER)[0]), [("5-hour", "7%".to_owned())]);
    }

    #[test]
    fn a_limit_of_one_model_is_not_everybodys() {
        let home = Home::new();
        let spark =
            json!({"limit_id": "codex_spark", "limit_name": "Spark", "primary": window(80.0, 300)});
        let own = json!({"primary": window(10.0, 300), "plan_type": "pro"});
        home.write("a", &(limited(0, own.clone()) + &limited(10, spark)));
        let is_both = || {
            let quotas = quotas(&home);
            let all: Vec<_> =
                quotas.iter().map(|it| (it.name.as_deref(), it.meters[0].reading(now()))).collect();
            assert_eq!(all, [(None, "10%".to_owned()), (Some("Spark"), "80%".to_owned())]);
        };
        is_both();
        // Whichever was said last.
        home.write("a", &limited(20, own));
        is_both();

        // One without a name is everybody's, and a name hides nothing.
        let home = Home::new();
        let nameless = json!({"limit_id": "", "limit_name": "", "primary": window(10.0, 300)});
        let other = json!({"limit_id": "spa\u{202e}rk", "primary": window(80.0, 300)});
        home.write("a", &(limited(0, nameless) + &limited(10, other)));
        let names: Vec<_> = quotas(&home).into_iter().map(|quota| quota.name).collect();
        assert_eq!(names, [None, Some("spark".to_owned())]);
    }

    #[test]
    fn what_a_fork_has_of_its_parents_limits_is_no_news() {
        let home = Home::new();
        let own = |used| json!({"primary": window(used, 10_080)});
        home.write("a", &(meta(0, "a", None) + &limited(10, own(1.0)) + &limited(5000, own(8.0))));
        let fork = [meta(9000, "b", Some("a")), meta(9000, "a", None), limited(9001, own(1.0))];
        home.write("b", &fork.concat());
        let mut codex = home.codex();
        let quota = codex.quotas(now(), &NEVER).remove(0);
        assert_eq!(read(&quota), [("Weekly", "8%".to_owned())]);
        assert_eq!(quota.taken.at, time(&at(5000)));
        home.write("b", &limited(9060, own(9.0)));
        assert_eq!(read(&codex.quotas(now(), &NEVER)[0]), [("Weekly", "9%".to_owned())]);
    }

    #[test]
    fn who_pays_by_the_token_has_no_limits() {
        let home = Home::new();
        let text: String = (0..300).map(|n| count(n, 1, n as u64)).collect();
        home.write("a", &text);
        assert!(quotas(&home).is_empty());
        assert!(quotas(&Home::new()).is_empty());
    }

    #[test]
    fn older_ones_wrote_how_long_it_still_ran() {
        let home = Home::new();
        let window =
            json!({"used_percent": 50.0, "window_minutes": 300, "resets_in_seconds": 36_000});
        home.write("a", &limited(0, json!({"primary": window})));
        let meter = &quotas(&home)[0].meters[0];
        assert_eq!(meter.resets(now()), "resets in 1 h");
        assert_eq!(meter.reading(time("2026-10-15T19:00:00Z")), "—");
    }

    /// The clock was a day ahead when it was written: it isn't the newest for
    /// a day.
    #[test]
    fn figures_from_tomorrow_are_as_old_as_their_file() {
        let home = Home::new();
        let path = home.write("a", &limited(86_400, json!({"primary": window(50.0, 300)})));
        let file = OpenOptions::new().append(true).open(path).unwrap();
        file.set_modified(moment::on_disk(time("2026-10-15T16:00:00Z"))).unwrap();
        assert_eq!(quotas(&home)[0].taken.words(now()), "more than 2 h ago");
    }
}
