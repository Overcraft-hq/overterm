//! One file's diff as the pane shows it, and what of it can be staged, taken
//! back or thrown away: Swift's `DiffModel.FileDiff`, `DiffHunk` and its line
//! picking. Made off the interface's thread; the drawing only reads it.

use std::collections::{BTreeMap, BTreeSet};

use overterm_git::diff::{self, Kind, Line};
use overterm_git::diff_patch::{self, Direction};

/// So many lines of one file are shown: a list that draws only what is in
/// sight takes them all, a file's whole rewrite is cut.
pub const LINES: usize = 20_000;
/// So many letters of a line are drawn; its patch keeps them all.
pub const LETTERS: usize = 400;

/// Which side of the index a hunk is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Staged,
    Unstaged,
}

/// What a hunk's or picked lines' button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Stage,
    Unstage,
    Discard,
}

impl Action {
    /// `git apply`, the patch on its input: Stage puts it in the index,
    /// Unstage takes a staged one back out, Discard takes an unstaged one out
    /// of the file.
    pub fn arguments(self) -> &'static [&'static str] {
        match self {
            Action::Stage => &["apply", "--cached", "--whitespace=nowarn", "-"],
            Action::Unstage => &["apply", "--cached", "--reverse", "--whitespace=nowarn", "-"],
            Action::Discard => &["apply", "--reverse", "--whitespace=nowarn", "-"],
        }
    }
}

/// One hunk of an uncommitted file: a patch of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub side: Side,
    /// The file's header and this hunk.
    pub patch: String,
    /// Not for an untracked file's: its Discard moves the file to the Trash.
    pub discardable: bool,
}

impl Hunk {
    /// Whether `action` is one of this hunk's.
    pub fn takes(&self, action: Action) -> bool {
        match action {
            Action::Stage => self.side == Side::Unstaged,
            Action::Unstage => self.side == Side::Staged,
            Action::Discard => self.side == Side::Unstaged && self.discardable,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    /// The hunks and their lines; of what comes before them only `\ No
    /// newline at end of file`.
    pub lines: Vec<Line>,
    pub is_cut: bool,
    /// Each hunk's patch by its `@@` line's id. None against a base: a
    /// branch's diff is only read.
    pub hunks: BTreeMap<usize, Hunk>,
    /// Staged and not staged both: the first line that isn't staged.
    pub unstaged_from: Option<usize>,
    /// Each changed line of a hunk with a patch: its `@@` line's id.
    pub hunk_of: BTreeMap<usize, usize>,
}

impl Card {
    /// A file's `git diff`, only to read.
    pub fn parsing(text: &str, limit: usize) -> Card {
        let (mut lines, is_cut) = diff::parse(text, limit);
        lines.retain(|it| it.kind != Kind::Meta || it.text.starts_with('\\'));
        for line in &mut lines {
            if let Some((end, _)) = line.text.char_indices().nth(LETTERS) {
                line.text.truncate(end);
                line.text.push('…');
            }
        }
        Card { lines, is_cut, ..Card::default() }
    }

    /// An uncommitted file's: what is staged (HEAD to the index), then what
    /// isn't (the index to the file), each hunk with its patch.
    pub fn uncommitted(staged: &str, unstaged: &str, limit: usize, untracked: bool) -> Card {
        let mut card = Card::parsing(&format!("{staged}{unstaged}"), limit);
        let sides = diff_patch::patches(staged)
            .into_iter()
            .map(|patch| Hunk { side: Side::Staged, patch, discardable: true })
            .chain(diff_patch::patches(unstaged).into_iter().map(|patch| Hunk {
                side: Side::Unstaged,
                patch,
                discardable: !untracked,
            }));
        let headers: Vec<usize> =
            card.lines.iter().filter(|it| it.kind == Kind::Hunk).map(|it| it.id).collect();
        card.hunks = headers.iter().copied().zip(sides).collect();
        let mut current = None;
        for line in &card.lines {
            match line.kind {
                Kind::Hunk => current = card.hunks.contains_key(&line.id).then_some(line.id),
                Kind::Added | Kind::Removed => {
                    if let Some(hunk) = current {
                        card.hunk_of.insert(line.id, hunk);
                    }
                }
                _ => {}
            }
        }
        let staged_count = diff_patch::split(staged).1.len();
        if staged_count > 0 && staged_count < headers.len() {
            card.unstaged_from = Some(headers[staged_count]);
        }
        card
    }

    /// The hunk a line is in, with a patch.
    pub fn hunk_at(&self, line: usize) -> Option<(usize, &Hunk)> {
        let id = *self.hunk_of.get(&line).or_else(|| self.hunks.get(&line).map(|_| &line))?;
        Some((id, self.hunks.get(&id)?))
    }

    /// A press on a changed line's numbers picks it, or takes it back; with
    /// Shift every changed line from the last one pressed, in the same hunk.
    /// A line of another hunk begins the picks again.
    pub fn pick(&self, picks: &mut Picks, line: usize, extend: bool) {
        let Some(&hunk) = self.hunk_of.get(&line) else { return };
        if picks.lines.first().is_some_and(|it| self.hunk_of.get(it) != Some(&hunk)) {
            picks.lines.clear();
        }
        match picks.anchor.filter(|it| extend && self.hunk_of.get(it) == Some(&hunk)) {
            Some(anchor) => {
                let (from, to) = (anchor.min(line), anchor.max(line));
                picks.lines = self
                    .hunk_of
                    .range(from..=to)
                    .filter(|(_, of)| **of == hunk)
                    .map(|(id, _)| *id)
                    .collect();
            }
            None => {
                if !picks.lines.remove(&line) {
                    picks.lines.insert(line);
                }
                picks.anchor = Some(line);
            }
        }
    }

    /// The picked lines as a hunk of their own, for `action`; or why not.
    pub fn picked_hunk(&self, picks: &Picks, action: Action) -> Result<Hunk, String> {
        let first = picks.lines.first().ok_or("No lines are picked.")?;
        let (id, hunk) = self.hunk_at(*first).ok_or("No lines are picked.")?;
        if !hunk.takes(action) {
            return Err(match hunk.side {
                Side::Staged => "Those lines are staged: unstage them first.".into(),
                Side::Unstaged => "Those lines can’t be discarded here.".into(),
            });
        }
        let selected: BTreeSet<usize> =
            picks.lines.iter().filter_map(|it| it.checked_sub(id + 1)).collect();
        let direction =
            if action == Action::Stage { Direction::Forward } else { Direction::Reverse };
        let patch = diff_patch::subset(&hunk.patch, &selected, direction)
            .map_err(|error| error.to_string())?;
        Ok(Hunk { side: hunk.side, patch, discardable: hunk.discardable })
    }
}

/// The lines picked in a card: all in one hunk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    pub lines: BTreeSet<usize>,
    anchor: Option<usize>,
}
