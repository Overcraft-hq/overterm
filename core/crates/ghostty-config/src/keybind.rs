//! `keybind`: which keys, and what they do.

use crate::action::Action;
use crate::keys::{Old, PhysicalKey, old};
use crate::value::Reason;

/// The keys held with another. Caps Lock and Num Lock may be written, and
/// make no difference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    /// Option, on a Mac.
    pub alt: bool,
    /// Command, or the Windows key: Ghostty's `super`.
    pub command: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundKey {
    /// By its place: `key_a`, `arrow_up`.
    Physical(PhysicalKey),
    /// By what it types.
    Char(char),
    /// Any that is not bound otherwise: `catch_all`.
    Any,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trigger {
    pub key: BoundKey,
    pub modifiers: Modifiers,
}

impl Trigger {
    /// `ctrl+shift+a`, in any order, one key.
    pub(crate) fn parse(text: &str) -> Result<Self, Reason> {
        let mut modifiers = Modifiers::default();
        let (mut caps, mut num) = (false, false);
        let mut key = None;
        let mut rest = text;
        while !rest.is_empty() {
            let part;
            (part, rest) = rest.split_once('+').unwrap_or((rest, ""));
            let modifier = match part {
                "shift" => Some(&mut modifiers.shift),
                "ctrl" | "control" => Some(&mut modifiers.control),
                "alt" | "opt" | "option" => Some(&mut modifiers.alt),
                "super" | "cmd" | "command" => Some(&mut modifiers.command),
                "caps_lock" => Some(&mut caps),
                "num_lock" => Some(&mut num),
                _ => None,
            };
            if let Some(modifier) = modifier {
                if std::mem::replace(modifier, true) {
                    return Err(Reason::bad(format!("{part} is there twice")));
                }
                continue;
            }
            if key.is_some() {
                return Err(Reason::bad("more than one key: a sequence is written with >"));
            }
            let named = Self::key(part);
            key = Some(named.ok_or_else(|| Reason::bad(format!("no key is called {part}")))?);
        }
        let key = key.ok_or_else(|| Reason::bad("no key in it"))?;
        Ok(Self { key, modifiers })
    }

    fn key(name: &str) -> Option<BoundKey> {
        // What is left of `ctrl++`.
        if name.is_empty() {
            return Some(BoundKey::Char('+'));
        }
        if let Some(key) = PhysicalKey::named(name) {
            return Some(BoundKey::Physical(key));
        }
        let mut chars = name.chars();
        if let (Some(char), None) = (chars.next(), chars.next()) {
            return Some(BoundKey::Char(char));
        }
        if let Some(key) = PhysicalKey::of_code(name) {
            return Some(BoundKey::Physical(key));
        }
        if name == "catch_all" {
            return Some(BoundKey::Any);
        }
        Some(match old(name)? {
            Old::Char(char) => BoundKey::Char(char),
            Old::Physical(key) => BoundKey::Physical(key),
        })
    }

    fn same(&self, other: &Self) -> bool {
        let key = match (self.key, other.key) {
            (BoundKey::Char(one), BoundKey::Char(other)) => folded(one) == folded(other),
            (one, other) => one == other,
        };
        key && self.modifiers == other.modifiers
    }
}

/// `A` and `a` are one key; the modifiers tell them apart.
fn folded(char: char) -> char {
    let mut lower = char.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(one), None) => one,
        _ => char,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    pub trigger: Trigger,
    /// One, and those chained to it.
    pub actions: Vec<Action>,
    /// Whether the program doesn't get the key.
    pub consumed: bool,
    /// Whether the key is the program's when the action can't be done now.
    pub performable: bool,
}

/// A key pressed, to look up.
#[derive(Clone, Copy, Debug, Default)]
pub struct Press {
    pub key: Option<PhysicalKey>,
    /// What it types, when that is one character.
    pub text: Option<char>,
    /// What it types with no modifier.
    pub unshifted: Option<char>,
    pub modifiers: Modifiers,
}

/// A line for each after one that says where they are from, in Ghostty's order.
const MACOS: &str = include_str!("keybinds-macos.txt");
const OTHER: &str = include_str!("keybinds-other.txt");

/// Which keys do what.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keybinds(Vec<Binding>);

impl Keybinds {
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// What Ghostty binds on this system where nobody binds anything, those
    /// the app can't do among them: see [`Keybinds::retain`].
    pub fn ghostty() -> Self {
        Self::table(if cfg!(target_os = "macos") { MACOS } else { OTHER })
    }

