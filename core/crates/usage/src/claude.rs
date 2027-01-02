//! What Claude Code writes down: a transcript of each session, with what every
//! reply took, and in its state file the limits that it was last told of. These
//! are the account's, not only Claude Code's: what a person uses in the chat
//! and in the desktop app counts in them too.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read as _;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use jiff::{SignedDuration, Timestamp};
use memchr::memmem;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::json::{self, Number, or_default};
use crate::moment::{self, moment};
use crate::place;
use crate::places::ClaudeFolder;
use crate::quota::{Meter, Quota, Taken};
use crate::scan::{By, Format, Heads, Kind, Listed, Reader, Said, Spent, Stamp, Work, id};
use crate::spending::{Agent, Gathering, Log, Missing, Spending, Unread, Why};
use crate::tokens::Tokens;

/// Claude Code's folders, and what is known of them.
pub struct Claude {
    folders: Vec<ClaudeFolder>,
    reader: Reader<Transcript>,
    heads: Heads<Head>,
    states: HashMap<PathBuf, (Stamp, Option<Told>)>,
}

impl Claude {
    pub fn new(folders: Vec<ClaudeFolder>) -> Self {
        let heads = Heads::new(read_head, |head| head.folder.is_some());
        Self { folders, reader: Reader::new(), heads, states: HashMap::new() }
    }

    /// Whether there is anything of Claude Code's here.
    pub fn is_present(&self) -> bool {
        let mut folders = self.folders.iter();
        folders.any(|it| it.projects().is_dir() || it.states.iter().any(|state| state.is_file()))
    }

    /// Every reply since then. It takes as long as the disk does the first time:
    /// not for a thread that draws.
    pub fn spending(&mut self, since: Timestamp, now: Timestamp, cancel: &AtomicBool) -> Spending {
        let transcripts: Vec<(Listed, Whose)> =
            self.folders.iter().flat_map(|folder| transcripts(&folder.projects())).collect();
        self.heads.forget_all_but(transcripts.iter().map(|(file, _)| file));
        self.reader.forget_all_but(transcripts.iter().map(|(file, _)| file));
        self.read(transcripts, since, now, cancel)
    }

    /// Every reply of one session and of the agents that it started, by its log.
    /// `None`: there is no such log. The first time all of it is read, and after
    /// that where it has grown: not for a thread that draws.
    pub fn session(&mut self, log: &Path, now: Timestamp, cancel: &AtomicBool) -> Option<Spending> {
        let own = Listed::at(log.to_owned())?;
        let session = Whose::Session(log.file_stem()?.to_str()?.to_owned());
        let mut transcripts = vec![(own, session.clone())];
        // Older versions had an agent's beside it, among those of all others.
        let agents = log.with_extension("").join("subagents");
        below(&agents, 4, &mut |file| transcripts.push((file, session.clone())));
        Some(self.read(transcripts, Timestamp::UNIX_EPOCH, now, cancel))
    }

    /// Where a conversation in `folder` is written down.
    pub fn log_of(&self, session: &str, folder: &Path) -> Option<PathBuf> {
        if !is_conversation(session) {
            return None;
        }
        let name = format!("{session}.jsonl");
        let mut logs = self.projects_of(folder).map(|it| it.join(&name));
        logs.find(|it| it.is_file())
    }

    /// The logs of all conversations in `folder`, the one that was written to
    /// last first.
    pub fn newest_in(&self, folder: &Path) -> Vec<PathBuf> {
        let is_one = |path: &PathBuf| {
            let is_log = path.extension().is_some_and(|it| it == "jsonl");
            is_log && path.file_stem().and_then(|it| it.to_str()).is_some_and(is_conversation)
        };
        let logs = self.projects_of(folder).flat_map(|it| entries(&it).collect::<Vec<_>>());
        let mut logs: Vec<Listed> = logs.filter(is_one).filter_map(Listed::at).collect();
        logs.sort_by_key(|it| std::cmp::Reverse(it.modified()));
        logs.into_iter().map(|it| it.path).collect()
    }

    /// The conversation of the Claude Code that is process `pid` and began so many
    /// microseconds after 1970: it writes that down itself while it runs.
    pub fn conversation(&self, pid: u32, started: u64) -> Option<String> {
        /// More than that is no such file.
        const MOST: u64 = 256 << 10;
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Running {
            pid: u32,
            session_id: String,
            /// In milliseconds since 1970.
            started_at: Option<f64>,
        }
        self.folders.iter().find_map(|folder| {
            let file = File::open(folder.folder.join("sessions").join(format!("{pid}.json")));
            let mut text = Vec::new();
            file.ok()?.take(MOST).read_to_end(&mut text).ok()?;
            let it: Running = serde_json::from_slice(&text).ok()?;
            // One that began earlier had the same number. It is written once the
            // program has started, and the two clocks may differ a little.
            let is_older = it.started_at.is_some_and(|at| at + 5e3 < started as f64 / 1e3);
            (it.pid == pid && !is_older && is_conversation(&it.session_id)).then_some(it.session_id)
        })
    }

    /// Its folder of logs in each of Claude Code's: named after it, with a dash
    /// for all that is no letter and no digit.
    fn projects_of(&self, folder: &Path) -> impl Iterator<Item = PathBuf> {
        let folder = folder.to_string_lossy();
        // An end that some write and some don't.
        let folder = folder.strip_suffix(['/', '\\']).unwrap_or(&folder);
        let dashed = |it: char| if it.is_ascii_alphanumeric() { it } else { '-' };
        let name: String = folder.chars().map(dashed).collect();
        self.folders.iter().map(move |it| it.projects().join(&name))
    }

