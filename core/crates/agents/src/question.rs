//! A question that an agent holds its terminal open for, read off the screen.
//!
//! Claude Code, Codex and Gemini CLI ask in one shape: a sentence, then numbered
//! choices, one of them marked (`❯`, Codex's `›`, Gemini's `●` in its box).
//! opencode's dialog has no numbers, and pi asks nothing.
//!
//! An answer allows an agent what it asks for, so nothing is guessed: the choices
//! are read whole, from 1 on, one of them marked, a question before them, and
//! nothing but the agent's own hints after them. Of anything less than that is said
//! that something is asked ([`Asks::Unclear`]), and the person looks in the pane.
//! How a choice is taken, [`crate::answer`] says.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use overterm_terraform::command;

use crate::screen::{Row, Screen, is_wide};
use crate::shown;

/// What an agent waits with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asks {
    Nothing,
    /// Choices stand there, or a dialog that takes keys, and what they are for isn't
    /// certain.
    Unclear,
    /// opencode's permission, in its words. No key is known that answers it.
    Permission(String),
    Question(Question),
}

impl Asks {
    /// What the tab's mark says of an agent that gives no sign itself. A question
    /// that nobody can refuse is no such: it may be an answer with a list in it.
    pub fn says(&self) -> Option<&str> {
        match self {
            Self::Permission(said) => Some(said),
            Self::Question(question) if question.is_approval() => Some(&question.text),
            _ => None,
        }
    }

    /// Whether what is typed goes to the agent as words. A dialog drops them, and
    /// the Return after them takes the choice that it has marked.
    pub fn takes_words(&self) -> bool {
        *self == Self::Nothing
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// `Do you want to make this edit?`
    pub text: String,
    /// Numbered from 1, in this order. Two at least.
    pub choices: Vec<Choice>,
    /// What it is about: the command or the change, all that is on the screen of
    /// it, a line a row, and the free ones in it. A card that has no room for all of
    /// them says how many more there are.
    pub about: Vec<String>,
    /// Where that begins isn't on the screen: more may stand above it.
    pub begins_above: bool,
    /// Something of it isn't shown as it stands on the screen: a password, or a
    /// letter that nobody would see.
    pub is_masked: bool,
    /// The write that saying yes would allow Terraform: `terraform apply`. Nobody
    /// answers such a one from anywhere but its pane.
    pub terraform: Option<String>,
    /// Of what is on the screen, passwords and all: two commands that are shown
    /// alike may not be the same.
    identity: u64,
    /// It takes a choice at its digit, the marked one too (Gemini CLI). With ten and
    /// more it waits a second for another digit, and takes it then.
    takes_digits: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub number: u8,
    pub label: String,
    /// The one that Return would take.
    pub is_marked: bool,
}

impl Choice {
    fn is_no(&self) -> bool {
        self.label.split(|it: char| !it.is_alphanumeric()).next().is_some_and(is_no)
    }
}

fn is_no(word: &str) -> bool {
    word.eq_ignore_ascii_case("no")
}

impl Question {
    pub fn marked(&self) -> &Choice {
        self.choices.iter().find(|it| it.is_marked).unwrap_or(&self.choices[0])
    }

    /// The one that says no: the last, where several do.
    pub fn deny(&self) -> Option<&Choice> {
        self.choices.iter().rfind(|it| it.is_no())
    }

    /// Yes, and it won't ask for the like again. Neither yes nor no, so it is found
    /// by its words and never by its place.
    pub fn always(&self) -> Option<&Choice> {
        const WORDS: [&str; 3] = ["don't ask again", "dont ask again", "for all future sessions"];
        self.choices.iter().find(|choice| {
            let label = choice.label.to_lowercase().replace('’', "'");
            !choice.is_no() && WORDS.iter().any(|it| label.contains(it))
        })
    }

    /// The one that allows this, once, and nothing else, by the words that agents have
    /// for it. For who can't look at the pane: of a yes in other words nobody knows
    /// how far it goes.
    pub fn allow_once(&self) -> Option<&Choice> {
        const WORDS: [&str; 5] =
            ["yes", "yes, proceed", "yes, allow once", "yes, just this once", "allow once"];
        self.certain_no()?;
        self.only(|words| WORDS.contains(&words))
    }

    /// The one that is a no and can be nothing else. `No tests` may be an answer like
    /// any other, and of two nobody knows which is meant.
    pub fn certain_no(&self) -> Option<&Choice> {
        self.only(|words| words == "no" || words.starts_with("no, "))
    }

