//! The versions that mise installed and that nothing asks for any more.
//!
//! Each tool's newest stays, its newest finished one, and every version that a
//! known checkout or the home folder names. A name that isn't a number (`lts`,
//! `ref:main`) and a file that can't be read keep all of that tool, or all.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use super::{Cache, Clean, by_number, entries, is_word};
use crate::system::{Computer, Files, Kind};

/// Which versions are asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pins {
    /// By tool; `None`: every version of it.
    tools: BTreeMap<String, Option<BTreeSet<String>>>,
    /// Something couldn't be read: every version of everything.
    keeps_all: bool,
}

/// Of mise, in a checkout or the home folder.
const SETTINGS: [&str; 9] = [
    "mise.toml",
    ".mise.toml",
    "mise.local.toml",
    ".mise.local.toml",
    "mise/config.toml",
    ".mise/config.toml",
    ".config/mise.toml",
    ".config/mise/config.toml",
    ".config/mise/config.local.toml",
];

/// A tool's own file, with a version in it.
const PLAIN: [(&str, &str); 6] = [
    (".nvmrc", "node"),
    (".node-version", "node"),
    (".python-version", "python"),
    (".ruby-version", "ruby"),
    (".go-version", "go"),
    (".java-version", "java"),
];

/// A file with versions in it is not longer than this.
const LONGEST: u64 = 1024 * 1024;

/// The name of the folder that mise gives a tool: `npm:@scope/cli` is in
/// `npm-scope-cli`.
fn folder_of(tool: &str) -> String {
    let words = tool.split(|one: char| !one.is_alphanumeric()).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join("-").to_lowercase()
}

impl Pins {
    /// Reads those of `checkouts` and of the home folder: a few small files at
    /// the top of each.
    pub fn read(home: &Path, checkouts: &[PathBuf]) -> Self {
        let mut pins = Self::default();
        for folder in checkouts.iter().map(PathBuf::as_path).chain([home]) {
            let mut each = |name: &str, add: &mut dyn FnMut(&mut Self, &str)| match text_of(
                &folder.join(name),
            ) {
                Ok(Some(text)) => add(&mut pins, &text),
                Ok(None) => {}
                Err(()) => pins.keeps_all = true,
            };
            for name in SETTINGS {
                each(name, &mut |pins, text| pins.add_settings(text));
            }
            each(".tool-versions", &mut |pins, text| pins.add_tool_versions(text));
            for (name, tool) in PLAIN {
                each(name, &mut |pins, text| {
                    for line in text.lines() {
                        pins.add(tool, line.split('#').next().unwrap_or_default());
                    }
                });
            }
        }
        pins
    }

    fn add(&mut self, tool: &str, version: &str) {
        let version = version.trim();
        let tool = folder_of(tool);
        if tool.is_empty() || version.is_empty() || version == "latest" {
            return;
        }
        let version = version.strip_prefix('v').unwrap_or(version);
        let is_version = version.starts_with(|first: char| first.is_ascii_digit())
            && version.chars().all(|one| one.is_ascii_alphanumeric() || ".-+_".contains(one));
        let kept = self.tools.entry(tool).or_insert_with(|| Some(BTreeSet::new()));
        match kept {
            Some(versions) if is_version => {
                versions.insert(version.to_owned());
            }
            kept => *kept = None,
        }
    }

    /// `.tool-versions`: `node 20.1.0 18.0.0`.
    fn add_tool_versions(&mut self, text: &str) {
        for line in text.lines() {
            let mut words = line.split('#').next().unwrap_or_default().split_whitespace();
            let Some(tool) = words.next() else { continue };
            for version in words {
                self.add(tool, version);
            }
        }
    }

    /// The `[tools]` of a `mise.toml`.
    fn add_settings(&mut self, text: &str) {
        let Ok(settings) = text.parse::<toml::Table>() else {
            self.keeps_all = true;
            return;
        };
        let Some(tools) = settings.get("tools").and_then(toml::Value::as_table) else { return };
        for (tool, value) in tools {
            self.add_value(tool, value);
        }
    }

