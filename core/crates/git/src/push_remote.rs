//! Which remote a branch or a tag is pushed to when it has no upstream yet
//! (Swift's `PushRemote`): never `origin` by name. git's own order —
//! `branch.<name>.pushRemote`, `remote.pushDefault`, `branch.<name>.remote`,
//! the one remote there is — then the person is asked.

use std::collections::BTreeMap;
use std::path::Path;

use crate::program::Git;
use overterm_platform::process::Cancel;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Remote(String),
    /// Several remotes and nothing configured: the person picks;
    /// `suggested` is preselected (origin, when there is one).
    Ask {
        remotes: Vec<String>,
        suggested: Option<String>,
    },
    /// No remote at all.
    None,
}

/// `git remote`: one name a line.
pub const REMOTES_ARGUMENTS: [&str; 1] = ["remote"];

/// The three keys the choice reads, in one call; exit 1 when none is set.
pub const CONFIG_ARGUMENTS: [&str; 4] =
    ["config", "-z", "--get-regexp", r"^(remote\.pushdefault|branch\..*\.(pushremote|remote))$"];

/// git lowercases a key's section and name but keeps a branch's own case.
fn normalized(key: &str) -> String {
    let parts: Vec<&str> = key.split('.').collect();
    if parts.len() < 2 {
        return key.to_lowercase();
    }
    let section = parts[0].to_lowercase();
    let name = parts[parts.len() - 1].to_lowercase();
    if parts.len() == 2 {
        return format!("{section}.{name}");
    }
    format!("{section}.{}.{name}", parts[1..parts.len() - 1].join("."))
}

/// `config -z --get-regexp`: `key\nvalue\0` a record.
pub fn parse_config(output: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for record in output.split('\0').filter(|it| !it.is_empty()) {
        let (key, value) = record.split_once('\n').unwrap_or((record, ""));
        if key.is_empty() {
            continue;
        }
        values.insert(normalized(key), value.to_owned());
    }
    values
}

/// `git remote`'s names.
pub fn parse_remotes(output: &str) -> Vec<String> {
    output
        .split(|c: char| {
            matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}')
        })
        .map(|it| it.trim_matches(crate::is_blank))
        .filter(|it| !it.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `branch`: the branch pushed (none for a tag, or detached). Only a remote
/// that exists is chosen.
pub fn choose(
    branch: Option<&str>,
    remotes: &[String],
    config: &BTreeMap<String, String>,
) -> Choice {
    if remotes.is_empty() {
        return Choice::None;
    }
    let mut keys = vec!["remote.pushdefault".to_owned()];
    if let Some(branch) = branch {
        keys = vec![
            format!("branch.{branch}.pushremote"),
            keys.remove(0),
            format!("branch.{branch}.remote"),
        ];
    }
    for key in keys {
        if let Some(name) = config.get(&key).filter(|it| remotes.contains(it)) {
            return Choice::Remote(name.clone());
        }
    }
    if let [only] = remotes {
        return Choice::Remote(only.clone());
    }
    let suggested = if remotes.iter().any(|it| it == "origin") {
        Some("origin".to_owned())
    } else {
        remotes.first().cloned()
    };
    Choice::Ask { remotes: remotes.to_vec(), suggested }
}

/// `push` for a branch: `--set-upstream` the first time.
pub fn push_arguments(remote: &str, branch: &str, set_upstream: bool) -> Vec<String> {
    let mut words = vec!["push".to_owned()];
    if set_upstream {
        words.push("--set-upstream".to_owned());
    }
    words.extend([remote.to_owned(), branch.to_owned()]);
    words
}

/// Reads the remotes and the keys in `root`, then chooses.
pub fn read(git: &Git, root: &Path, branch: Option<&str>, cancel: &Cancel) -> Choice {
    let remotes = git
        .run(root, &REMOTES_ARGUMENTS, cancel)
        .map(|it| parse_remotes(&it.text))
        .unwrap_or_default();
    // Exit 1 is git saying no key is set: an answer, as a failure is none.
    let config = git
        .run(root, &CONFIG_ARGUMENTS, cancel)
        .map(|it| parse_config(&it.text))
        .unwrap_or_default();
    choose(branch, &remotes, &config)
}