    /// The one choice whose words `is_it` takes, without the key after them: `(esc)`.
    fn only(&self, is_it: impl Fn(&str) -> bool) -> Option<&Choice> {
        const KEYS: [&str; 5] = ["(y)", "(n)", "(esc)", "(enter)", "(return)"];
        let mut found = self.choices.iter().filter(|choice| {
            let label = choice.label.trim().to_lowercase();
            let bare = KEYS.iter().find_map(|key| label.strip_suffix(key));
            is_it(bare.unwrap_or(&label).trim_end())
        });
        found.next().filter(|_| found.next().is_none())
    }

    pub fn is_approval(&self) -> bool {
        self.deny().is_some()
    }

    /// Whether the choice may be taken by somebody who had so many lines of
    /// [`about`](Self::about) before him: nobody allows what he wasn't shown. A no may
    /// always be said. Anything else may be a yes, and takes all of the lines and where
    /// they begin. What Terraform is asked to write is answered in its pane alone.
    pub fn may_take(&self, number: u8, lines_shown: usize) -> bool {
        let Some(choice) = self.choices.iter().find(|it| it.number == number) else {
            return false;
        };
        let is_all_shown = !self.begins_above && lines_shown >= self.about.len();
        self.terraform.is_none() && (choice.is_no() || is_all_shown)
    }

    /// Whether `other` asks the same about the same, whichever choice is marked.
    pub fn is(&self, other: &Self) -> bool {
        self.identity == other.identity
    }

    pub(crate) fn takes_digits(&self) -> bool {
        self.takes_digits
    }

    /// For a card, after the tab's name: `wants to make this edit`.
    pub fn summary(&self) -> String {
        let asked = self.text.strip_suffix('?').unwrap_or(&self.text);
        for (before, instead) in [
            ("Do you want to ", "wants to "),
            ("Would you like to ", "wants to "),
            ("Allow execution of ", "wants to run "),
        ] {
            if let Some(rest) = asked.strip_prefix(before) {
                return format!("{instead}{rest}");
            }
        }
        asked.to_owned()
    }
}

/// So far up from the end a list is looked for, if it isn't at the end.
pub(crate) const NEAR: usize = 40;
/// So many rows may stand between a question and its choices, and so many where
/// they are what a dialog is about.
const BETWEEN: usize = 8;
const COMMAND: usize = 100;
/// A choice or a question of more rows is none.
const ROWS_OF_ONE: usize = 6;
/// So many rows Gemini CLI has under its box: its files, its folder, its model.
const UNDER_A_BOX: usize = 4;

pub(crate) fn read(screen: &Screen) -> Asks {
    if let Some(question) = question(screen) {
        return Asks::Question(question);
    }
    if let Some(said) = permission(screen) {
        return Asks::Permission(said);
    }
    match has_choices(screen) || has_keys(screen) || is_terraforms(screen) {
        true => Asks::Unclear,
        false => Asks::Nothing,
    }
}

/// Whether Terraform itself waits on the last row, for a yes or for a variable.
fn is_terraforms(screen: &Screen) -> bool {
    let last = screen.rows.iter().rfind(|it| !it.is_blank());
    last.is_some_and(|it| it.text.starts_with("Enter a value:"))
}

/// Whether choices stand near the end, whatever is before, between and after them:
/// a marked one, and a neighbour of its that isn't. One alone is somebody's `1. do
/// it` at an agent's own `❯`.
fn has_choices(screen: &Screen) -> bool {
    let near = &screen.rows[screen.rows.len().saturating_sub(NEAR)..];
    let choices = near.iter().enumerate();
    let choices: Vec<_> = choices.filter_map(|(at, it)| Some((at, Numbered::of(it)?))).collect();
    choices.iter().any(|(marked, it)| {
        let is_beside = |(at, other): &(usize, Numbered)| {
            let is_before = at < marked && other.number + 1 == it.number;
            let is_after = at > marked && other.number == it.number + 1;
            other.mark.is_none() && (is_before || is_after) && at.abs_diff(*marked) <= BETWEEN
        };
        it.mark.is_some_and(|it| it != '*') && choices.iter().any(is_beside)
    })
}

/// Whether the last rows say which keys a dialog takes: a list without numbers is
/// known by nothing else.
fn has_keys(screen: &Screen) -> bool {
    let last = screen.rows.iter().rev().filter(|it| !it.is_blank() && !it.is_line()).take(3);
    last.filter(|it| is_hint(&it.text)).any(|it| {
        let text = it.text.to_lowercase();
        text.contains("enter to ") || text.contains("esc to cancel")
    })
}

fn question(screen: &Screen) -> Option<Question> {
    let list = List::last(screen)?;
    if !is_newest(screen, &list) {
        return None;
    }
    let asked = asked(screen, &list)?;
    let (about, begins_above) = about(screen, &asked, &list);
    let mut identity = DefaultHasher::new();
    let first = about.first().copied().unwrap_or(asked.start).min(asked.start);
    for row in &screen.rows[first..list.rows.end] {
        // Without the mark, which goes up and down and changes nothing.
        match Numbered::of(row) {
            Some(it) => (it.number, it.label).hash(&mut identity),
            None => row.text.hash(&mut identity),
        }
    }
    let raw: Vec<String> = about.iter().map(|at| screen.rows[*at].text.clone()).collect();
    let goes_on =
        |at: usize| about.get(at + 1) == Some(&(about[at] + 1)) && screen.goes_on(about[at]);
    let text = screen.joined(asked.start, asked.end - 1);
    let (shown_text, about) = (shown::line(&text), shown::lines(&raw, goes_on));
    Some(Question {
        is_masked: shown_text != text || about != raw,
        text: shown_text,
        choices: list.choices,
        terraform: terraform(&raw),
        about,
        begins_above,
        identity: identity.finish(),
        takes_digits: list.mark == '●',
    })
}

/// `❯ 2. Yes, and don't ask again`.
struct Numbered<'a> {
    mark: Option<char>,
    number: u8,
    label: &'a str,
    /// The column of its number.
    column: usize,
}