    fn read(
        &mut self,
        mut transcripts: Vec<(Listed, Whose)>,
        since: Timestamp,
        now: Timestamp,
        cancel: &AtomicBool,
    ) -> Spending {
        transcripts
            .sort_by(|(one, _), (other, _)| (one.made, &one.path).cmp(&(other.made, &other.path)));
        let whose: HashMap<&Path, &Whose> =
            transcripts.iter().map(|(file, whose)| (file.path.as_path(), whose)).collect();

        let mut found = Gathering::new(Agent::Claude, since, now);
        let files = transcripts.iter().map(|(file, _)| file);
        let since = moment::seconds(since);
        let left = self.reader.read_all(files, since, cancel, |file, known| {
            if known.replies().iter().all(|reply| reply.at < since) {
                return;
            }
            found.add(known.replies().iter().copied(), || {
                let head = self.heads.of(file);
                let session = match whose[file.path.as_path()] {
                    Whose::Session(name) => name.clone(),
                    Whose::ItSays(name) => head.session.clone().unwrap_or_else(|| name.clone()),
                };
                Log { session, folder: head.folder.clone(), path: file.path.clone() }
            });
        });
        let unread = |file: &&Listed| Unread {
            file: (*file).clone(),
            why: Why::Unreadable,
            session: match whose[file.path.as_path()] {
                Whose::Session(name) => Some(name.clone()),
                Whose::ItSays(_) => None,
            },
        };
        let logs = left.unreadable.iter().map(unread).collect();
        found.done(self.reader.models(), Missing { is_cancelled: left.is_cancelled, logs })
    }

    /// What is left, one for each account: the person's own first. Of one that
    /// is used in several folders the newest figures are the true ones.
    pub fn quotas(&mut self, now: Timestamp) -> Vec<Quota> {
        let mut told: Vec<Told> = Vec::new();
        for folder in &self.folders {
            for path in &folder.states {
                let Some(file) = Listed::at(path.clone()) else {
                    self.states.remove(path);
                    continue;
                };
                let known = self.states.get(path);
                if known.is_none_or(|(stamp, _)| *stamp != file.stamp)
                    && let Some(state) = read_state(path)
                {
                    let name = folder.folder.file_name().map(|name| name.to_string_lossy());
                    let written = file.modified().map(moment::at);
                    let told = state.told(name.unwrap_or_default().into(), written, now);
                    self.states.insert(path.clone(), (file.stamp, told));
                }
                // When it couldn't be read it was being written: what it said
                // before still holds, and it has its age.
                let Some((_, Some(this))) = self.states.get(path) else { continue };
                match told.iter_mut().find(|other| other.account == this.account) {
                    None => told.push(this.clone()),
                    Some(other) if other.quota.taken.at < this.quota.taken.at => {
                        other.quota = this.quota.clone();
                    }
                    Some(_) => {}
                }
            }
        }
        let named = |(place, told): (usize, Told)| Quota {
            name: (place > 0).then_some(told.folder),
            ..told.quota
        };
        told.into_iter().enumerate().map(named).collect()
    }

    pub fn work(&self) -> Work {
        self.reader.work
    }
}

/// Whether it is what Claude Code calls a session: it goes into a path.
fn is_conversation(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|it| it.is_ascii_hexdigit() || it == '-')
}

/// Which session a transcript belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Whose {
    Session(String),
    /// Older versions put an agent's beside the session's that started it, and
    /// only its lines say which that is.
    ItSays(String),
}

/// Every transcript in a folder of projects: the sessions of each project, those
/// that Claude Code set aside, and further down those of the agents that a
/// session started. What these took is written nowhere else.
fn transcripts(projects: &Path) -> Vec<(Listed, Whose)> {
    let mut found = Vec::new();
    for project in entries(projects) {
        for path in entries(&project) {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else { continue };
            if is_transcript(name) {
                let session = name.split('.').next().unwrap_or(name).to_owned();
                let is_agent = session.starts_with("agent-");
                let whose = if is_agent { Whose::ItSays } else { Whose::Session };
                let whose = whose(session);
                found.extend(Listed::at(path).map(|file| (file, whose)));
            } else if !name.contains('.') {
                let whose = Whose::Session(name.to_owned());
                below(&path.join("subagents"), 4, &mut |file| found.push((file, whose.clone())));
            }
        }
    }
    found
}

/// The conversations in those projects whose folder's name is wanted. Not what
/// their agents wrote, and nothing that Claude Code set aside.
pub(crate) fn conversations(projects: &Path, is_wanted: impl Fn(&str) -> bool) -> Vec<Listed> {
    let name = |path: &Path| path.file_name()?.to_str().map(str::to_owned);
    let is_conversation = |path: &PathBuf| {
        let session = name(path).and_then(|name| Some(name.strip_suffix(".jsonl")?.to_owned()));
        session.is_some_and(|it| !it.contains('.') && !it.starts_with("agent-"))
    };
    entries(projects)
        .filter(|project| name(project).is_some_and(|name| is_wanted(&name)))
        .flat_map(|project| entries(&project).collect::<Vec<_>>())
        .filter(is_conversation)
        .filter_map(Listed::at)
        .collect()
}

