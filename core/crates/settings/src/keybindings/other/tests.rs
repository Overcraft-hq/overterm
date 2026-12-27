use std::collections::BTreeMap;

use super::*;
use crate::keybindings::COMMANDS;
use crate::keys::{KeyCombo, KeySequence};

/// Ghostty's own defaults on Linux and Windows, as `ghostty-config` has them.
const GHOSTTY_OTHER: &str = include_str!("../../../../ghostty-config/src/keybinds-other.txt");

const OTHERS: [System; 2] = [System::Linux, System::Windows];

/// A key as one or two combos.
fn steps(text: &str) -> Vec<KeyCombo> {
    if let Some(one) = KeyCombo::parse(text) {
        return vec![one];
    }
    let two = KeySequence::parse(text).unwrap_or_else(|| panic!("{text} is no key"));
    vec![two.first, two.second]
}

fn keyed(system: System) -> impl Iterator<Item = (&'static Command, &'static str)> {
    COMMANDS.iter().filter_map(move |it| it.key_on(system).map(|key| (it, key)))
}

/// Where a key is heard, for one being on another there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Scope {
    Window,
    /// The editor and fields: [`Place::Text`] and [`Place::Editor`].
    Typing,
    Browser,
}

fn scope(place: Place) -> Scope {
    match place {
        Place::Window => Scope::Window,
        Place::Text | Place::Editor => Scope::Typing,
        Place::Browser => Scope::Browser,
    }
}

#[test]
fn every_command_has_its_row_in_order() {
    let ids: Vec<&str> = OTHER_KEYS.iter().map(|it| it.id).collect();
    let commands: Vec<&str> = COMMANDS.iter().map(|it| it.id).collect();
    assert_eq!(ids, commands);
}

#[test]
fn every_key_is_one_the_file_can_hold() {
    for system in OTHERS {
        for (command, key) in keyed(system) {
            let parsed = KeyCombo::parse(key).map(|it| it.text()).or_else(|| {
                let two = KeySequence::parse(key)?;
                assert_eq!(two.refusal(), None, "{}: {key}", command.id);
                Some(two.text())
            });
            assert_eq!(
                parsed.as_deref(),
                Some(key),
                "{} on {system:?}, as the file writes it",
                command.id
            );
        }
    }
}

#[test]
fn no_two_commands_share_a_key_where_both_are_heard() {
    for system in OTHERS {
        let mut seen: BTreeMap<(Scope, String), &str> = BTreeMap::new();
        for (command, key) in keyed(system) {
            let at = (scope(command.place()), key.to_owned());
            if let Some(other) = seen.insert(at, command.id) {
                panic!("{key} on {system:?}: {other} and {}", command.id);
            }
        }
    }
}

#[test]
fn a_leading_key_is_nothing_else_where_it_leads() {
    for system in OTHERS {
        let all: Vec<_> = keyed(system).collect();
        for (command, key) in &all {
            let Some(two) = KeySequence::parse(key) else { continue };
            let lead = two.first.text();
            // Leads of the window's are heard in the editor and the browser too.
            let heard = |it: &Command| {
                let (mine, theirs) = (scope(command.place()), scope(it.place()));
                mine == theirs || mine == Scope::Window
            };
            for (other, other_key) in &all {
                assert!(
                    !(heard(other) && **other_key == lead),
                    "{lead} leads {} on {system:?}, and is {} too",
                    command.id,
                    other.id
                );
            }
        }
    }
}

/// The editor's and the browser's keys that are a window's key too: there
/// theirs, elsewhere the window's, as on the Mac (⌘D, ⌘W).
const SHADOWS: &[(&str, &str, &str)] = &[
    ("ctrl+shift+o", "editor.goToSymbol", "splits.right"),
    ("ctrl+shift+enter", "editor.insertLineAbove", "splits.zoom"),
    ("ctrl+shift+k", "editor.deleteLine", "terminal.clear"),
    ("ctrl+shift+m", "editor.problems", "terminal.copyMode"),
    ("ctrl+shift+l", "editor.selectAll", "terminal.rerun"),
    ("ctrl+shift+t", "browser.reopenPage", "tabs.new"),
    ("ctrl+shift+r", "browser.reloadFromOrigin", "tabs.reopenClosed"),
];

#[test]
fn what_the_editor_and_the_browser_take_from_the_window_is_named() {
    for system in OTHERS {
        let window: BTreeMap<&str, &str> = keyed(system)
            .filter(|(it, _)| it.place() == Place::Window)
            .map(|(it, key)| (key, it.id))
            .collect();
        let mut found = Vec::new();
        for (command, key) in keyed(system).filter(|(it, _)| it.place() != Place::Window) {
            if let Some(theirs) = window.get(key) {
                found.push((key, command.id, *theirs));
            }
        }
        found.sort_unstable();
        let mut named = SHADOWS.to_vec();
        named.sort_unstable();
        assert_eq!(found, named, "{system:?}");
    }
}

