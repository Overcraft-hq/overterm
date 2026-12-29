//! Going places: to a definition, to one of the references, to a symbol of the
//! file. Its language server knows them; the symbols its grammar too. What is in another file is for the
//! owner to open ([`EditorEvent::GoTo`]).

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::future::{Either, select};
use gpui::{Context, Focusable as _, SharedString, Task, Window};
use overterm_lsp::{Answer, Fault, Location, Symbol};
use overterm_text::{Document, Line, Rope, Selection, position};

use crate::keys;
use crate::look::Look;
use crate::pane::{EditorEvent, EditorPane};
use crate::picker::{Goes, Order, Row};
use crate::problems::on_a_line;

/// What takes longer than this is said to be going on.
const SOON: Duration = Duration::from_millis(400);
/// The most that is read of other files, to show a line of each place in them.
const READ_AT_MOST: u64 = 64 << 20;
/// A longer line is cut in a list.
const LINE_AT_MOST: usize = 200;

/// A place, and what a list shows of it.
struct Found {
    goes: Goes,
    /// From the checkout's top.
    path: String,
    line: usize,
    text: String,
}

/// A place in a file that may not be open: what is given to the pane that has
/// it, or will.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// As a language server names it.
    Location(Location),
    /// In bytes of the text.
    Place { file: PathBuf, place: Selection },
    /// As a person says it, both from 1: a character of a line, or all of it.
    Line { file: PathBuf, line: usize, column: Option<usize> },
    /// Nowhere in it: it is shown as it would be, or as it is.
    File(PathBuf),
}

impl Target {
    pub fn file(&self) -> &Path {
        match self {
            Self::Location(location) => &location.path,
            Self::Place { file, .. } | Self::Line { file, .. } | Self::File(file) => file,
        }
    }

    /// In its text, which may be another than it was.
    fn place(&self, text: &Rope) -> Selection {
        match self {
            Self::Location(location) => location.bytes(text),
            Self::Place { place, .. } => place.clone(),
            Self::Line { line, column, .. } => of_line(text, *line, *column),
            Self::File(_) => 0..0,
        }
    }
}

/// Both from 1, and the last there is where there are fewer.
pub(crate) fn of_line(text: &Rope, line: usize, column: Option<usize>) -> Selection {
    let line = Line::numbered(text, line.clamp(1, position::lines(text)) - 1);
    let Some(column) = column else { return line.start..line.text_end };
    let before = position::chars(text, line.start);
    let place = position::from_chars(text, before.saturating_add(column.max(1) - 1));
    let place = place.min(line.text_end);
    place..place
}

/// The line a person typed, and the column if they did: `12`, `12:4`.
pub(crate) fn typed_line(typed: &str) -> Option<(usize, Option<usize>)> {
    let mut numbers = typed.split(':').filter_map(|number| number.trim().parse().ok());
    Some((numbers.next()?, numbers.next()))
}

/// The row for the line that is typed, if one is.
pub(crate) fn line_row(typed: &str, text: &Rope) -> Option<Row> {
    let (line, column) = typed_line(typed)?;
    let place = of_line(text, line, column);
    let line = position::line(text, place.start);
    let words = match column {
        Some(_) => {
            let start = position::line_start(text, line);
            let column = position::chars(text, place.start) - position::chars(text, start);
            format!("Line {}, column {}", line + 1, column + 1)
        }
        None => format!("Line {}", line + 1),
    };
    Some(Row {
        badge: SharedString::default(),
        color: |look| look.dim,
        text: words.into(),
        detail: line_words(text, place.start).into(),
        goes: Goes::Here(place),
    })
}

/// The line a place is on, as a list shows it.
fn line_words(text: &Rope, place: usize) -> String {
    let line = Line::at(text, place);
    let end = position::clamp(text, line.text_end.min(line.start + 4 * LINE_AT_MOST));
    let words = text.slice(line.start..end).to_string();
    words.trim().chars().take(LINE_AT_MOST).collect()
}

