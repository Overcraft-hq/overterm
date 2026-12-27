use std::borrow::Cow;

use crate::scrub;

/// What stands for an escape sequence while the text is looked at: characters
/// nothing is written with, and no letters, so that a word begins after one.
const FIRST: u32 = 0x10_0000;
const MANY: usize = 0xFFFE;

/// What a program printed, with its styles' escape sequences, and every
/// credential in it masked that can be told for one. One in a colour of its own
/// is found, and one that has some in the middle; the sequences stay.
pub fn scrub_printed(text: &str) -> Cow<'_, str> {
    const BEGINS: &str = "\x1b[";
    if !text.contains(BEGINS) {
        return scrub(text);
    }
    let (mut plain, mut sequences) = (String::with_capacity(text.len()), Vec::new());
    let mut rest = text;
    while let Some(at) = rest.find(BEGINS) {
        plain.push_str(&own(&rest[..at]));
        let sequence = &rest[at..];
        let end = sequence[BEGINS.len()..].find(|it| ('@'..='~').contains(&it));
        // Its last is a letter or a sign: one byte.
        let length = end.map_or(sequence.len(), |it| BEGINS.len() + it + 1);
        plain.extend(char::from_u32(FIRST + (sequences.len() % MANY) as u32));
        sequences.push(&sequence[..length]);
        rest = &sequence[length..];
    }
    plain.push_str(&own(rest));
    let mut out = String::with_capacity(text.len());
    let mut next = 0;
    for character in scrub(&plain).chars() {
        let Some(place) = u32::from(character).checked_sub(FIRST) else {
            out.push(character);
            continue;
        };
        // Those before it that went with what was masked, too.
        let place = next + (place as usize + MANY - next % MANY) % MANY;
        out.extend(sequences.iter().take(place + 1).skip(next).copied());
        next = place + 1;
    }
    out.extend(sequences.iter().skip(next).copied());
    out.into()
}

/// The text without the characters that stand for something here.
fn own(text: &str) -> Cow<'_, str> {
    let is_ours = |it: char| u32::from(it) >= FIRST;
    if text.contains(is_ours) { text.replace(is_ours, "\u{fffd}").into() } else { text.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MASK;

    #[test]
    fn what_has_no_secret_stays_as_it_is() {
        for text in [
            "plain",
            "\x1b[32m~/work\x1b[0m $ make\n\x1b[1;31mfailed\x1b[0m: 2\n",
            "\x1b]8;;https://example.com/a\x1b\\here\x1b]8;;\x1b\\ and \x1b]2;title\x07there",
            "commit \x1b[33m5a57463c2f1be7d0a1b2c3d4e5f60718293a4b5c\x1b[m\nöğle ☕\n",
            "an end in the middle \x1b[3",
            "\x1b",
            "\x1b(Bİ\x1bİ",
        ] {
            assert_eq!(scrub_printed(text), text);
        }
    }

    /// The end of a sequence is a letter: the word would begin with it.
    #[test]
    fn a_secret_in_a_colour_is_found() {
        let printed = "a \x1b[32mAKIAIOSFODNN7EXAMPLE\x1b[0m b";
        assert_eq!(scrub(printed), printed);
        assert_eq!(scrub_printed(printed), format!("a \x1b[32m{MASK}\x1b[0m b"));
    }

    #[test]
    fn a_secret_with_colours_in_it_goes_and_they_stay() {
        let printed = "password=\x1b[1mhun\x1b[31mter2x\x1b[0m done \x1b[2mok\x1b[0m";
        let masked = scrub_printed(printed);
        assert!(!masked.contains("hun") && !masked.contains("ter2x"), "{masked:?}");
        for sequence in ["\x1b[1m", "\x1b[31m", "\x1b[2mok\x1b[0m"] {
            assert!(masked.contains(sequence), "{sequence:?} in {masked:?}");
        }
        assert_eq!(masked.matches('\x1b').count(), 5);
    }

    #[test]
    fn more_sequences_than_there_are_characters_for() {
        let text = "\x1b[1mx\x1b[0m ".repeat(MANY);
        assert_eq!(scrub_printed(&text), text);
    }
}
