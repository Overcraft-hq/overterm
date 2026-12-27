//! Keys. Ghostty's come from the person's configuration and mean what they
//! mean there; what Ghostty has no action for is the window's own, on a key
//! that nothing of theirs is on.

use ghostty_config::{Action, BoundKey, Keybinds, Modifiers, Trigger};
use gpui::{App, KeyBinding, KeyBindingContextPredicate, actions};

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
    ]
);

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

/// On a Mac, and elsewhere. There every one is with Ctrl and Shift, which a
/// program in a terminal is never sent; what would need another has none. And
/// none is one that the editor has.
const OWN: [(&str, Option<&str>, Does); 9] = [
    ("cmd-shift-t", Some("ctrl-shift-r"), does::<ReopenTab>),
    ("ctrl-cmd-[", Some("ctrl-shift-["), does::<GoBack>),
    ("ctrl-cmd-]", Some("ctrl-shift-]"), does::<GoForward>),
    ("alt-cmd-down", Some("ctrl-shift-y"), does::<NextAttention>),
    ("cmd-b", Some("ctrl-shift-b"), does::<ToggleSidebar>),
    ("ctrl-alt-cmd-1", Some("ctrl-shift-s"), does::<FocusSidebar>),
    ("ctrl-alt-cmd-2", None, does::<FocusFront>),
    ("f6", None, does::<NextColumn>),
    ("shift-f6", None, does::<PreviousColumn>),
];

fn key(mac: &'static str, other: Option<&'static str>) -> Option<&'static str> {
    if cfg!(target_os = "macos") { Some(mac) } else { other }
}

/// Those that this system has.
fn own() -> impl Iterator<Item = (&'static str, Does)> {
    OWN.into_iter().filter_map(|(mac, other, does)| Some((key(mac, other)?, does)))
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

/// The same key as Ghostty writes it.
fn trigger(key: &str) -> Trigger {
    let line = format!("{}=ignore", key.replace('-', "+"));
    let keys = Keybinds::of(&[&line]);
    keys.iter().next().expect("a key").trigger
}

/// The window's own keys and its panels', but those the person has something
/// else on.
pub fn bind_keys(theirs: &Keybinds, panels: &[&'static About], cx: &mut App) {
    let free = |key: &str| theirs.iter().all(|it| it.trigger != trigger(key));
    let panels = panels.iter().filter_map(|it| Some((panel_key(it)?, it.id)));
    let panels = panels.map(|(key, id)| (key, Box::new(ShowPanel(id)) as Box<dyn gpui::Action>));
    let all = own().map(|(key, does)| (key, does())).chain(panels);
    let all = all.filter(|(key, _)| free(key)).map(|(key, action)| binding(key, action, cx));
    let all: Vec<_> = all.collect();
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
    own.next().map(|(key, _)| words(&trigger(key)))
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
        });
    }
}
