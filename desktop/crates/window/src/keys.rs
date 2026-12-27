//! Keys. Ghostty's come from the person's configuration and mean what they
//! mean there; what Ghostty has no action for is the window's own, on a key
//! that nothing of theirs is on.

use ghostty_config::{Action, BoundKey, Keybinds, Modifiers, Trigger};
use gpui::{App, KeyBinding, KeyBindingContextPredicate, Keystroke, actions};

use crate::panel::About;

actions!(
    window,
    [
        /// The tab closed last, or what is left of it, back.
        ReopenTab,
        /// To where you were before, over tabs.
        GoBack,
        GoForward,
        /// To the tab that has waited longest for you.
        NextAttention,
        ToggleSidebar,
        /// The keyboard to the sidebar, or back to what is in front.
        FocusSidebar,
        FocusFront,
        NextColumn,
        PreviousColumn,
        /// The tabs that are marked, or the one in front, as an island.
        GroupTabs,
        SwitchGroup,
        /// Only the island you are in, or all of them again.
        FocusGroup,
        StashGroup,
        /// One line for every tab of the island you are in.
        Broadcast,
        /// After the first of two keys, that it was not meant.
        Nevermind,
    ]
);

/// To the island at this place in the strip, from 1.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = window, no_json)]
pub struct GoToGroup(pub usize);

/// A panel or a page, by its id: shown, or put away when it has the keyboard.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = window, no_json)]
pub struct ShowPanel(pub &'static str);

/// The name the window has for the keyboard.
pub(crate) const CONTEXT: &str = "OvertermWindow";

type Does = fn() -> Box<dyn gpui::Action>;

fn does<A: gpui::Action + Default>() -> Box<dyn gpui::Action> {
    Box::new(A::default())
}

fn to_group<const N: usize>() -> Box<dyn gpui::Action> {
    Box::new(GoToGroup(N))
}

/// On a Mac, and elsewhere. There every one is with Ctrl and Shift, which a
/// program in a terminal is never sent; what would need another has none. The
/// islands' are two, one after the other: the letters are used up. None is one
/// that the editor has.
const OWN: [(&str, Option<&str>, Does, &str); 23] = [
    ("cmd-shift-t", Some("ctrl-shift-r"), does::<ReopenTab>, "Reopen Closed Tab"),
    ("ctrl-cmd-[", Some("ctrl-shift-["), does::<GoBack>, "Go Back"),
    ("ctrl-cmd-]", Some("ctrl-shift-]"), does::<GoForward>, "Go Forward"),
    ("alt-cmd-down", Some("ctrl-shift-y"), does::<NextAttention>, "Next Tab That Wants You"),
    ("cmd-b", Some("ctrl-shift-b"), does::<ToggleSidebar>, "Toggle Sidebar"),
    ("ctrl-alt-cmd-1", Some("ctrl-shift-s"), does::<FocusSidebar>, "Go to Sidebar"),
    ("ctrl-alt-cmd-2", None, does::<FocusFront>, "Go to Tab"),
    ("f6", None, does::<NextColumn>, "Next Column"),
    ("shift-f6", None, does::<PreviousColumn>, "Previous Column"),
    ("ctrl-cmd-n", Some("ctrl-shift-g n"), does::<GroupTabs>, "Group Selected Tabs"),
    ("ctrl-cmd-g", Some("ctrl-shift-g g"), does::<SwitchGroup>, "Group Switcher"),
    ("ctrl-cmd-f", Some("ctrl-shift-g f"), does::<FocusGroup>, "Focus on This Group"),
    ("ctrl-cmd-s", Some("ctrl-shift-g s"), does::<StashGroup>, "Stash Group"),
    ("ctrl-cmd-b", Some("ctrl-shift-g b"), does::<Broadcast>, "Broadcast Input to Group"),
    ("ctrl-cmd-1", Some("ctrl-shift-g 1"), to_group::<1>, "Go to Group 1"),
    ("ctrl-cmd-2", Some("ctrl-shift-g 2"), to_group::<2>, "Go to Group 2"),
    ("ctrl-cmd-3", Some("ctrl-shift-g 3"), to_group::<3>, "Go to Group 3"),
    ("ctrl-cmd-4", Some("ctrl-shift-g 4"), to_group::<4>, "Go to Group 4"),
    ("ctrl-cmd-5", Some("ctrl-shift-g 5"), to_group::<5>, "Go to Group 5"),
    ("ctrl-cmd-6", Some("ctrl-shift-g 6"), to_group::<6>, "Go to Group 6"),
    ("ctrl-cmd-7", Some("ctrl-shift-g 7"), to_group::<7>, "Go to Group 7"),
    ("ctrl-cmd-8", Some("ctrl-shift-g 8"), to_group::<8>, "Go to Group 8"),
    ("ctrl-cmd-9", Some("ctrl-shift-g 9"), to_group::<9>, "Go to Group 9"),
];

fn key(mac: &'static str, other: Option<&'static str>) -> Option<&'static str> {
    if cfg!(target_os = "macos") { Some(mac) } else { other }
}

/// Those that this system has.
fn own() -> impl Iterator<Item = (&'static str, Does)> {
    OWN.into_iter().filter_map(|(mac, other, does, _)| Some((key(mac, other)?, does)))
}

/// What may follow a key that is the first of two: the second, and what it
/// does then.
pub(crate) fn after(first: &Keystroke) -> Vec<(String, &'static str)> {
    let is_it = |key: &'static str| {
        let key = Keystroke::parse(key).expect("a key of ours");
        key.key == first.key && key.modifiers == first.modifiers
    };
    let two = OWN.into_iter().filter_map(|(mac, other, _, name)| {
        let (one, second) = key(mac, other)?.split_once(' ')?;
        is_it(one).then(|| (words(&trigger(second)), name))
    });
    two.collect()
}