    /// `"20"`, `["3.12", "3.11"]`, `{ version = "1.22" }`.
    fn add_value(&mut self, tool: &str, value: &toml::Value) {
        match value {
            toml::Value::String(version) => self.add(tool, version),
            toml::Value::Array(all) => all.iter().for_each(|one| self.add_value(tool, one)),
            toml::Value::Table(table) => match table.get("version") {
                Some(version) => self.add_value(tool, version),
                None => self.add(tool, "?"),
            },
            other => self.add(tool, &other.to_string()),
        }
    }

    /// A name keeps what mise takes for it: `20` every 20.x.
    fn keeps(&self, tool: &str, version: &str) -> bool {
        if self.keeps_all {
            return true;
        }
        match self.tools.get(&folder_of(tool)) {
            None => false,
            Some(None) => true,
            Some(Some(pins)) => pins.iter().any(|pin| {
                let rest = version.strip_prefix(&**pin);
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '-', '+']))
            }),
        }
    }
}

/// `None`: there is no such file. An error: there is, and it can't be read.
fn text_of(path: &Path) -> Result<Option<String>, ()> {
    match Computer.look_through(path) {
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => return Err(()),
        Err(_) => return Ok(None),
        Ok(look) if look.kind == Kind::Folder => return Ok(None),
        // Reading would fetch it, or wait for a pipe.
        Ok(look) if look.is_in_the_cloud || look.kind != Kind::File => return Err(()),
        Ok(_) => {}
    }
    let mut text = String::new();
    let file = std::fs::File::open(path).map_err(|_| ())?;
    let length = file.take(LONGEST + 1).read_to_string(&mut text).map_err(|_| ())?;
    if length as u64 > LONGEST { Err(()) } else { Ok(Some(text)) }
}