/// The nearest folder above with a `.git`.
pub(crate) fn top(path: &Path) -> Option<&Path> {
    path.ancestors().skip(1).take(64).find(|above| above.join(".git").symlink_metadata().is_ok())
}

/// Reads what is there; not on the interface's thread.
fn found(locations: Vec<Location>, own: Option<PathBuf>, text: &Rope) -> Vec<Found> {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let own = own.map(|own| real(&own));
    let top = own.as_deref().and_then(top);
    let mut left = READ_AT_MOST;
    let mut read = |path: &Path| {
        let size = path.metadata().ok()?.len();
        left = left.checked_sub(size)?;
        Some(Document::open(path).ok()?.buffer().text().clone())
    };
    let mut others: HashMap<PathBuf, (PathBuf, Option<Rope>)> = HashMap::new();
    let one = |location: Location| {
        let (path, theirs) = match others.entry(location.path.clone()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => {
                let path = real(&location.path);
                let is_own = Some(&path) == own.as_ref();
                let text = if is_own { Some(text.clone()) } else { read(&path) };
                new.insert((path, text))
            }
        };
        let is_own = Some(&*path) == own.as_ref();
        // One outside of it as the server names it: Windows' own word for a
        // real path is not a person's.
        let shown = top.and_then(|top| path.strip_prefix(top).ok()).unwrap_or(&location.path);
        let place = theirs.as_ref().map(|text| location.bytes(text));
        let words = place.as_ref().zip(theirs.as_ref());
        let words = words.map(|(place, text)| line_words(text, place.start));
        let shown = shown.display().to_string();
        Found {
            path: shown,
            line: location.range.start.line as usize + 1,
            text: words.unwrap_or_default(),
            goes: match place.filter(|_| is_own) {
                Some(place) => Goes::Here(place),
                None => Goes::There(Target::Location(location)),
            },
        }
    };
    locations.into_iter().map(one).collect()
}

/// A symbol's kind, as a badge and in a word, and its colour in the text.
fn kind(kind: u8) -> (&'static str, &'static str, fn(&Look) -> gpui::Hsla) {
    fn of(look: &Look, name: &str) -> gpui::Hsla {
        look.syntax.get(name).and_then(|style| style.color).unwrap_or(look.dim)
    }
    let function: fn(&Look) -> gpui::Hsla = |look| of(look, "function");
    let of_type: fn(&Look) -> gpui::Hsla = |look| of(look, "type");
    let member: fn(&Look) -> gpui::Hsla = |look| of(look, "variable.other.member");
    let constant: fn(&Look) -> gpui::Hsla = |look| of(look, "constant");
    let other: fn(&Look) -> gpui::Hsla = |look| look.dim;
    match kind {
        1 => ("file", "file", other),
        2 => ("mod", "module", of_type),
        3 => ("mod", "namespace", of_type),
        4 => ("mod", "package", of_type),
        5 => ("T", "class", of_type),
        6 => ("fn", "method", function),
        7 => ("fld", "property", member),
        8 => ("fld", "field", member),
        9 => ("fn", "constructor", function),
        10 => ("T", "enum", of_type),
        11 => ("T", "interface", of_type),
        12 => ("fn", "function", function),
        13 => ("var", "variable", |look| look.text),
        14 => ("K", "constant", constant),
        22 => ("case", "case", constant),
        23 => ("T", "struct", of_type),
        26 => ("T", "type", of_type),
        _ => ("•", "symbol", other),
    }
}

fn as_a_servers(symbol: overterm_syntax::Symbol) -> Symbol {
    let overterm_syntax::Symbol { name, kind: word, range, name_range, depth } = symbol;
    // What has no kind of its own there is a macro.
    let kind = (1..=26).find(|&number| kind(number).1 == word).unwrap_or(12);
    Symbol { name, kind, detail: None, range, name_range, depth }
}

