//! What an agent shows, as it may be drawn elsewhere: without its credentials,
//! and with nothing in it that can't be seen.
//!
//! What can't be seen is said, not left out: who allows a command from what a
//! card shows of it has to see that a mark turns its end around.

use std::borrow::Cow;
use std::fmt::Write as _;

use overterm_command_line::quote::is_control;
use overterm_masking::arguments::mask_arguments;
use overterm_masking::{MASK, names, scrub};

/// One line of an agent's words.
pub fn line(text: &str) -> String {
    lines(&[text.to_owned()], |_| false).concat()
}

/// Lines that belong together, as a command over several of them does: the
/// password may stand under its flag. `goes_on` says of each whether the next
/// one was broken off it, which can go through the middle of a token. As many
/// come back, but where a key had lines of its own.
pub fn lines(texts: &[String], goes_on: impl Fn(usize) -> bool) -> Vec<String> {
    if texts.is_empty() {
        return Vec::new();
    }
    let seen: Vec<Cow<str>> = texts.iter().map(|it| without_unseen(it)).collect();
    let mut words: Vec<Vec<String>> =
        seen.iter().map(|it| it.split(' ').map(str::to_owned).collect()).collect();
    mask_broken(&mut words, goes_on);
    mask_commands(&mut words);
    let text = words.iter().map(|it| it.join(" ")).collect::<Vec<_>>().join("\n");
    let masked = scrub(&names::mask_urls(&text)).into_owned();
    let masked: Vec<&str> = masked.split('\n').collect();
    if masked.len() != texts.len() {
        return masked.into_iter().map(str::to_owned).collect();
    }
    let as_it_was = |(at, masked): (usize, &str)| match masked == seen[at] {
        true => said(&texts[at]),
        false => masked.to_owned(),
    };
    masked.into_iter().enumerate().map(as_it_was).collect()
}

/// Whether `letter` is there and nobody sees it. What joins two letters of a
/// script or a picture (`👩‍💻`) is seen in them.
fn is_unseen(before: Option<char>, letter: char) -> bool {
    let joins = matches!(letter, '\u{200c}' | '\u{200d}' | '\u{fe0e}' | '\u{fe0f}');
    let is_blank = matches!(letter, '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}' | '\u{2800}');
    match joins {
        true => before.is_none_or(|it| it.is_ascii()),
        false => is_control(letter) || is_blank || ('\u{e0000}'..='\u{e0fff}').contains(&letter),
    }
}

/// Each letter of `text` with whether it is unseen.
fn letters(text: &str) -> impl Iterator<Item = (char, bool)> {
    let mut before = None;
    text.chars().map(move |letter| {
        let is_unseen = is_unseen(before.replace(letter), letter);
        (letter, is_unseen)
    })
}

/// For looking at: a mark of no width in a token would hide it.
fn without_unseen(text: &str) -> Cow<'_, str> {
    if text.is_ascii() && !text.contains(|it: char| it.is_ascii_control()) {
        return Cow::Borrowed(text);
    }
    let kept = letters(text).filter(|(letter, is_unseen)| !is_unseen || *letter == '\t');
    kept.map(|(letter, _)| if letter == '\t' { ' ' } else { letter }).collect()
}

/// For showing: `rm \u{202E}txt.a`.
fn said(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (letter, is_unseen) in letters(text) {
        match letter {
            '\t' => out.push(' '),
            _ if is_unseen => {
                let _ = write!(out, "\\u{{{:X}}}", u32::from(letter));
            }
            _ => out.push(letter),
        }
    }
    out
}

/// A token that the end of a row went through is one in neither half.
fn mask_broken(words: &mut [Vec<String>], goes_on: impl Fn(usize) -> bool) {
    for at in 0..words.len().saturating_sub(1) {
        if !goes_on(at) {
            continue;
        }
        let (above, below) = words.split_at_mut(at + 1);
        let (Some(above), Some(below)) = (above[at].last_mut(), below[0].first_mut()) else {
            continue;
        };
        let whole = format!("{above}{below}");
        let is_one = |it: &str| scrub(it) != *it;
        if is_one(&whole) && !(is_one(above) && is_one(below)) {
            // `TOKEN=` says what was there.
            let name = whole.split_once('=').map_or("", |(name, _)| &whole[..=name.len()]);
            *above = match above.starts_with(name) {
                true => format!("{name}{MASK}"),
                false => MASK.into(),
            };
            *below = MASK.into();
        }
    }
}

