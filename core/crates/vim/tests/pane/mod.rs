//! A pane without a window: it does what the engine asks, and types in insert
//! mode, as the crate's docs say one is to.

#![allow(dead_code, reason = "each file of tests has a use for a part of it")]
#![allow(clippy::single_range_in_vec_init, reason = "one selection is a list of one range")]

use std::time::{Duration, Instant};

use overterm_text::{
    Applied, Buffer, Change, Edit, IndentStyle, Kind, LineEnding, Selection, commands, position,
};
use overterm_vim::{Do, Key, Memory, Mode, Pane, Vim};

pub struct Editor {
    pub buffer: Buffer,
    pub selection: Selection,
    pub reversed: bool,
    pub vim: Vim,
    pub clipboard: Option<String>,
    /// The lines on the screen; all of them, if none.
    pub screen: Option<std::ops::Range<usize>>,
    pub read_only: bool,
    /// Return keeps the indentation, as the app's editor does.
    pub indents: bool,
    /// What was asked for that is neither the text's nor the selection's.
    pub asked: Vec<Do>,
    /// What the engine itself took, of all its keys.
    pub spent: Duration,
}

impl Editor {
    /// `|` is the cursor.
    pub fn new(text: &str) -> Self {
        let at = text.find('|');
        let text = text.replacen('|', "", 1);
        let at = at.unwrap_or(0);
        Self {
            buffer: Buffer::new(text.as_str()),
            selection: at..at,
            reversed: false,
            vim: Vim::new(Memory::default()),
            clipboard: None,
            screen: None,
            read_only: false,
            indents: false,
            asked: Vec::new(),
            spent: Duration::ZERO,
        }
    }

    fn with_pane<T>(&mut self, act: impl FnOnce(&mut Vim, &Pane) -> T) -> T {
        let clipboard = || self.clipboard.clone();
        let lines = 0..position::lines(self.buffer.text());
        let pane = Pane {
            buffer: &self.buffer,
            selection: self.selection.clone(),
            reversed: self.reversed,
            screen: self.screen.clone().unwrap_or(lines),
            indent: IndentStyle::Spaces(4),
            tab_width: 4,
            language: None,
            read_only: self.read_only,
            clipboard: &clipboard,
        };
        act(&mut self.vim, &pane)
    }

    /// Whether the engine took the key.
    pub fn key(&mut self, key: &Key) -> bool {
        let start = Instant::now();
        let answer = self.with_pane(|vim, pane| vim.key(key, pane));
        self.spent += start.elapsed();
        self.make(answer.todo);
        if !answer.taken {
            self.type_key(key);
        }
        answer.taken
    }

    /// Keys as Vim writes them: `dw`, `<esc>`, `<c-r>`. Whether the engine
    /// took the last.
    pub fn keys(&mut self, keys: &str) -> bool {
        read(keys).iter().fold(false, |_, key| self.key(key))
    }

    fn make(&mut self, todo: Vec<Do>) {
        for ask in todo {
            match ask {
                Do::Edit { edit, before } => {
                    let version = self.buffer.version();
                    let edited = self.buffer.edit(edit, Kind::Command, &[before]);
                    let applied = edited.expect("an edit of this text");
                    assert_ne!(self.buffer.version(), version, "an edit that changes nothing");
                    self.follow(&applied);
                }
                Do::Select { selection, reversed } => {
                    self.selection = selection;
                    self.reversed = reversed;
                }
                Do::Join(since) => {
                    self.buffer.join(since);
                }
                Do::Undo(times) => self.step(times, false),
                Do::Redo(times) => self.step(times, true),
                Do::Copy(text) => self.clipboard = Some(text),
                other => self.asked.push(other),
            }
        }
    }

    fn step(&mut self, times: usize, redo: bool) {
        for _ in 0..times {
            let applied = if redo { self.buffer.redo() } else { self.buffer.undo() };
            let Some(applied) = applied else { break };
            self.follow(&applied);
            self.selection = self.vim.undone(&self.buffer, &applied, redo);
        }
    }