impl EditorPane {
    /// Goes to a place in this file; if it isn't read yet, once it is. For
    /// [`EditorEvent::GoTo`], when the file is open.
    pub fn go_to(&mut self, target: &Target, cx: &mut Context<Self>) {
        if !matches!(target, Target::File(_)) {
            let target = target.clone();
            self.go_when_read(move |text| vec![target.place(text)], cx);
        }
    }

    /// Something for the foot, until the person goes on.
    pub fn say(&mut self, words: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.said = Some(words.into());
        cx.notify();
    }

    pub(crate) fn say_fault(&mut self, fault: &Fault, cx: &mut Context<Self>) {
        self.say(self.fault_words(fault), cx);
    }

    pub(crate) fn fault_words(&self, fault: &Fault) -> String {
        match fault {
            // Why there is none is known.
            Fault::NoServer => self.server_words().map_or_else(
                || "No language server is there for this file".to_owned(),
                |(_, whole)| whole,
            ),
            fault if fault.is_passing() => "The language server was busy: try again".to_owned(),
            fault => {
                let words = on_a_line(&fault.to_string());
                let mut chars = words.chars();
                let first = chars.next().map(|first| first.to_uppercase().to_string());
                first.unwrap_or_default() + chars.as_str()
            }
        }
    }

    /// The person went on, or the text did: what was asked is of no use.
    pub(crate) fn go_on(&mut self) {
        (self.asking, self.said) = (None, None);
    }

