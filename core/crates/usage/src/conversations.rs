//! The conversations that Claude Code and Codex have kept, of some folders: what
//! can be picked up again there.
//!
//! Which folder a conversation is of says its log's beginning, where the agent was
//! started: it has to be started there again to find it. What it is called and what
//! was asked last stand at the end. So of each log a little is read, and the next
//! time only what is new.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use jiff::Timestamp;

use crate::claude;
use crate::codex;
use crate::doing::{Sessions, first_request, shown};
use crate::moment;
use crate::place;
use crate::places::Places;
use crate::scan::{Heads, Listed, Stamp};
use crate::spending::Agent;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    pub agent: Agent,
    /// By which the agent goes on with it.
    pub id: String,
    /// Where it was started, as the log has it: no words for a screen.
    pub folder: String,
    /// What the person calls it, else what the agent does.
    pub title: Option<String>,
    /// What was asked last. Where that is too far up, what was asked first. Neither
    /// this nor a title: nobody could say what is in it.
    pub request: Option<String>,
    /// When somebody wrote to it last.
    pub updated: Timestamp,
    pub log: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    /// The newest first.
    pub conversations: Vec<Conversation>,
    /// There are older ones.
    pub has_more: bool,
    /// It was told to stop: there may be any.
    pub is_cancelled: bool,
}

/// The agents' folders, and what is known of the logs in them.
pub struct Conversations {
    places: Places,
    claude: Heads<claude::Head>,
    codex: Heads<codex::Head>,
    names: HashMap<PathBuf, (Stamp, HashMap<String, String>)>,
    ends: Sessions,
    /// What was asked first, in logs where nothing else was found.
    beginnings: HashMap<PathBuf, Option<String>>,
}

impl Conversations {
    pub fn new(places: Places) -> Self {
        Self {
            places,
            claude: Heads::new(claude::read_head, |head| head.folder.is_some()),
            codex: Heads::new(codex::read_head, |head| head.folder.is_some()),
            names: HashMap::new(),
            ends: Sessions::by_name(),
            beginnings: HashMap::new(),
        }
    }

    /// The `most` newest that were started in one of `folders` or below it. It asks
    /// the disk: not for a thread that draws.
    pub fn list(&mut self, folders: &[String], most: usize, cancel: &AtomicBool) -> Found {
        let folders = with_links_followed(folders);
        let logs = self.logs(&folders);
        self.claude.forget_all_but(logs.iter().map(|(_, log)| log));
        self.codex.forget_all_but(logs.iter().map(|(_, log)| log));
        self.read_names();

        let mut found = Found::default();
        let mut seen = HashSet::new();
        for (agent, log) in &logs {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let Some((id, folder)) = self.whose(*agent, log) else { continue };
            if !folders.iter().any(|it| place::is_in(&folder, it)) || seen.contains(&id) {
                continue;
            }
            // One more than was asked for says that there is one more.
            let Some(conversation) = self.read(*agent, log, &id, folder, cancel) else { continue };
            if found.conversations.len() == most {
                found.has_more = true;
                break;
            }
            seen.insert(id);
            found.conversations.push(conversation);
        }
        found.is_cancelled = cancel.load(Ordering::Relaxed);
        let there: HashSet<&Path> = logs.iter().map(|(_, log)| log.path.as_path()).collect();
        self.ends.forget_all_but(there.iter().copied());
        self.beginnings.retain(|log, _| there.contains(log.as_path()));
        found
    }

    /// So many bytes of the logs' ends were read in all.
    pub fn bytes(&self) -> u64 {
        self.ends.bytes()
    }

