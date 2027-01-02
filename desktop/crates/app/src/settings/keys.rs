//! `keybindings.json`, beside the settings: the keys the person chose. A command is
//! done in one of three places, and its key goes to each: what Ghostty does too is
//! among a terminal's keys, the rest among those of the window and of the editor
//! (`overterm_field::chosen`).

use ghostty_config::{Action, Binding, Keybinds, Trigger};
use overterm_field::chosen::Said;
use overterm_settings::keybindings::{Entry, KeyFile, Keybindings, command};
use overterm_settings::keys::{KeyCombo, KeySequence};
use overterm_settings::read;
use overterm_window::commands;

use super::words::Fault;
use crate::host::PANELS;

/// What the file says, in its order. A command with `-` before it loses the key.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys(Vec<Entry>);

/// The file as it was read. Nothing here writes it.
struct Read(String);

impl KeyFile for Read {
    fn read(&self) -> Option<String> {
        Some(self.0.clone())
    }

    fn write(&mut self, _: &str) -> bool {
        false
    }
}

impl Keys {
    /// None where the text doesn't parse: the keys stay what they were.
    pub(super) fn read(text: &str) -> (Option<Self>, Option<Fault>) {
        let file = Keybindings::load(Read(text.to_owned()), |_| None);
        let entries = file.entries().to_vec();
        let mut problems = file.problems().to_vec();
        if read::array(text).is_err() {
            return (None, Fault::of(&problems));
        }
        let (entries, refused): (Vec<_>, _) =
            entries.into_iter().partition(|it| refusal(it).is_none());
        problems.extend(refused.iter().filter_map(refusal));
        (Some(Self(entries)), Fault::of(&problems))
    }

    /// For the window's commands and the editor's.
    pub fn said(&self) -> impl Iterator<Item = (String, Said)> {
        self.0.iter().filter_map(|Entry { key, command }| {
            let (id, adds) = named(command);
            let said = match (KeyCombo::parse(key), KeySequence::parse(key)) {
                (Some(key), _) if adds => Said::On(written(&key)),
                (Some(key), _) => Said::Off(written(&key)),
                (None, two) => {
                    let two = two?;
                    let two = format!("{} {}", written(&two.first), written(&two.second));
                    if adds { Said::Also(two) } else { Said::Off(two) }
                }
            };
            Some((id.to_owned(), said))
        })
    }

    /// Over a terminal's keys, the person's own from Ghostty's files among them.
    pub fn over(&self, theirs: &mut Keybinds, performs: fn(&Action) -> bool) {
        for (at, Entry { key, command }) in self.0.iter().enumerate() {
            let (id, adds) = named(command);
            let action = action_of(id);
            let one = KeyCombo::parse(key);
            let first = one.clone().or_else(|| Some(KeySequence::parse(key)?.first));
            let trigger = first.and_then(|it| Trigger::parse(&it.ghostty()).ok());
            let Some(trigger) = trigger else { continue };
            let is_undone = self.0[at + 1..].iter().any(|later| {
                let (other, on) = named(&later.command);
                let key = KeyCombo::parse(&later.key);
                other == id && one.is_some() && key.is_some() && (on || key == one)
            });
            match action {
                // The first of two keys, and what the window does itself: a
                // terminal must not have it first.
                _ if adds && (one.is_none() || action.is_none()) => {
                    if !is_undone && is_the_windows(id) {
                        theirs.unbind(&trigger);
                    }
                }
                Some(action) if adds && !is_undone && performs(&action) => {
                    let of = |it: &&Binding| it.actions == [action.clone()];
                    let before = theirs.iter().find(of).cloned();
                    theirs.retain(|it| *it != action);
                    let (consumed, performable) =
                        before.map_or((true, false), |it| (it.consumed, it.performable));
                    let actions = vec![action];
                    theirs.bind(Binding { trigger, actions, consumed, performable });
                }
                Some(action) if !adds && one.is_some() => {
                    let is_it =
                        |it: &Binding| it.trigger == trigger && it.actions == [action.clone()];
                    if theirs.iter().any(is_it) {
                        theirs.unbind(&trigger);
                    }
                }
                _ => {}
            }
        }
    }
}