fn reserved(system: System, combo: &KeyCombo, place: Place) -> Option<&'static str> {
    let text = combo.text();
    let listed = match system {
        System::Linux => RESERVED_LINUX,
        System::Windows => RESERVED_WINDOWS,
        System::Mac => &[],
    };
    if listed.contains(&text.as_str()) {
        return Some("the system's or a desktop's");
    }
    if combo.command {
        return Some("Super and the Windows key are the desktop's");
    }
    let is_digit = combo.key.chars().count() == 1 && combo.key.chars().all(|c| c.is_ascii_digit());
    if combo.control && combo.shift && !combo.option && is_digit {
        return Some("Ctrl+Shift and a digit switch keyboard layouts on Windows");
    }
    if combo.control && combo.option {
        let arrow = matches!(combo.key.as_str(), "up" | "down" | "left" | "right");
        if system == System::Linux {
            return Some("Ctrl+Alt is the desktop's");
        }
        if !(arrow && place == Place::Editor) {
            return Some("Ctrl+Alt is AltGr on Windows");
        }
    }
    None
}

#[test]
fn no_default_is_on_a_key_the_system_holds() {
    for system in OTHERS {
        for (command, key) in keyed(system) {
            if GHOSTTY_KEPT.contains(&key) {
                continue;
            }
            for step in steps(key) {
                if let Some(why) = reserved(system, &step, command.place()) {
                    panic!("{} on {system:?}: {key} — {why}", command.id);
                }
            }
        }
    }
}

#[test]
fn a_window_key_leaves_the_programs_in_a_terminal_theirs() {
    for system in OTHERS {
        for (command, key) in keyed(system).filter(|(it, _)| it.place() == Place::Window) {
            if GHOSTTY_KEPT.contains(&key) {
                continue;
            }
            let first = &steps(key)[0];
            assert!(
                first.control && first.shift && !first.option && !first.command,
                "{} on {system:?}: {key} would be taken from what runs in a terminal",
                command.id
            );
        }
    }
}

#[test]
fn a_text_key_is_the_systems_own_and_never_a_terminals() {
    for system in OTHERS {
        for id in TEXT_COMMANDS {
            let command = crate::keybindings::command(id).expect("a command");
            assert_eq!(command.place(), Place::Text);
            let key = KeyCombo::parse(command.key_on(system).expect("a key")).expect("one key");
            assert!(key.control && !key.shift && !key.option && !key.command, "{id}: {key}");
        }
    }
}

/// Ghostty's own default on these systems for `combo`, by its action.
fn ghostty_action(combo: &KeyCombo) -> Option<&'static str> {
    let trigger = combo.ghostty();
    GHOSTTY_OTHER.lines().skip(1).find_map(|line| {
        let line = line.strip_prefix("performable:").unwrap_or(line);
        // The trigger may end in `=` itself: the action begins with a letter.
        let at = line.char_indices().position(|(i, c)| {
            c == '=' && line[i + 1..].starts_with(|c: char| c.is_ascii_alphabetic())
        })?;
        let (key, action) = (&line[..at], &line[at + 1..]);
        (key == trigger).then_some(action)
    })
}

/// A window key on Ghostty's for another action, kept for the same purpose.
const GHOSTTY_SAME: &[(&str, &str)] =
    &[("tabs.close", "close_tab"), ("palette.show", "toggle_command_palette")];

#[test]
fn a_window_key_is_not_one_ghostty_has_for_something_else() {
    // The window gives way to what Ghostty has on the same key, so ours
    // would never be heard.
    for system in OTHERS {
        for (command, key) in keyed(system).filter(|(it, _)| it.place() == Place::Window) {
            let first = &steps(key)[0];
            let Some(action) = ghostty_action(first) else { continue };
            let same =
                command.ghostty == Some(action) || GHOSTTY_SAME.contains(&(command.id, action));
            assert!(same, "{} on {system:?}: {key} is Ghostty's {action}", command.id);
        }
    }
}

#[test]
fn ghosttys_actions_keep_ghosttys_keys() {
    let ghostty = |id: &str| {
        let command = crate::keybindings::command(id).expect("a command");
        ghostty_action(
            &KeyCombo::parse(command.key_on(System::Linux).expect("a key")).expect("one"),
        )
    };
    assert_eq!(ghostty("tabs.new"), Some("new_tab"));
    assert_eq!(ghostty("splits.right"), Some("new_split:right"));
    assert_eq!(ghostty("splits.next"), Some("goto_split:next"));
    assert_eq!(ghostty("terminal.promptPrevious"), Some("jump_to_prompt:-1"));
    assert_eq!(ghostty("window.close"), Some("close_window"));
    assert_eq!(ghostty("app.settings"), Some("open_config"));
}

