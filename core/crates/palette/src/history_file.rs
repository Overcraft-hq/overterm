//! `history.json` in the support folder, as the Swift app's `CommandHistory`
//! keeps it: `JSONEncoder`'s list of entries, `lastRun` a `Date` as
//! Foundation writes one — seconds since 2001 —, written whole for the user
//! alone. A file that can't be read is set aside, never written over; an
//! entry an earlier version kept that carries a secret goes, and the file is
//! written again without it. With no file, the shell's own history seeds it.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::history::{HistoryEntry, LIMIT, carries_secret, from_shell_history};

/// Foundation's dates count from 2001-01-01; ours from 1970.
pub const REFERENCE: f64 = 978_307_200.0;

/// The largest history file read: 2,000 commands are a few hundred KB.
const MOST: u64 = 16 << 20;
/// The largest shell history read; its newest lines are at its end.
const MOST_SHELL: u64 = 64 << 20;

/// The entries in `bytes`, as `JSONDecoder` reads them; none when it doesn't.
pub fn decode(bytes: &[u8]) -> Option<Vec<HistoryEntry>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let number = |object: &Map<String, Value>, key: &str| object.get(key).and_then(Value::as_f64);
    let optional = |object: &Map<String, Value>, key: &str| match object.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(it) => it.as_f64().map(Some),
    };
    value
        .as_array()?
        .iter()
        .map(|item| {
            let object = item.as_object()?;
            let exit = optional(object, "exit")?;
            Some(HistoryEntry {
                command: object.get("command")?.as_str()?.to_owned(),
                folder: match object.get("folder") {
                    None | Some(Value::Null) => None,
                    Some(it) => Some(it.as_str()?.to_owned()),
                },
                exit: match exit {
                    Some(it) if it.fract() == 0.0 => Some(it as i64),
                    Some(_) => return None,
                    None => None,
                },
                seconds: optional(object, "seconds")?,
                last_run: number(object, "lastRun")? + REFERENCE,
                runs: object.get("runs")?.as_i64()?,
            })
        })
        .collect()
}

/// The file's text for `entries`, as `JSONEncoder` writes it (its keys sorted,
/// which Foundation reads as well as any order). A nil is left out.
pub fn encode(entries: &[HistoryEntry]) -> String {
    let list = entries
        .iter()
        .map(|it| {
            let mut object = json!({
                "command": it.command,
                "lastRun": it.last_run - REFERENCE,
                "runs": it.runs,
            });
            let fields = object.as_object_mut().expect("an object");
            if let Some(folder) = &it.folder {
                fields.insert("folder".into(), json!(folder));
            }
            if let Some(exit) = it.exit {
                fields.insert("exit".into(), json!(exit));
            }
            if let Some(seconds) = it.seconds {
                fields.insert("seconds".into(), json!(seconds));
            }
            object
        })
        .collect();
    overterm_foundation::serialization_sorted(&Value::Array(list))
}

/// What opening the history found.
#[derive(Debug, Default, PartialEq)]
pub struct Opened {
    pub entries: Vec<HistoryEntry>,
    /// It is to be written now: an entry left out, or seeded from the shell.
    pub write: bool,
    /// The file couldn't be read, and is kept: nothing is written over it.
    pub locked: bool,
}

/// The file at `path`; with none, the shell's history at `shell` (none in an
/// isolated run: what the person ran is theirs). `now` stamps those seeded.
pub fn open(path: &Path, shell: Option<&Path>, now: f64) -> Opened {
    match overterm_platform::kept::read(path, MOST) {
        Ok(Some(bytes)) => match decode(&bytes) {
            Some(saved) => {
                let kept: Vec<HistoryEntry> =
                    saved.iter().filter(|it| !carries_secret(&it.command)).cloned().collect();
                let write = kept.len() != saved.len();
                Opened { entries: kept, write, locked: false }
            }
            None => {
                let stamp = (now as i64).to_string();
                let locked = overterm_platform::kept::set_aside(path, stamp).is_err();
                Opened { entries: seed(shell, now), write: !locked, locked }
            }
        },
        Ok(None) => {
            let entries = seed(shell, now);
            Opened { write: !entries.is_empty(), entries, locked: false }
        }
        // There, and not to be read: left alone, and nothing written.
        Err(_) => Opened { entries: Vec::new(), write: false, locked: true },
    }
}

fn seed(shell: Option<&Path>, now: f64) -> Vec<HistoryEntry> {
    let Some(shell) = shell else { return Vec::new() };
    let Ok(Some(bytes)) = overterm_platform::kept::read(shell, MOST_SHELL) else {
        return Vec::new();
    };
    // zsh writes it latin-1-ish with metafied bytes: a mangled character in
    // an old command is better than no history.
    from_shell_history(&String::from_utf8_lossy(&bytes), now, LIMIT)
}

/// Written whole, the user's alone.
pub fn write(path: &Path, entries: &[HistoryEntry]) -> std::io::Result<()> {
    overterm_platform::kept::write(path, encode(entries).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(command: &str, folder: Option<&str>, exit: Option<i64>) -> HistoryEntry {
        HistoryEntry {
            command: command.into(),
            folder: folder.map(str::to_owned),
            exit,
            seconds: exit.map(|_| 2.5),
            last_run: 1_767_225_600.0,
            runs: 3,
        }
    }

    #[test]
    fn the_file_is_read_and_written_as_foundation_does() {
        // As Swift's JSONEncoder wrote it: a Date from 2001, `/` escaped, nil left out.
        let swift = br#"[{"command":"make test","folder":"\/tmp\/app","exit":2,"seconds":2.5,"lastRun":788918400,"runs":3},{"command":"ls","lastRun":788918400,"runs":3}]"#;
        let read = decode(swift).unwrap();
        assert_eq!(read, [entry("make test", Some("/tmp/app"), Some(2)), entry("ls", None, None)]);
        assert_eq!(decode(encode(&read).as_bytes()).unwrap(), read);
        assert!(encode(&read).contains(r#""folder":"\/tmp\/app""#));
        assert_eq!(decode(br#"[{"command":"ls"}]"#), None);
        assert_eq!(decode(b"{}"), None);
    }

    #[test]
    fn a_secret_kept_by_an_earlier_version_goes() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("history.json");
        let both = [entry("ls", None, None), entry("export GITHUB_TOKEN=ghp_abc123", None, None)];
        write(&path, &both).unwrap();
        let opened = open(&path, None, 0.0);
        assert_eq!(opened.entries, [entry("ls", None, None)]);
        assert!(opened.write && !opened.locked);
    }

    #[test]
    fn with_no_file_the_shells_history_seeds_it_and_a_wrong_one_is_set_aside() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("history.json");
        let shell = folder.path().join(".zsh_history");
        std::fs::write(&shell, ": 1699999999:0;git status\nmake\ngit status\n").unwrap();
        let opened = open(&path, Some(&shell), 10.0);
        let commands: Vec<_> = opened.entries.iter().map(|it| it.command.as_str()).collect();
        assert_eq!(commands, ["git status", "make"]);
        assert!(opened.write);
        assert_eq!(open(&path, None, 10.0), Opened::default(), "an isolated run: nothing");

        std::fs::write(&path, "not json").unwrap();
        let opened = open(&path, None, 10.0);
        assert!(!opened.locked && opened.entries.is_empty());
        assert!(!path.exists(), "set aside");
        let aside = std::fs::read_dir(folder.path()).unwrap().filter_map(Result::ok);
        assert!(
            aside
                .map(|it| it.file_name().to_string_lossy().into_owned())
                .any(|it| it.contains("unreadable"))
        );
    }
}
