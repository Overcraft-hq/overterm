//! Names compared as people and disks compare them.
//!
//! A path in the vault is kept as the disk has it, with `/` between its parts
//! on every system. To look one up, its [`key`] is used: Obsidian ignores
//! case, and a name's accents may be written apart on the disk (NFD, as macOS
//! long did) and together in a link (NFC).

use std::borrow::Cow;

use icu_normalizer::properties::CanonicalCombiningClassMapBorrowed;
use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};

/// Two names with the same key are the same name.
pub fn key(name: &str) -> String {
    if name.is_ascii() {
        return name.to_ascii_lowercase();
    }
    composed(&name.to_lowercase()).into_owned()
}

/// Accents written together with their letters.
pub fn composed(text: &str) -> Cow<'_, str> {
    ComposingNormalizerBorrowed::new_nfc().normalize(text)
}

/// For searching: no case and no accents. `cafe` finds `Café`.
pub fn plain(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let marks = CanonicalCombiningClassMapBorrowed::new();
    let lower = text.to_lowercase();
    let apart = DecomposingNormalizerBorrowed::new_nfd().normalize(&lower);
    apart.chars().filter(|char| marks.get_u8(*char) == 0).collect()
}

/// `Folder/Plan.md` → `Plan.md`.
pub fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `Folder/Sub/Plan.md` → `Folder/Sub`; nothing for one at the top.
pub fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// `Plan.md` → `md`, in lower case; nothing for `.hidden`.
pub fn extension(path: &str) -> String {
    match name(path).rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => extension.to_lowercase(),
        _ => String::new(),
    }
}

/// The name without its extension.
pub fn stem(path: &str) -> &str {
    match name(path).rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name(path),
    }
}

/// `text` without `ending`, whatever its case; None when it ends otherwise.
pub fn without<'a>(text: &'a str, ending: &str) -> Option<&'a str> {
    let at = text.len().checked_sub(ending.len())?;
    let (start, end) = (text.get(..at)?, text.get(at..)?);
    end.eq_ignore_ascii_case(ending).then_some(start)
}

/// A path without a note's `.md`; anything else whole.
pub fn without_md(path: &str) -> &str {
    without(path, ".md").unwrap_or(path)
}

/// Whether `path` is `folder` or in it. Nothing is the vault itself.
pub fn is_within(path: &str, folder: &str) -> bool {
    folder.is_empty()
        || path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// `a/./b/../c` → `a/c`; None when it climbs out of the vault.
pub fn standardized(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        match part {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// `path` as it is said from `folder`: `../Other/Plan`.
pub fn relative(path: &str, folder: &str) -> String {
    let to: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let from: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    let most = to.len().saturating_sub(1).min(from.len());
    let common = (0..most).take_while(|&at| to[at] == from[at]).count();
    let up = std::iter::repeat_n("..", from.len() - common);
    up.chain(to[common..].iter().copied()).collect::<Vec<_>>().join("/")
}

/// A name's place in a list, as the Finder sorts them: numbers by their
/// value, case and accents only between names otherwise the same.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Order {
    letters: Vec<u32>,
    accents: String,
    exact: String,
}

/// Signs in the order the Finder gives them, before digits and letters.
const SIGNS: &str = " _-,;:!?./'\"()[]{}@*\\&#%`^+<=>|~$";
const DIGITS: u32 = 1 << 8;
const LETTERS: u32 = 1 << 9;

impl Order {
    pub fn of(name: &str) -> Self {
        let mut letters = Vec::with_capacity(name.len());
        let plain = plain(name);
        let mut rest = plain.chars().peekable();
        while let Some(char) = rest.next() {
            if char.is_ascii_digit() {
                let mut digits = Vec::new();
                let mut next = Some(char);
                while let Some(digit) = next {
                    if digit != '0' || !digits.is_empty() {
                        digits.push(u32::from(digit));
                    }
                    next = rest.next_if(char::is_ascii_digit);
                }
                // More digits, once the zeros before them are gone, is more.
                letters.extend([DIGITS, u32::try_from(digits.len()).unwrap_or(u32::MAX)]);
                letters.extend(digits);
            } else if let Some(at) = SIGNS.find(char) {
                letters.push(at as u32 + 1);
            } else {
                match char {
                    'ı' => letters.push(LETTERS + u32::from('i')),
                    'ø' => letters.push(LETTERS + u32::from('o')),
                    'ł' => letters.push(LETTERS + u32::from('l')),
                    'đ' => letters.push(LETTERS + u32::from('d')),
                    'ß' => letters.extend([LETTERS + u32::from('s'); 2]),
                    'æ' => letters.extend(['a', 'e'].map(|one| LETTERS + u32::from(one))),
                    'œ' => letters.extend(['o', 'e'].map(|one| LETTERS + u32::from(one))),
                    other => letters.push(LETTERS + u32::from(other)),
                }
            }
        }
        Self { letters, accents: key(name), exact: name.to_owned() }
    }
}

/// Paths in the Finder's order.
pub fn sort_paths<T: AsRef<str>>(paths: &mut [T]) {
    paths.sort_by_cached_key(|path| Order::of(path.as_ref()));
}

/// The first `most` letters as a person counts them, never half of one.
pub(crate) fn cut(text: &str, most: usize) -> &str {
    use unicode_segmentation::UnicodeSegmentation;
    if text.len() <= most {
        return text;
    }
    text.grapheme_indices(true).nth(most).map_or(text, |(end, _)| &text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_the_same_however_its_accents_are_written() {
        assert_eq!(key("Cafe\u{301}.md"), key("café.MD"));
        assert_eq!(key("İstanbul"), key("i\u{307}stanbul"));
        assert_ne!(key("cafe"), key("café"));
        assert_eq!(plain("Café ÜST"), "cafe ust");
    }

    #[test]
    fn names_sort_as_the_finder_sorts_them() {
        let mut names =
            ["b", "Note 10", "a", "Note 2", "Ä", "B", "_x", "1", "A", "z", "Note 02", "ı", "j"];
        sort_paths(&mut names);
        assert_eq!(
            names,
            ["_x", "1", "A", "a", "Ä", "B", "b", "ı", "j", "Note 02", "Note 2", "Note 10", "z"]
        );
    }

    #[test]
    fn paths_come_apart() {
        assert_eq!((folder("a/b/c.md"), name("a/b/c.md"), stem("a/b/c.md")), ("a/b", "c.md", "c"));
        assert_eq!((extension("x/.hidden"), stem("x/.hidden")), (String::new(), ".hidden"));
        assert_eq!(extension("a.b/Plan"), "");
        assert_eq!(standardized("a/./b/../c//d").as_deref(), Some("a/c/d"));
        assert_eq!(standardized("a/../../x"), None);
        assert_eq!(relative("Work/Plan", "Home/Sub"), "../../Work/Plan");
        assert_eq!(relative("Work/Plan", "Work"), "Plan");
        assert!(is_within("Work/a", "Work") && !is_within("Workshop", "Work"));
        assert_eq!(without("çok.MD", ".md"), Some("çok"));
        assert_eq!(without("ç", ".md"), None);
        assert_eq!(cut("👩‍👩‍👧ab", 2), "👩‍👩‍👧a");
    }
}
