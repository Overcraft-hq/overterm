//! Which logs are of a folder: those of the agents that were started there or below it.
//!
//! Claude Code keeps them by the folder's name, which another folder may share, and Codex
//! by the day. So it is a log's beginning that says where its agent was started.

use std::fs;

use crate::claude;
use crate::codex;
use crate::place;
use crate::places::Places;
use crate::scan::{Heads, Listed};
use crate::spending::Agent;

/// The agents' folders, and what is known of the logs' beginnings.
pub(crate) struct Logs {
    pub places: Places,
    claude: Heads<claude::Head>,
    codex: Heads<codex::Head>,
}

/// Whose conversation a log has.
pub(crate) struct Whose {
    /// The session. That of an agent which another one started is the other's.
    pub session: String,
    /// Where it was started, as the log has it.
    pub folder: String,
    /// A person started it, and no agent.
    pub is_a_persons: bool,
}

impl Logs {
    pub fn new(places: Places) -> Self {
        Self {
            places,
            claude: Heads::new(claude::read_head, |head| head.folder.is_some()),
            codex: Heads::new(codex::read_head, |head| head.folder.is_some()),
        }
    }

    /// Those that may be of `folders`, the newest first. Of the others nothing is known
    /// any more.
    pub fn list(&mut self, folders: &[String]) -> Vec<(Agent, Listed)> {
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
        self.claude.forget_all_but(logs.iter().map(|(_, log)| log));
        self.codex.forget_all_but(logs.iter().map(|(_, log)| log));
        logs
    }

    /// `None`: it doesn't say where.
    pub fn whose(&mut self, agent: Agent, log: &Listed) -> Option<Whose> {
        match agent {
            Agent::Claude => {
                let session = log.path.file_stem()?.to_str()?.to_owned();
                let folder = self.claude.of(log).folder.clone()?;
                Some(Whose { session, folder, is_a_persons: true })
            }
            Agent::Codex => {
                let codex::Head { session, folder, is_a_persons, .. } = self.codex.of(log);
                let is_a_persons = *is_a_persons;
                Some(Whose { session: session.clone(), folder: folder.clone()?, is_a_persons })
            }
        }
    }
}

/// The folders, and what they are really called where a link leads to them: that is
/// what an agent writes down.
pub(crate) fn with_links_followed(folders: &[String]) -> Vec<String> {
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
mod tests {
    use super::*;

    #[test]
    fn a_project_is_called_after_its_folder() {
        for (folder, name) in [
            ("/src/shop", "-src-shop"),
            ("/src/Shop.next/", "-src-shop-next"),
            (r"C:\Src\web", "c--src-web"),
            (r"\\?\C:\Src\web", "c--src-web"),
            ("/", ""),
            // One for each unit of UTF-16.
            ("/ş/🐢", "-----"),
        ] {
            assert_eq!(project(folder), name, "{folder}");
        }
        for (name, folder, may_be) in [
            ("-src-shop", "-src-shop", true),
            ("-Src-Shop-api", "-src-shop", true),
            ("-src-shopping", "-src-shop", false),
            ("-src", "-src-shop", false),
            ("-src-shop", "", true),
        ] {
            assert_eq!(may_be_in(name, folder), may_be, "{name} in {folder}");
        }
        // Cut, and with a number behind it.
        let long = format!("/src/{}", "a".repeat(300));
        let cut = &project(&long)[..];
        assert_eq!(cut.len(), NAME);
        assert!(may_be_in(&format!("{cut}-1x2y3z"), cut));
    }
}
