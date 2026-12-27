//! Keys. Ghostty's come from the person's configuration and mean what they
//! mean there; what Ghostty has no action for is the window's own, on a key
//! that nothing of theirs is on.

use ghostty_config::{Action, BoundKey, Keybinds, Modifiers, Trigger};
use gpui::{App, KeyBinding, KeyBindingContextPredicate, Keystroke};

use crate::commands::{self, Nevermind};
use crate::panel::About;

/// A panel or a page, by its id: shown, or put away when it has the keyboard.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = window, no_json)]
pub struct ShowPanel(pub &'static str);

/// The name the window has for the keyboard.
pub(crate) const CONTEXT: &str = "OvertermWindow";
/// One that nothing has: see [`only_shown`].
const NOWHERE: &str = "OvertermNowhere";

/// Of a Mac's key and the others', the one this system has.
pub(crate) fn here(mac: &'static str, other: Option<&'static str>) -> Option<&'static str> {
    if cfg!(target_os = "macos") { Some(mac) } else { other }
}

/// What may follow a key that is the first of two: the second, and what it
/// does then.
pub(crate) fn after(first: &Keystroke) -> Vec<(String, &'static str)> {
    let is_it = |key: &'static str| {
        let key = Keystroke::parse(key).expect("a key of ours");
        key.key == first.key && key.modifiers == first.modifiers
    };
    let two = commands::all().iter().filter_map(|it| {
        let (one, second) = it.own_key()?.split_once(' ')?;
        is_it(one).then(|| (words(&trigger(second)), it.title))
    });
    two.collect()
}

fn panel_key(about: &About) -> Option<&'static str> {
    about.key.and_then(|(mac, other)| here(mac, Some(other)))
}

/// The key as GPUI hears of it: with Shift, a sign's key is the other sign on
/// it. Where that sign isn't on this keyboard, it is the key that is there.
fn binding(key: &str, action: Box<dyn gpui::Action>, cx: &App) -> KeyBinding {
    let heard = match key.strip_suffix(['[', ']']).and_then(|it| it.strip_suffix("shift-")) {
        Some(held) if key.ends_with('[') => format!("{held}{{"),
        Some(held) => format!("{held}}}"),
        None => key.to_owned(),
    };
    let place = KeyBindingContextPredicate::parse(CONTEXT).expect("a name").into();
    KeyBinding::load(&heard, action, Some(place), true, None, cx).expect("a key of ours")
}

/// The same key as Ghostty writes it; of two, the first.
fn trigger(key: &str) -> Trigger {
    let first = key.split(' ').next().unwrap_or(key);
    let line = format!("{}=ignore", first.replace('-', "+"));
    let keys = Keybinds::of(&[&line]);
    keys.iter().next().expect("a key").trigger
}

/// The window's own keys and its panels', but those the person has something
/// else on. One of them is never sent to what runs in a terminal: with nothing
/// to do it for, it does nothing.
pub fn bind_keys(theirs: &Keybinds, panels: &[&'static About], cx: &mut App) {
    if cfg!(target_os = "macos") {
        let all = commands::all().iter();
        let shown = all.filter_map(|it| Some((written(it.ghostty()?, theirs)?, it.action())));
        let shown = shown.map(|(key, action)| only_shown(&key, action, cx)).collect::<Vec<_>>();
        cx.bind_keys(shown);
    }
    let own = commands::all().iter().filter_map(|it| Some((it.own_key()?, it.action())));
    let panels = panels.iter().filter_map(|it| Some((panel_key(it)?, it.id)));
    let panels = panels.map(|(key, id)| (key, Box::new(ShowPanel(id)) as Box<dyn gpui::Action>));
    let mut all: Vec<_> = own.chain(panels).collect();
    if !cfg!(target_os = "macos") {
        all.push(("ctrl-shift-g escape", Box::new(Nevermind)));
    }
    let all = all.into_iter().filter(|(key, _)| is_free(key, theirs));
    // Of two on one key the later is asked first.
    let both = all.flat_map(|(key, action)| [(key, Box::new(Nevermind) as _), (key, action)]);
    let both: Vec<_> = both.map(|(key, action)| binding(key, action, cx)).collect();
    cx.bind_keys(both);
}

/// Whether the person has nothing on it.
pub fn is_free(key: &str, theirs: &Keybinds) -> bool {
    theirs.iter().all(|it| it.trigger != trigger(key))
}

/// A key that the system's bar of menus shows beside an action. By itself it
/// does nothing: whoever has the keyboard does it, or the bar, asked last.
pub fn only_shown(key: &str, action: Box<dyn gpui::Action>, cx: &App) -> KeyBinding {
    let place = KeyBindingContextPredicate::parse(NOWHERE).expect("a name").into();
    KeyBinding::load(key, action, Some(place), false, None, cx).expect("a key as GPUI writes it")
}

/// The one bound last, as Ghostty shows it.
fn trigger_of<'a>(action: &Action, keys: &'a Keybinds) -> Option<&'a Trigger> {
    let bound = keys.iter().filter(|it| it.actions.first() == Some(action));
    bound.last().map(|it| &it.trigger)
}