/// What the agents wrote that a conversation started.
pub(crate) fn started_by(conversation: &Path) -> Vec<Listed> {
    let mut found = Vec::new();
    below(&conversation.with_extension("").join("subagents"), 4, &mut |file| found.push(file));
    found
}

/// `<session>.jsonl`, and one set aside: `<session>.orphaned-….jsonl` or
/// `<session>.jsonl.superseded-…`.
fn is_transcript(name: &str) -> bool {
    name.ends_with(".jsonl") || name.contains(".jsonl.superseded-")
}

fn below(folder: &Path, depth: usize, found: &mut impl FnMut(Listed)) {
    for path in entries(folder) {
        let name = path.file_name().and_then(|name| name.to_str());
        if name.is_some_and(is_transcript) {
            Listed::at(path).into_iter().for_each(&mut *found);
        } else if depth > 1 && path.extension().is_none() {
            below(&path, depth - 1, found);
        }
    }
}

/// What is in a folder; nothing when it isn't one.
fn entries(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder).into_iter().flatten().filter_map(|entry| Some(entry.ok()?.path()))
}

/// What the first lines of a transcript say of it.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Head {
    #[serde(rename = "cwd", default, deserialize_with = "or_default")]
    pub folder: Option<String>,
    #[serde(rename = "sessionId", default, deserialize_with = "or_default")]
    session: Option<String>,
}

/// So much of a transcript is read for it. What was sent to the model may stand
/// before the first line that names the folder.
const HEAD: u64 = 8 << 20;

