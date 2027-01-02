//! A key with its modifiers, written as keybindings.json has it:
//! `cmd+shift+d`, `ctrl+alt+left`, `cmd+=`, VS Code's form (Swift's
//! `KeyCombo`, its parts that know no system).

use std::fmt;

use crate::keybindings::System;

/// One key and the modifiers held with it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    pub control: bool,
    pub option: bool,
    pub shift: bool,
    pub command: bool,
    /// A character (`d`, `[`, `=`) or a named key (`enter`, `up`, `f5`).
    pub key: String,
}

/// The keys named rather than typed.
pub const NAMED_KEYS: &[&str] = &[
    "enter",
    "tab",
    "space",
    "escape",
    "backspace",
    "delete",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
];

/// The characters a US keyboard has keys of: what a system-wide hot key can
/// be registered for.
const US_CHARACTERS: &str = "abcdefghijklmnopqrstuvwxyz0123456789-=[]\\;',./`";

impl KeyCombo {
    /// `cmd+shift+d`; `None` when it isn't one key with modifiers. Any case,
    /// space around it; the key may itself be `+` (`cmd++`).
    pub fn parse(text: &str) -> Option<KeyCombo> {
        let trimmed = crate::trim_spaces(text).to_lowercase();
        let mut parts: Vec<&str> = trimmed.split('+').collect();
        if trimmed.ends_with("++") {
            parts.truncate(parts.len().saturating_sub(2));
            parts.push("+");
        }
        let last = parts.pop().filter(|it| !it.is_empty())?;
        let mut combo = KeyCombo {
            control: false,
            option: false,
            shift: false,
            command: false,
            key: String::new(),
        };
        for part in parts {
            match part {
                "cmd" | "command" | "super" => combo.command = true,
                "shift" => combo.shift = true,
                "alt" | "opt" | "option" => combo.option = true,
                "ctrl" | "control" => combo.control = true,
                _ => return None,
            }
        }
        if last.chars().count() != 1 && !NAMED_KEYS.contains(&last) {
            return None;
        }
        combo.key = last.to_owned();
        Some(combo)
    }

    /// As keybindings.json writes it, the modifiers in a fixed order.
    pub fn text(&self) -> String {
        format!("{}{}", self.prefix(["ctrl+", "alt+", "shift+", "cmd+"]), self.key)
    }

    /// As menus show it: ⌃⌥⇧⌘ and the key.
    pub fn display(&self) -> String {
        format!("{}{}", self.modifiers_display(), display_name(&self.key))
    }

    /// As `system` writes it: ⌃⌥⇧⌘ on the Mac, `Ctrl+Shift+T` on Linux, with
    /// the Windows key `Win+` on Windows and `Super+` on Linux.
    pub fn display_on(&self, system: System) -> String {
        let command = match system {
            System::Mac => return self.display(),
            System::Windows => "Win+",
            System::Linux => "Super+",
        };
        let name = match self.key.as_str() {
            "enter" => "Enter",
            "tab" => "Tab",
            "space" => "Space",
            "escape" => "Esc",
            "backspace" => "Backspace",
            "delete" => "Delete",
            "up" => "Up",
            "down" => "Down",
            "left" => "Left",
            "right" => "Right",
            "home" => "Home",
            "end" => "End",
            "pageup" => "PageUp",
            "pagedown" => "PageDown",
            other => {
                return self.prefix(["Ctrl+", "Alt+", "Shift+", command]) + &other.to_uppercase();
            }
        };
        self.prefix(["Ctrl+", "Alt+", "Shift+", command]) + name
    }

    /// The modifiers alone, as menus show them: ⌃⌥⇧⌘.
    pub fn modifiers_display(&self) -> String {
        self.prefix(["⌃", "⌥", "⇧", "⌘"])
    }

    /// As a Ghostty keybind's trigger: `super+shift+d`, `super+arrow_up`.
    pub fn ghostty(&self) -> String {
        let name = match self.key.as_str() {
            "up" | "down" | "left" | "right" => format!("arrow_{}", self.key),
            "pageup" => "page_up".to_owned(),
            "pagedown" => "page_down".to_owned(),
            other => other.to_owned(),
        };
        format!("{}{name}", self.prefix(["ctrl+", "alt+", "shift+", "super+"]))
    }

