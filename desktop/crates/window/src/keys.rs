//! Keys. Ghostty's come from the person's configuration and mean what they
//! mean there; what Ghostty has no action for is the window's own, on a key
//! that nothing of theirs is on, or on the one the person chose here
//! (`overterm_field::chosen`).

use std::collections::BTreeSet;

use ghostty_config::{Action, Binding, BoundKey, Keybinds, Modifiers, Trigger};
use gpui::{App, KeyBinding, KeyBindingContextPredicate, Keystroke};
use overterm_field::chosen;

use crate::commands::{self, CommandPalette, Nevermind};
use crate::panel::{About, PanelCommand, Stands};

/// A panel or a page, by its id: shown, or put away when it has the keyboard.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = window, no_json)]
pub struct ShowPanel(pub &'static str);

/// Does one of a panel's own commands, by its name.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = window, no_json)]
pub struct AskPanel(pub &'static str);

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
pub(crate) fn after(first: &Keystroke, cx: &App) -> Vec<(String, &'static str)> {
    let is_it = |key: &str| {
        let key = Keystroke::parse_with_os(&chosen::heard(key, cx), cx.platform_info().os);
        key.is_ok_and(|key| key.key == first.key && key.modifiers == first.modifiers)
    };
    let all = commands::all().iter();
    let two = all.flat_map(|it| it.own_keys(cx).into_iter().map(move |keys| (keys, it.title)));
    let two = two.filter_map(|(keys, title)| {
        let (one, second) = keys.split_once(' ')?;
        is_it(one).then(|| (words_of_both(second), title))
    });
    two.collect()
}

/// The name a panel's key has in the file of a person's keys.
pub(crate) fn command_of(about: &About) -> String {
    match about.stands {
        _ if about.id == crate::TAB_LIST.id => "tabs.list".into(),
        // The shipped app has it by this name: it is of the same tasks.
        _ if about.id == "tasks" => "agents.overview".into(),
        _ if about.id == "terraform-roots" => "terraform.page".into(),
        // Beside the terminal, as the shipped app names it; full size is `browser.page`.
        _ if about.id == "browser" => "browser.toggle".into(),
        _ if about.id == "browser-page" => "browser.page".into(),
        // The shipped app's: the phone in the title bar.
        _ if about.id == "simulator" => "simulator.toggle".into(),
        // The shipped app's name for the changes at the right.
        _ if about.id == "changes" => "changes.toggle".into(),
        // The shipped app's: the page reviews the branch of the tab in front.
        _ if about.id == "review" => "review.branch".into(),
        // One of the notes' own, as the shipped app names it.
        _ if about.id == "notes-graph" => "notes.graph".into(),
        // The rail's, as the shipped app names it; the page is `docker.page`.
        _ if about.id == "docker-panel" => "docker.panel".into(),
        _ if about.id == "kubernetes-panel" => "kubernetes.panel".into(),
        // The app's own, as the shipped app names it.
        _ if about.id == "settings" => "app.settings".into(),
        Stands::Over => format!("{}.page", about.id),
        Stands::Beside | Stands::Right => format!("{}.show", about.id),
    }
}

fn panel_keys(about: &About, cx: &App) -> Vec<String> {
    let ours = about.key.and_then(|(mac, other)| here(mac, Some(other)));
    chosen::keys(&command_of(about), ours.as_slice(), cx)
}

fn asked_keys(command: &PanelCommand, cx: &App) -> Vec<String> {
    let ours = command.key.and_then(|(mac, other)| here(mac, Some(other)));
    chosen::keys(command.id, ours.as_slice(), cx)
}

/// Whether the window does what is called so, itself or by one of its panels.
pub fn has(id: &str, panels: &[&'static About]) -> bool {
    commands::named(id).is_some() || {
        let is_its =
            |it: &&'static About| command_of(it) == id || it.commands.iter().any(|it| it.id == id);
        panels.iter().any(is_its)
    }
}

/// None for a key that GPUI doesn't know. Where a sign isn't on this keyboard, it
/// is the key that is there.
fn binding(key: &str, action: Box<dyn gpui::Action>, cx: &App) -> Option<KeyBinding> {
    let place = KeyBindingContextPredicate::parse(CONTEXT).expect("a name").into();
    KeyBinding::load(&chosen::heard(key, cx), action, Some(place), true, None, cx).ok()
}

/// The same key as Ghostty writes it; of two, the first.
fn trigger(key: &str) -> Option<Trigger> {
    let first = key.split(' ').next().unwrap_or(key);
    let (held, name) = match first.strip_suffix("--") {
        Some(held) => (held, "-"),
        None => first.rsplit_once('-').unwrap_or(("", first)),
    };
    let name = match name {
        "pageup" => "page_up",
        "pagedown" => "page_down",
        name => name,
    };
    let held = if held.is_empty() { String::new() } else { held.replace('-', "+") + "+" };
    Trigger::parse(&(held + name)).ok()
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
    let mut all: Vec<(String, bool, Box<dyn gpui::Action>)> = Vec::new();
    for command in commands::all() {
        let is_chosen = chosen::is_chosen(command.id, cx);
        all.extend(command.own_keys(cx).into_iter().map(|key| (key, is_chosen, command.action())));
    }
    for panel in panels {
        let is_chosen = chosen::is_chosen(&command_of(panel), cx);
        let shows = |key| (key, is_chosen, Box::new(ShowPanel(panel.id)) as _);
        all.extend(panel_keys(panel, cx).into_iter().map(shows));
        for command in panel.commands {
            let is_chosen = chosen::is_chosen(command.id, cx);
            let asks = |key| (key, is_chosen, Box::new(AskPanel(command.id)) as _);
            all.extend(asked_keys(command, cx).into_iter().map(asks));
        }
    }
    // The second of two that wasn't meant.
    let leads = all.iter().filter_map(|it| it.0.split_once(' ').map(|(first, _)| first.to_owned()));
    let leads: BTreeSet<String> = leads.collect();
    all.extend(leads.into_iter().map(|it| (it + " escape", false, Box::new(Nevermind) as _)));
    // What was chosen here has the last word, over ours and over Ghostty's.
    let taken: Vec<String> = all.iter().filter(|it| it.1).map(|it| it.0.clone()).collect();
    let is_taken = |key: &str| taken.iter().any(|it| chosen::is_same(it, key));
    all.retain(|(key, is_chosen, action)| {
        let is_open = || is_free(key, theirs) || is_same_there(&**action, key, theirs);
        *is_chosen || !is_taken(key) && is_open()
    });
    let both = all
        .into_iter()
        .flat_map(|(key, _, action)| [(key.clone(), Box::new(Nevermind) as _), (key, action)]);
    let both: Vec<_> = both.filter_map(|(key, action)| binding(&key, action, cx)).collect();
    cx.bind_keys(both);
}

/// Whether the person has nothing on it.
pub fn is_free(key: &str, theirs: &Keybinds) -> bool {
    trigger(key).is_none_or(|key| theirs.iter().all(|it| it.trigger != key))
}

/// Whether Ghostty has it for the same purpose, as it has the command palette's off the
/// Mac. The window needn't give way to that: Ghostty does it in a terminal alone.
fn is_same_there(action: &dyn gpui::Action, key: &str, theirs: &Keybinds) -> bool {
    let is_it = |it: &Binding, key: &Trigger| {
        it.trigger == *key && it.actions.first() == Some(&Action::ToggleCommandPalette)
    };
    action.partial_eq(&CommandPalette)
        && trigger(key).is_some_and(|key| theirs.iter().any(|it| is_it(it, &key)))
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

/// One key, or two one after the other, as a person reads them.
pub fn words_of_both(key: &str) -> String {
    let one = |key: &str| trigger(key).map_or_else(|| key.to_owned(), |it| words(&it));
    key.split(' ').map(one).collect::<Vec<_>>().join(" ")
}

pub(crate) fn words_of_panel(about: &'static About, cx: &App) -> Option<String> {
    is_bound(&ShowPanel(about.id), cx)?;
    panel_keys(about, cx).first().map(|key| words_of_both(key))
}

pub(crate) fn words_of_asked(command: &'static PanelCommand, cx: &App) -> Option<String> {
    is_bound(&AskPanel(command.id), cx)?;
    asked_keys(command, cx).first().map(|key| words_of_both(key))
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

/// The key a command is on now, as a person reads it, by its name in the file of a
/// person's keys: the window's own, or a panel's. None for one that has no key, or that is
/// Ghostty's.
pub fn key_words(id: &str, panels: &[&'static About], cx: &App) -> Option<String> {
    if let Some(command) = commands::named(id) {
        if command.ghostty().is_some() {
            return None;
        }
        return words_of_own(command.own_keys(cx).first()?, &*command.action(), cx);
    }
    let about = panels.iter().find(|it| command_of(it) == id)?;
    words_of_panel(about, cx)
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
        let ours = cx.update(|cx| {
            let all = commands::all().iter();
            let keys = all.flat_map(|it| it.own_keys(cx).into_iter().map(|key| (key, it.action())));
            keys.collect::<Vec<_>>()
        });
        for (key, action) in &ours {
            let is_open = is_free(key, &ghostty) || is_same_there(&**action, key, &ghostty);
            assert!(is_open && trigger(key).is_some(), "{key}");
        }
        let reopen = cx.update(|cx| command::<ReopenTab>().own_keys(cx).remove(0));
        cx.update(|cx| {
            bind_keys(&ghostty, &[], cx);
            assert!(key_of::<ReopenTab>(&ghostty, cx).is_some());
            assert!(key_of::<NextAttention>(&ghostty, cx).is_some());
            assert!(key_of::<CommandPalette>(&ghostty, cx).is_some());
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
            // The palette's goes too, once the person has something else on it.
            let key = command::<CommandPalette>().own_keys(cx).remove(0).replace('-', "+");
            let theirs = Keybinds::of(&[&format!("{}=new_tab", key.replace("cmd", "super"))]);
            bind_keys(&theirs, &[], cx);
            assert_eq!(key_of::<CommandPalette>(&theirs, cx), None);
            cx.clear_key_bindings();
            let theirs = Keybinds::of(&["ctrl+super+f=new_window"]);
            bind_keys(&theirs, &[], cx);
            assert_eq!(key_of::<FocusGroup>(&theirs, cx).is_none(), cfg!(target_os = "macos"));
        });
    }

    fn is_only_shown(bound: &KeyBinding) -> bool {
        bound.predicate().is_some_and(|it| it.to_string() == NOWHERE)
    }

    /// The decided list's, for Linux and Windows (docs/rust.md, Keys). Those that aren't
    /// here are Ghostty's there, or have none.
    #[test]
    fn the_keys_off_the_mac_are_the_decided_ones() {
        let ours = commands::all().iter().filter_map(|it| Some((it.id, it.elsewhere()?)));
        let ours: Vec<_> = ours.filter(|it| !it.0.starts_with("groups.goto")).collect();
        let decided = [
            ("tabs.newClaude", "ctrl-shift-x c"),
            ("tabs.newCodex", "ctrl-shift-x x"),
            ("tabs.newOpencode", "ctrl-shift-x shift-o"),
            ("tasks.new", "ctrl-shift-x shift-n"),
            ("tabs.reopenClosed", "ctrl-shift-r"),
            ("tabs.nextAttention", "ctrl-shift-y"),
            ("agents.askSelection", "ctrl-shift-d"),
            ("terminal.copyOutput", "ctrl-shift-x shift-c"),
            ("terminal.rerun", "ctrl-shift-x shift-l"),
            ("terminal.commands", "ctrl-shift-h"),
            ("terminal.copyMode", "ctrl-shift-x shift-x"),
            ("tabs.info", "ctrl-shift-x t"),
            // Ghostty's toggle_command_palette in a terminal, the same purpose.
            ("palette.show", "ctrl-shift-p"),
            ("search.files", "ctrl-shift-x f"),
            ("tabs.peek", "ctrl-shift-x o"),
            ("sidebar.toggle", "ctrl-shift-b"),
            ("groups.new", "ctrl-shift-g n"),
            ("groups.switcher", "ctrl-shift-g g"),
            ("groups.focus", "ctrl-shift-g f"),
            ("groups.stash", "ctrl-shift-g s"),
            ("groups.broadcast", "ctrl-shift-g b"),
            ("splits.equalize", "ctrl-shift-g ="),
            ("columns.sidebar", "ctrl-shift-s"),
            ("tabs.back", "ctrl-shift-["),
            ("tabs.forward", "ctrl-shift-]"),
        ];
        assert_eq!(ours, decided);
    }

    #[gpui::test]
    fn two_keys_one_after_the_other(cx: &mut gpui::TestAppContext) {
        let theirs = Keybinds::new();
        cx.update(|cx| bind_keys(&theirs, &[], cx));
        let new = cx.update(|cx| key_of::<GroupTabs>(&theirs, cx));
        let leads = |key: &'static str, cx: &mut gpui::TestAppContext| {
            cx.update(|cx| after(&Keystroke::parse(key).unwrap(), cx))
        };
        let islands = leads("ctrl-shift-g", cx);
        if cfg!(target_os = "macos") {
            assert_eq!(new, Some("⌃⌘N".into()));
            assert!(islands.is_empty());
        } else {
            assert_eq!(new, Some("Ctrl+Shift+G N".into()));
            assert!(islands.contains(&("N".into(), "Group Selected Tabs")));
            assert!(islands.contains(&("=".into(), "Equalize Panes")));
            assert_eq!(islands.len(), 15);
        }
        assert!(leads("ctrl-shift-r", cx).is_empty());
    }

    /// It is shown, the one it had is free, and of two on one key it is the one.
    #[gpui::test]
    fn a_key_that_was_chosen_here(cx: &mut gpui::TestAppContext) {
        use overterm_field::chosen::{Said, choose};
        let theirs = Keybinds::of(&["ctrl+alt+k=new_tab"]);
        let say = |all: &[(&str, Said)], cx: &mut App| {
            choose(all.iter().map(|(id, said)| ((*id).to_owned(), said.clone())), cx);
            cx.clear_key_bindings();
            bind_keys(&theirs, &[&crate::TAB_LIST], cx);
        };
        let does = |key: &str, cx: &App| {
            let key = Keystroke::parse_with_os(key, cx.platform_info().os).unwrap();
            let bound = cx.key_bindings();
            let bound = bound.borrow();
            let place = [gpui::KeyContext::parse(CONTEXT).unwrap()];
            let (all, _) = bound.bindings_for_input(&[key], &place);
            all.first().map(|it| it.action().name())
        };
        cx.update(|cx| {
            say(&[], cx);
            let before = key_of::<ReopenTab>(&theirs, cx).unwrap();
            say(&[("tabs.reopenClosed", Said::On("ctrl-alt-k".into()))], cx);
            let shown = if cfg!(target_os = "macos") { "⌃⌥K" } else { "Ctrl+Alt+K" };
            assert_eq!(key_of::<ReopenTab>(&theirs, cx).as_deref(), Some(shown));
            assert_ne!(before, shown);
            assert_eq!(does("ctrl-alt-k", cx), Some("window::ReopenTab"));
            // Ours for something else gives way.
            let goes = command::<GoBack>().own_keys(cx).remove(0);
            say(&[("tabs.reopenClosed", Said::On(goes.clone()))], cx);
            assert_eq!(does(&chosen::heard(&goes, cx), cx), Some("window::ReopenTab"));
            assert_eq!(key_of::<GoBack>(&theirs, cx), None);
            // None at all.
            say(
                &[
                    ("tabs.reopenClosed", Said::Off("cmd-shift-t".into())),
                    ("tabs.reopenClosed", Said::Off("ctrl-shift-r".into())),
                ],
                cx,
            );
            assert_eq!(key_of::<ReopenTab>(&theirs, cx), None);
            // A panel's, and one of Ghostty's on two keys.
            say(
                &[
                    ("tabs.list", Said::On("ctrl-alt-l".into())),
                    ("window.new", Said::Also("ctrl-alt-j shift-pageup".into())),
                ],
                cx,
            );
            assert!(words_of_panel(&crate::TAB_LIST, cx).unwrap().ends_with('L'));
            let shown = key_of::<crate::commands::NewWindow>(&Keybinds::new(), cx).unwrap();
            assert!(shown.ends_with("Page Up"), "{shown}");
            let leads = after(&Keystroke::parse("ctrl-alt-j").unwrap(), cx);
            assert_eq!(leads.len(), 1);
            assert_eq!(leads[0].1, "New Window");
        });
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