impl<'a> Numbered<'a> {
    fn of(row: &'a Row) -> Option<Self> {
        // `>` is Claude Code's on a console without the letters for `❯`.
        const MARKS: [char; 5] = ['❯', '›', '●', '>', '*'];
        let mark = row.text.chars().next().filter(|it| MARKS.contains(it));
        let rest = row.text[mark.map_or(0, char::len_utf8)..].trim_start();
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let number = rest[..digits].parse().ok().filter(|_| digits <= 2)?;
        let label = rest[digits..].strip_prefix(['.', ')'])?;
        let is_apart = label.starts_with(char::is_whitespace);
        let label = label.trim_start();
        // A mark takes one column, and what is between it and the number are spaces.
        let column = row.start + row.text[..row.text.len() - rest.len()].chars().count();
        (is_apart && !label.is_empty()).then_some(Self { mark, number, label, column })
    }
}

/// The last list on a screen, whole and with one choice marked.
struct List {
    rows: Range<usize>,
    choices: Vec<Choice>,
    /// Of the marked one.
    mark: char,
}

impl List {
    fn last(screen: &Screen) -> Option<Self> {
        let rows = &screen.rows;
        let mut at = rows.iter().rposition(|it| Numbered::of(it).is_some())?;
        let mut choice = Numbered::of(&rows[at])?;
        if choice.number < 2 {
            return None;
        }
        let goes_on = |choice: &Numbered, row: usize| {
            screen.goes_on(row) && rows[row + 1].start > choice.column
        };
        let mut end = at + 1;
        while end - at < ROWS_OF_ONE && goes_on(&choice, end - 1) {
            end += 1;
        }
        let (mut below, mut choices, mut marks) = (end, Vec::new(), Vec::new());
        loop {
            // The label as it is on its row, and the rows that it went on in.
            let label = screen.joined(at, below - 1);
            let label = &label[rows[at].text.len() - choice.label.len()..];
            choices.push(Choice {
                number: choice.number,
                label: shown::line(label),
                is_marked: choice.mark.is_some(),
            });
            marks.extend(choice.mark);
            if choice.number == 1 {
                choices.reverse();
                // No mark: an answer that ends in a list. More: Markdown's own.
                let [mark] = marks[..] else { return None };
                return Some(Self { rows: at..end, choices, mark });
            }
            below = at;
            let above = (below.saturating_sub(ROWS_OF_ONE)..below)
                .rev()
                .find_map(|row| Some((row, Numbered::of(&rows[row])?)));
            let (row, before) = above.filter(|(_, it)| it.number + 1 == choice.number)?;
            // A row between them that is no part of the choice: what it is for
            // nobody knows, and what a number does there neither.
            if !(row..below - 1).all(|it| goes_on(&before, it)) {
                return None;
            }
            (at, choice) = (row, before);
        }
    }
}