    /// Whether a US keyboard has a key for it, so that a system-wide hot key
    /// can be registered for it.
    pub fn has_key_code(&self) -> bool {
        NAMED_KEYS.contains(&self.key.as_str())
            || (self.key.chars().count() == 1
                && self.key.chars().all(|c| US_CHARACTERS.contains(c)))
    }

    fn prefix(&self, [control, option, shift, command]: [&str; 4]) -> String {
        let mut out = String::new();
        for (held, word) in [
            (self.control, control),
            (self.option, option),
            (self.shift, shift),
            (self.command, command),
        ] {
            if held {
                out.push_str(word);
            }
        }
        out
    }
}

impl fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}

fn display_name(key: &str) -> String {
    match key {
        "enter" => "↩",
        "tab" => "⇥",
        "space" => "Space",
        "escape" => "⎋",
        "backspace" => "⌫",
        "delete" => "⌦",
        "up" => "↑",
        "down" => "↓",
        "left" => "←",
        "right" => "→",
        "home" => "Home",
        "end" => "End",
        "pageup" => "Page Up",
        "pagedown" => "Page Down",
        other => return other.to_uppercase(),
    }
    .to_owned()
}

/// Keys every app needs (editing, quitting, closing, hiding, switching apps,
/// Spotlight), refused for a system-wide hot key: taken, they would stop
/// working everywhere.
pub const REFUSED_HOT_KEYS: &[&str] = &[
    "cmd+c",
    "cmd+v",
    "cmd+x",
    "cmd+z",
    "cmd+a",
    "cmd+q",
    "cmd+w",
    "cmd+tab",
    "cmd+space",
    "cmd+h",
    "cmd+m",
];

/// Whether `combo` is one of [`REFUSED_HOT_KEYS`].
pub fn refuses_hot_key(combo: &KeyCombo) -> bool {
    REFUSED_HOT_KEYS.contains(&combo.text().as_str())
}

/// Two keys, one after the other (`cmd+j d`): the first taken from the
/// terminal and held, the second done (Swift's `KeySequence`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeySequence {
    pub first: KeyCombo,
    pub second: KeyCombo,
}

impl KeySequence {
    /// Exactly two keys with space between; else `None`.
    pub fn parse(text: &str) -> Option<KeySequence> {
        let steps: Vec<&str> = text.split_whitespace().collect();
        let [first, second] = steps.as_slice() else { return None };
        Some(KeySequence { first: KeyCombo::parse(first)?, second: KeyCombo::parse(second)? })
    }

    pub fn text(&self) -> String {
        format!("{} {}", self.first.text(), self.second.text())
    }

    pub fn display(&self) -> String {
        format!("{} {}", self.first.display(), self.second.display())
    }

    /// As `system` writes it ([`KeyCombo::display_on`]).
    pub fn display_on(&self, system: System) -> String {
        format!("{} {}", self.first.display_on(system), self.second.display_on(system))
    }

    /// Why it can't be bound whatever else is; `None` when it can. The first
    /// key is taken from the terminal, so it has ⌘, ⌃ or ⌥ (or is an F key);
    /// Esc is how a held one is given up.
    pub fn refusal(&self) -> Option<&'static str> {
        let function_key = self.first.key.starts_with('f') && self.first.key.chars().count() > 1;
        if !self.first.command && !self.first.control && !self.first.option && !function_key {
            return Some("its first key needs Command, Control or Option");
        }
        if self.second.key == "escape" {
            return Some("Esc gives a held key up, so it can't be the second");
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_written_as_its_system_writes_it() {
        let said = |text: &str, system| KeyCombo::parse(text).unwrap().display_on(system);
        assert_eq!(said("ctrl+shift+t", System::Mac), "⌃⇧T");
        assert_eq!(said("ctrl+shift+t", System::Linux), "Ctrl+Shift+T");
        assert_eq!(said("cmd+alt+enter", System::Windows), "Alt+Win+Enter");
        assert_eq!(said("cmd+up", System::Linux), "Super+Up");
        assert_eq!(said("f5", System::Linux), "F5");
        let two = KeySequence::parse("ctrl+k ctrl+0").unwrap();
        assert_eq!(two.display_on(System::Windows), "Ctrl+K Ctrl+0");
    }
}
