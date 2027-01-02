//! keybindings.json, VS Code's way (Swift's `Keybindings`): a list of
//! `{ "key", "command" }`, each adding a binding; `-command` takes that key
//! from it. One key a command, a menu item holds one, so the last entry
//! wins; a two-step key is beside it, never instead. Its file goes through
//! [`KeyFile`]; Ghostty's own defaults are asked of the caller.

mod commands;
mod other;

pub use commands::COMMANDS;
pub use other::{
    GHOSTTY_KEPT, OTHER_KEYS, OtherKeys, Place, RESERVED_LINUX, RESERVED_WINDOWS, System,
    TEXT_COMMANDS, other_keys,
};

use serde_json::Value as Json;

use crate::keys::{KeyCombo, KeySequence};
use crate::read;
use crate::value::quoted;

/// Something a key can do: a menu item (by id), a Ghostty action in the
/// terminal, or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub id: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    /// Its default key; `None` for Ghostty's own actions, whose default is
    /// what the person's Ghostty config (or Ghostty) binds.
    pub key: Option<&'static str>,
    /// The Ghostty action that also binds the default key, or, for a
    /// terminal-only command, is the command.
    pub ghostty: Option<&'static str>,
    /// A menu item carries it.
    pub menu: bool,
    /// Only while the editor has the keyboard: the editor takes the key
    /// before the menu, and the terminal never sees it.
    pub editor: bool,
    /// Only while the browser has the keyboard; its menu item carries no key.
    pub browser: bool,
}

impl Command {
    /// Commands in one scope may not share a key; across scopes they do by
    /// design (⌘W: the editor's Close File, the window's Close).
    pub fn shares_scope(&self, other: &Command) -> bool {
        self.editor == other.editor && self.browser == other.browser
    }

    /// What the page's search reads, lowercased.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || [self.title, self.group, self.id]
                .iter()
                .any(|field| field.to_lowercase().contains(&query))
    }
}

/// The command of `id`.
pub fn command(id: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|command| command.id == id)
}

/// The groups, in the page's order.
pub const GROUPS: &[&str] = &[
    "Overterm", "Tabs", "Groups", "Panes", "Panels", "Git", "Editing", "Terminal", "Window",
    "Editor",
];

/// Ghostty's defaults for the actions it binds as "performable", which its
/// config doesn't report: not knowing ⌘F was the terminal's search, the menu
/// had Ghostty let go of it.
pub const PERFORMABLE_DEFAULTS: &[(&str, &str)] =
    &[("start_search", "cmd+f"), ("search_selection", "cmd+e"), ("end_search", "shift+cmd+f")];

/// The same on Linux and Windows (Ghostty's `Keybinds.init` there).
pub const PERFORMABLE_DEFAULTS_OTHER: &[(&str, &str)] =
    &[("start_search", "ctrl+shift+f"), ("end_search", "escape")];

/// keybindings.json.
pub trait KeyFile {
    fn read(&self) -> Option<String>;
    /// False when it couldn't be written.
    fn write(&mut self, text: &str) -> bool;
}

/// One line of the file, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub command: String,
}

/// A two-step key and what it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceBinding {
    pub sequence: KeySequence,
    pub command: String,
}

/// Ghostty's own key for an action, without Overterm's overrides.
pub type GhosttyDefault = Box<dyn Fn(&str) -> Option<KeyCombo>>;

/// The keys in effect.
pub struct Keybindings<F: KeyFile> {
    file: F,
    system: System,
    ghostty_default: GhosttyDefault,
    entries: Vec<Entry>,
    problems: Vec<String>,
    parses: bool,
}

const HEADER: &str = "// Overterm keybindings (Settings ▸ Keyboard Shortcuts writes this file; editing it by hand works too).\n// { \"key\": \"cmd+shift+d\", \"command\": \"splits.down\" } binds a key; \"-splits.down\" removes that key from it.\n// Two keys, one after the other: { \"key\": \"cmd+j d\", \"command\": \"splits.down\" }.";

impl<F: KeyFile> Keybindings<F> {
    /// The file as it is, over the Mac's defaults, as the Swift app has
    /// them; `ghostty_default` says Ghostty's own key for an action, without
    /// Overterm's overrides.
    pub fn load(
        file: F,
        ghostty_default: impl Fn(&str) -> Option<KeyCombo> + 'static,
    ) -> Keybindings<F> {
        Keybindings::load_on(System::Mac, file, ghostty_default)
    }

    /// The same with `system`'s defaults ([`Command::key_on`]).
    pub fn load_on(
        system: System,
        file: F,
        ghostty_default: impl Fn(&str) -> Option<KeyCombo> + 'static,
    ) -> Keybindings<F> {
        let text = file.read();
        let mut keys = Keybindings {
            file,
            system,
            ghostty_default: Box::new(ghostty_default),
            entries: Vec::new(),
            problems: Vec::new(),
            parses: true,
        };
        keys.apply(text.as_deref().unwrap_or(""));
        keys
    }

