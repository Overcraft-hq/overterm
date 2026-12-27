//! What the agents keep: Claude Code's transcripts, a folder for each project,
//! Codex's sessions, a folder for each month, and the worktrees that agents
//! made. It is measured and never cleaned: every row says who keeps it and for
//! how long.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::caches::{Cache, Clean, entries};
use crate::checkout::{Checkout, made_by};
use crate::system::{Files, Kind, Os};
use crate::text;

pub const NONE: &str = "No agent’s transcripts or worktrees here.";
pub const CLAUDE_KEEPS: &str =
    "Claude Code removes transcripts after 30 days — cleanupPeriodDays in its settings";
pub const CODEX_KEEPS: &str =
    "Codex keeps its sessions until they are removed — nothing here removes them";
pub const WORKTREE: &str = "A checkout: Remove Worktree… in Checkouts, asked";

/// Where the agents keep what they keep.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Kept {
    /// Claude Code's folder of projects.
    pub claude: Option<PathBuf>,
    /// Codex's folder of sessions.
    pub codex: Option<PathBuf>,
}

/// The two that a checkpoint has a line for: the beginning of their rows' ids,
/// and what the line is called.
pub(crate) const PARTS: [(&str, &str); 2] =
    [("agent:claude", "Claude Code transcripts"), ("agent:codex", "Codex sessions")];

/// Claude Code's name for the folder of a project: whatever isn't a letter or a
/// digit is a `-`.
pub fn project_folder(directory: &Path) -> String {
    let plain = |one: char| if one.is_ascii_alphanumeric() { one } else { '-' };
    directory.to_string_lossy().chars().map(plain).collect()
}

/// A row for each. One listing of each folder, and no file is opened.
pub fn catalog(files: &dyn Files, kept: &Kept, known: &[Checkout]) -> Vec<Cache> {
    let row = |id: String, name: &str, path: PathBuf, keeps: &str, note: &str| {
        Cache::new(&id, name, vec![path], Clean::Nothing(keeps.to_owned()), note)
    };
    let folders = |folder: &Path| {
        let all = entries(files, folder).into_iter();
        let all = all.filter(|entry| entry.look.kind == Kind::Folder);
        all.filter_map(|entry| entry.name.into_string().ok()).collect::<Vec<_>>()
    };
    // Where the disk takes capitals for the same, the agent's folder has those
    // that its own working folder was written with: `c--` as well as `C--`.
    let key = |folder: &str| match Os::HERE {
        Os::Linux => folder.to_owned(),
        Os::Mac | Os::Windows => folder.to_ascii_lowercase(),
    };
    let mut rows = Vec::new();
    if let Some(projects) = &kept.claude {
        let mut by_folder = HashMap::new();
        for checkout in known {
            // As the agent's own folder is called: by either name of a place
            // that has two.
            let real = files.real(&checkout.path).ok();
            for path in real.iter().chain([&checkout.path]) {
                by_folder.insert(key(&project_folder(path)), checkout);
            }
        }
        for folder in folders(projects).into_iter().filter(|name| !name.starts_with('.')) {
            let path = projects.join(&folder);
            let id = format!("agent:claude:{folder}");
            let (name, note) = match by_folder.get(&key(&folder)) {
                Some(checkout) => (
                    format!("{} · {}", checkout.repository_name(), checkout.name()),
                    "transcripts; its memory is kept apart, never offered",
                ),
                None => (folder, "transcripts of a folder no tab here is in"),
            };
            rows.push(row(id, &format!("Claude Code · {name}"), path, CLAUDE_KEEPS, note));
        }
    }
    if let Some(sessions) = &kept.codex {
        let dated = |folder: &Path, digits: usize| {
            let mut all = folders(folder);
            all.retain(|name| name.len() == digits && name.bytes().all(|one| one.is_ascii_digit()));
            all.reverse();
            all
        };
        for year in dated(sessions, 4) {
            for month in dated(&sessions.join(&year), 2) {
                let path = sessions.join(&year).join(&month);
                let (id, name) = (format!("agent:codex:{year}-{month}"), format!("{year}-{month}"));
                rows.push(row(id, &format!("Codex · {name}"), path, CODEX_KEEPS, "sessions"));
            }
        }
    }
    for checkout in known.iter().filter(|checkout| !checkout.is_main) {
        let Some(agent) = checkout.agent.as_deref().or_else(|| made_by(&checkout.path)) else {
            continue;
        };
        let name =
            format!("{agent}’s worktree · {} · {}", checkout.repository_name(), checkout.name());
        let id = format!("agent:worktree:{}", checkout.path.display());
        let is_free = checkout.tabs.is_empty();
        let note = if is_free { "no tab open in it" } else { "a tab is open in it" };
        rows.push(row(id, &name, checkout.path.clone(), WORKTREE, note));
    }
    rows
}

