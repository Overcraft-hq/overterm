//! What a process was started with, as `KERN_PROCARGS2` gives it: how many
//! words there are; the program's file, with NULs up to a multiple of eight;
//! the words; the environment; an empty entry; and what launchd added.

use std::ops::Range;

use crate::command::{LONGEST, RawArguments};
use crate::origin::Markers;
use crate::system::{Arguments, Wants};
use crate::terraform::selects;

pub fn read(bytes: &[u8], wants: Wants) -> Option<Arguments> {
    let layout = Layout::of(bytes)?;
    let words = || {
        let word = |range: &Range<usize>| String::from_utf8_lossy(&bytes[range.clone()]).into();
        RawArguments::new(layout.words.iter().map(word).collect())
            .cut(layout.is_cut)
            .title(layout.is_title)
    };
    Some(Arguments {
        command: wants.command.then(words),
        markers: wants.markers.then(|| Markers::read(&bytes[layout.environment..])),
        terraform: wants.terraform.then(|| selects(&bytes[layout.environment..])).flatten(),
    })
}

/// Where the parts lie. None of them is a text yet.
struct Layout {
    words: Vec<Range<usize>>,
    is_cut: bool,
    is_title: bool,
    /// Where the environment begins.
    environment: usize,
}

impl Layout {
    fn of(bytes: &[u8]) -> Option<Self> {
        let count = i32::from_ne_bytes(*bytes.first_chunk()?);
        let count = usize::try_from(count).ok().filter(|count| *count <= bytes.len())?;
        let file = 4..end(bytes, 4)?;
        // The words begin at the next multiple of eight. Going over every NUL
        // instead would eat an empty first word, and take the environment's
        // first entry for a word.
        let padded = 4 + (file.len() + 1).next_multiple_of(8);
        let is_padding = bytes.get(file.end..padded).is_some_and(|all| all.iter().all(is_nul));
        let mut at = if is_padding { padded } else { past_nuls(bytes, file.end) };

        let is_title = count > 1 && is_title(bytes, at, count, &bytes[file]);
        let longest = bytes.len().min(at + LONGEST);
        let mut layout = Self { words: Vec::new(), is_cut: false, is_title, environment: 0 };
        for _ in 0..if is_title { 1 } else { count } {
            if at >= bytes.len() {
                break;
            }
            let end = end(bytes, at).unwrap_or(bytes.len());
            // One that ends beyond is left out whole.
            if end >= longest {
                layout.is_cut = true;
            } else if !layout.is_cut {
                layout.words.push(at..end);
            }
            at = end + 1;
        }
        // A title shorter than the words it replaced leaves NULs.
        layout.environment = past_nuls(bytes, at.min(bytes.len()));
        Some(layout)
    }
}

/// Whether the first word is a title that the program wrote over its words,
/// with NULs to their end: then what the count takes for the next words is
/// nothing and entries of the environment. A first word that names the
/// program's file is none, nor is one with another real word after it.
fn is_title(bytes: &[u8], at: usize, count: usize, file: &[u8]) -> bool {
    let Some(first) = bytes.get(at..) else { return false };
    let mut words = first.split(|byte| *byte == 0);
    if words.next().is_none_or(|word| names(word, file)) {
        return false;
    }
    words.take(count - 1).all(|word| word.is_empty() || is_entry(word))
}

/// `node` and `/usr/local/bin/node` name `/usr/local/bin/node`, and `-zsh`
/// names `/bin/zsh`.
fn names(word: &[u8], file: &[u8]) -> bool {
    let name = |path: &[u8]| path.rsplit(|byte| *byte == b'/').next().unwrap_or(&[]).to_vec();
    let program = name(file);
    program.is_empty() || name(word) == program || word.strip_prefix(b"-") == Some(&program)
}

/// `NAME=value`.
fn is_entry(word: &[u8]) -> bool {
    let name = word.split(|byte| *byte == b'=').next().unwrap_or(word);
    name.len() < word.len()
        && name.first().is_some_and(|first| *first != b'-')
        && !name.iter().any(|byte| b"/ \t\n\r".contains(byte))
}

fn is_nul(byte: &u8) -> bool {
    *byte == 0
}