/// The passwords of commands, by the program and the flag before them.
fn mask_commands(words: &mut [Vec<String>]) {
    // A shell's words are those between the spaces, however many, and a backslash at
    // the end of a line is none of them: else one of these were the flag's password.
    let is_word = |line: &[String], at: usize| {
        let is_last = line[at + 1..].iter().all(String::is_empty);
        !line[at].is_empty() && !(line[at] == "\\" && is_last)
    };
    let places: Vec<(usize, usize)> = (0..words.len())
        .flat_map(|line| (0..words[line].len()).map(move |at| (line, at)))
        .filter(|(line, at)| is_word(&words[*line], *at))
        .collect();
    // A command in a sentence stands between two of these: "`mysql" is no program.
    let is_mark = |it: char| it == '`';
    let all: Vec<String> = places
        .iter()
        .map(|(line, at)| words[*line][*at].trim_matches(is_mark).to_owned())
        .collect();
    let mut masked = mask_arguments(&all);
    if masked.len() != all.len() {
        return;
    }
    let mut quote = None;
    let mut is_variable = false;
    for (at, word) in all.iter().enumerate() {
        // `--password 'two words'` is one value, and more words here.
        if let Some(open) = quote {
            masked[at] = MASK.into();
            if word.contains(open) {
                quote = None;
            }
            continue;
        }
        // Terraform's variables: what is secret their names don't always say.
        let value = match is_variable {
            true => Some((0, word.as_str())),
            false => ["-var=", "--var="]
                .iter()
                .find_map(|flag| Some((flag.len(), word.strip_prefix(flag)?))),
        };
        is_variable = word == "-var" || word == "--var";
        if let Some((flag, value)) = value
            && let Some(name) = value.find('=')
        {
            masked[at] = format!("{}{MASK}", &word[..=flag + name]);
        }
        if masked[at] != *word {
            quote = ['\'', '"'].into_iter().find(|it| word.matches(*it).count() % 2 == 1);
        }
    }
    for ((line, at), (bare, masked)) in places.into_iter().zip(all.iter().zip(masked)) {
        let word = &mut words[line][at];
        if *bare != masked {
            *word = word.replacen(bare, &masked, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(texts: &[&str]) -> Vec<String> {
        lines(&texts.iter().map(|it| it.to_string()).collect::<Vec<_>>(), |_| true)
    }

    #[test]
    fn a_commands_passwords_are_not_shown() {
        for (text, expected) in [
            ("npm run test:unit", "npm run test:unit"),
            ("mysql -u root -pmade-up-pw shop", "mysql -u root -p•••••• shop"),
            ("curl -u me:made-up-pw https://x.test", "curl -u me:•••••• https://x.test"),
            (
                "psql postgres://me:made-up-pw@db.test/shop",
                "psql postgres://me:••••••@db.test/shop",
            ),
            ("DB_PASSWORD=made-up-pw make", "DB_PASSWORD=•••••• make"),
            ("Yes, for `mysql -pmade-up-pw`", "Yes, for `mysql -p••••••`"),
            ("login --password 'made up pw' --now", "login --password •••••• •••••• •••••• --now"),
            (
                "terraform plan -var region=eu -var='pin=made-up' -out x",
                "terraform plan -var region=•••••• -var='pin=•••••• -out x",
            ),
        ] {
            assert_eq!(line(text), expected);
        }
    }

    #[test]
    fn a_password_under_its_flag_is_not_shown() {
        assert_eq!(
            shown(&["login --password \\", "  made-up-pw  --now"]),
            ["login --password \\", "  ••••••  --now"]
        );
        assert_eq!(line("login --password   made-up-pw"), "login --password   ••••••");
        assert_eq!(
            shown(&["login --password", "made-up-pw --now"]),
            ["login --password", "•••••• --now"]
        );
    }

    #[test]
    fn a_token_that_a_row_ended_in_is_not_shown() {
        let (above, below) =
            ("curl -H x-key: ghp_abcdefghij", "klmnopqrstuvwxyz0123 https://x.test");
        assert_eq!(shown(&[above, below]), ["curl -H x-key: ••••••", "•••••• https://x.test"]);
        // Where nothing says that one went on in the other, they are two words.
        let apart = lines(&["one two".into(), "three".into()], |_| false);
        assert_eq!(apart, ["one two", "three"]);
    }

    #[test]
    fn what_is_not_seen_is_said() {
        for (text, expected) in [
            ("rm \u{202e}txt.a", r"rm \u{202E}txt.a"),
            ("r\u{200b}m a", r"r\u{200B}m a"),
            ("a\u{200d}b", r"a\u{200D}b"),
            ("a\u{3164}b", r"a\u{3164}b"),
            ("a\tb\u{7}", r"a b\u{7}"),
            // Seen, each in its own way.
            (
                "👩\u{200d}💻 cafe\u{301} 保存 ışık ❤\u{fe0f}",
                "👩\u{200d}💻 cafe\u{301} 保存 ışık ❤\u{fe0f}",
            ),
            // It hides no token.
            ("ghp_abcdefghij\u{200b}klmnopqrstuvwxyz0123", "ghp_••••••"),
        ] {
            assert_eq!(line(text), expected, "{text:?}");
        }
    }
}