/// What agents have of one checkout, for Tab Info.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Theirs {
    /// There is a [`project_folder`] for it.
    pub has_transcripts: bool,
    /// Its size and whether that is only what was seen; `None`: not read yet.
    pub transcripts: Option<(u64, bool)>,
    /// So many worktrees of its repository were made by an agent.
    pub worktrees: u64,
    pub worktrees_size: Option<(u64, bool)>,
}

impl Theirs {
    /// None when they have nothing here.
    pub fn lines(&self) -> Vec<String> {
        let sum = |(size, is_at_least)| text::at_least(size, is_at_least);
        let transcripts = self.has_transcripts.then(|| {
            let size = self.transcripts.map_or_else(|| "measuring…".to_owned(), sum);
            format!("Claude’s transcripts for this checkout: {size}")
        });
        let worktrees = (self.worktrees > 0).then(|| {
            let count = text::count(self.worktrees, "worktree", "worktrees");
            let size = self.worktrees_size.map(|size| format!(", {}", sum(size)));
            format!("Made by an agent: {count}{}", size.unwrap_or_default())
        });
        transcripts.into_iter().chain(worktrees).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Disk, MB};

    fn checkout(path: &str, branch: &str, is_main: bool) -> Checkout {
        Checkout {
            path: path.into(),
            repository: "/w/shop".into(),
            branch: Some(branch.to_owned()),
            is_main,
            ..Checkout::default()
        }
    }

    #[test]
    fn a_projects_folder_is_named_as_claude_code_does() {
        assert_eq!(project_folder(Path::new("/Users/b/.claude")), "-Users-b--claude");
        assert_eq!(project_folder(Path::new("C:\\Users\\b\\caf\u{e9}")), "C--Users-b-caf-");
    }

    #[test]
    fn each_is_named_by_its_checkout_and_none_can_be_cleaned() {
        let disk = Disk::default();
        for file in ["claude/-w-shop/a.jsonl", "claude/-tmp-elsewhere/b", "claude/.hidden/c"] {
            disk.file(&format!("/h/{file}"), MB);
        }
        disk.file("/h/claude/notes.txt", MB);
        for file in ["2025/12/x", "2026/02/x", "2026/11/x", "2026/today/x", "other/01/x"] {
            disk.file(&format!("/h/codex/{file}"), MB);
        }
        let known = [
            checkout("/w/shop", "main", true),
            checkout("/w/shop/.claude/worktrees/fix", "fix", false),
            Checkout {
                agent: Some("Codex".to_owned()),
                tabs: vec!["1".into()],
                ..checkout("/w/try", "try", false)
            },
            checkout("/w/mine", "mine", false),
        ];
        let kept = Kept { claude: Some("/h/claude".into()), codex: Some("/h/codex".into()) };
        let rows = catalog(&disk, &kept, &known);
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Claude Code · -tmp-elsewhere",
                "Claude Code · shop · main",
                "Codex · 2026-11",
                "Codex · 2026-02",
                "Codex · 2025-12",
                "Claude’s worktree · shop · fix",
                "Codex’s worktree · shop · try",
            ]
        );
        assert!(rows.iter().all(|row| !row.clean.cleans()));
        assert_eq!(rows[6].note, "a tab is open in it");
        assert!(catalog(&disk, &Kept::default(), &[]).is_empty());
    }

    #[test]
    fn tab_info_says_what_agents_have_of_a_checkout() {
        let mut theirs = Theirs {
            has_transcripts: true,
            worktrees: 3,
            worktrees_size: Some((11_000_000_000, false)),
            ..Theirs::default()
        };
        let measuring = "Claude’s transcripts for this checkout: measuring…";
        assert_eq!(theirs.lines(), [measuring, "Made by an agent: 3 worktrees, 11 GB"]);
        theirs.transcripts = Some((410_000_000, true));
        assert_eq!(theirs.lines()[0], "Claude’s transcripts for this checkout: ≥ 410 MB");
        assert!(Theirs::default().lines().is_empty());
    }
}
