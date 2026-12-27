//! Keys. Ghostty's come from the person's configuration and mean what they
//! mean there; what Ghostty has no action for is the window's own, on a key
//! that nothing of theirs is on.

use ghostty_config::{Action, BoundKey, Keybinds, Modifiers, Trigger};
use gpui::{App, KeyBinding, actions};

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
    ]
);

/// The name the window has for the keyboard.
pub(crate) const CONTEXT: &str = "OvertermWindow";

type Bind = fn(&'static str) -> KeyBinding;

fn bound<A: gpui::Action + Default>(key: &'static str) -> KeyBinding {
    KeyBinding::new(key, A::default(), Some(CONTEXT))
}

/// On a Mac, and elsewhere. There every one is with Ctrl and Shift, which a
/// program in a terminal is never sent.
const OWN: [(&str, &str, Bind); 4] = [
    ("cmd-shift-t", "ctrl-shift-r", bound::<ReopenTab>),
    ("ctrl-cmd-[", "ctrl-shift-[", bound::<GoBack>),
    ("ctrl-cmd-]", "ctrl-shift-]", bound::<GoForward>),
    ("alt-cmd-down", "ctrl-shift-m", bound::<NextAttention>),
];

fn key(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { other }
}

/// The same key as Ghostty writes it.
fn trigger(key: &str) -> Trigger {
    let line = format!("{}=ignore", key.replace('-', "+"));
    let keys = Keybinds::of(&[&line]);
    keys.iter().next().expect("a key").trigger
}

/// The window's own keys, but those the person has something else on.
pub fn bind_keys(theirs: &Keybinds, cx: &mut App) {
    let free = |key: &str| theirs.iter().all(|it| it.trigger != trigger(key));
    let own = OWN.iter().map(|(mac, other, bind)| (key(mac, other), bind));
    cx.bind_keys(own.filter(|(key, _)| free(key)).map(|(key, bind)| bind(key)));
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
    cx.key_bindings().borrow().bindings_for_action(&action).next()?;
    let own = OWN.iter().map(|(mac, other, bind)| (key(mac, other), bind));
    let mut own = own.filter(|(key, bind)| bind(key).action().partial_eq(&action));
    own.next().map(|(key, _)| words(&trigger(key)))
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
        for (mac, other, _) in OWN {
            let own = trigger(key(mac, other));
            assert!(ghostty.iter().all(|it| it.trigger != own), "{mac} {other}");
        }
        let reopen = key(OWN[0].0, OWN[0].1);
        cx.update(|cx| {
            bind_keys(&ghostty, cx);
            assert!(words_of_own::<ReopenTab>(cx).is_some());
            assert!(words_of_own::<NextAttention>(cx).is_some());
            cx.clear_key_bindings();
            let line = format!("{}=ignore", reopen.replace('-', "+"));
            bind_keys(&Keybinds::of(&[&line]), cx);
            assert_eq!(words_of_own::<ReopenTab>(cx), None);
            assert!(words_of_own::<GoBack>(cx).is_some());
        });
    }
}