/// Commands with a key on the Mac that have none on Linux and Windows, each
/// for a reason written beside it in the table.
const NONE_OFF_THE_MAC: &[&str] = &[
    "app.hide",
    "app.hideOthers",
    "columns.terminal",
    "columns.editor",
    "columns.right",
    "columns.inbox",
    "columns.next",
    "columns.previous",
    "git.fetch",
    "git.pull",
    "git.pullRebase",
    "git.push",
    "git.commit",
    "git.stash",
    "git.newBranch",
    "pullRequests.inbox",
    "browser.privatePage",
    "browser.timeline",
    "browser.stop",
    "file.saveAll",
    "window.minimize",
];

/// The same on Linux alone.
const NONE_ON_LINUX: &[&str] = &["editor.duplicateLineUp", "editor.duplicateLineDown"];

#[test]
fn a_mac_key_left_behind_is_named() {
    for system in OTHERS {
        let mut dropped: Vec<&str> = COMMANDS
            .iter()
            .filter(|it| it.key.is_some() && it.key_on(system).is_none())
            .map(|it| it.id)
            .collect();
        dropped.sort_unstable();
        let mut named = NONE_OFF_THE_MAC.to_vec();
        if system == System::Linux {
            named.extend(NONE_ON_LINUX);
        }
        named.sort_unstable();
        assert_eq!(dropped, named, "{system:?}");
    }
}

#[test]
fn only_the_editor_gains_a_key_the_mac_has_not() {
    for system in OTHERS {
        for (command, key) in keyed(system).filter(|(it, _)| it.key.is_none()) {
            assert_eq!(command.place(), Place::Editor, "{}: {key}", command.id);
        }
    }
}

#[test]
fn the_mac_keeps_its_own() {
    for command in COMMANDS {
        assert_eq!(command.key_on(System::Mac), command.key);
    }
}

#[test]
fn the_window_s_keys_are_kept() {
    // What `overterm-window` and docs/rust.md (Keys) had decided before.
    for (id, key) in [
        ("tabs.reopenClosed", "ctrl+shift+r"),
        ("tabs.nextAttention", "ctrl+shift+y"),
        ("tabs.info", "ctrl+shift+x t"),
        ("tabs.peek", "ctrl+shift+x o"),
        ("inbox.show", "ctrl+shift+x i"),
        ("sidebar.toggle", "ctrl+shift+b"),
        ("groups.new", "ctrl+shift+g n"),
        ("groups.goto9", "ctrl+shift+g 9"),
        ("columns.sidebar", "ctrl+shift+s"),
        ("tabs.back", "ctrl+shift+["),
        ("agents.askSelection", "ctrl+shift+d"),
        ("terminal.commands", "ctrl+shift+h"),
        ("terminal.clear", "ctrl+shift+k"),
        ("palette.show", "ctrl+shift+p"),
    ] {
        let command = crate::keybindings::command(id).expect("a command");
        assert_eq!(command.key_on(System::Linux), Some(key), "{id}");
        assert_eq!(command.key_on(System::Windows), Some(key), "{id}");
    }
}

struct Empty;

impl crate::keybindings::KeyFile for Empty {
    fn read(&self) -> Option<String> {
        None
    }

    fn write(&mut self, _: &str) -> bool {
        false
    }
}

#[test]
fn the_file_is_read_over_this_systems_defaults() {
    use crate::keybindings::{Keybindings, command};
    let linux = Keybindings::load_on(System::Linux, Empty, |_| None);
    let key = |id| linux.key_for(command(id).expect("a command")).map(|it| it.text());
    assert_eq!(key("tabs.new").as_deref(), Some("ctrl+shift+t"));
    assert_eq!(key("edit.copy").as_deref(), Some("ctrl+c"));
    // Two keys aren't one, and are told apart.
    assert_eq!(key("tabs.info"), None);
    let info = linux.default_sequence(command("tabs.info").expect("a command"));
    assert_eq!(info.map(|it| it.text()).as_deref(), Some("ctrl+shift+x t"));
    // Ghostty's, where neither has a key: the terminal's search.
    assert_eq!(key("search.terminal").as_deref(), Some("ctrl+shift+f"));
    let mac = Keybindings::load(Empty, |_| None);
    assert_eq!(mac.system(), System::Mac);
    let copy = mac.key_for(command("edit.copy").expect("a command"));
    assert_eq!(copy.map(|it| it.text()).as_deref(), Some("cmd+c"));
}