/// The command's name, and whether it gets the key.
fn named(command: &str) -> (&str, bool) {
    command.strip_prefix('-').map_or((command, true), |id| (id, false))
}

/// What of Ghostty's a command is.
fn action_of(id: &str) -> Option<Action> {
    if let Some(own) = commands::named(id) {
        return own.ghostty().cloned();
    }
    let line = format!("a={}", command(id)?.ghostty?);
    // The program's own words, and no person's: a test reads all of them.
    Keybinds::of(&[&line]).iter().next()?.actions.first().cloned()
}

/// Whether it is heard before a terminal hears anything.
fn is_the_windows(id: &str) -> bool {
    overterm_window::has(id, &PANELS) || ["app.hide", "app.hideOthers", "app.quit"].contains(&id)
}

/// Why two keys can't be a command's.
fn refusal(entry: &Entry) -> Option<String> {
    let two = KeySequence::parse(&entry.key)?;
    let (id, _) = named(&entry.command);
    if let Some(why) = two.refusal() {
        return Some(format!("\"{}\" isn't bound: {why}.", entry.key));
    }
    let is_a_terminals = !is_the_windows(id) && command(id).is_some_and(|it| it.ghostty.is_some());
    let is_the_editors = overterm_editor::Command::named(id).is_some();
    (is_a_terminals && !is_the_editors).then(|| {
        format!("\"{}\" isn't bound: in a terminal, {id} has one key, not two.", entry.key)
    })
}

/// As GPUI writes it.
fn written(key: &KeyCombo) -> String {
    let held = [
        (key.control, "ctrl-"),
        (key.option, "alt-"),
        (key.shift, "shift-"),
        (key.command, "cmd-"),
    ];
    held.iter().filter(|it| it.0).map(|it| it.1).collect::<String>() + &key.key
}

#[cfg(test)]
mod tests {
    use ghostty_config::NewSplit;
    use overterm_settings::keybindings::COMMANDS;

    use super::*;

    fn read(text: &str) -> (Keys, Option<String>) {
        let (keys, fault) = Keys::read(text);
        (keys.expect("it is a list"), fault.map(|it| it.words))
    }

    /// The keys an action is on, once `lines` lie over what a person has in
    /// Ghostty's files.
    fn on(action: &Action, theirs: &[&str], lines: &str) -> Vec<Trigger> {
        let mut theirs = Keybinds::of(theirs);
        read(lines).0.over(&mut theirs, |it| !matches!(it, Action::OpenConfig(_)));
        let its = theirs.iter().filter(|it| it.actions == [action.clone()]);
        its.map(|it| it.trigger).collect()
    }

    fn triggers(keys: &[&str]) -> Vec<Trigger> {
        keys.iter().map(|it| Trigger::parse(it).unwrap()).collect()
    }

    #[test]
    fn every_action_of_the_settings_is_one_of_ghosttys() {
        let named = COMMANDS.iter().filter(|it| it.ghostty.is_some());
        for command in named {
            assert!(action_of(command.id).is_some(), "{}", command.id);
        }
        assert_eq!(action_of("tabs.pin"), None);
        assert_eq!(action_of("nobody.knows"), None);
        assert_eq!(action_of("splits.right"), Some(Action::NewSplit(NewSplit::Right)));
    }