/// The key an action of Ghostty's is on, as a person reads it.
pub(crate) fn words_of(action: &Action, keys: &Keybinds) -> Option<String> {
    trigger_of(action, keys).map(words)
}

/// The same as GPUI writes it, where it knows that key.
pub fn written(action: &Action, keys: &Keybinds) -> Option<String> {
    let Trigger { key, modifiers } = trigger_of(action, keys)?;
    let key = match key {
        BoundKey::Char(char) => char.to_string(),
        BoundKey::Physical(key) => heard(key.name())?,
        BoundKey::Any => return None,
    };
    let Modifiers { shift, control, alt, command } = *modifiers;
    let held = [(control, "ctrl-"), (alt, "alt-"), (shift, "shift-"), (command, "cmd-")];
    Some(held.iter().filter(|it| it.0).map(|it| it.1).collect::<String>() + &key)
}

/// What GPUI calls a key that is bound by its place. Two that it has no
/// letter for in a menu go by the sign a menu has for them.
fn heard(name: &str) -> Option<String> {
    let known = match name {
        "enter" => "↩",
        "tab" => "⇥",
        "escape" | "backspace" | "delete" | "space" | "home" | "end" | "insert" => name,
        "page_up" => "pageup",
        "page_down" => "pagedown",
        _ if name.strip_prefix('f').is_some_and(|it| it.parse::<u8>().is_ok()) => name,
        _ => name
            .strip_prefix("arrow_")
            .or_else(|| name.strip_prefix("digit_"))
            .or_else(|| name.strip_prefix("key_"))
            .or_else(|| sign(name))?,
    };
    Some(known.to_owned())
}

/// The key one of the window's own is on, unless the person's took it.
pub(crate) fn words_of_own(key: &str, action: &dyn gpui::Action, cx: &App) -> Option<String> {
    is_bound(action, cx)?;
    Some(words_of_both(key))
}

/// One key, or two one after the other.
fn words_of_both(key: &str) -> String {
    key.split(' ').map(|it| words(&trigger(it))).collect::<Vec<_>>().join(" ")
}

pub(crate) fn words_of_panel(about: &'static About, cx: &App) -> Option<String> {
    is_bound(&ShowPanel(about.id), cx)?;
    panel_key(about).map(|key| words(&trigger(key)))
}

/// The key any other action is on: the first that was bound, as a Mac's bar has
/// it.
pub(crate) fn words_bound(action: &dyn gpui::Action, cx: &App) -> Option<String> {
    let keys = cx.key_bindings();
    let keys = keys.borrow();
    let one = |it: &gpui::KeybindingKeystroke| {
        let Keystroke { modifiers: held, key, .. } = it.inner();
        let (shift, control, alt, command) = (held.shift, held.control, held.alt, held.platform);
        let modifiers = Modifiers { shift, control, alt, command };
        said(modifiers, if key.chars().count() == 1 { key.to_uppercase() } else { physical(key) })
    };
    let own = keys.bindings_for_action(action).next()?.keystrokes().iter();
    Some(own.map(one).collect::<Vec<_>>().join(" "))
}

fn is_bound(action: &dyn gpui::Action, cx: &App) -> Option<()> {
    cx.key_bindings().borrow().bindings_for_action(action).next().map(|_| ())
}

fn words(trigger: &Trigger) -> String {
    match &trigger.key {
        BoundKey::Char(char) => said(trigger.modifiers, char.to_uppercase().collect()),
        BoundKey::Physical(key) => said(trigger.modifiers, physical(key.name())),
        BoundKey::Any => String::new(),
    }
}

