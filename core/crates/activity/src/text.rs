//! Other programs' text, made fit to be seen and handed on.

use std::fmt::Write;

use crate::command::Masker;

/// The most an agent reads of one field that another program wrote.
pub const AGENT_FIELD: usize = 120;

/// The last part of a path, on either kind of system. `/` and `a/` name none.
pub fn file_name(path: &str) -> &str {
    let end = if cfg!(windows) { path.rfind(['/', '\\']) } else { path.rfind('/') };
    end.map_or(path, |at| &path[at + 1..])
}

/// A folder as a person calls it: its last part, or all of it when it has
/// none.
pub fn folder_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    let name = file_name(trimmed);
    if name.is_empty() { path } else { name }
}

/// `path` is `folder` or in it: `/work/shop2` isn't in `/work/shop`.
pub fn is_inside(path: &str, folder: &str) -> bool {
    let folder = folder.trim_end_matches('/');
    !folder.is_empty()
        && path.strip_prefix(folder).is_some_and(|rest| {
            rest.is_empty() || rest.starts_with('/') || (cfg!(windows) && rest.starts_with('\\'))
        })
}

/// The text with nothing in it out of sight: a control character or a change
/// of direction as its code, a long run of blanks said as one. What a
/// question shows before something is stopped.
pub fn displayed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = String::new();
    let flush = |blank: &mut String, out: &mut String| {
        let count = blank.chars().count();
        if count > 4 {
            let lines = blank.chars().filter(|c| *c == '\n').count();
            let _ = if lines > 0 {
                write!(out, " ⟨{count} blank characters, {lines} line breaks⟩ ")
            } else {
                write!(out, " ⟨{count} spaces⟩ ")
            };
        } else {
            out.push_str(blank);
        }
        blank.clear();
    };
    for character in text.chars() {
        if matches!(character, ' ' | '\n' | '\t') {
            blank.push(character);
            continue;
        }
        flush(&mut blank, &mut out);
        if is_hidden(character) {
            let _ = write!(out, "\\u{{{:X}}}", u32::from(character));
        } else {
            out.push(character);
        }
    }
    flush(&mut blank, &mut out);
    out
}

/// The same on one line: a line break and a tab as spaces.
pub fn on_one_line(text: &str) -> String {
    displayed(&text.replace(|c| is_newline(c) || c == '\t', " "))
}

