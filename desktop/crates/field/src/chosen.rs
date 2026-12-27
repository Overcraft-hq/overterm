//! The keys a person gave commands, in place of those we give them: by the names
//! that commands have in the file of their keys. One table for the whole app, and
//! whoever has commands asks it as they are bound and as their keys are shown.
//!
//! A key is written as GPUI does, `cmd-shift-d`, with what is on the key without
//! Shift; two, one after the other, with a space between them.

use std::collections::HashMap;

use gpui::{App, Global};

use crate::keyboard;

/// What was said of a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// It is on this key, and on no other.
    On(String),
    /// On these two as well.
    Also(String),
    /// Not on this one, or these two.
    Off(String),
}

#[derive(Default)]
struct Chosen(HashMap<String, Vec<Said>>);

impl Global for Chosen {}

/// Takes the place of what was chosen before. The keys have to be bound again.
pub fn choose(all: impl IntoIterator<Item = (String, Said)>, cx: &mut App) {
    let mut chosen = Chosen::default();
    for (id, said) in all {
        chosen.0.entry(id).or_default().push(said);
    }
    cx.set_global(chosen);
}

fn said<'a>(id: &str, cx: &'a App) -> &'a [Said] {
    cx.try_global::<Chosen>().and_then(|it| it.0.get(id)).map_or(&[], Vec::as_slice)
}

/// Whether the person gave it a key: of two commands on one theirs is meant. One
/// that only lost some has the rest of ours.
pub fn is_chosen(id: &str, cx: &App) -> bool {
    said(id, cx).iter().any(|it| !matches!(it, Said::Off(_)))
}

/// The keys of the command called `id`, where `ours` are those it has when nobody
/// says anything.
pub fn keys(id: &str, ours: &[&str], cx: &App) -> Vec<String> {
    let mut keys: Vec<String> = ours.iter().map(|it| (*it).to_owned()).collect();
    let mut two = Vec::new();
    for said in said(id, cx) {
        match said {
            Said::On(key) => keys = vec![key.clone()],
            Said::Also(key) => two.push(key.clone()),
            Said::Off(key) => {
                keys.retain(|it| !is_same(it, key));
                two.retain(|it| !is_same(it, key));
            }
        }
    }
    keys.extend(two);
    keys
}

const HELD: [&str; 5] = ["ctrl-", "alt-", "shift-", "cmd-", "fn-"];

/// What is held, in one order, and the key.
fn parts(key: &str) -> ([bool; 5], &str) {
    let (mut held, mut rest) = ([false; 5], key);
    while let Some((at, after)) =
        HELD.iter().enumerate().find_map(|(at, it)| Some((at, rest.strip_prefix(it)?)))
    {
        (held[at], rest) = (true, after);
    }
    (held, rest)
}

/// Whether they are one key, in whatever order what is held is written.
pub fn is_same(one: &str, other: &str) -> bool {
    one.split(' ').map(parts).eq(other.split(' ').map(parts))
}

/// The key as GPUI hears of it: with Shift, a sign's key is the other sign on it.
/// By the American keyboard, from which GPUI finds the place on the one in use, or by the
/// one in use where it doesn't ([`keyboard`]).
pub fn heard(key: &str, cx: &App) -> String {
    const SIGNS: &str = "`~1!2@3#4$5%6^7&8*9(0)-_=+[{]}\\|;:'\",<.>/?";
    let one = |key: &str| {
        let (held, sign) = parts(key);
        let mut signs = SIGNS.chars().step_by(2).zip(SIGNS.chars().skip(1).step_by(2));
        let other = held[2].then(|| signs.find(|it| sign.chars().eq([it.0]))).flatten();
        let Some((_, other)) = other else { return key.to_owned() };
        let other = other.to_string();
        let here = sign.chars().next().and_then(|it| keyboard::with_shift(it, cx));
        let (other, says_shift) = here.unwrap_or((&other, false));
        let is_said = |it: &str| says_shift || it != "shift-";
        let held = HELD.iter().zip(held).filter(|(it, held)| *held && is_said(it));
        held.map(|it| *it.0).collect::<String>() + other
    };
    key.split(' ').map(one).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn shift_makes_another_sign(cx: &mut gpui::TestAppContext) {
        for (key, is) in [
            ("ctrl-shift-[", "ctrl-{"),
            ("shift-cmd-/", "cmd-?"),
            ("cmd-shift-1", "cmd-!"),
            ("cmd--", "cmd--"),
            ("cmd-shift--", "cmd-_"),
            ("cmd-shift-d", "cmd-shift-d"),
            ("shift-f6", "shift-f6"),
            ("cmd-j shift-]", "cmd-j }"),
            // One that no American keyboard has.
            ("cmd-shift-ş", "cmd-shift-ş"),
        ] {
            assert_eq!(cx.update(|cx| heard(key, cx)), is, "{key}");
        }
    }

    #[gpui::test]
    fn the_last_word_counts(cx: &mut gpui::TestAppContext) {
        let on = |key: &str| ("a".to_owned(), Said::On(key.into()));
        let also = |key: &str| ("a".to_owned(), Said::Also(key.into()));
        let off = |key: &str| ("a".to_owned(), Said::Off(key.into()));
        let ours = ["cmd-a", "ctrl-g a"];
        let keys = |all: &[(String, Said)]| {
            cx.update(|cx| {
                choose(all.iter().cloned(), cx);
                assert!(!is_chosen("b", cx));
                assert_eq!(super::keys("b", &["cmd-b"], cx), ["cmd-b"]);
                super::keys("a", &ours, cx).join(", ")
            })
        };
        assert_eq!(keys(&[]), "cmd-a, ctrl-g a");
        cx.update(|cx| {
            choose([off("cmd-a")], cx);
            assert!(!is_chosen("a", cx));
            choose([off("cmd-a"), on("cmd-x")], cx);
            assert!(is_chosen("a", cx));
        });
        assert_eq!(keys(&[on("cmd-x")]), "cmd-x");
        assert_eq!(keys(&[on("cmd-x"), on("cmd-y")]), "cmd-y");
        assert_eq!(keys(&[off("cmd-a")]), "ctrl-g a");
        assert_eq!(keys(&[off("cmd-z")]), "cmd-a, ctrl-g a");
        // In whatever order what is held is written.
        assert_eq!(keys(&[on("shift-cmd-x"), off("cmd-shift-x")]), "");
        assert_eq!(keys(&[also("cmd-j d"), on("cmd-x")]), "cmd-x, cmd-j d");
        assert_eq!(keys(&[also("cmd-j d"), off("cmd-j d")]), "cmd-a, ctrl-g a");
    }
}