    fn table(text: &str) -> Self {
        Self::of(&text.lines().skip(1).collect::<Vec<_>>())
    }

    /// Lines as the configuration has them, for the app's own keys.
    ///
    /// # Panics
    /// If one of them is wrong: they are the program's own.
    pub fn of(lines: &[&str]) -> Self {
        Self::new().with(lines)
    }

    /// The same with these lines after them, `unbind` too.
    ///
    /// # Panics
    /// As [`Keybinds::of`].
    #[must_use]
    pub fn with(mut self, lines: &[&str]) -> Self {
        for line in lines {
            match Line::parse(line) {
                Ok(Line::Bind(binding)) => self.bind(binding),
                Ok(Line::Unbind(trigger)) => self.unbind(&trigger),
                other => panic!("{line}: {other:?}"),
            }
        }
        self
    }

    /// Leaves out those that ask for anything `performs` says no to: their
    /// keys are then as if nothing had bound them.
    pub fn retain(&mut self, performs: impl Fn(&Action) -> bool) {
        self.0.retain(|binding| binding.actions.iter().all(&performs));
    }

    pub fn iter(&self) -> impl Iterator<Item = &Binding> {
        self.0.iter()
    }

    /// In place of what the keys did.
    pub fn bind(&mut self, binding: Binding) {
        self.unbind(&binding.trigger);
        self.0.push(binding);
    }

    pub fn unbind(&mut self, trigger: &Trigger) {
        self.0.retain(|binding| !binding.trigger.same(trigger));
    }

    /// Adds to the binding made last.
    pub(crate) fn chain(&mut self, action: Action) {
        if let Some(last) = self.0.last_mut() {
            last.actions.push(action);
        }
    }

    /// The key's place first, then what it types, then what it would without
    /// a modifier, then `catch_all`.
    pub fn find(&self, press: &Press) -> Option<&Binding> {
        let with = |key, modifiers| {
            let trigger = Trigger { key, modifiers };
            self.0.iter().find(|binding| binding.trigger.same(&trigger))
        };
        let held = press.modifiers;
        press
            .key
            .and_then(|key| with(BoundKey::Physical(key), held))
            .or_else(|| with(BoundKey::Char(press.text?), held))
            .or_else(|| with(BoundKey::Char(press.unshifted?), held))
            .or_else(|| with(BoundKey::Any, held))
            .or_else(|| with(BoundKey::Any, Modifiers::default()))
    }
}

/// What one `keybind` line says.
#[derive(Debug, PartialEq)]
pub(crate) enum Line {
    Bind(Binding),
    Unbind(Trigger),
    Chain(Action),
    /// `clear`.
    Clear,
}

impl Line {
    /// What Ghostty takes and we don't is read to the end first, so that a
    /// mistake in it is said rather than that.
    pub fn parse(text: &str) -> Result<Self, Reason> {
        if text == "clear" {
            return Ok(Self::Clear);
        }
        let mut unsupported = None;
        let mut rest = text;
        if let Some((table, binding)) = table(text) {
            unsupported = Some("key tables are not supported");
            if binding.is_empty() {
                return Err(Reason::unsupported(format!("key tables are not supported ({table})")));
            }
            rest = binding;
        }
        let (mut all, mut global, mut consumed, mut performable) = (false, false, true, false);
        while let Some((prefix, after)) = rest.split_once(':') {
            let repeated = match prefix {
                "all" => std::mem::replace(&mut all, true),
                "global" => std::mem::replace(&mut global, true),
                "unconsumed" => !std::mem::replace(&mut consumed, false),
                "performable" => std::mem::replace(&mut performable, true),
                _ => break,
            };
            if repeated {
                return Err(Reason::bad(format!("{prefix}: is there twice")));
            }
            rest = after;
        }
        let equal = equal_sign(rest).ok_or_else(|| Reason::bad("written keys=action"))?;
        let (keys, action) = (&rest[..equal], Action::parse(&rest[equal + 1..])?);
        if keys == "chain" {
            if all || global || !consumed || performable {
                return Err(Reason::bad("a chain takes no prefix: it has its keybind's"));
            }
            if action == Action::Unbind {
                return Err(Reason::bad("unbind can't be chained"));
            }
            return match unsupported {
                Some(why) => Err(Reason::unsupported(why)),
                None => Ok(Self::Chain(action)),
            };
        }
        let triggers = keys.split('>').map(Trigger::parse).collect::<Result<Vec<_>, _>>()?;
        if triggers.len() > 1 {
            if all || global {
                return Err(Reason::bad("a sequence can't be all: or global:"));
            }
            unsupported = unsupported.or(Some("key sequences are not supported"));
        }
        if global {
            unsupported = unsupported.or(Some("global: keys are not supported"));
        } else if all {
            unsupported = unsupported.or(Some("all: is not supported"));
        }
        if let Some(why) = unsupported {
            return Err(Reason::unsupported(why));
        }
        let trigger = triggers[0];
        Ok(if action == Action::Unbind {
            Self::Unbind(trigger)
        } else {
            Self::Bind(Binding { trigger, actions: vec![action], consumed, performable })
        })
    }
}