    /// Asks one thing at a time; when it takes long, the foot says so.
    fn ask<T: 'static>(
        &mut self,
        question: Answer<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<T, Fault>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.go_on();
        self.asking = Some(cx.spawn_in(window, async move |pane, cx| {
            let late = cx.background_executor().timer(SOON);
            let answer = match select(question, late).await {
                Either::Left((answer, _)) => answer,
                Either::Right(((), question)) => {
                    let words = "Asking the language server…";
                    let _ = pane.update(cx, |pane, cx| pane.say(words, cx));
                    question.await
                }
            };
            let _ = Self::in_window(&pane, cx, |pane, window, cx| {
                pane.said = None;
                then(pane, answer, window, cx);
                cx.notify();
            });
        }));
    }

    pub(crate) fn go_to_definition(
        &mut self,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(server) = &self.service.server else {
            return self.say_fault(&Fault::NoServer, cx);
        };
        self.ask(server.definitions(at), window, cx, |pane, answer, window, cx| {
            pane.show_places(answer, "Definitions", "No definition was found", window, cx);
        });
    }

    pub(crate) fn find_definition(
        &mut self,
        _: &keys::GoToDefinition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.standing(cx)[0].0.start;
        match self.named_in_note(at) {
            Some((_, to)) => cx.emit(EditorEvent::Follow(to)),
            None => self.go_to_definition(at, window, cx),
        }
    }

    pub(crate) fn find_references(
        &mut self,
        _: &keys::FindReferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.standing(cx)[0].0.start;
        let Some(server) = &self.service.server else {
            return self.say_fault(&Fault::NoServer, cx);
        };
        self.ask(server.references(at, true), window, cx, |pane, answer, window, cx| {
            pane.show_places(answer, "References", "No reference was found", window, cx);
        });
    }

    /// Goes to the only definition, and shows a list of all else.
    fn show_places(
        &mut self,
        answer: Result<Vec<Location>, Fault>,
        title: &'static str,
        nothing: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locations = match answer {
            Ok(locations) if locations.is_empty() => return self.say(nothing, cx),
            Ok(locations) => locations,
            Err(fault) => return self.say_fault(&fault, cx),
        };
        let (own, text) = (self.file().map(Path::to_owned), self.text().clone());
        let found = cx.background_executor().spawn(async move { found(locations, own, &text) });
        self.asking = Some(cx.spawn_in(window, async move |pane, cx| {
            let mut found = found.await;
            let _ = Self::in_window(&pane, cx, |pane, window, cx| {
                if title == "Definitions" && found.len() == 1 {
                    pane.go_as(found.remove(0).goes, cx);
                    return;
                }
                let title = format!("{title} — {}", found.len());
                let row = |one: Found| Row {
                    badge: SharedString::default(),
                    color: |look| look.dim,
                    text: format!("{}:{}", one.path, one.line).into(),
                    detail: one.text.into(),
                    goes: one.goes,
                };
                let rows = found.into_iter().map(row).collect();
                pane.choose_from(title, nothing, Order::AsGiven, rows, window, cx);
            });
        }));
    }

    pub(crate) fn go_as(&mut self, goes: Goes, cx: &mut Context<Self>) {
        self.leave_place(cx);
        match goes {
            Goes::Here(place) => {
                // To Vim what is selected is its visual mode.
                let is_vim = self.vim.is_some();
                let place = if is_vim { place.start..place.start } else { place };
                self.show(vec![(place, false)], cx);
            }
            Goes::There(target) if self.file() == Some(target.file()) => self.go_to(&target, cx),
            Goes::There(target) => cx.emit(EditorEvent::GoTo(target)),
        }
    }

    pub(crate) fn go_to_line(
        &mut self,
        _: &keys::GoToLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.text();
        let line = position::line(text, self.standing(cx)[0].0.start) + 1;
        let now = format!("Line {line} of {}", position::lines(text));
        self.choose_from("Line, or line:column", now, Order::Line, Vec::new(), window, cx);
    }

    pub(crate) fn list_symbols(
        &mut self,
        _: &keys::GoToSymbol,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(answer) = self.symbols(cx) else {
            return self.say_fault(&Fault::NoServer, cx);
        };
        self.go_on();
        // There at once: what is typed next is looked for, and in no text.
        let title = format!("Symbols in {}", self.name());
        self.choose_from(title, "Looking for symbols…", Order::Ranked, Vec::new(), window, cx);
        let asking: Task<()> = cx.spawn_in(window, async move |pane, cx| {
            let answer = answer.await;
            let _ = Self::in_window(&pane, cx, |pane, window, cx| match answer {
                Ok(symbols) => {
                    pane.symbols_came(&symbols, cx);
                    pane.pick_if_told(window, cx);
                }
                Err(fault) => {
                    pane.close_picker(window, cx);
                    pane.say_fault(&fault, cx);
                }
            });
        });
        if let Some(picker) = &mut self.picker {
            picker.wait(asking);
        }
    }

    /// What the file defines, as its language server says, or where none does as
    /// its grammar does. None: there is neither.
    pub(crate) fn symbols(&self, cx: &Context<Self>) -> Option<Task<Result<Vec<Symbol>, Fault>>> {
        let answer = self.service.server.as_ref().map(|server| server.symbols());
        let by_grammar = self.colors.definitions(self.text());
        if answer.is_none() && by_grammar.is_none() {
            return None;
        }
        Some(cx.background_executor().spawn(async move {
            let said = match answer {
                Some(answer) => answer.await,
                None => Err(Fault::NoServer),
            };
            match by_grammar {
                Some(by_grammar) if said.as_ref().map_or(true, Vec::is_empty) => {
                    Ok(by_grammar().into_iter().map(as_a_servers).collect())
                }
                _ => said,
            }
        }))
    }

    fn symbols_came(&mut self, symbols: &[Symbol], cx: &mut Context<Self>) {
        let Some(picker) = &mut self.picker else { return };
        let text = self.document.buffer().text();
        let row = |symbol: &Symbol, place: Selection| {
            let (badge, name, color) = kind(symbol.kind);
            let line = position::line(text, position::clamp(text, place.start)) + 1;
            Row {
                badge: badge.into(),
                color,
                text: on_a_line(&symbol.name).into(),
                detail: format!("{name} · line {line}").into(),
                goes: Goes::Here(place),
            }
        };
        let rows = |since: &crate::bridge::Since| {
            symbols.iter().map(|one| row(one, since.carry(&one.name_range))).collect()
        };
        picker.fill(rows, "No symbol was found", text, cx);
        cx.notify();
    }

    /// As the view has the keyboard again after a list.
    pub(crate) fn take_keyboard(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle(cx), cx);
    }
}
