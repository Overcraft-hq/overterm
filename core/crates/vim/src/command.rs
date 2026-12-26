//! Keys to a command: `"a2d3w` is register a, six times, delete a word. They
//! are read again from the first at each key, which is how the status can say
//! `2d` while it waits.

use crate::key::Key;
use crate::{Fold, Scroll};

/// No count is more: past the lines of any text there is.
const MAX_COUNT: usize = 999_999_999;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Motion {
    /// `wraps`: Space and Backspace go over a line's end, `h` and `l` don't.
    Left {
        wraps: bool,
    },
    Right {
        wraps: bool,
    },
    Down,
    Up,
    /// `+`, `-`, `_`.
    NextLine,
    PreviousLine,
    ThisLine,
    Word {
        big: bool,
    },
    WordEnd {
        big: bool,
    },
    WordBack {
        big: bool,
    },
    WordEndBack {
        big: bool,
    },
    LineStart,
    FirstNonBlank,
    LineEnd,
    LastNonBlank,
    Column,
    TextStart,
    TextEnd,
    Find {
        letter: String,
        forward: bool,
        till: bool,
    },
    FindAgain {
        back: bool,
    },
    /// `%`: the other bracket, or with a count that far into the text.
    Match,
    Paragraph,
    ParagraphBack,
    ScreenTop,
    ScreenMiddle,
    ScreenBottom,
    HalfPage {
        down: bool,
    },
    Page {
        down: bool,
    },
    /// `n`, `N`.
    Found {
        back: bool,
    },
    /// `*`, `#`.
    WordUnder {
        forward: bool,
    },
    Mark {
        name: char,
        lines: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum What {
    Word { big: bool },
    Quote(u8),
    Pair { open: u8, close: u8 },
    Paragraph,
}

/// `iw`, `a(`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Object {
    pub what: What,
    pub around: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Operator {
    Delete,
    Change,
    Yank,
    Indent,
    Outdent,
    Reindent,
    Upper,
    Lower,
    Toggle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    Motion(Motion),
    Object(Object),
    /// `dd`.
    Lines,
    /// `d/`, with what is to be typed still.
    Search {
        forward: bool,
    },
    /// What visual mode has, and its whole lines: `D`, `Y`.
    Selection,
    SelectedLines,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Before,
    After,
    LineStart,
    FirstNonBlank,
    LineEnd,
    Below,
    Above,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Act {
    Move(Motion),
    Operate(Operator, Target),
    /// A text object in visual mode.
    Select(Object),
    Insert(Place),
    Put {
        before: bool,
    },
    Join {
        spaces: bool,
    },
    ToggleLetters,
    ReplaceLetters(String),
    Replace,
    Undo,
    Redo,
    Again,
    Visual {
        lines: bool,
    },
    Reselect,
    SwapEnds,
    Scroll {
        to: Scroll,
        first_non_blank: bool,
    },
    ScrollLines {
        down: bool,
    },
    Fold(Fold),
    SetMark(char),
    /// `:`, `/` or `?`.
    Line(char),
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Command {
    pub register: Option<char>,
    pub count: Option<usize>,
    pub act: Act,
}

impl Command {
    pub fn times(&self) -> usize {
        self.count.unwrap_or(1).max(1)
    }

    /// It changes the text, and `.` does it again.
    pub fn is_change(&self) -> bool {
        match &self.act {
            Act::Operate(operator, _) => *operator != Operator::Yank,
            Act::Insert(_)
            | Act::Put { .. }
            | Act::Join { .. }
            | Act::ToggleLetters
            | Act::ReplaceLetters(_)
            | Act::Replace => true,
            _ => false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Parsed<T> {
    /// It may be one with more keys.
    More,
    Not,
    Is(T),
}

pub(crate) fn parse(keys: &[Key], visual: bool) -> Parsed<Command> {
    let mut keys = Keys { keys, at: 0 };
    match command(&mut keys, visual) {
        Ok(command) => Parsed::Is(command),
        Err(Stop::More) => Parsed::More,
        Err(Stop::Not) => Parsed::Not,
    }
}

enum Stop {
    More,
    Not,
}

struct Keys<'a> {
    keys: &'a [Key],
    at: usize,
}

impl<'a> Keys<'a> {
    fn next(&mut self) -> Result<&'a Key, Stop> {
        let key = self.keys.get(self.at).ok_or(Stop::More)?;
        self.at += 1;
        Ok(key)
    }

    /// The next key, when it is `letter`.
    fn takes(&mut self, letter: &str) -> bool {
        let is = matches!(self.keys.get(self.at), Some(Key::Letter(next)) if next == letter);
        self.at += usize::from(is);
        is
    }

    fn count(&mut self) -> Option<usize> {
        let mut count: Option<usize> = None;
        while let Some(Key::Letter(letter)) = self.keys.get(self.at)
            && let [digit @ b'0'..=b'9'] = letter.as_bytes()
            // `0` alone is a motion.
            && (count.is_some() || *digit != b'0')
        {
            let more = count.unwrap_or(0) * 10 + usize::from(digit - b'0');
            count = Some(more.min(MAX_COUNT));
            self.at += 1;
        }
        count
    }

    /// A key that stands for itself: a register, a mark, a letter to find.
    fn char(&mut self) -> Result<char, Stop> {
        let Key::Letter(letter) = self.next()? else { return Err(Stop::Not) };
        let mut chars = letter.chars();
        chars.next().filter(|_| chars.next().is_none()).ok_or(Stop::Not)
    }

    fn text(&mut self) -> Result<String, Stop> {
        self.next()?.as_text().map(str::to_owned).ok_or(Stop::Not)
    }
}

fn times(one: Option<usize>, other: Option<usize>) -> Option<usize> {
    match (one, other) {
        (Some(one), Some(other)) => Some(one.saturating_mul(other).min(MAX_COUNT)),
        (one, other) => one.or(other),
    }
}

fn command(keys: &mut Keys, visual: bool) -> Result<Command, Stop> {
    let mut count = keys.count();
    let mut register = None;
    if keys.takes("\"") {
        let name = keys.char()?;
        if !name.is_ascii_alphabetic() && !matches!(name, '+' | '*' | '_' | '"') {
            return Err(Stop::Not);
        }
        register = Some(name);
        count = times(count, keys.count());
    }
    let begin = keys.at;
    let key = keys.next()?;
    let act = if visual { in_visual(key, keys)? } else { in_normal(key, keys, &mut count)? };
    let act = match act {
        Some(act) => act,
        None => {
            keys.at = begin + 1;
            match in_both(key, keys)? {
                Some(act) => act,
                None => {
                    keys.at = begin;
                    Act::Move(motion(keys)?)
                }
            }
        }
    };
    Ok(Command { register, count, act })
}

fn in_visual(key: &Key, keys: &mut Keys) -> Result<Option<Act>, Stop> {
    let on = |operator| Ok(Some(Act::Operate(operator, Target::Selection)));
    let on_lines = |operator| Ok(Some(Act::Operate(operator, Target::SelectedLines)));
    let Key::Letter(letter) = key else {
        return if *key == Key::Delete { on(Operator::Delete) } else { Ok(None) };
    };
    match letter.as_str() {
        "d" | "x" => on(Operator::Delete),
        "c" | "s" => on(Operator::Change),
        "y" => on(Operator::Yank),
        ">" => on(Operator::Indent),
        "<" => on(Operator::Outdent),
        "=" => on(Operator::Reindent),
        "U" => on(Operator::Upper),
        "u" => on(Operator::Lower),
        "~" => on(Operator::Toggle),
        "D" | "X" => on_lines(Operator::Delete),
        "C" | "S" | "R" => on_lines(Operator::Change),
        "Y" => on_lines(Operator::Yank),
        "i" | "a" => Ok(Some(Act::Select(object(keys, letter == "a")?))),
        "o" | "O" => Ok(Some(Act::SwapEnds)),
        "J" => Ok(Some(Act::Join { spaces: true })),
        "r" => Ok(Some(Act::ReplaceLetters(keys.text()?))),
        "g" => match keys.next()? {
            Key::Letter(second) => match second.as_str() {
                "U" => on(Operator::Upper),
                "u" => on(Operator::Lower),
                "~" => on(Operator::Toggle),
                "J" => Ok(Some(Act::Join { spaces: false })),
                _ => Ok(None),
            },
            _ => Ok(None),
        },
        _ => Ok(None),
    }
}

fn in_normal(key: &Key, keys: &mut Keys, count: &mut Option<usize>) -> Result<Option<Act>, Stop> {
    let operate = |operator, motion| Ok(Some(Act::Operate(operator, Target::Motion(motion))));
    let insert = |place| Ok(Some(Act::Insert(place)));
    let (left, right) = (Motion::Left { wraps: false }, Motion::Right { wraps: false });
    let letter = match key {
        Key::Letter(letter) => letter.as_str(),
        Key::Delete => return operate(Operator::Delete, right),
        Key::Control('r') => return Ok(Some(Act::Redo)),
        _ => return Ok(None),
    };
    let operator = match letter {
        "d" => Operator::Delete,
        "c" => Operator::Change,
        "y" => Operator::Yank,
        ">" => Operator::Indent,
        "<" => Operator::Outdent,
        "=" => Operator::Reindent,
        "g" => {
            let second = keys.next()?.as_text().unwrap_or_default();
            let operator = match second {
                "U" => Operator::Upper,
                "u" => Operator::Lower,
                "~" => Operator::Toggle,
                "J" => return Ok(Some(Act::Join { spaces: false })),
                "I" => return insert(Place::LineStart),
                _ => return Ok(None),
            };
            *count = times(*count, keys.count());
            // `gUU`, and `gUgU`.
            return Ok(Some(Act::Operate(operator, target(keys, second, true)?)));
        }
        "x" => return operate(Operator::Delete, right),
        "X" => return operate(Operator::Delete, left),
        "s" => return operate(Operator::Change, right),
        "S" => return Ok(Some(Act::Operate(Operator::Change, Target::Lines))),
        "C" => return operate(Operator::Change, Motion::LineEnd),
        "D" => return operate(Operator::Delete, Motion::LineEnd),
        "Y" => return Ok(Some(Act::Operate(Operator::Yank, Target::Lines))),
        "i" => return insert(Place::Before),
        "a" => return insert(Place::After),
        "I" => return insert(Place::FirstNonBlank),
        "A" => return insert(Place::LineEnd),
        "o" => return insert(Place::Below),
        "O" => return insert(Place::Above),
        "J" => return Ok(Some(Act::Join { spaces: true })),
        "~" => return Ok(Some(Act::ToggleLetters)),
        "R" => return Ok(Some(Act::Replace)),
        "u" => return Ok(Some(Act::Undo)),
        "." => return Ok(Some(Act::Again)),
        "r" => return Ok(Some(Act::ReplaceLetters(keys.text()?))),
        "m" => {
            let name = keys.char()?;
            return if name.is_alphabetic() {
                Ok(Some(Act::SetMark(name)))
            } else {
                Err(Stop::Not)
            };
        }
        _ => return Ok(None),
    };
    *count = times(*count, keys.count());
    Ok(Some(Act::Operate(operator, target(keys, letter, false)?)))
}

/// What an operator works on. `itself`: the operator's last key, which twice
/// is the line.
fn target(keys: &mut Keys, itself: &str, after_g: bool) -> Result<Target, Stop> {
    let begin = keys.at;
    if keys.takes(itself) {
        return Ok(Target::Lines);
    }
    if after_g && keys.takes("g") {
        if keys.next()?.as_text() == Some(itself) {
            return Ok(Target::Lines);
        }
        keys.at = begin;
    }
    for (letter, around) in [("i", false), ("a", true)] {
        if keys.takes(letter) {
            return Ok(Target::Object(object(keys, around)?));
        }
    }
    for (letter, forward) in [("/", true), ("?", false)] {
        if keys.takes(letter) {
            return Ok(Target::Search { forward });
        }
    }
    match motion(keys)? {
        // They move the text on the screen: Vim takes none for a motion.
        Motion::HalfPage { .. } | Motion::Page { .. } => Err(Stop::Not),
        motion => Ok(Target::Motion(motion)),
    }
}

fn in_both(key: &Key, keys: &mut Keys) -> Result<Option<Act>, Stop> {
    let letter = match key {
        Key::Letter(letter) => letter.as_str(),
        Key::Control('e') => return Ok(Some(Act::ScrollLines { down: true })),
        Key::Control('y') => return Ok(Some(Act::ScrollLines { down: false })),
        key if key.is_escape() => return Ok(Some(Act::Cancel)),
        _ => return Ok(None),
    };
    let scroll = |to, first_non_blank| Ok(Some(Act::Scroll { to, first_non_blank }));
    let fold = |fold| Ok(Some(Act::Fold(fold)));
    Ok(Some(match letter {
        "p" => Act::Put { before: false },
        "P" => Act::Put { before: true },
        "v" => Act::Visual { lines: false },
        "V" => Act::Visual { lines: true },
        ":" | "/" | "?" => Act::Line(letter.chars().next().unwrap_or(':')),
        "g" if keys.takes("v") => Act::Reselect,
        "z" => {
            return match keys.next()? {
                Key::Enter => scroll(Scroll::Top, true),
                Key::Letter(second) => match second.as_str() {
                    "z" => scroll(Scroll::Center, false),
                    "." => scroll(Scroll::Center, true),
                    "t" => scroll(Scroll::Top, false),
                    "b" => scroll(Scroll::Bottom, false),
                    "-" => scroll(Scroll::Bottom, true),
                    "a" => fold(Fold::Toggle),
                    "c" => fold(Fold::Close),
                    "o" => fold(Fold::Open),
                    "M" => fold(Fold::CloseAll),
                    "R" => fold(Fold::OpenAll),
                    _ => Err(Stop::Not),
                },
                _ => Err(Stop::Not),
            };
        }
        _ => return Ok(None),
    }))
}

fn object(keys: &mut Keys, around: bool) -> Result<Object, Stop> {
    let Key::Letter(letter) = keys.next()? else { return Err(Stop::Not) };
    let pair = |open, close| What::Pair { open, close };
    let what = match letter.as_str() {
        "w" => What::Word { big: false },
        "W" => What::Word { big: true },
        "\"" => What::Quote(b'"'),
        "'" => What::Quote(b'\''),
        "`" => What::Quote(b'`'),
        "(" | ")" | "b" => pair(b'(', b')'),
        "[" | "]" => pair(b'[', b']'),
        "{" | "}" | "B" => pair(b'{', b'}'),
        "<" | ">" => pair(b'<', b'>'),
        "p" => What::Paragraph,
        _ => return Err(Stop::Not),
    };
    Ok(Object { what, around })
}

fn motion(keys: &mut Keys) -> Result<Motion, Stop> {
    let letter = match keys.next()? {
        Key::Letter(letter) => letter.as_str(),
        key => {
            return Ok(match key {
                Key::Left => Motion::Left { wraps: false },
                Key::Backspace | Key::Control('h') => Motion::Left { wraps: true },
                Key::Right => Motion::Right { wraps: false },
                Key::Down | Key::Control('n' | 'j') => Motion::Down,
                Key::Up | Key::Control('p') => Motion::Up,
                Key::Enter => Motion::NextLine,
                Key::Home => Motion::LineStart,
                Key::End => Motion::LineEnd,
                Key::Control('d') => Motion::HalfPage { down: true },
                Key::Control('u') => Motion::HalfPage { down: false },
                Key::Control('f') | Key::PageDown => Motion::Page { down: true },
                Key::Control('b') | Key::PageUp => Motion::Page { down: false },
                _ => return Err(Stop::Not),
            });
        }
    };
    Ok(match letter {
        "h" => Motion::Left { wraps: false },
        "l" => Motion::Right { wraps: false },
        " " => Motion::Right { wraps: true },
        "j" => Motion::Down,
        "k" => Motion::Up,
        "+" => Motion::NextLine,
        "-" => Motion::PreviousLine,
        "_" => Motion::ThisLine,
        "w" | "W" => Motion::Word { big: letter == "W" },
        "b" | "B" => Motion::WordBack { big: letter == "B" },
        "e" | "E" => Motion::WordEnd { big: letter == "E" },
        "0" => Motion::LineStart,
        "^" => Motion::FirstNonBlank,
        "$" => Motion::LineEnd,
        "|" => Motion::Column,
        "G" => Motion::TextEnd,
        "%" => Motion::Match,
        "{" => Motion::ParagraphBack,
        "}" => Motion::Paragraph,
        "H" => Motion::ScreenTop,
        "M" => Motion::ScreenMiddle,
        "L" => Motion::ScreenBottom,
        "n" | "N" => Motion::Found { back: letter == "N" },
        "*" | "#" => Motion::WordUnder { forward: letter == "*" },
        ";" | "," => Motion::FindAgain { back: letter == "," },
        "f" | "F" | "t" | "T" => Motion::Find {
            letter: keys.text()?,
            forward: letter == "f" || letter == "t",
            till: letter == "t" || letter == "T",
        },
        "`" | "'" => Motion::Mark { name: keys.char()?, lines: letter == "'" },
        "g" => match keys.next()? {
            Key::Letter(second) => match second.as_str() {
                "g" => Motion::TextStart,
                "e" | "E" => Motion::WordEndBack { big: second == "E" },
                "_" => Motion::LastNonBlank,
                _ => return Err(Stop::Not),
            },
            _ => return Err(Stop::Not),
        },
        _ => return Err(Stop::Not),
    })
}