/// Whether nothing came after the choices: only what the agent says of its keys,
/// and what stands under its box.
fn is_newest(screen: &Screen, list: &List) -> bool {
    let is_boxed = screen.rows[list.rows.start].boxes > 0;
    let after = screen.rows[list.rows.end..].iter().filter(|it| !it.is_blank() && !it.is_line());
    let others: Vec<&Row> = after.filter(|it| !is_hint(&it.text)).collect();
    others.is_empty()
        || is_boxed
            && others.len() <= UNDER_A_BOX
            && others.iter().all(|it| it.boxes == 0 && !is_told(&it.text) && !is_typed(&it.text))
}

/// `Esc to cancel · Tab to amend`, `Press enter to confirm or esc to cancel`: a
/// row that begins with keys and what they are for.
pub(crate) fn is_hint(text: &str) -> bool {
    const KEYS: [&str; 20] = [
        "alt",
        "arrow",
        "arrows",
        "backspace",
        "cmd",
        "control",
        "ctrl",
        "enter",
        "esc",
        "escape",
        "key",
        "keys",
        "option",
        "or",
        "press",
        "return",
        "shift",
        "space",
        "tab",
        "use",
    ];
    let Some((keys, _)) = text.split_once(" to ") else { return false };
    let is_key = |word: &str| {
        let is_arrow = word.chars().all(|it| "↑↓←→⏎↵⇧⌃⌥⌘".contains(it));
        let is_letter = word.len() == 1 && word.bytes().all(|it| it.is_ascii_lowercase());
        is_arrow || is_letter || KEYS.contains(&word.to_lowercase().as_str())
    };
    let words = keys.split([' ', '/', '+', '-', ',', '(', '[']).filter(|it| !it.is_empty());
    let words: Vec<&str> = words.collect();
    (1..=6).contains(&words.len()) && words.iter().all(|it| is_key(it))
}

/// Whether an agent tells here what it said or did.
fn is_told(text: &str) -> bool {
    text.starts_with(['⏺', '•', '●', '✦', '✓', '✔', '✗', '✳', '⎿', '└'])
}

/// Whether an agent or a shell waits here for something to be typed.
fn is_typed(text: &str) -> bool {
    text.starts_with(['>', '❯', '›', '$', '%', '#'])
}

/// The rows of the question that the choices from row `list` on are for.
fn asked(screen: &Screen, list: &List) -> Option<Range<usize>> {
    let from_codex = list.mark == '›';
    from_codex.then(|| codex(screen, list)).flatten().or_else(|| nearest(screen, list))
}

/// Codex's: `Would you like to run the following command?`, why, `$ make test`.
/// Why is a question itself more often than not, and the command may be long and
/// say anything: it is the first of these that nothing was told after.
fn codex(screen: &Screen, list: &List) -> Option<Range<usize>> {
    const TITLES: [&str; 5] = [
        "Do you want to approve network access to",
        "Would you like to grant these permissions?",
        "Would you like to make the following edits?",
        "Would you like to run the following command?",
        "Would you like to send input to",
    ];
    let above = (0..list.rows.start).rev().take(COMMAND);
    let above = above.take_while(|it| !is_told(&screen.rows[*it].text));
    let titles = above.filter_map(|start| {
        let end = screen.last_of(start) + 1;
        let text = screen.joined(start, end - 1);
        let is_title = text.ends_with('?') && TITLES.iter().any(|it| text.starts_with(it));
        is_title.then_some(start..end)
    });
    titles.last()
}

/// The one right above the choices; or, with something between, the next one up.
fn nearest(screen: &Screen, list: &List) -> Option<Range<usize>> {
    const KNOWN: [&str; 4] = ["Allow ", "Approve ", "Do you want ", "Would you like "];
    let rows = &screen.rows;
    let ends = (1..=list.rows.start).rev().take(BETWEEN);
    let ends = ends.filter(|it| !rows[*it - 1].is_blank() && !rows[*it - 1].is_line());
    ends.filter(|it| rows[*it - 1].text.ends_with('?')).find_map(|end| {
        let start = (0..end).rev().take(ROWS_OF_ONE).find(|it| *it == 0 || !screen.goes_on(it - 1));
        let start = start?;
        let text = screen.joined(start, end - 1);
        // It may have begun above the screen: `a-long-name.ts?`. A script without
        // spaces doesn't show it.
        let is_rest = text.starts_with(char::is_lowercase)
            || !text.contains(' ') && !text.starts_with(is_wide);
        let is_whole = start > 0 || !is_rest || KNOWN.iter().any(|it| text.starts_with(it));
        is_whole.then_some(start..end)
    })
}