fn end(bytes: &[u8], from: usize) -> Option<usize> {
    Some(from + bytes.get(from..)?.iter().position(is_nul)?)
}

fn past_nuls(bytes: &[u8], from: usize) -> usize {
    let rest = &bytes[from..];
    from + rest.iter().position(|byte| !is_nul(byte)).unwrap_or(rest.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::made::Bullets;

    /// As the kernel lays it out. `title`: written over the words.
    fn made(file: &str, words: &[&str], environment: &[&str], title: Option<&str>) -> Vec<u8> {
        let mut bytes = (words.len() as i32).to_ne_bytes().to_vec();
        let nul = |text: &str| [text.as_bytes(), &[0]].concat();
        bytes.extend(nul(file));
        while !(bytes.len() - 4).is_multiple_of(8) {
            bytes.push(0);
        }
        let mut area: Vec<u8> = words.iter().flat_map(|word| nul(word)).collect();
        if let Some(title) = title {
            let mut written = title.as_bytes()[..title.len().min(area.len() - 1)].to_vec();
            written.resize(area.len(), 0);
            area = written;
        }
        bytes.extend(area);
        bytes.extend(environment.iter().flat_map(|entry| nul(entry)));
        bytes.extend(b"\0ptr_munge=\0");
        bytes
    }

    fn line(bytes: &[u8]) -> (String, Markers) {
        let read = read(bytes, Wants { command: true, markers: true, ..Wants::default() }).unwrap();
        let command = Command::masked(read.command.unwrap(), None, &Bullets);
        (command.text().to_owned(), read.markers.unwrap())
    }

    const NODE: &str = "/usr/local/bin/node";
    const TAGS: [&str; 3] = ["PATH=/bin", "OVERTERM_TAB_ID=pane-1", "OVERTERM_MCP_TOKEN=s3cret"];

    #[test]
    fn words_and_marks_are_told_apart() {
        let bytes = made(NODE, &["node", "", "server.js"], &TAGS, None);
        let (text, markers) = line(&bytes);
        assert_eq!(text, "node  server.js");
        assert_eq!(markers, Markers { tab: Some("pane-1".into()), ..Markers::default() });
        // Its first word is empty: the environment isn't taken for words.
        let (text, markers) = line(&made(NODE, &["", "x"], &TAGS, None));
        assert_eq!((text.as_str(), markers.tab.as_deref()), (" x", Some("pane-1")));
        for bytes in [&b""[..], b"\x01\0\0", b"\xff\xff\xff\xff/bin/x\0", b"\x01\0\0\0/bin/x"] {
            assert!(
                read(bytes, Wants { command: true, markers: true, ..Wants::default() }).is_none(),
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn a_title_isnt_taken_for_words() {
        let words = ["node", "server.js", "--port", "3000"];
        let title = |title| {
            let read = read(&made(NODE, &words, &TAGS, Some(title)), Wants::default()).unwrap();
            assert!(read.command.is_none() && read.markers.is_none());
            Layout::of(&made(NODE, &words, &TAGS, Some(title))).unwrap()
        };
        let layout = title("acme-server");
        assert!(layout.is_title && layout.words.len() == 1);
        let bytes = made(NODE, &words, &TAGS, Some("acme-server: ready to serve you all"));
        let (text, markers) = line(&bytes);
        assert!(text.starts_with("acme-server: ready"), "{text}");
        assert_eq!(markers.tab.as_deref(), Some("pane-1"));
        // One that still has its words has none.
        assert!(!Layout::of(&made(NODE, &words, &TAGS, None)).unwrap().is_title);
        assert!(!Layout::of(&made("/bin/zsh", &["-zsh", ""], &TAGS, None)).unwrap().is_title);
    }

    #[test]
    fn a_very_long_line_is_cut_between_two_words() {
        let long = "x".repeat(LONGEST - 20);
        let bytes = made(NODE, &["node", &long, "--password=abc", "last"], &TAGS, None);
        let (text, markers) = line(&bytes);
        assert!(text.ends_with("x …cut"), "{}", &text[text.len() - 30..]);
        assert_eq!(markers.tab.as_deref(), Some("pane-1"));
    }
}