fn said(modifiers: Modifiers, named: String) -> String {
    let Modifiers { shift, control, alt, command } = modifiers;
    if cfg!(target_os = "macos") {
        let held = [(control, "⌃"), (alt, "⌥"), (shift, "⇧"), (command, "⌘")];
        let held: String = held.iter().filter(|it| it.0).map(|it| it.1).collect();
        return held + &named;
    }
    let system = if cfg!(windows) { "Win+" } else { "Super+" };
    let held = [(control, "Ctrl+"), (alt, "Alt+"), (shift, "Shift+"), (command, system)];
    let held: String = held.iter().filter(|it| it.0).map(|it| it.1).collect();
    held + &named
}

/// What is on a key that has a sign on it.
fn sign(name: &str) -> Option<&'static str> {
    let sign = match name {
        "equal" => "=",
        "minus" => "-",
        "comma" => ",",
        "period" => ".",
        "slash" => "/",
        "backslash" => "\\",
        "bracket_left" => "[",
        "bracket_right" => "]",
        "semicolon" => ";",
        "quote" => "'",
        "backquote" => "`",
        _ => return None,
    };
    Some(sign)
}

/// `digit_1`, `arrow_up`, `key_a`, `page_up`.
fn physical(name: &str) -> String {
    let mac = cfg!(target_os = "macos");
    let sign = match name {
        "arrow_up" => "↑",
        "arrow_down" => "↓",
        "arrow_left" => "←",
        "arrow_right" => "→",
        "enter" if mac => "↩",
        "tab" if mac => "⇥",
        "escape" if mac => "⎋",
        "backspace" if mac => "⌫",
        "delete" if mac => "⌦",
        _ if sign(name).is_some() => sign(name).unwrap_or_default(),
        _ => {
            let bare = name.strip_prefix("digit_").or_else(|| name.strip_prefix("key_"));
            let word = |word: &str| {
                let mut chars = word.chars();
                let first = chars.next().map(|it| it.to_uppercase().to_string());
                first.unwrap_or_default() + chars.as_str()
            };
            return bare.unwrap_or(name).split('_').map(word).collect::<Vec<_>>().join(" ");
        }
    };
    sign.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{FocusGroup, GoBack, GroupTabs, NextAttention, ReopenTab, command};

    #[test]
    fn keys_are_read_as_the_system_writes_them() {
        let keys = Keybinds::of(&["ctrl+shift+t=new_tab", "super+shift+digit_1=goto_tab:1"]);
        let (new, first) = (Action::NewTab, Action::GotoTab(1));
        let said = |action| words_of(action, &keys).unwrap();
        if cfg!(target_os = "macos") {
            assert_eq!((said(&new), said(&first)), ("⌃⇧T".into(), "⇧⌘1".into()));
        } else {
            assert_eq!(said(&new), "Ctrl+Shift+T");
        }
        assert_eq!(words_of(&Action::NextTab, &keys), None);
        assert_eq!(physical("page_up"), "Page Up");
        assert_eq!(physical("arrow_up"), "↑");
    }

    fn key_of<A: gpui::Action>(theirs: &Keybinds, cx: &App) -> Option<String> {
        command::<A>().key(theirs, cx)
    }

    /// A key of the person's is never taken from them, and none of ours is on
    /// one that Ghostty has.
    #[gpui::test]
    fn the_windows_own_give_way(cx: &mut gpui::TestAppContext) {
        let ghostty = overterm_terminal::TerminalSettings::keys();
        for key in commands::all().iter().filter_map(|it| it.own_key()) {
            assert!(ghostty.iter().all(|it| it.trigger != trigger(key)), "{key}");
        }
        let reopen = command::<ReopenTab>().own_key().unwrap();
        cx.update(|cx| {
            bind_keys(&ghostty, &[], cx);
            assert!(key_of::<ReopenTab>(&ghostty, cx).is_some());
            assert!(key_of::<NextAttention>(&ghostty, cx).is_some());
            // No system tells of Shift and a sign: it tells of the other sign.
            for bound in cx.key_bindings().borrow().bindings() {
                for key in bound.keystrokes().iter().filter(|_| !is_only_shown(bound)) {
                    let (key, held) = (&key.inner().key, key.inner().modifiers);
                    let is_sign = key.chars().count() == 1 && !key.contains(char::is_alphabetic);
                    assert!(!is_sign || !held.shift, "{key}");
                }
            }
            cx.clear_key_bindings();
            let theirs = Keybinds::of(&[&format!("{}=ignore", reopen.replace('-', "+"))]);
            bind_keys(&theirs, &[], cx);
            assert_eq!(key_of::<ReopenTab>(&theirs, cx), None);
            assert!(key_of::<GoBack>(&theirs, cx).is_some());
            cx.clear_key_bindings();
            let theirs = Keybinds::of(&["ctrl+super+f=new_window"]);
            bind_keys(&theirs, &[], cx);
            assert_eq!(key_of::<FocusGroup>(&theirs, cx).is_none(), cfg!(target_os = "macos"));
        });
    }

    fn is_only_shown(bound: &KeyBinding) -> bool {
        bound.predicate().is_some_and(|it| it.to_string() == NOWHERE)
    }

    #[gpui::test]
    fn two_keys_one_after_the_other(cx: &mut gpui::TestAppContext) {
        let theirs = Keybinds::new();
        cx.update(|cx| bind_keys(&theirs, &[], cx));
        let new = cx.update(|cx| key_of::<GroupTabs>(&theirs, cx));
        let leads = after(&Keystroke::parse("ctrl-shift-g").unwrap());
        if cfg!(target_os = "macos") {
            assert_eq!(new, Some("⌃⌘N".into()));
            assert!(leads.is_empty());
        } else {
            assert_eq!(new, Some("Ctrl+Shift+G N".into()));
            assert!(leads.contains(&("N".into(), "Group Selected Tabs")));
            assert_eq!(leads.len(), 14);
        }
        assert!(after(&Keystroke::parse("ctrl-shift-r").unwrap()).is_empty());
    }

    /// What the system's bar of menus shows is what the key is by now.
    #[gpui::test]
    fn a_menu_shows_the_key_the_person_chose(cx: &mut gpui::TestAppContext) {
        let line = |key: &str, action| written(action, &Keybinds::of(&[key]));
        let (tab, zoom) = (Action::NewTab, Action::ToggleSplitZoom);
        for (key, action, is) in [
            ("super+t=new_tab", &tab, Some("cmd-t")),
            ("ctrl+alt+shift+super+arrow_up=new_tab", &tab, Some("ctrl-alt-shift-cmd-up")),
            ("super+shift+bracket_left=new_tab", &tab, Some("shift-cmd-[")),
            ("shift+super+enter=toggle_split_zoom", &zoom, Some("shift-cmd-↩")),
            ("ctrl+tab=new_tab", &tab, Some("ctrl-⇥")),
            ("super+-=new_tab", &tab, Some("cmd--")),
            ("super+digit_7=new_tab", &tab, Some("cmd-7")),
            ("f5=new_tab", &tab, Some("f5")),
            // No menu has a sign for it.
            ("super+numpad_7=new_tab", &tab, None),
            ("super+t=new_window", &tab, None),
        ] {
            assert_eq!(line(key, action).as_deref(), is, "{key}");
        }
        if !cfg!(target_os = "macos") {
            return;
        }
        let shown = |theirs: &Keybinds, cx: &mut App| {
            cx.clear_key_bindings();
            bind_keys(theirs, &[], cx);
            let all = commands::all().iter().filter(|it| it.ghostty().is_some());
            let all = all.filter_map(|it| {
                let bound = cx.key_bindings();
                let bound = bound.borrow();
                let action = it.action();
                let key = bound.bindings_for_action(&*action).next()?.keystrokes();
                Some((
                    it.id,
                    key.iter()
                        .map(|it| it.inner().unparse(gpui::OperatingSystem::Mac))
                        .collect::<String>(),
                ))
            });
            all.collect::<std::collections::HashMap<_, _>>()
        };
        cx.update(|cx| {
            let ghostty = overterm_terminal::TerminalSettings::keys();
            let before = shown(&ghostty, cx);
            assert_eq!(before["tabs.new"], "cmd-t");
            assert_eq!(before["splits.right"], "cmd-d");
            assert_eq!(before["splits.next"], "cmd-]");
            assert_eq!(before.get("splits.bestFit"), None);
            let after = shown(&ghostty.with(&["cmd+t=unbind", "cmd+j=new_tab"]), cx);
            assert_eq!(after["tabs.new"], "cmd-j");
            assert_eq!(after["window.new"], before["window.new"]);
        });
    }
}