/// The rows that say what the question is about, and whether they begin further up
/// than the screen does.
fn about(screen: &Screen, asked: &Range<usize>, list: &List) -> (Vec<usize>, bool) {
    let rows = &screen.rows;
    let between = asked.end..list.rows.start;
    // Codex says why, and then the command.
    let command = between.clone().find(|it| rows[*it].text.starts_with("$ "));
    let is_free = |it: &usize| rows[*it].is_blank() && command.is_none_or(|first| *it < first);
    let between: Vec<usize> = between.filter(|it| !is_free(it)).collect();
    if between.iter().any(|it| !rows[*it].is_blank()) {
        return (trimmed(screen, between), false);
    }
    if list.mark == '›' {
        // All of it is in the question.
        return (Vec::new(), false);
    }
    let Some(top) = top(screen, asked.start) else {
        // The rows up to a free one, and nobody knows what is above that.
        let above = (0..asked.start).rev().skip_while(|it| rows[*it].is_blank());
        let mut above: Vec<usize> = above.take_while(|it| !rows[*it].is_blank()).collect();
        above.reverse();
        return (trimmed(screen, above), true);
    };
    let mut inside = trimmed(screen, (top..asked.start).collect());
    // `Bash command`, and a free row: what the dialog is called.
    if inside.len() > 2 && rows[inside[1]].is_blank() {
        inside.remove(0);
    }
    (trimmed(screen, inside), false)
}

/// Without the lines that are only drawn, and the free rows at both ends.
fn trimmed(screen: &Screen, mut rows: Vec<usize>) -> Vec<usize> {
    rows.retain(|it| !screen.rows[*it].is_line());
    let is_free = |it: &usize| screen.rows[*it].is_blank();
    let end = rows.iter().rposition(|it| !is_free(it)).map_or(0, |last| last + 1);
    rows.truncate(end);
    let start = rows.iter().take_while(|it| is_free(it)).count();
    rows.split_off(start)
}

/// The first row of the dialog that the question on row `asked` is in: under its
/// box's edge, or under the line that Claude Code draws across the pane. A command
/// may have free rows in it, and what is above them belongs to it too.
fn top(screen: &Screen, asked: usize) -> Option<usize> {
    let rows = &screen.rows;
    let above = (0..asked).rev().take(COMMAND);
    if rows[asked].boxes > 0 {
        let top = above.take_while(|it| rows[*it].boxes > 0).last().unwrap_or(asked);
        // The box goes on above the screen: how it begins isn't there.
        return (top > 0).then_some(top);
    }
    for row in above {
        let is_across = rows[row].is_line()
            && rows[row].start == 0
            && rows[row].end + 2 >= screen.columns
            && rows[row].text.starts_with(['─', '━', '═']);
        if is_across {
            return Some(row + 1);
        }
        if is_told(&rows[row].text) {
            return None;
        }
    }
    None
}

/// The first write that the command in `rows` would have Terraform do. A long one
/// went on in the next rows, between two words or in the middle of one.
fn terraform(rows: &[String]) -> Option<String> {
    const JOINED: usize = 4;
    let is_named = |it: &String| command::TOOLS.iter().any(|tool| it.contains(tool));
    let plain = |row: &String| {
        let row = row.strip_prefix("$ ").unwrap_or(row);
        row.strip_suffix('\\').unwrap_or(row).trim().to_owned()
    };
    if !is_named(&rows.concat()) {
        return None;
    }
    let rows: Vec<String> = rows.iter().map(plain).collect();
    let write = |line: &str| {
        let write = command::commands(line).into_iter().find(command::Command::is_write);
        write.map(|it| it.said())
    };
    (0..rows.len()).find_map(|first| {
        (1..=JOINED.min(rows.len() - first)).find_map(|count| {
            let part = &rows[first..first + count];
            write(&part.join(" ")).or_else(|| write(&part.concat()))
        })
    })
}

/// opencode's `△ Permission required`, while its buttons are under it.
fn permission(screen: &Screen) -> Option<String> {
    let rows = &screen.rows;
    let first = rows.iter().rposition(|it| it.text.contains("Permission required"))?;
    let below = &rows[first..];
    let button = |label| below.iter().rposition(|it: &Row| it.text.contains(label));
    let last = button("Allow once")?.max(button("Reject")?);
    let after = below[last + 1..].iter().filter(|it| !it.is_blank() && !it.is_line()).count();
    if after > UNDER_A_BOX {
        return None;
    }
    let command = below.iter().find(|it| it.text.starts_with("$ "));
    let command = command.map(|it| format!(" — {}", shown::line(&it.text))).unwrap_or_default();
    Some(format!("Permission required{command}"))
}
