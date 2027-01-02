//! Whether an agent's program is where a new tab's shell looks for it. Asked before its
//! tab is opened: a program that isn't there is said before the shell says it.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use overterm_activity::agent::Agent;

/// Where Claude Code's installers put it, below the home folder or not. One that is only
/// there is reached by an alias, which no `PATH` shows.
const CLAUDES: [&str; 5] =
    [".local/bin", ".claude/local", "/opt/homebrew/bin", "/usr/local/bin", ".bun/bin"];
/// macOS asks the person before an app looks into these. A `PATH` with one of them in it
/// is no reason to have him asked.
const GUARDED: [&str; 4] = ["Desktop", "Documents", "Downloads", "Library/Mobile Documents"];

/// `path` is the `PATH` that the person's shell said; `has` whether a folder has a program
/// of this name that may be run. No agent is started for it.
///
/// Never said of one that may be there after all: where a folder wasn't looked into.
pub fn is_missing(
    agent: Agent,
    path: &OsStr,
    home: &Path,
    has: impl Fn(&Path, &str) -> bool,
) -> bool {
    !folders(agent, path, home).iter().any(|it| is_guarded(it, home) || has(it, agent.command()))
}

/// Where it is, by the same folders in the same order. The guarded aren't looked into.
pub fn find(
    agent: Agent,
    path: &OsStr,
    home: &Path,
    at: impl Fn(&Path, &str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    let folders = folders(agent, path, home);
    folders.iter().filter(|it| !is_guarded(it, home)).find_map(|it| at(it, agent.command()))
}

fn folders(agent: Agent, path: &OsStr, home: &Path) -> Vec<PathBuf> {
    let known = CLAUDES.iter().filter(|_| agent == Agent::Claude).map(|it| home.join(it));
    std::env::split_paths(path).filter(|it| it.is_absolute()).chain(known).collect()
}

fn is_guarded(folder: &Path, home: &Path) -> bool {
    cfg!(target_os = "macos") && GUARDED.iter().any(|name| folder.starts_with(home.join(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path from the top, which on Windows is a drive's.
    fn from_the_top(path: &str) -> String {
        let drive = if cfg!(windows) && path.starts_with('/') { "C:" } else { "" };
        format!("{drive}{path}")
    }

    fn is_missing(agent: Agent, path: &[&str], there: &[&str]) -> bool {
        let path = std::env::join_paths(path.iter().map(|it| from_the_top(it))).unwrap();
        let has = |folder: &Path, name: &str| {
            assert!(!folder.ends_with("Documents/bin"), "it was looked into");
            there.iter().any(|it| folder.join(name) == Path::new(&from_the_top(it)))
        };
        super::is_missing(agent, &path, Path::new(&from_the_top("/home/me")), has)
    }

    #[test]
    fn it_looks_where_the_shell_looks() {
        for (agent, path, there, missing) in [
            (Agent::Codex, &["/usr/bin", "/opt/bin"][..], &["/opt/bin/codex"][..], false),
            (Agent::Codex, &["/usr/bin"], &["/opt/bin/codex"], true),
            // What stands for wherever one is says nothing.
            (Agent::Codex, &["bin"], &["bin/codex"], true),
            // An alias may lead there.
            (Agent::Claude, &["/usr/bin"], &["/home/me/.claude/local/claude"], false),
            (Agent::Claude, &["/usr/bin"], &["/opt/homebrew/bin/claude"], false),
            (Agent::Codex, &["/usr/bin"], &["/home/me/.local/bin/codex"], true),
            (Agent::Claude, &["/usr/bin"], &[], true),
        ] {
            assert_eq!(is_missing(agent, path, there), missing, "{agent:?} {path:?} {there:?}");
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_folder_that_is_guarded_is_left_alone() {
        assert!(!is_missing(Agent::Pi, &["/usr/bin", "/home/me/Documents/bin"], &[]));
        assert!(is_missing(Agent::Pi, &["/usr/bin", "/home/me/documents-of-mine"], &[]));
    }
}