    pub fn file(&self) -> &F {
        &self.file
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// The file's text, a fresh one when there is none.
    pub fn file_text(&self) -> String {
        self.file.read().unwrap_or_else(|| text_of(&[]))
    }

    pub fn system(&self) -> System {
        self.system
    }

    /// Its default key: its own on this system, else Ghostty's for its
    /// action. A default of two keys is [`Keybindings::default_sequence`].
    pub fn default_key(&self, command: &Command) -> Option<KeyCombo> {
        if let Some(text) = command.key_on(self.system) {
            return KeyCombo::parse(text);
        }
        let action = command.ghostty?;
        let performable = match self.system {
            System::Mac => PERFORMABLE_DEFAULTS,
            System::Linux | System::Windows => PERFORMABLE_DEFAULTS_OTHER,
        };
        (self.ghostty_default)(action).or_else(|| {
            performable
                .iter()
                .find(|(name, _)| *name == action)
                .and_then(|(_, key)| KeyCombo::parse(key))
        })
    }

    /// Its default of two keys, one after the other: the editor's
    /// `ctrl+k ctrl+0` on Linux and Windows. None on the Mac.
    pub fn default_sequence(&self, command: &Command) -> Option<KeySequence> {
        command.key_on(self.system).and_then(KeySequence::parse)
    }

    /// The key that does it now: the file's last word on it, else the default.
    pub fn key_for(&self, command: &Command) -> Option<KeyCombo> {
        self.key_in(command, &self.entries)
    }

    fn key_in(&self, command: &Command, entries: &[Entry]) -> Option<KeyCombo> {
        let mut key = self.default_key(command);
        for entry in entries.iter().filter(|entry| KeySequence::parse(&entry.key).is_none()) {
            if entry.command == command.id {
                key = KeyCombo::parse(&entry.key);
            } else if entry.command.strip_prefix('-') == Some(command.id)
                && KeyCombo::parse(&entry.key) == key
            {
                key = None;
            }
        }
        key
    }

    pub fn is_changed(&self, command: &Command) -> bool {
        self.key_for(command) != self.default_key(command)
    }

    /// Other commands on the same key in its scope. Two defaults sharing one
    /// is by design (⌘F: the editor's find, the terminal's search); only a
    /// key someone chose is a clash.
    pub fn conflicts(&self, command: &Command) -> Vec<&'static Command> {
        let Some(key) = self.key_for(command) else { return Vec::new() };
        COMMANDS
            .iter()
            .filter(|other| {
                other.id != command.id
                    && other.shares_scope(command)
                    && self.key_for(other).as_ref() == Some(&key)
                    && (self.is_changed(command) || self.is_changed(other))
            })
            .collect()
    }