pub(crate) fn read_head(path: &Path) -> Head {
    let mut found = Head::default();
    let Ok(file) = File::open(path) else { return found };
    // What was read before an error is as good.
    let _ = crate::lines::forwards(file, HEAD, |line| {
        if memmem::find(line, br#""cwd""#).is_some()
            && let Some(head) = json::object::<Head>(line)
            && head.folder.as_deref().is_some_and(place::is_whole)
        {
            found = head;
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    });
    found
}

/// A line of a transcript.
enum Transcript {}

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    timestamp: String,
    #[serde(default, deserialize_with = "or_default")]
    message: Message,
}

#[derive(Deserialize, Default)]
struct Message {
    #[serde(default, deserialize_with = "or_default")]
    id: String,
    #[serde(default, deserialize_with = "or_default")]
    model: String,
    #[serde(default, deserialize_with = "or_default")]
    usage: Usage,
}

#[derive(Deserialize, Default)]
pub(crate) struct Usage {
    #[serde(default)]
    input_tokens: Number,
    #[serde(default)]
    output_tokens: Number,
    #[serde(default)]
    cache_read_input_tokens: Number,
    #[serde(default)]
    cache_creation_input_tokens: Number,
    #[serde(default, deserialize_with = "or_default")]
    cache_creation: Creation,
}

#[derive(Deserialize, Default)]
struct Creation {
    #[serde(default)]
    ephemeral_5m_input_tokens: Number,
    #[serde(default)]
    ephemeral_1h_input_tokens: Number,
}

impl Usage {
    /// What was read from a cache is not in the input here.
    pub(crate) fn tokens(&self) -> Tokens {
        let hour = self.cache_creation.ephemeral_1h_input_tokens.count();
        let minutes = self.cache_creation.ephemeral_5m_input_tokens.count();
        // Older transcripts have only the sum. It counts as the cheaper one.
        let rest = self.cache_creation_input_tokens.count().saturating_sub(hour);
        Tokens {
            input: self.input_tokens.count(),
            output: self.output_tokens.count(),
            cache_read: self.cache_read_input_tokens.count(),
            cache_write_5m: minutes.max(rest),
            cache_write_1h: hour,
        }
    }
}

impl Format for Transcript {
    fn said(line: &[u8]) -> Option<Said> {
        // Of a tool's answer, however long it is, nothing more is looked at.
        memmem::find(line, br#""usage""#)?;
        memmem::find(line, br#""assistant""#)?;
        let line: Line = json::object(line)?;
        let tokens = line.message.usage.tokens();
        if line.kind != "assistant" || tokens.total() == 0 {
            return None;
        }
        let at = moment::seconds(moment(&line.timestamp)?);
        let Message { id: name, model, .. } = line.message;
        let is_nobody = model.is_empty() || model.starts_with('<');
        Some(Said::Spent(Spent {
            id: if name.is_empty() {
                id((&line.timestamp, &model, tokens.total()))
            } else {
                id(name)
            },
            at,
            kind: Kind::Reply,
            // "<synthetic>": it talks to itself.
            model: if is_nobody { By::Nobody } else { By::Model(model) },
            tokens,
        }))
    }
}

/// What a state file said.
#[derive(Debug, Clone)]
struct Told {
    /// Which account it is of. Nothing is done with it but to compare it.
    account: u64,
    folder: String,
    quota: Quota,
}

#[derive(Deserialize)]
struct State {
    #[serde(rename = "cachedUsageUtilization", default)]
    cached: Value,
    #[serde(rename = "oauthAccount", default)]
    account: Value,
}

/// `None`: it is being written, or can't be read.
fn read_state(path: &Path) -> Option<State> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

impl State {
    /// `None`: it says nothing of limits. Someone who pays by the token has none.
    fn told(self, folder: String, written: Option<Timestamp>, now: Timestamp) -> Option<Told> {
        let taken = Taken::of(moment::given(&self.cached["fetchedAtMs"]), written, now);
        let meters = windows(self.cached["utilization"].as_object()?, taken);
        if meters.is_empty() {
            return None;
        }
        let part = |name: &str| self.account[name].as_str().unwrap_or_default().to_owned();
        let account = id((part("accountUuid"), part("organizationUuid")));
        Some(Told { account, folder, quota: Quota { name: None, plan: None, taken, meters } })
    }
}

/// The windows in an answer. Its shape moves: there is a list of limits now,
/// and beside it a long tail of windows with code names, most of them `null` and
/// one of them a real allowance. So it is the list when there is one, and else
/// all that has a percentage: a list of names would go out of date unnoticed.
fn windows(answer: &Map<String, Value>, taken: Taken) -> Vec<Meter> {
    let meter = |kind: &str, name: String, percent: &Value, window: &Value| {
        let money = |names: [&str; 2]| names.iter().find_map(|name| window[*name].as_f64());
        let length = length(kind).map(SignedDuration::from_hours);
        let resets = moment::given(&window["resets_at"]);
        let meter = Meter::new(name, percent.as_f64()?, resets, length, taken).with_money(
            money(["used_dollars", "used_credits"]),
            money(["limit_dollars", "monthly_limit"]),
        );
        Some(meter.of_session(is_session(kind)))
    };
    let limits = answer.get("limits").and_then(Value::as_array).into_iter().flatten();
    let listed: Vec<Meter> = limits
        .filter_map(|limit| {
            let kind = limit["kind"].as_str().or(limit["group"].as_str()).unwrap_or("limit");
            // `is_active` marks the one that bites, not those that there are.
            let percent =
                if limit["percent"].is_null() { &limit["utilization"] } else { &limit["percent"] };
            let name = match limit["scope"]["model"]["display_name"].as_str() {
                Some(model) => format!("{} ({model})", label(kind)),
                None => label(kind),
            };
            meter(kind, name, percent, limit)
        })
        .collect();
    if !listed.is_empty() {
        return listed;
    }
    let mut named: Vec<(u8, Meter)> = answer
        .iter()
        .filter(|(_, window)| window["is_enabled"].as_bool() != Some(false))
        .filter_map(|(key, window)| {
            Some((order(key), meter(key, label(key), &window["utilization"], window)?))
        })
        .collect();
    named.sort_by(|(one, a), (other, b)| (one, &a.name).cmp(&(other, &b.name)));
    named.into_iter().map(|(_, meter)| meter).collect()
}

/// Those that everybody has come first, in the order in which they bite.
fn order(key: &str) -> u8 {
    match key {
        "five_hour" => 0,
        "seven_day" => 1,
        "seven_day_opus" | "seven_day_sonnet" => 2,
        "extra_usage" => 4,
        _ => 3,
    }
}

fn is_session(kind: &str) -> bool {
    matches!(kind, "session" | "five_hour" | "five_hour_limit")
}

/// In hours, where the name says it.
fn length(kind: &str) -> Option<i64> {
    let is_week = kind.starts_with("weekly") || kind.starts_with("seven_day");
    if is_session(kind) { Some(5) } else { is_week.then_some(7 * 24) }
}

/// The words of Claude Code's own `/usage`, so that both can be read side by
/// side.
fn label(key: &str) -> String {
    let words = match key {
        "five_hour" | "five_hour_limit" | "session" => "Session",
        "seven_day" | "weekly_limit" | "weekly_all" | "weekly" => "Week (all models)",
        "weekly_scoped" => "Week",
        "seven_day_opus" => "Week (Opus)",
        "seven_day_sonnet" => "Week (Sonnet)",
        "extra_usage" => "Extra usage",
        // A code name that nobody outside can read is still a real allowance.
        _ => return key.split('_').map(capital).collect::<Vec<_>>().join(" "),
    };
    words.to_owned()
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect()
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::io::Write;

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::places::Places;

    static NEVER: AtomicBool = AtomicBool::new(false);

    fn time(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn now() -> Timestamp {
        time("2026-10-15T18:00:00Z")
    }

    fn reply(id: &str, at: &str, input: u64, output: u64) -> String {
        let usage = json!({"input_tokens": input, "output_tokens": output});
        let message = json!({"id": id, "model": "claude-opus-5", "usage": usage});
        json!({"type": "assistant", "timestamp": at, "message": message}).to_string() + "\n"
    }

    /// A home folder that the test makes. Never the person's.
    struct Home(TempDir);

    impl Home {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }

        fn write(&self, path: &str, text: &str) -> PathBuf {
            let path = self.0.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut file = OpenOptions::new().append(true).create(true).open(&path).unwrap();
            file.write_all(text.as_bytes()).unwrap();
            path
        }

        fn claude(&self) -> Claude {
            Claude::new(Places::find(self.0.path(), |_| None).claude)
        }
    }

    fn today(claude: &mut Claude) -> Spending {
        claude.spending(time("2026-10-15T00:00:00Z"), now(), &NEVER)
    }

    fn sessions(spending: &Spending) -> Vec<(&str, Option<&str>, u64)> {
        let mut all: Vec<_> = spending
            .replies()
            .map(|it| (it.log.session.as_str(), it.log.folder.as_deref(), it.tokens.total()))
            .collect();
        all.sort();
        all
    }

    fn spent(line: &str) -> Option<Spent> {
        match Transcript::said(line.as_bytes()) {
            Some(Said::Spent(spent)) => Some(spent),
            _ => None,
        }
    }

    #[test]
    fn a_reply_with_what_it_wrote_into_each_cache() {
        let line = r#"{"type":"assistant","timestamp":"2026-10-15T14:23:45.123Z","message":{"id":"msg_1","model":"claude-opus-5","usage":{"input_tokens":2,"cache_creation_input_tokens":20455,"cache_read_input_tokens":30344,"output_tokens":514,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":20455}}}}"#;
        let found = spent(line).unwrap();
        assert_eq!(found.id, id("msg_1".to_owned()));
        assert_eq!(found.at, 1_792_074_225);
        assert_eq!(found.model, By::Model("claude-opus-5".to_owned()));
        let tokens = Tokens {
            input: 2,
            output: 514,
            cache_read: 30344,
            cache_write_5m: 0,
            cache_write_1h: 20455,
        };
        assert_eq!(found.tokens, tokens);
        // Older ones have the sum only, newer ones may have a field that is null.
        let written = |usage: Value| {
            let message = json!({"id": "m", "model": "a", "usage": usage});
            let line = json!({"type": "assistant", "timestamp": "2026-10-15T14:23:45Z", "message": message});
            let tokens = spent(&line.to_string()).unwrap().tokens;
            (tokens.cache_write_5m, tokens.cache_write_1h)
        };
        assert_eq!(
            written(json!({"cache_creation_input_tokens": 7, "cache_creation": null})),
            (7, 0)
        );
        assert_eq!(written(json!({"cache_creation_input_tokens": 7.0})), (7, 0));
        let both = json!({"ephemeral_5m_input_tokens": 3, "ephemeral_1h_input_tokens": 4});
        assert_eq!(
            written(json!({"cache_creation_input_tokens": 7, "cache_creation": both})),
            (3, 4)
        );
        assert_eq!(written(json!({"cache_creation": both})), (3, 4));
    }

    #[test]
    fn what_is_no_reply_is_not_counted() {
        let synthetic = r#"{"type":"assistant","timestamp":"2026-10-15T14:23:45.123Z","message":{"id":"m","model":"<synthetic>","usage":{"input_tokens":1,"output_tokens":1}}}"#;
        assert_eq!(spent(synthetic).unwrap().model, By::Nobody);
        assert_eq!(spent(&synthetic.replace(":1", ":0")), None, "an error that cost nothing");
        // A tool that ran an agent answers with what that took: it is in the
        // agent's own transcript.
        let answer = r#"{"type":"user","timestamp":"2026-10-15T14:23:45.123Z","message":{"role":"user","content":"\"assistant\""},"toolUseResult":{"type":"assistant","message":{"usage":{"input_tokens":5}},"usage":{"input_tokens":5}}}"#;
        assert_eq!(spent(answer), None);
        let progress = r#"{"type":"progress","timestamp":"2026-10-15T14:23:45.123Z","data":{"message":{"type":"assistant","message":{"id":"x","model":"claude-opus-5","usage":{"input_tokens":5}}}}}"#;
        assert_eq!(spent(progress), None);
        assert_eq!(spent(r#"{"type":"assistant","message":{"usage":{"input_tokens":5}}}"#), None);
    }

    /// For a tab: its session alone, whenever it began, and read once.
    #[test]
    fn one_session_by_its_log() {
        let home = Home::new();
        let projects = ".claude/projects/-src-my-app";
        let old = reply("a", "2025-01-01T09:00:00Z", 1, 2);
        let log = home.write(&format!("{projects}/a1.jsonl"), &old);
        let agent = format!("{projects}/a1/subagents/agent-1.jsonl");
        home.write(&agent, &reply("b", "2026-10-15T09:00:00Z", 10, 0));
        home.write(&format!("{projects}/b2.jsonl"), &reply("c", "2026-10-15T09:00:00Z", 100, 0));
        let mut claude = home.claude();
        let mut session = |home: &Home, more: &str| {
            home.write(&format!("{projects}/a1.jsonl"), more);
            let found = claude.session(&log, now(), &NEVER).unwrap();
            let models: Vec<_> = found.replies().map(|it| it.model.unwrap().to_owned()).collect();
            assert!(models.iter().all(|it| it == "claude-opus-5"), "{models:?}");
            (found.replies().len(), found.tokens().total(), claude.work())
        };
        let (replies, tokens, first) = session(&home, "");
        assert_eq!((replies, tokens), (2, 13));
        // Nothing new: nothing is read.
        assert_eq!(session(&home, ""), (2, 13, first));
        let (replies, tokens, _) = session(&home, &reply("d", "2026-10-15T10:00:00Z", 1000, 0));
        assert_eq!((replies, tokens), (3, 1013));
        assert!(claude.session(&log.with_file_name("c3.jsonl"), now(), &NEVER).is_none());
        // One of them after the other forgets neither.
        let other = log.with_file_name("b2.jsonl");
        claude.session(&other, now(), &NEVER).unwrap();
        let before = claude.work();
        claude.session(&log, now(), &NEVER).unwrap();
        claude.session(&other, now(), &NEVER).unwrap();
        assert_eq!(claude.work(), before);
    }

    #[test]
    fn whose_conversation_it_is_and_where_its_log_is() {
        let home = Home::new();
        let (first, second) = ("0b1c-1", "0b1c-2");
        let log = |id| format!(".claude/projects/-src-my-app/{id}.jsonl");
        let one = home.write(&log(first), "{}\n");
        let two = home.write(&log(second), "{}\n");
        home.write(".claude/projects/-src-my-app/notes.jsonl", "{}\n");
        let old = moment::on_disk(time("2026-10-14T09:00:00Z"));
        File::options().append(true).open(&one).unwrap().set_modified(old).unwrap();
        let claude = home.claude();
        for folder in ["/src/my app", "/src/my.app/"] {
            assert_eq!(claude.newest_in(Path::new(folder)), [two.clone(), one.clone()], "{folder}");
            assert_eq!(claude.log_of(first, Path::new(folder)), Some(one.clone()));
        }
        assert!(claude.newest_in(Path::new("/src/my")).is_empty());
        assert_eq!(claude.log_of("0b1c-3", Path::new("/src/my app")), None);
        // It goes into a path, whoever wrote it.
        assert_eq!(claude.log_of("../-src-my-app/0b1c-1", Path::new("/src/my app")), None);

        const AT: u64 = 1_792_000_000_000;
        let runs = |pid: u32, says: Value| {
            home.write(&format!(".claude/sessions/{pid}.json"), &says.to_string());
        };
        runs(70, json!({"pid": 70, "sessionId": first, "startedAt": AT, "cwd": "/src/my app"}));
        runs(71, json!({"pid": 72, "sessionId": first, "startedAt": AT}));
        runs(73, json!({"pid": 73, "sessionId": "../x", "startedAt": AT}));
        runs(74, json!({"pid": 74, "sessionId": second}));
        let at = |pid, seconds: i64| {
            claude.conversation(pid, (AT * 1000).saturating_add_signed(seconds * 1_000_000))
        };
        assert_eq!(at(70, -2), Some(first.into()), "it writes that as it is up");
        assert_eq!(at(70, 3), Some(first.into()));
        assert_eq!(at(70, 60), None, "that was another process");
        assert_eq!([at(71, 0), at(73, 0), at(75, 0)], [None, None, None]);
        assert_eq!(at(74, 0), Some(second.into()), "an older version says no time");
    }

    #[test]
    fn every_session_and_the_agents_that_it_started() {
        let home = Home::new();
        let projects = ".claude/projects/-src-app";
        let first = r#"{"type":"user","cwd":"/src/\u0131\/app","sessionId":"one"}"#;
        let main = format!(
            "{}\n{first}\n{}",
            json!({"type": "summary"}),
            reply("a", "2026-10-15T09:00:00Z", 1, 0)
        );
        home.write(&format!("{projects}/one.jsonl"), &main);
        let agent = |id| format!("{first}\n{}", reply(id, "2026-10-15T09:01:00Z", 10, 0));
        home.write(&format!("{projects}/one/subagents/agent-1.jsonl"), &agent("b"));
        home.write(&format!("{projects}/one/subagents/workflows/w1/agent-2.jsonl"), &agent("c"));
        home.write(&format!("{projects}/agent-3.jsonl"), &agent("d"));
        home.write(&format!("{projects}/one/tool-results/x.jsonl"), &agent("no"));
        home.write(&format!("{projects}/memory/MEMORY.md"), "usage");
        home.write(
            ".claude-work/projects/C--src/two.jsonl",
            &format!(
                "{}\n{}",
                json!({"cwd": "C:\\src", "type": "user"}),
                reply("e", "2026-10-15T09:02:00Z", 5, 0)
            ),
        );
        home.write(
            ".claude/projects/-other/three.jsonl",
            &reply("f", "2026-10-15T09:03:00Z", 7, 0),
        );
        let mut claude = home.claude();
        assert!(claude.is_present());
        let found = today(&mut claude);
        let app = Some("/src/ı/app");
        assert_eq!(
            sessions(&found),
            [
                ("one", app, 1),
                ("one", app, 10),
                ("one", app, 10),
                ("one", app, 10),
                ("three", None, 7),
                ("two", Some("C:\\src"), 5),
            ]
        );
        assert_eq!(found.missing, Missing::default());
        assert!(found.replies().all(|reply| reply.model == Some("claude-opus-5")));
        // The head says it later than its first reply.
        home.write(
            ".claude/projects/-other/three.jsonl",
            "{\"type\":\"user\",\"cwd\":\"/other\"}\n",
        );
        assert_eq!(sessions(&today(&mut claude))[4], ("three", Some("/other"), 7));
        assert!(!Home::new().claude().is_present());
    }

    /// A session that was forked begins with its parent's lines, and one that
    /// was set aside is there twice.
    #[test]
    fn a_reply_that_is_in_two_transcripts_counts_once() {
        let home = Home::new();
        let old =
            [reply("a", "2026-10-15T09:00:00Z", 1, 0), reply("b", "2026-10-15T09:01:00Z", 2, 0)];
        let path = home.write(".claude/projects/-p/one.jsonl", &old.concat());
        // The disk may say the time of making in steps: this one is older.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let fork = old.concat() + &reply("c", "2026-10-15T10:00:00Z", 4, 0);
        home.write(".claude/projects/-p/a-fork.jsonl", &fork);
        home.write(".claude/projects/-p/one.jsonl.superseded-1760", &old.concat());
        home.write(
            ".claude/projects/-p/one.orphaned-1760-x.jsonl",
            &reply("d", "2026-10-15T09:00:30Z", 8, 0),
        );
        let mut claude = home.claude();
        let expected = [("a-fork", None, 4), ("one", None, 1), ("one", None, 2), ("one", None, 8)];
        assert_eq!(sessions(&today(&mut claude)), expected);
        // The parent is gone: what the fork has of it still was used.
        fs::remove_file(path).unwrap();
        fs::remove_file(home.0.path().join(".claude/projects/-p/one.jsonl.superseded-1760"))
            .unwrap();
        assert_eq!(today(&mut claude).tokens().total(), 15);
    }

    /// Its parts are a line each, and another agent's may stand between them.
    #[test]
    fn a_reply_belongs_to_the_day_it_began_on() {
        let home = Home::new();
        let text = [
            reply("a", "2026-10-14T23:59:59Z", 1, 0),
            reply("b", "2026-10-15T00:00:00Z", 2, 0),
            reply("a", "2026-10-15T00:00:01Z", 1, 4),
        ];
        home.write(".claude/projects/-p/one.jsonl", &text.concat());
        assert_eq!(today(&mut home.claude()).tokens().total(), 2);
        let found = home.claude().spending(time("2026-10-14T00:00:00Z"), now(), &NEVER);
        assert_eq!(found.tokens().total(), 7, "and is as large as its last part says");
    }

    #[test]
    fn a_reply_of_tomorrow_was_used_today() {
        let home = Home::new();
        home.write(
            ".claude/projects/-p/one.jsonl",
            &[
                reply("a", "2026-10-14T23:59:59Z", 1, 0),
                reply("b", "2026-10-15T03:00:00+03:00", 2, 0),
                reply("c", "2026-10-16T09:00:00Z", 4, 0),
            ]
            .concat(),
        );
        let mut claude = home.claude();
        let found = today(&mut claude);
        assert_eq!(found.tokens().total(), 6);
        assert!(found.replies().all(|reply| reply.at <= now()));
    }

    #[test]
    fn a_transcript_that_was_not_written_to_since_is_not_opened() {
        let home = Home::new();
        let path =
            home.write(".claude/projects/-p/one.jsonl", &reply("a", "2026-10-15T09:00:00Z", 1, 0));
        let set = |at: Timestamp| {
            let file = OpenOptions::new().append(true).open(&path).unwrap();
            file.set_modified(moment::on_disk(at)).unwrap();
        };
        let mut claude = home.claude();
        set(time("2026-10-13T12:00:00Z"));
        assert_eq!(today(&mut claude).replies().len(), 0);
        assert_eq!(claude.work().files, 0);
        // The disk's clock is a little behind the one that wrote the lines.
        set(time("2026-10-14T23:30:00Z"));
        assert_eq!(today(&mut claude).replies().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn one_that_can_not_be_read_is_said_to_be_missing() {
        use std::os::unix::fs::PermissionsExt;
        let home = Home::new();
        let path =
            home.write(".claude/projects/-p/one.jsonl", &reply("a", "2026-10-15T09:00:00Z", 1, 0));
        home.write(".claude/projects/-p/two.jsonl", &reply("b", "2026-10-15T09:00:00Z", 2, 0));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o0)).unwrap();
        if File::open(&path).is_ok() {
            return; // Nothing is closed to this user.
        }
        let mut claude = home.claude();
        let found = today(&mut claude);
        assert_eq!(found.tokens().total(), 2);
        let [unread] = found.missing.logs.as_slice() else { panic!("{:?}", found.missing) };
        assert_eq!((unread.path(), unread.why), (path.as_path(), Why::Unreadable));
        assert_eq!(unread.session.as_deref(), Some("one"));
        let stopped = AtomicBool::new(true);
        let home = Home::new();
        home.write(".claude/projects/-p/two.jsonl", &reply("b", "2026-10-15T09:00:00Z", 2, 0));
        let found = home.claude().spending(time("2026-10-15T00:00:00Z"), now(), &stopped);
        assert!(found.missing.is_cancelled);
    }

    fn answer() -> Value {
        json!({
            "five_hour": {"utilization": 90.0, "resets_at": "2026-10-15T21:10:00.812478+00:00"},
            "seven_day": {"utilization": 28, "resets_at": "2026-10-22T02:00:00.812532+00:00"},
            "seven_day_opus": null,
            "iguana_necktie": {"utilization": 12.0, "resets_at": "2026-11-05T07:59:00+00:00", "limit_dollars": 250.0, "used_dollars": 30.0},
            "extra_usage": {"is_enabled": false, "utilization": 4.0},
        })
    }

    fn state(answer: Value, at: Timestamp) -> String {
        let cached = json!({"fetchedAtMs": at.as_millisecond(), "utilization": answer});
        json!({"numStartups": 5, "cachedUsageUtilization": cached}).to_string()
    }

    fn read(quota: &Quota) -> Vec<(&str, String)> {
        quota.meters.iter().map(|meter| (meter.name.as_str(), meter.reading(now()))).collect()
    }

    #[test]
    fn the_windows_that_everybody_has_come_first_and_the_odd_ones_are_kept() {
        let home = Home::new();
        home.write(".claude.json", &state(answer(), time("2026-10-15T17:40:00Z")));
        let quotas = home.claude().quotas(now());
        let [quota] = quotas.as_slice() else { panic!("{quotas:?}") };
        let percent = |text: &str| text.to_owned();
        assert_eq!(
            read(quota),
            [
                ("Session", percent("90%")),
                ("Week (all models)", percent("28%")),
                ("Iguana Necktie", percent("12%")),
            ]
        );
        assert_eq!(quota.name, None);
        assert_eq!(quota.taken.words(now()), "20 min ago");
        assert_eq!(quota.gauge(now()).unwrap().name, "Session");
        let crate::quota::State::Used { money, resets, .. } = quota.meters[2].state(now()) else {
            panic!()
        };
        assert_eq!(money, Some(crate::quota::Money { used: Some(30.0), limit: Some(250.0) }));
        assert_eq!(resets, Some(time("2026-11-05T07:59:00Z")));
        // The session of ten hours later is another one.
        let later = time("2026-10-16T04:00:00Z");
        assert_eq!(quota.meters[0].reading(later), "—");
        assert_eq!(quota.gauge(later).unwrap().name, "Week (all models)");
    }

    #[test]
    fn a_list_of_limits_is_the_truth_and_all_of_it_is_shown() {
        let mut answer = answer();
        answer["limits"] = json!([
            {"kind": "session", "group": "session", "percent": 90.0, "resets_at": "2026-10-15T21:10:00.812478+00:00", "is_active": true},
            {"kind": "weekly_all", "group": "weekly", "percent": 28.0, "resets_at": "2026-10-22T02:00:00Z", "is_active": false},
            {"kind": "weekly_scoped", "group": "weekly", "percent": 0.0, "resets_at": null, "is_active": false, "scope": {"model": {"id": null, "display_name": "Fable"}}},
        ]);
        let taken = Taken { at: now(), or_before: false };
        let names = |answer: &Value| -> Vec<String> {
            windows(answer.as_object().unwrap(), taken)
                .into_iter()
                .map(|meter| meter.name)
                .collect()
        };
        assert_eq!(names(&answer), ["Session", "Week (all models)", "Week (Fable)"]);
        answer["limits"] = json!([]);
        assert_eq!(names(&answer), ["Session", "Week (all models)", "Iguana Necktie"]);
    }

    #[test]
    fn the_newest_figures_of_an_account_are_the_true_ones() {
        let home = Home::new();
        let session = |percent: u32| json!({"five_hour": {"utilization": percent}});
        home.write(".claude.json", &state(session(1), time("2026-10-15T12:00:00Z")));
        home.write(".claude/.claude.json", &state(session(2), time("2026-10-15T16:00:00Z")));
        home.write(".claude-b/.claude.json", &state(session(3), time("2026-10-15T14:00:00Z")));
        home.write(".claude-b/projects/x", "");
        let quotas = home.claude().quotas(now());
        assert_eq!(quotas.len(), 1);
        assert_eq!(quotas[0].meters[0].reading(now()), "2%");
        // Another person's, or the same one's at work.
        let mut other: Value =
            serde_json::from_str(&state(session(70), time("2026-10-15T17:00:00Z"))).unwrap();
        other["oauthAccount"] =
            json!({"accountUuid": "made-up", "emailAddress": "nobody@example.com"});
        home.write(".claude-work/.claude.json", &other.to_string());
        home.write(".claude-work/projects/x", "");
        let quotas = home.claude().quotas(now());
        let all: Vec<_> =
            quotas.iter().map(|it| (it.name.as_deref(), it.meters[0].reading(now()))).collect();
        assert_eq!(all, [(None, "2%".to_owned()), (Some(".claude-work"), "70%".to_owned())]);
    }

    /// Claude Code writes the whole file again while it runs.
    #[test]
    fn a_state_that_is_being_written_says_what_it_said_before() {
        let home = Home::new();
        let whole = state(answer(), time("2026-10-15T17:40:00Z"));
        let path = home.write(".claude.json", &whole);
        let mut claude = home.claude();
        assert_eq!(claude.quotas(now()).len(), 1);
        for cut in [0, 1, whole.len() / 2, whole.len() - 1] {
            fs::write(&path, &whole[..cut]).unwrap();
            assert_eq!(claude.quotas(now()).len(), 1, "{cut}");
        }
        // Whole, and without limits: signed out, or paying by the token.
        fs::write(&path, r#"{"numStartups":6}"#).unwrap();
        assert!(claude.quotas(now()).is_empty());
        fs::write(&path, &whole).unwrap();
        assert_eq!(claude.quotas(now()).len(), 1);
        fs::remove_file(&path).unwrap();
        assert!(claude.quotas(now()).is_empty());
    }

    #[test]
    fn figures_without_a_time_are_as_old_as_their_file_or_older() {
        let home = Home::new();
        let path = home.write(
            ".claude.json",
            &json!({"cachedUsageUtilization": {"utilization": answer()}}).to_string(),
        );
        let file = OpenOptions::new().append(true).open(path).unwrap();
        file.set_modified(moment::on_disk(time("2026-10-15T10:00:00Z"))).unwrap();
        let quota = home.claude().quotas(now()).remove(0);
        assert_eq!(quota.taken.words(now()), "more than 8 h ago");
    }
}