fn panel_key(about: &About) -> Option<&'static str> {
    about.key.and_then(|(mac, other)| key(mac, Some(other)))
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
/// else on.
pub fn bind_keys(theirs: &Keybinds, panels: &[&'static About], cx: &mut App) {
    let free = |key: &str| theirs.iter().all(|it| it.trigger != trigger(key));
    let panels = panels.iter().filter_map(|it| Some((panel_key(it)?, it.id)));
    let panels = panels.map(|(key, id)| (key, Box::new(ShowPanel(id)) as Box<dyn gpui::Action>));
    let mut all: Vec<_> = own().map(|(key, does)| (key, does())).chain(panels).collect();
    if !cfg!(target_os = "macos") {
        all.push(("ctrl-shift-g escape", Box::new(Nevermind)));
    }
    let all = all.into_iter().filter(|(key, _)| free(key));
    let all: Vec<_> = all.map(|(key, action)| binding(key, action, cx)).collect();
    cx.bind_keys(all);
}

/// The key an action of Ghostty's is on, as a person reads it: the one bound
/// last, as Ghostty shows it.
pub(crate) fn words_of(action: &Action, keys: &Keybinds) -> Option<String> {
    let is_it = |actions: &[Action]| actions.first() == Some(action);
    let bound = keys.iter().filter(|it| is_it(&it.actions));
    bound.last().map(|it| words(&it.trigger))
}

/// The key one of the window's own is on, unless the person's took it.
pub(crate) fn words_of_own<A: gpui::Action + Default>(cx: &App) -> Option<String> {
    let action = A::default();
    is_bound(&action, cx)?;
    let mut own = own().filter(|(_, does)| does().partial_eq(&action));
    own.next().map(|(key, _)| words_of_both(key))
}

/// One key, or two one after the other.
fn words_of_both(key: &str) -> String {
    key.split(' ').map(|it| words(&trigger(it))).collect::<Vec<_>>().join(" ")
}

pub(crate) fn words_of_panel(about: &'static About, cx: &App) -> Option<String> {
    is_bound(&ShowPanel(about.id), cx)?;
    panel_key(about).map(|key| words(&trigger(key)))
}

fn is_bound(action: &dyn gpui::Action, cx: &App) -> Option<()> {
    cx.key_bindings().borrow().bindings_for_action(action).next().map(|_| ())
}

fn words(trigger: &Trigger) -> String {
    let Trigger { key, modifiers } = trigger;
    let Modifiers { shift, control, alt, command } = *modifiers;
    let named = match key {
        BoundKey::Char(char) => char.to_uppercase().collect(),
        BoundKey::Physical(key) => physical(key.name()),
        BoundKey::Any => return String::new(),
    };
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
        "equal" => "=",
        "minus" => "-",
        "comma" => ",",
        "period" => ".",
        "slash" => "/",
        "backslash" => "\\",
        "bracket_left" => "[",
        "bracket_right" => "]",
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

    /// A key of the person's is never taken from them, and none of ours is on
    /// one that Ghostty has.
    #[gpui::test]
    fn the_windows_own_give_way(cx: &mut gpui::TestAppContext) {
        let ghostty = overterm_terminal::TerminalSettings::keys();
        for (key, _) in own() {
            assert!(ghostty.iter().all(|it| it.trigger != trigger(key)), "{key}");
        }
        let (reopen, _) = own().next().unwrap();
        cx.update(|cx| {
            bind_keys(&ghostty, &[], cx);
            assert!(words_of_own::<ReopenTab>(cx).is_some());
            assert!(words_of_own::<NextAttention>(cx).is_some());
            // No system tells of Shift and a sign: it tells of the other sign.
            for bound in cx.key_bindings().borrow().bindings() {
                for key in bound.keystrokes() {
                    let (key, held) = (&key.inner().key, key.inner().modifiers);
                    let is_sign = key.chars().count() == 1 && !key.contains(char::is_alphabetic);
                    assert!(!is_sign || !held.shift, "{key}");
                }
            }
            cx.clear_key_bindings();
            let line = format!("{}=ignore", reopen.replace('-', "+"));
            bind_keys(&Keybinds::of(&[&line]), &[], cx);
            assert_eq!(words_of_own::<ReopenTab>(cx), None);
            assert!(words_of_own::<GoBack>(cx).is_some());
            cx.clear_key_bindings();
            bind_keys(&Keybinds::of(&["ctrl+super+f=new_window"]), &[], cx);
            assert_eq!(words_of_own::<FocusGroup>(cx).is_none(), cfg!(target_os = "macos"));
        });
    }

    #[gpui::test]
    fn two_keys_one_after_the_other(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| bind_keys(&Keybinds::new(), &[], cx));
        let new = cx.update(|cx| words_of_own::<GroupTabs>(cx));
        let leads = after(&Keystroke::parse("ctrl-shift-g").unwrap());
        if cfg!(target_os = "macos") {
            assert_eq!(new, Some("⌃⌘N".into()));
            assert!(leads.is_empty());
        } else {
            assert_eq!(new, Some("Ctrl+Shift+G N".into()));
            assert_eq!(leads[0], ("N".into(), "Group Selected Tabs"));
            assert_eq!(leads.len(), 14);
        }
        assert!(after(&Keystroke::parse("ctrl-shift-r").unwrap()).is_empty());
    }
}