    /// Those that may be of `folders`, the newest first.
    fn logs(&self, folders: &[String]) -> Vec<(Agent, Listed)> {
        let names: Vec<String> = folders.iter().map(|folder| project(folder)).collect();
        let is_wanted = |name: &str| names.iter().any(|it| may_be_in(name, it));
        let claude = self.places.claude.iter();
        let claude = claude.flat_map(|it| claude::conversations(&it.projects(), is_wanted));
        let codex = self.places.codex.iter().flat_map(|home| codex::conversations(home));
        let mut logs: Vec<(Agent, Listed)> = claude.map(|log| (Agent::Claude, log)).collect();
        logs.extend(codex.map(|log| (Agent::Codex, log)));
        logs.sort_by(|(_, one), (_, other)| {
            (other.stamp.written(), &other.path).cmp(&(one.stamp.written(), &one.path))
        });
        logs
    }

    /// A log's conversation, and where it was started.
    fn whose(&mut self, agent: Agent, log: &Listed) -> Option<(String, String)> {
        match agent {
            Agent::Claude => {
                let id = log.path.file_stem()?.to_str()?.to_owned();
                Some((id, self.claude.of(log).folder.clone()?))
            }
            Agent::Codex => {
                let head = self.codex.of(log);
                let is_a_persons = head.is_a_persons.then_some(&head.session);
                Some((is_a_persons?.clone(), head.folder.clone()?))
            }
        }
    }

    /// `None` when nothing was asked in it: there is nothing to go on with.
    fn read(
        &mut self,
        agent: Agent,
        log: &Listed,
        id: &str,
        folder: String,
        cancel: &AtomicBool,
    ) -> Option<Conversation> {
        let doing = self.ends.doing(agent, &log.path, cancel)?;
        let named = || self.names.values().find_map(|(_, names)| names.get(id));
        let title = match agent {
            Agent::Claude => doing.title,
            Agent::Codex => named().and_then(|name| shown(name, 160)),
        };
        let mut request = doing.request;
        if title.is_none() && request.is_none() {
            if Sessions::is_read_whole(log.stamp.size) {
                return None;
            }
            let first = self.beginnings.entry(log.path.clone());
            request = first.or_insert_with(|| first_request(agent, &log.path)).clone();
        }
        let updated = log.stamp.written().and_then(moment::of_disk).unwrap_or_default();
        let (id, log) = (id.to_owned(), log.path.clone());
        Some(Conversation { agent, id, folder, title, request, updated, log })
    }

    fn read_names(&mut self) {
        for home in &self.places.codex {
            let Some(file) = Listed::at(codex::names_in(home)) else {
                self.names.remove(home);
                continue;
            };
            if self.names.get(home).is_none_or(|(stamp, _)| *stamp != file.stamp) {
                self.names.insert(home.clone(), (file.stamp, codex::names(&file.path)));
            }
        }
    }
}

/// The folders, and what they are really called where a link leads to them: that is
/// what an agent writes down.
fn with_links_followed(folders: &[String]) -> Vec<String> {
    let real = folders.iter().filter_map(|folder| {
        let real = fs::canonicalize(folder).ok()?.into_os_string().into_string().ok()?;
        (place::key(&real) != place::key(folder)).then_some(real)
    });
    let real: Vec<String> = real.collect();
    folders.iter().cloned().chain(real).collect()
}

/// Of a long name only so much is in that of a project, and a number behind it.
const NAME: usize = 200;

/// What Claude Code calls the project of a folder: whatever is no letter and no
/// digit is a `-`.
fn project(folder: &str) -> String {
    let folder = folder.strip_prefix(r"\\?\").unwrap_or(folder).trim_end_matches(['/', '\\']);
    let letters = folder.encode_utf16().map(|unit| match u8::try_from(unit) {
        Ok(byte) if byte.is_ascii_alphanumeric() => byte.to_ascii_lowercase().into(),
        _ => '-',
    });
    letters.take(NAME).collect()
}

/// Whether the project called `name` may be of a folder called `folder`, or of one
/// below it. `shop-api` may be `shop/api` or another folder beside `shop`: only its
/// logs say which.
fn may_be_in(name: &str, folder: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let rest = name.strip_prefix(folder);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-') || folder.len() == NAME)
}

#[cfg(test)]
mod tests;