    /// The commands on `key` now besides `command`, in its scope: who a key
    /// being recorded is taken from.
    pub fn holders(&self, key: &KeyCombo, besides: &Command) -> Vec<&'static Command> {
        COMMANDS
            .iter()
            .filter(|other| {
                other.id != besides.id
                    && other.shares_scope(besides)
                    && self.key_for(other).as_ref() == Some(key)
            })
            .collect()
    }

    /// Binds `key` to `command`; `None` leaves it without one.
    pub fn set(&mut self, command: &Command, key: Option<&KeyCombo>) {
        if self.parses {
            let entries = self.binding(command, key, &self.entries);
            self.save(&text_of(&entries));
        }
    }

    /// Binds `key` to `command` and takes it from `others`, in one write:
    /// each keeps its other key, its default when the key taken was given,
    /// and only loses this one.
    pub fn reassign(&mut self, command: &Command, key: &KeyCombo, others: &[&Command]) {
        if !self.parses {
            return;
        }
        let mut kept = self.binding(command, Some(key), &self.entries);
        for other in others.iter().filter(|other| other.id != command.id) {
            kept.retain(|entry| {
                !(entry.command == other.id && KeyCombo::parse(&entry.key).as_ref() == Some(key))
            });
            if self.key_in(other, &kept).as_ref() == Some(key) {
                kept.push(Entry { key: key.text(), command: format!("-{}", other.id) });
            }
        }
        self.save(&text_of(&kept));
    }

    /// `entries` with `command` on `key` (`None`: none), as few lines as say it.
    fn binding(&self, command: &Command, key: Option<&KeyCombo>, entries: &[Entry]) -> Vec<Entry> {
        let unbind = format!("-{}", command.id);
        let mut kept: Vec<Entry> = entries
            .iter()
            .filter(|entry| {
                (entry.command != command.id && entry.command != unbind)
                    || KeySequence::parse(&entry.key).is_some()
            })
            .cloned()
            .collect();
        let fallback = self.default_key(command);
        if key != fallback.as_ref() {
            match (key, fallback) {
                (Some(key), _) => {
                    kept.push(Entry { key: key.text(), command: command.id.to_owned() })
                }
                (None, Some(fallback)) => {
                    kept.push(Entry { key: fallback.text(), command: unbind })
                }
                (None, None) => {}
            }
        }
        kept
    }

    pub fn reset(&mut self, command: &Command) {
        if self.parses {
            let unbind = format!("-{}", command.id);
            let kept: Vec<Entry> = self
                .entries
                .iter()
                .filter(|entry| entry.command != command.id && entry.command != unbind)
                .cloned()
                .collect();
            self.save(&text_of(&kept));
        }
    }

    pub fn reset_all(&mut self) {
        self.save(&text_of(&[]));
    }

    /// The JSON view's Save. False when the file couldn't be written:
    /// nothing applied.
    pub fn save(&mut self, text: &str) -> bool {
        if !self.file.write(text) {
            return false;
        }
        self.apply(text);
        true
    }

    /// Reads the file again after someone else wrote it.
    pub fn reload(&mut self) {
        let text = self.file.read();
        self.apply(text.as_deref().unwrap_or(""));
    }

    fn apply(&mut self, text: &str) {
        let list = match read::array(text) {
            Ok(list) => list,
            Err(error) => {
                self.parses = false;
                self.problems = vec![format!(
                    "keybindings.json doesn't parse, so the shortcuts stay as they were until it does: {}",
                    error.message
                )];
                return;
            }
        };
        self.parses = true;
        let mut parsed = Vec::new();
        let mut found = Vec::new();
        for (index, item) in list.iter().enumerate() {
            let number = index + 1;
            let (Some(key), Some(command)) = (
                item.get("key").and_then(Json::as_str),
                item.get("command").and_then(Json::as_str),
            ) else {
                found.push(format!("Entry {number} needs a \"key\" and a \"command\"."));
                continue;
            };
            if KeyCombo::parse(key).is_none() && KeySequence::parse(key).is_none() {
                found.push(format!("\"{key}\" isn't a key Overterm can bind (entry {number})."));
                continue;
            }
            let id = command.strip_prefix('-').unwrap_or(command);
            if self::command(id).is_none() {
                found.push(format!(
                    "\"{command}\" isn't a command Overterm knows (entry {number})."
                ));
                continue;
            }
            parsed.push(Entry { key: key.to_owned(), command: command.to_owned() });
        }
        self.problems = found;
        self.entries = parsed;
    }

    /// The two-step keys the file gives, in its order, each beside its
    /// command's single key; `-command` takes one away again.
    pub fn sequences(&self) -> Vec<SequenceBinding> {
        let mut found: Vec<SequenceBinding> = Vec::new();
        for entry in &self.entries {
            let Some(sequence) = KeySequence::parse(&entry.key) else { continue };
            let (command, adds) = match entry.command.strip_prefix('-') {
                Some(command) => (command.to_owned(), false),
                None => (entry.command.clone(), true),
            };
            found.retain(|it| !(it.sequence == sequence && it.command == command));
            if adds {
                found.push(SequenceBinding { sequence, command });
            }
        }
        found
    }

    /// Ghostty's lines for what differs from the defaults. A menu command's
    /// key is the menu's: Ghostty lets go of its old key and of the new one,
    /// else it would take the key first, in the terminal. A terminal
    /// command's is Ghostty's: the old key let go, the new one bound. Every
    /// unbind comes before every bind: Ghostty applies them in order.
    pub fn ghostty_lines(&self) -> Vec<String> {
        // Keys a terminal command of ours holds on purpose (⌘F is the
        // editor's find and the terminal's search).
        let terminal_keys: Vec<String> = COMMANDS
            .iter()
            .filter(|command| !command.menu && command.ghostty.is_some())
            .filter_map(|command| self.key_for(command).map(|key| key.ghostty()))
            .collect();
        let mut lines = Vec::new();
        let mut binds = Vec::new();
        for command in COMMANDS.iter().filter(|command| !command.browser) {
            let new = self.key_for(command);
            if let Some(action) = command.ghostty
                && let Some(mine) = (self.ghostty_default)(action)
                && Some(&mine) != new.as_ref()
            {
                lines.push(format!("keybind = {}=unbind", mine.ghostty()));
            }
            let Some(new) = new else { continue };
            if command.menu {
                if (command.ghostty.is_none() || self.is_changed(command))
                    && !terminal_keys.contains(&new.ghostty())
                {
                    lines.push(format!("keybind = {}=unbind", new.ghostty()));
                }
            } else if let Some(action) = command.ghostty
                && (self.is_changed(command)
                    || (self.ghostty_default)(action).as_ref() != Some(&new))
            {
                binds.push(format!("keybind = {}={action}", new.ghostty()));
            }
        }
        lines.extend(binds);
        lines
    }
}

/// The file holding `entries`, with the header that says how to write it.
pub fn text_of(entries: &[Entry]) -> String {
    if entries.is_empty() {
        return format!("{HEADER}\n[\n]\n");
    }
    let lines: Vec<String> = entries
        .iter()
        .map(|entry| {
            format!(
                "  {{ \"key\": {}, \"command\": {} }}",
                quoted(&entry.key),
                quoted(&entry.command)
            )
        })
        .collect();
    format!("{HEADER}\n[\n{}\n]\n", lines.join(",\n"))
}