/// The row of all old versions together: mise's own command removes them.
pub fn old_versions(files: &dyn Files, installs: &Path, pins: &Pins) -> Cache {
    const ID: &str = "mise-old";
    const NAME: &str = "Old mise tool versions";
    let mut paths = Vec::new();
    let mut words = Vec::new();
    // What mise links (`latest`, `20`) are names of the others.
    let folders = |folder: &Path| -> Vec<String> {
        let entries = entries(files, folder).into_iter();
        let folders = entries.filter(|entry| entry.look.kind == Kind::Folder);
        let names = folders.filter_map(|entry| entry.name.into_string().ok());
        // They become words of a command: a name that a shell reads otherwise
        // is left alone.
        names.filter(|name| !name.starts_with('.') && is_word(name)).collect()
    };
    for tool in folders(installs) {
        let mut versions = folders(&installs.join(&tool));
        versions.sort_by(|one, other| by_number(one, other));
        let newest = versions.last().cloned();
        let is_finished =
            |version: &&String| version.chars().all(|c| c.is_ascii_digit() || c == '.');
        let finished = versions.iter().rfind(is_finished).cloned();
        for version in versions {
            let name = Some(&version);
            if name != newest.as_ref() && name != finished.as_ref() && !pins.keeps(&tool, &version)
            {
                paths.push(installs.join(&tool).join(&version));
                words.push(format!("{tool}@{version}"));
            }
        }
    }
    if paths.is_empty() {
        let why = "only the newest of each tool and what your checkouts pin".to_owned();
        return Cache::new(ID, NAME, paths, Clean::Nothing(why), "");
    }
    let words = words.join(" ");
    let clean = Clean::Command {
        line: format!("mise uninstall {words}"),
        dry_run: Some(format!("mise uninstall --dry-run {words}")),
    };
    let note = "keeps each tool’s newest and every version that a known checkout’s mise.toml or \
                .tool-versions pins";
    Cache::new(ID, NAME, paths, clean, note)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::Disk;

    fn keeps(pins: &Pins, tool: &str) -> Vec<&'static str> {
        let all = ["3.1", "18.0.0", "20.1.0", "20.11.1", "200.0.0"];
        all.into_iter().filter(|version| pins.keeps(tool, version)).collect()
    }

    #[test]
    fn every_way_of_naming_a_version_keeps_it() {
        let mut pins = Pins::default();
        pins.add_settings(
            r#"
            [env]
            go = "18"
            [tools]
            node = "20"
            python = ["3.1", "v18.0.0"]
            java = { version = "18.0" }
            ruby = "lts"
            deno = "latest"
            "npm:@scope/cli" = "20.1.0"
            [tools.zig]
            version = "200"
            [tools.bun]
            os = ["linux"]
            "#,
        );
        assert_eq!(keeps(&pins, "node"), ["20.1.0", "20.11.1"], "and not 200");
        assert_eq!(keeps(&pins, "python"), ["3.1", "18.0.0"]);
        assert_eq!(keeps(&pins, "java"), ["18.0.0"]);
        assert_eq!(keeps(&pins, "ruby").len(), 5, "not a number: all of it");
        assert_eq!(keeps(&pins, "bun").len(), 5);
        assert_eq!(keeps(&pins, "npm-scope-cli"), ["20.1.0"]);
        assert_eq!(keeps(&pins, "zig"), ["200.0.0"]);
        assert!(keeps(&pins, "deno").is_empty() && keeps(&pins, "go").is_empty());
        pins.add_tool_versions("# node 3.1\nnode 18.0.0 3.1 # both\ngo\n");
        assert_eq!(keeps(&pins, "node").len(), 4);
        pins.add_settings("[tools\n");
        assert_eq!(keeps(&pins, "go").len(), 5, "not read: nothing is old");
    }

    #[test]
    fn a_checkouts_files_are_read_and_the_homes() {
        let folder = tempfile::tempdir().unwrap();
        let (home, shop) = (folder.path().join("home"), folder.path().join("shop"));
        let write = |path: PathBuf, text: &[u8]| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(home.join(".config/mise/config.toml"), b"[tools]\nnode = \"18\"\n");
        write(shop.join(".python-version"), b"3.1\n");
        write(shop.join("mise.toml/a"), b"a folder");
        let pins = Pins::read(&home, std::slice::from_ref(&shop));
        assert_eq!(keeps(&pins, "node"), ["18.0.0"]);
        assert_eq!(keeps(&pins, "python"), ["3.1"]);
        assert!(keeps(&pins, "go").is_empty());
        write(shop.join(".tool-versions"), b"\xff\xfe");
        assert_eq!(keeps(&Pins::read(&home, &[shop]), "go").len(), 5);
    }

    #[test]
    fn the_newest_of_each_stays() {
        let disk = Disk::default();
        for version in ["9.0.0", "10.0.0", "20.0.0", "20.0.0-rc.1", "18.0.0"] {
            disk.file(&format!("/m/node/{version}/bin/node"), 10);
        }
        disk.link("/m/node/latest")
            .file("/m/go/1; x/go", 1)
            .file("/m/go/1.22/go", 1)
            .file("/m/.hidden/1/x", 1);
        let mut pins = Pins::default();
        pins.add("node", "9");
        let row = old_versions(&disk, Path::new("/m"), &pins);
        let Clean::Command { line, dry_run } = &row.clean else { panic!("{row:?}") };
        assert_eq!(line, "mise uninstall node@10.0.0 node@18.0.0");
        assert_eq!(dry_run.as_deref(), Some("mise uninstall --dry-run node@10.0.0 node@18.0.0"));
        assert_eq!(row.paths.len(), 2);
        pins.keeps_all = true;
        let row = old_versions(&disk, Path::new("/m"), &pins);
        assert!(matches!(row.clean, Clean::Nothing(_)) && row.paths.is_empty());
    }
}
