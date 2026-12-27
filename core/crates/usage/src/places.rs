//! Where the agents keep what they write.
//!
//! - Claude Code: `~/.claude` on every system, `%USERPROFILE%\.claude` on
//!   Windows; `CLAUDE_CONFIG_DIR` names another folder. Its state is
//!   `.claude.json`, beside `~/.claude` and inside any other folder
//!   (<https://code.claude.com/docs/en/claude-directory>).
//! - Codex: `.codex` in the home folder that the system names, on every system;
//!   `CODEX_HOME` names another, and an empty one names none
//!   (`codex-rs/utils/home-dir` in <https://github.com/openai/codex>).
//!
//! The variable may be set for one start of an agent only, an alias for each
//! account, and an app that is started from the desktop never sees it. So the
//! folders beside `~/.claude` that have transcripts in them count too.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

/// One of Claude Code's folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeFolder {
    pub folder: PathBuf,
    /// Where its state may be. Which of them it is depends on whether
    /// `CLAUDE_CONFIG_DIR` was set, be it to the same folder.
    pub states: Vec<PathBuf>,
}

impl ClaudeFolder {
    fn new(folder: PathBuf, home: &Path) -> Self {
        let mut states = vec![folder.join(".claude.json")];
        if folder == home.join(".claude") {
            states.insert(0, home.join(".claude.json"));
        }
        Self { folder, states }
    }

    pub(crate) fn projects(&self) -> PathBuf {
        self.folder.join("projects")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Places {
    /// The person's own first.
    pub claude: Vec<ClaudeFolder>,
    pub codex: Vec<PathBuf>,
}

impl Places {
    /// Lists the home folder and looks whether those that it may name are
    /// there. A distribution inside Windows is another home, with no variables
    /// that can be seen from outside.
    pub fn find(home: &Path, variable: impl Fn(&str) -> Option<OsString>) -> Self {
        // One that is not whole means another folder for each start.
        let named = |name| variable(name).map(PathBuf::from).filter(|path| path.is_absolute());
        let mut claude: Vec<PathBuf> = named("CLAUDE_CONFIG_DIR").into_iter().collect();
        claude.push(home.join(".claude"));
        let mut others: Vec<PathBuf> = fs::read_dir(home)
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| {
                let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
                name.starts_with(".claude-") || name.starts_with(".claude.")
            })
            .collect();
        others.sort();
        // Some versions on Linux were there. No document names it.
        let config = named("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        others.push(config.join("claude"));
        others.retain(|folder| folder.join("projects").is_dir());
        claude.append(&mut others);
        let codex = named("CODEX_HOME").into_iter().chain([home.join(".codex")]).collect();
        let claude = once_each(claude).into_iter().map(|folder| ClaudeFolder::new(folder, home));
        Self { claude: claude.collect(), codex: once_each(codex) }
    }

    /// Those of another home beside these.
    pub fn and(mut self, others: Self) -> Self {
        self.claude.extend(others.claude);
        self.codex.extend(others.codex);
        self
    }
}

/// Two names may lead to one folder.
fn once_each(folders: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = Vec::new();
    folders
        .into_iter()
        .filter(|folder| {
            let real = folder.canonicalize().unwrap_or_else(|_| folder.clone());
            let is_new = !seen.contains(&real);
            seen.push(real);
            is_new
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(folder: &Path) {
        fs::create_dir_all(folder).unwrap();
    }

    fn folders(places: &Places) -> Vec<&Path> {
        places.claude.iter().map(|claude| claude.folder.as_path()).collect()
    }

    #[test]
    fn the_persons_own_and_those_of_other_accounts() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        make(&home.join(".claude-work/projects"));
        make(&home.join(".claude-empty"));
        make(&home.join(".claude.old/projects"));
        make(&home.join(".claudette/projects"));
        fs::write(home.join(".claude.json"), "{}").unwrap();
        let places = Places::find(home, |_| None);
        let expected = [".claude", ".claude-work", ".claude.old"].map(|name| home.join(name));
        assert_eq!(folders(&places), expected);
        assert_eq!(places.codex, [home.join(".codex")]);
        let own = [home.join(".claude.json"), home.join(".claude/.claude.json")];
        assert_eq!(places.claude[0].states, own);
        assert_eq!(places.claude[1].states, [home.join(".claude-work/.claude.json")]);
        make(&home.join(".config/claude/projects"));
        assert_eq!(folders(&Places::find(home, |_| None))[3], home.join(".config/claude"));
    }

    #[test]
    fn what_the_variables_name_comes_first() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let other = home.join("elsewhere");
        let find = |claude: &Path, codex: &Path| {
            Places::find(home, |name| match name {
                "CLAUDE_CONFIG_DIR" => Some(claude.into()),
                "CODEX_HOME" => Some(codex.into()),
                _ => None,
            })
        };
        let places = find(&other, &other);
        assert_eq!(folders(&places), [other.as_path(), &home.join(".claude")]);
        assert_eq!(places.claude[0].states, [other.join(".claude.json")]);
        assert_eq!(places.codex, [other.as_path(), &home.join(".codex")]);
        // Set to where it is anyhow: the state may be in either place.
        let same = find(&home.join(".claude"), &home.join(".codex"));
        assert_eq!((same.claude.len(), same.codex.len()), (1, 1));
        assert_eq!(same.claude[0].states.len(), 2);
        for nothing in ["", "relative/folder"] {
            assert_eq!(find(nothing.as_ref(), nothing.as_ref()), Places::find(home, |_| None));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_with_two_names_is_one() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        make(&home.join(".claude/projects"));
        std::os::unix::fs::symlink(home.join(".claude"), home.join(".claude-link")).unwrap();
        assert_eq!(folders(&Places::find(home, |_| None)), [home.join(".claude")]);
    }
}