    #[test]
    fn a_file_is_read_as_vs_codes() {
        let (keys, fault) = read(
            r#"[
                // Mine.
                { "key": "Cmd+Shift+D", "command": "tabs.pin" },
                { "key": "cmd+b", "command": "-sidebar.toggle" },
                { "key": "ctrl+j shift+]", "command": "editor.fold" },
            ]"#,
        );
        assert_eq!(fault, None);
        let said: Vec<_> = keys.said().collect();
        let of = |id: &str, said| (id.to_owned(), said);
        assert_eq!(
            said,
            [
                of("tabs.pin", Said::On("shift-cmd-d".into())),
                of("sidebar.toggle", Said::Off("cmd-b".into())),
                of("editor.fold", Said::Also("ctrl-j shift-]".into())),
            ]
        );
        assert_eq!(read("").0, Keys::default());
        // One line that is wrong is said, and the others hold.
        let (keys, fault) = read(
            r#"[{ "key": "cmd+e", "command": "tabs.pin" }, { "key": "hyper+x", "command": "tabs.pin" }]"#,
        );
        assert_eq!(keys.said().count(), 1);
        assert!(fault.unwrap().contains("hyper+x"));
        let (keys, fault) = Keys::read("[\n{ nonsense\n]");
        let fault = fault.unwrap();
        assert!(keys.is_none() && fault.line == Some(3), "{fault:?}");
    }

    #[test]
    fn what_ghostty_does_too_is_among_a_terminals_keys() {
        let ghosttys = ["super+t=new_tab", "super+j=scroll_to_selection", "super+n=new_tab"];
        let new = |lines: &str| on(&Action::NewTab, &ghosttys, lines);
        assert_eq!(new("[]"), triggers(&["super+t", "super+n"]));
        // On that key alone, from whoever had it.
        let chosen = r#"[{ "key": "cmd+j", "command": "tabs.new" }]"#;
        assert_eq!(new(chosen), triggers(&["super+j"]));
        assert_eq!(on(&Action::ScrollToSelection, &ghosttys, chosen), []);
        // The last word on it, and nothing of those before.
        let twice = r#"[
            { "key": "cmd+j", "command": "tabs.new" }, { "key": "cmd+up", "command": "tabs.new" }
        ]"#;
        assert_eq!(new(twice), triggers(&["super+arrow_up"]));
        assert_eq!(on(&Action::ScrollToSelection, &ghosttys, twice).len(), 1);
        assert_eq!(new(r#"[{ "key": "cmd+t", "command": "-tabs.new" }]"#), triggers(&["super+n"]));
        assert_eq!(new(r#"[{ "key": "cmd+j", "command": "-tabs.new" }]"#).len(), 2);
        // Two keys: the first isn't a terminal's any more, and what it is on stays.
        let two = r#"[{ "key": "cmd+j d", "command": "tabs.new" }]"#;
        assert_eq!(new(two), triggers(&["super+t", "super+n"]));
        assert_eq!(on(&Action::ScrollToSelection, &ghosttys, two), []);
    }

    #[test]
    fn a_terminal_lets_go_of_what_the_window_does_and_of_nothing_else() {
        let ghosttys = ["super+t=new_tab", "super+d=new_split:right"];
        let has = |id: &str| {
            let line = format!(r#"[{{ "key": "cmd+t", "command": "{id}" }}]"#);
            on(&Action::NewTab, &ghosttys, &line).len()
        };
        // Its own, a panel's and the app's.
        assert_eq!((has("tabs.pin"), has("files.show"), has("app.hide")), (0, 0, 0));
        // The editor's is heard in the editor; what nobody does yet, nowhere; and
        // an action the app can't do isn't put on a key for nothing.
        let others = ["editor.fold", "browser.history", "app.settings"];
        assert_eq!(others.map(has), [1, 1, 1]);
    }

    #[test]
    fn two_keys_that_cannot_be() {
        let refused = |key: &str, id: &str| {
            let (keys, fault) = read(&format!(r#"[{{ "key": "{key}", "command": "{id}" }}]"#));
            assert_eq!(keys == Keys::default(), fault.is_some());
            fault.unwrap_or_default()
        };
        assert!(refused("d j", "tabs.pin").contains("needs Command, Control or Option"));
        assert!(refused("cmd+j escape", "tabs.pin").contains("Esc"));
        let of_a_terminal = refused("cmd+k c", "terminal.clear");
        assert!(of_a_terminal.contains("terminal.clear has one key"), "{of_a_terminal}");
        assert_eq!(refused("cmd+k c", "tabs.new"), "");
        assert_eq!(refused("cmd+k c", "edit.copy"), "");
    }
}