    fn follow(&mut self, applied: &Applied) {
        self.selection = applied.selections[0].clone();
        self.reversed = false;
        self.vim.followed(&self.buffer, &applied.splices);
    }

    pub fn select(&mut self, selection: Selection, reversed: bool) {
        self.selection = selection;
        self.reversed = reversed;
        self.buffer.end_step();
        let todo = self.with_pane(|vim, pane| vim.selected(pane));
        self.make(todo);
    }

    /// Someone else's edit.
    pub fn edit(&mut self, changes: Vec<Change>, kind: Kind) {
        let selections = [self.selection.clone()];
        self.make_edit(Edit::carrying(changes, &selections), kind);
        if self.vim.mode() == Mode::Normal {
            self.select(self.selection.clone(), false);
        }
    }

    /// The plainest of editors, as the Swift tests' is: no indentation.
    fn type_key(&mut self, key: &Key) {
        let moves = matches!(key, Key::Left | Key::Right | Key::Delete);
        if self.vim.mode() != Mode::Insert && !moves {
            return;
        }
        let text = self.buffer.text();
        let Selection { start, end } = self.selection.clone();
        let (range, new, kind) = match key {
            Key::Letter(letter) => (start..end, letter.as_str(), Kind::Typing),
            Key::Tab => (start..end, "\t", Kind::Typing),
            Key::Enter if self.indents => {
                let edit = commands::newline(text, &[start..end], IndentStyle::Spaces(4), None);
                return self.make_edit(edit, Kind::Command);
            }
            Key::Enter => (start..end, LineEnding::for_new_lines(text), Kind::Command),
            Key::Backspace if start == end => {
                let before = if start > 0 { position::letter_before(text, start) } else { 0 };
                (before..end, "", Kind::Deleting)
            }
            Key::Delete if start == end => {
                let after = if end < text.len() { position::letter_after(text, end) } else { end };
                (start..after, "", Kind::Deleting)
            }
            Key::Backspace | Key::Delete => (start..end, "", Kind::Deleting),
            Key::Left if start > 0 => {
                let at = position::letter_before(text, start);
                return self.select(at..at, false);
            }
            Key::Right if end < text.len() => {
                let at = position::letter_after(text, end);
                return self.select(at..at, false);
            }
            _ => return,
        };
        let caret = range.start + new.len();
        let changes = vec![Change::new(range, new)];
        self.make_edit(Edit { changes, selections: vec![caret..caret] }, kind);
    }

    fn make_edit(&mut self, edit: Edit, kind: Kind) {
        let before = [self.selection.clone()];
        let applied = self.buffer.edit(edit, kind, &before).expect("an edit of this text");
        self.follow(&applied);
    }

    pub fn cursor(&self) -> usize {
        self.vim.visual_cursor().unwrap_or(self.selection.start)
    }

    /// The text with `|` at the cursor.
    pub fn shown(&self) -> String {
        let mut text = self.buffer.text().to_string();
        text.insert(self.cursor(), '|');
        text
    }
}

pub fn read(keys: &str) -> Vec<Key> {
    let mut read = Vec::new();
    let mut rest = keys;
    while !rest.is_empty() {
        if let Some((key, after)) = named(rest) {
            read.push(key);
            rest = after;
            continue;
        }
        let end = Key::typed(rest).first().map_or(rest.len(), |key| match key {
            Key::Letter(letter) => letter.len(),
            _ => 1,
        });
        read.extend(Key::typed(&rest[..end]));
        rest = &rest[end..];
    }
    read
}

fn named(keys: &str) -> Option<(Key, &str)> {
    let (name, after) = keys.strip_prefix('<')?.split_once('>')?;
    let key = match name {
        "esc" => Key::Escape,
        "cr" => Key::Enter,
        "tab" => Key::Tab,
        "space" => Key::Letter(" ".into()),
        "bs" => Key::Backspace,
        "del" => Key::Delete,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        name => {
            let char = name.strip_prefix("c-")?;
            Key::Control(char.chars().next().filter(|_| char.chars().count() == 1)?)
        }
    };
    Some((key, after))
}