/// `name/binding`. A `/` that is a key, or in an action, is no table's.
fn table(text: &str) -> Option<(&str, &str)> {
    let (name, binding) = text.split_once('/')?;
    (!name.is_empty() && !name.contains(['=', '+', '>'])).then_some((name, binding))
}

/// The one between the keys and the action: one with a `+` or another after it
/// is a key, as in `ctrl+==text:a`.
fn equal_sign(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let is_key = |at: usize| matches!(bytes.get(at + 1), Some(b'+' | b'='));
    text.match_indices('=').map(|(at, _)| at).find(|at| !is_key(*at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Text;

    fn trigger(text: &str) -> Trigger {
        Trigger::parse(text).unwrap_or_else(|why| panic!("{text}: {why}"))
    }

    fn physical(name: &str) -> BoundKey {
        BoundKey::Physical(PhysicalKey::named(name).unwrap())
    }

    #[test]
    fn keys_are_written_in_any_order_and_by_many_names() {
        let keys = trigger("shift+a+ctrl");
        assert_eq!(keys.key, BoundKey::Char('a'));
        assert_eq!(keys.modifiers, Modifiers { shift: true, control: true, ..Default::default() });
        let all = Modifiers { shift: false, control: true, alt: true, command: true };
        assert_eq!(trigger("control+option+cmd+x").modifiers, all);
        assert_eq!(trigger("control+option+cmd+x"), trigger("super+alt+ctrl+x"));
        assert_eq!(trigger("KeyA").key, physical("key_a"));
        assert_eq!(trigger("physical:up").key, physical("arrow_up"));
        assert_eq!(trigger("kp_enter").key, physical("numpad_enter"));
        assert_eq!(trigger("zero").key, BoundKey::Char('0'));
        assert_eq!(trigger("ctrl++").key, BoundKey::Char('+'));
        assert_eq!(trigger("+").key, BoundKey::Char('+'));
        assert_eq!(trigger("ö").key, BoundKey::Char('ö'));
        assert_eq!(trigger("ctrl+catch_all").key, BoundKey::Any);
        assert_eq!(trigger("caps_lock+a").modifiers, Modifiers::default());
    }

    #[test]
    fn wrong_keys_are_refused() {
        for wrong in ["", "ctrl", "ctrl+ctrl+a", "cmd+super+a", "a+b", "ctrl+nokey", "Ctrl+a"] {
            assert!(Trigger::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_line_has_prefixes_keys_and_an_action() {
        let Ok(Line::Bind(binding)) = Line::parse("unconsumed:performable:ctrl+a=text:b=c") else {
            panic!("no binding");
        };
        assert!(!binding.consumed && binding.performable);
        assert_eq!(binding.actions, [Action::Text(Text(b"b=c".to_vec()))]);
        let key = |line| match Line::parse(line) {
            Ok(Line::Bind(binding)) => binding.trigger.key,
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(key("ctrl+==ignore"), BoundKey::Char('='));
        assert_eq!(key("=+ctrl=ignore"), BoundKey::Char('='));
        assert_eq!(key("ctrl+/=ignore"), BoundKey::Char('/'));
        assert_eq!(key("/=ignore"), BoundKey::Char('/'));
        assert_eq!(key("ctrl+a=text:/"), BoundKey::Char('a'));
        assert_eq!(Line::parse("a=unbind"), Ok(Line::Unbind(trigger("a"))));
        assert_eq!(Line::parse("chain=new_tab"), Ok(Line::Chain(Action::NewTab)));
        assert_eq!(Line::parse("clear"), Ok(Line::Clear));
    }

    #[test]
    fn what_is_wrong_and_what_is_not_supported_are_two_things() {
        for wrong in [
            "",
            "ctrl+a",
            "ctrl+a=",
            "all:all:a=ignore",
            "unconsumed:unconsumed:a=ignore",
            "global:a>b=ignore",
            "all:chain=ignore",
            "chain=unbind",
            "a>=ignore",
            "table/a=nothing",
            "a>b=nothing",
            "physical:=ignore",
        ] {
            assert!(matches!(Line::parse(wrong), Err(Reason::BadValue(_))), "{wrong}");
        }
        for later in [
            "global:ctrl+a=new_window",
            "all:ctrl+a=text:a",
            "ctrl+a>n=new_window",
            "vim/",
            "vim/j=scroll_page_lines:1",
        ] {
            assert!(matches!(Line::parse(later), Err(Reason::NotSupported(_))), "{later}");
        }
    }

    #[test]
    fn ghosttys_own_are_read_whole_for_every_system() {
        for (table, count) in [(MACOS, 93), (OTHER, 74)] {
            assert_eq!(Keybinds::table(table).iter().count(), count);
            let said = table.lines().next().unwrap();
            let pin = include_str!("../../ghostty-vt-sys/ghostty/build.zig.zon");
            let version = said.split_whitespace().find_map(|word| word.strip_prefix("ghostty-"));
            let version = version.expect("the version they are from");
            assert!(
                pin.contains(&format!("ghostty-{version}-")),
                "write the keybinds again: {said}"
            );
        }
        let action = |table, line| {
            let own = Keybinds::table(table);
            let wanted = trigger(line);
            let binding = own.iter().find(|binding| binding.trigger.same(&wanted));
            binding.map(|binding| (binding.actions[0].name(), binding.performable))
        };
        assert_eq!(action(MACOS, "cmd+c"), Some(("copy_to_clipboard", true)));
        assert_eq!(action(MACOS, "cmd+d"), Some(("new_split", false)));
        assert_eq!(action(OTHER, "ctrl+c"), None);
        // Bound twice there; the later one is what the key does.
        assert_eq!(action(OTHER, "ctrl+shift+w"), Some(("close_tab", false)));
        assert_eq!(action(OTHER, "shift+insert"), Some(("paste_from_selection", false)));
    }

    #[test]
    fn a_key_the_app_can_do_nothing_for_is_as_if_unbound() {
        let mut keys = Keybinds::of(&["cmd+a=select_all", "cmd+n=new_window", "cmd+r=reset"]);
        keys.retain(|action| *action != Action::NewWindow);
        let keys = keys.with(&["cmd+r=unbind"]);
        assert_eq!(keys, Keybinds::of(&["cmd+a=select_all"]));
    }

    fn found(keys: &Keybinds, press: Press) -> Option<&Action> {
        keys.find(&press).map(|binding| &binding.actions[0])
    }

    #[test]
    fn a_place_is_before_a_character_and_catch_all_is_last() {
        let keys = Keybinds::of(&[
            "ctrl+a=select_all",
            "ctrl+key_a=reset",
            "ctrl+catch_all=new_tab",
            "catch_all=ignore",
        ]);
        let control = Modifiers { control: true, ..Default::default() };
        let q = PhysicalKey::named("key_q");
        let a = PhysicalKey::named("key_a");
        let press =
            |key, char, modifiers| Press { key, text: None, unshifted: Some(char), modifiers };
        assert_eq!(found(&keys, press(a, 'a', control)), Some(&Action::Reset));
        // A French keyboard's A stands where the American Q does.
        assert_eq!(found(&keys, press(q, 'a', control)), Some(&Action::SelectAll));
        assert_eq!(found(&keys, press(q, 'q', control)), Some(&Action::NewTab));
        let alt = Modifiers { alt: true, ..Default::default() };
        assert_eq!(found(&keys, press(q, 'q', alt)), Some(&Action::Ignore));
    }

    #[test]
    fn case_is_shifts_and_a_later_binding_takes_the_place() {
        let mut keys = Keybinds::of(&["ctrl+A=reset", "ctrl+a=select_all", "ctrl+?=ignore"]);
        assert_eq!(keys.iter().count(), 2);
        let control = Modifiers { control: true, ..Default::default() };
        let press = Press { text: Some('A'), modifiers: control, ..Default::default() };
        assert_eq!(found(&keys, press), Some(&Action::SelectAll));
        keys.unbind(&trigger("ctrl+A"));
        assert_eq!(found(&keys, press), None);
    }
}