fn is_newline(character: char) -> bool {
    matches!(character, '\n' | '\r' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// A control character or one that only formats (Unicode's `Cc`, `Cf`, and
/// the two that end lines).
fn is_hidden(character: char) -> bool {
    character.is_control()
        || matches!(u32::from(character),
            0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x890..=0x891 | 0x8E2 | 0x180E
            | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF
            | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

/// How a text is handed to an agent: secrets out, the home folder as `~`, one
/// line, everything visible, cut at `most` characters.
#[derive(Clone, Copy)]
pub struct ForAgents<'a> {
    pub masker: &'a dyn Masker,
    pub home: &'a str,
}

impl ForAgents<'_> {
    /// Another program's words, cut at [`AGENT_FIELD`].
    pub fn field(&self, text: &str) -> String {
        cut(self.whole(text), AGENT_FIELD)
    }

    /// The same with another end: `most` characters.
    pub fn at_most(&self, most: usize, text: &str) -> String {
        cut(self.whole(text), most)
    }

    /// Overterm's own, which aren't cut.
    pub fn whole(&self, text: &str) -> String {
        on_one_line(&with_home(self.home, &title(self.masker, text)))
    }
}

/// A tab's title, or any text that a program wrote: often a command, so it is
/// masked as one, then as text.
pub fn title(masker: &dyn Masker, text: &str) -> String {
    let words = masker.words(&[text.to_owned()]);
    masker.text(words.first().map_or(text, String::as_str))
}

/// At most `most` characters, the last of them `…` where some are missing.
pub fn cut(text: String, most: usize) -> String {
    if text.chars().nth(most).is_none() {
        return text;
    }
    text.chars().take(most.saturating_sub(1)).chain(['…']).collect()
}

/// `home` as `~` wherever a path starts with it, never `/home/ann2` for
/// `/home/ann`.
pub fn with_home(home: &str, text: &str) -> String {
    if home.is_empty() || home == "/" {
        return text.to_owned();
    }
    with_folder(home, "~", text)
}

/// `folder` as `word`, wherever a path is it or in it.
pub(crate) fn with_folder(folder: &str, word: &str, text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(folder) {
        let after = &rest[at + folder.len()..];
        let ends = after.chars().next().is_none_or(|next| {
            next.is_whitespace() || matches!(next, '/' | '\\' | '"' | '\'' | ')' | ',' | ';' | ':')
        });
        out.push_str(&rest[..at]);
        out.push_str(if ends { word } else { folder });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `1.2 GB`, `640 MB`, `12 KB`: the same in every country.
pub fn bytes(count: u64) -> String {
    let count = count as f64;
    if count >= 1_073_741_824.0 {
        format!("{:.1} GB", count / 1_073_741_824.0)
    } else if count >= 1_048_576.0 {
        format!("{:.0} MB", count / 1_048_576.0)
    } else {
        format!("{:.0} KB", count / 1_024.0)
    }
}

/// The same with a digit after the point below 100, as a column of a list has
/// it: `1.2 GB`, `64.0 MB`, `640 MB`.
pub fn size(count: u64) -> String {
    let (amount, unit) = in_units(count);
    let digits = usize::from(unit > 0 && amount < 100.0);
    format!("{amount:.digits$} {}", ["B", "KB", "MB", "GB", "TB"][unit])
}

/// Sorts as [`size`] reads: what reads alike is alike.
pub fn size_order(count: u64) -> u64 {
    let (amount, unit) = in_units(count);
    let tenths = if unit > 0 && amount < 100.0 {
        (amount * 10.0).round() as u64
    } else {
        amount.round() as u64 * 10
    };
    unit as u64 * 100_000 + tenths
}

fn in_units(count: u64) -> (f64, usize) {
    let (mut amount, mut unit) = (count as f64, 0);
    while amount >= 1024.0 && unit < 4 {
        amount /= 1024.0;
        unit += 1;
    }
    (amount, unit)
}

/// `1 child`, `3 children`.
pub(crate) fn count(number: usize, one: &str, more: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { more })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_out_of_sight() {
        assert_eq!(displayed("a\u{202E}b\u{7}"), "a\\u{202E}b\\u{7}");
        assert_eq!(displayed("rm      -rf"), "rm ⟨6 spaces⟩ -rf");
        assert_eq!(displayed("a\n\n\n\n\nb"), "a ⟨5 blank characters, 5 line breaks⟩ b");
        assert_eq!(displayed("a  b\n"), "a  b\n");
    }

    #[test]
    fn a_folder_isnt_in_one_with_a_shorter_name() {
        assert!(is_inside("/work/shop", "/work/shop/"));
        assert!(is_inside("/work/shop/src", "/work/shop"));
        assert!(!is_inside("/work/shop2", "/work/shop"));
        assert!(!is_inside("/work", "/"));
        assert_eq!((folder_name("/work/shop/"), folder_name("/")), ("shop", "/"));
    }

    #[test]
    fn sizes_are_said_as_the_systems_tools_say_them() {
        assert_eq!(bytes(1_288_490_189), "1.2 GB");
        assert_eq!(bytes(671_088_640), "640 MB");
        assert_eq!(bytes(12_288), "12 KB");
        let sizes = [512, 1_536, 67_108_864, 671_088_640, 1_288_490_189, 5 << 40];
        let said = ["512 B", "1.5 KB", "64.0 MB", "640 MB", "1.2 GB", "5.0 TB"];
        assert_eq!(sizes.map(size), said);
        assert!(sizes.map(size_order).is_sorted());
        assert_eq!(size_order(67_108_864), size_order(67_108_900));
    }
}
