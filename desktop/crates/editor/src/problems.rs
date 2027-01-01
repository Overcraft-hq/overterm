//! What a language server has against the text: underlined in it, marked
//! beside its lines, said at the foot, and gone through one by one.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use gpui::{
    App, Bounds, ContentMask, Context, Entity, Hsla, Pixels, Point, SharedString, UnderlineStyle,
    WeakEntity, Window, fill, point, px, size,
};
use gpui_base::input::EditorState;
use overterm_lsp::{Diagnostic, Severity};
use overterm_text::{Line, Rope, Selection, position};

use crate::keys;
use crate::look::Look;
use crate::pane::{EditorEvent, EditorPane};
use crate::picker::{Goes, Order, Row};
use crate::places::Target;

/// The most that are underlined at once: a screen has no room for more.
const MARKED: usize = 1_000;
/// The most that are in a list; the rest are counted.
const LISTED: usize = 2_000;

/// Whose problems a list has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProblemsOf {
    File,
    OpenFiles,
}

impl ProblemsOf {
    pub fn other(self) -> Self {
        match self {
            Self::File => Self::OpenFiles,
            Self::OpenFiles => Self::File,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::File => "This File",
            Self::OpenFiles => "All Open Files",
        }
    }
}

pub(crate) fn color(severity: Severity, look: &Look) -> Hsla {
    match severity {
        Severity::Error => look.error,
        Severity::Warning => look.caution,
        Severity::Information => look.note,
        Severity::Hint => look.dim,
    }
}

fn name(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Information => "info",
        Severity::Hint => "hint",
    }
}

/// On one line, for there is one.
pub(crate) fn on_a_line(message: &str) -> String {
    message.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "1 error", "2 errors", and nothing for none.
fn several(count: usize, one: &str) -> Option<String> {
    match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{count} {one}s")),
    }
}

/// "2 errors, 1 warning"; where there is neither, what there is.
fn count(problems: &[Diagnostic]) -> Option<String> {
    let of = |severity| problems.iter().filter(|one| one.severity == severity).count();
    let (errors, warnings) = (of(Severity::Error), of(Severity::Warning));
    let some: Vec<_> =
        [several(errors, "error"), several(warnings, "warning")].into_iter().flatten().collect();
    let rest = problems.len() - errors - warnings;
    if some.is_empty() { several(rest, "note") } else { Some(some.join(", ")) }
}

/// A problem in a list: `before` and its line and column, and who says it.
fn row(problem: &Diagnostic, text: &Rope, before: &str, goes: Goes) -> Row {
    let start = position::clamp(text, problem.range.start);
    let line = position::line(text, start);
    let column =
        position::chars(text, start) - position::chars(text, position::line_start(text, line));
    let source = problem.source.as_ref().map(|source| format!(" · {}", on_a_line(source)));
    let place = format!("{before}{}:{}{}", line + 1, column + 1, source.unwrap_or_default());
    let severity = problem.severity;
    Row {
        badge: name(severity).into(),
        color: match severity {
            Severity::Error => |look| look.error,
            Severity::Warning => |look| look.caution,
            Severity::Information => |look| look.note,
            Severity::Hint => |look| look.dim,
        },
        text: on_a_line(&problem.message).into(),
        detail: place.into(),
        goes,
    }
}

/// The part of `text` a problem is drawn under: a letter where it is about a
/// place between two.
fn drawn(text: &Rope, range: &Selection) -> Selection {
    if range.is_empty() && Line::at(text, range.start).text_end > range.start {
        return range.start..position::letter_after(text, range.end);
    }
    range.clone()
}

impl EditorPane {
    pub(crate) fn problem_count(&self) -> Option<String> {
        count(&self.service.problems)
    }

    /// The problem at a place: the worst, and of those the narrowest.
    pub(crate) fn problem_at(&self, at: usize) -> Option<&Diagnostic> {
        let here =
            self.service.problems.iter().filter(|one| one.range.start <= at && at <= one.range.end);
        here.min_by_key(|one| (one.severity, one.range.len()))
    }

    /// The next problem from the caret, or the one before it; round the end
    /// of the text.
    pub(crate) fn go_to_problem(&mut self, next: bool, cx: &mut Context<Self>) {
        let caret = self.standing(cx)[0].0.start;
        let mut places: Vec<_> = self.service.problems.iter().map(|one| one.range.start).collect();
        places.sort_unstable();
        let place = if next {
            places.iter().find(|&&at| at > caret).or(places.first())
        } else {
            places.iter().rfind(|&&at| at < caret).or(places.last())
        };
        if let Some(&place) = place {
            self.leave_place(cx);
            self.go(vec![(place..place, false)], cx);
            // What it is, said there; once it is known that the caret went.
            self.looked_at(cx);
            self.hover_at_caret(cx);
        }
    }

    pub(crate) fn next_problem(
        &mut self,
        _: &keys::NextProblem,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_to_problem(true, cx);
    }

    pub(crate) fn previous_problem(
        &mut self,
        _: &keys::PreviousProblem,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_to_problem(false, cx);
    }

    /// This file's, or those of every file that is open, as a list to go to
    /// one from.
    pub(crate) fn list_problems(
        &mut self,
        of: ProblemsOf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = match of {
            ProblemsOf::File => format!("Problems in {}", self.name()),
            ProblemsOf::OpenFiles => "Problems in the open files".to_owned(),
        };
        let (rows, summary) = self.problem_rows(of, cx);
        self.choose_from(title, "No problem is known", Order::Problems(of), rows, window, cx);
        if let Some(picker) = &mut self.picker {
            picker.summary = summary;
        }
    }

    /// Every open file's problems, in the list's order and as far as it goes,
    /// for an agent to fix (Ask an Agent to Fix Problems…).
    pub(crate) fn fix_problems(&mut self, cx: &mut Context<Self>) {
        let mut files: Vec<_> = std::iter::once(&*self)
            .chain(self.others(cx))
            .filter_map(|pane| {
                let worst = pane.service.problems.iter().map(|one| one.severity).min()?;
                Some((worst, self.path_of(pane), pane))
            })
            .collect();
        files.sort_by(|one, other| (one.0, &one.1).cmp(&(other.0, &other.1)));
        let mut problems = Vec::new();
        for (_, path, pane) in &files {
            let text = pane.text();
            let mut these: Vec<_> = pane.service.problems.iter().collect();
            these.sort_by_key(|one| (one.severity, one.range.start));
            problems.extend(these.into_iter().map(|one| {
                let start = position::clamp(text, one.range.start);
                let line = position::line(text, start);
                let column = position::chars(text, start)
                    - position::chars(text, position::line_start(text, line));
                crate::fixing::Problem {
                    path: path.clone(),
                    line: line + 1,
                    column: column + 1,
                    severity: one.severity,
                    message: one.message.clone(),
                    source: one.source.clone(),
                }
            }));
        }
        // What the list has no room for is the least that is wrong.
        let left = problems.len().saturating_sub(LISTED);
        if left > 0 {
            let mut kept: Vec<_> = problems.into_iter().enumerate().collect();
            kept.sort_by_key(|(at, one)| (one.severity, *at));
            kept.truncate(LISTED);
            kept.sort_by_key(|(at, _)| *at);
            problems = kept.into_iter().map(|(_, one)| one).collect();
        }
        match crate::fixing::brief(&problems, left, crate::fixing::MOST) {
            Some(brief) => cx.emit(EditorEvent::FixProblems(brief)),
            None => self.say("No problem is known", cx),
        }
    }

    /// The other list, for the same words.
    pub(crate) fn list_other_problems(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &self.picker else { return };
        let Order::Problems(of) = picker.order else { return };
        let typed = picker.typed(cx);
        self.list_problems(of.other(), window, cx);
        if let Some(picker) = &mut self.picker {
            picker.type_in(&typed, self.document.buffer().text(), window, cx);
        }
    }

    /// A server said something new of a file: lists of problems say it too,
    /// in whichever pane they are open.
    pub(crate) fn tell_lists(cx: &mut Context<Self>) {
        let panes = Self::known(cx);
        cx.defer(move |cx| {
            for pane in panes.iter().filter_map(WeakEntity::upgrade) {
                pane.update(cx, |pane, cx| {
                    let Some(picker) = &pane.picker else { return };
                    let Order::Problems(of) = picker.order else { return };
                    let (rows, summary) = pane.problem_rows(of, cx);
                    if let Some(picker) = &mut pane.picker {
                        picker.renew(rows, pane.document.buffer().text(), cx);
                        picker.summary = summary;
                        cx.notify();
                    }
                });
            }
        });
    }

    /// The rows, and how many of what they are. This file's go by its text; of
    /// several the ones with the worst come first, and in each the worst.
    fn problem_rows(&self, of: ProblemsOf, cx: &Context<Self>) -> (Vec<Row>, String) {
        let others = match of {
            ProblemsOf::File => Vec::new(),
            ProblemsOf::OpenFiles => self.others(cx),
        };
        let panes = std::iter::once(self).chain(others);
        let mut files: Vec<_> = panes
            .filter_map(|pane| {
                let worst = pane.service.problems.iter().map(|one| one.severity).min()?;
                Some((worst, self.path_of(pane), pane))
            })
            .collect();
        files.sort_by(|one, other| (one.0, &one.1).cmp(&(other.0, &other.1)));
        let mut listed = Vec::new();
        for (file, (_, _, pane)) in files.iter().enumerate() {
            let mut problems: Vec<_> = pane.service.problems.iter().collect();
            match of {
                ProblemsOf::File => problems.sort_by_key(|one| (one.range.start, one.severity)),
                ProblemsOf::OpenFiles => {
                    problems.sort_by_key(|one| (one.severity, one.range.start));
                }
            }
            listed.extend(problems.into_iter().enumerate().map(|(at, one)| ((file, at), one)));
        }
        let left_out = listed.len().saturating_sub(LISTED);
        if left_out > 0 {
            // The least that is wrong is left out, wherever it is.
            listed.sort_by_key(|(_, one)| one.severity);
            listed.truncate(LISTED);
            listed.sort_by_key(|(place, _)| *place);
        }

        let of_severity =
            |severity| listed.iter().filter(|(_, one)| one.severity == severity).count();
        let (errors, warnings) = (of_severity(Severity::Error), of_severity(Severity::Warning));
        let notes = listed.len() - errors - warnings;
        let counts = [(errors, "error"), (warnings, "warning"), (notes, "note")];
        let counts = counts.into_iter().filter_map(|(count, one)| several(count, one));
        let mut summary = counts.collect::<Vec<_>>().join(", ");
        if of == ProblemsOf::OpenFiles
            && let Some(files) = several(files.len(), "file")
        {
            summary = format!("{summary} in {files}");
        }
        if left_out > 0 {
            summary = format!("{summary} · {left_out} more not listed");
        }
        let row = |((file, _), one): ((usize, usize), &Diagnostic)| {
            let (_, path, pane) = &files[file];
            let place = one.range.start..one.range.start;
            match of {
                ProblemsOf::File => row(one, pane.text(), "Line ", Goes::Here(place)),
                ProblemsOf::OpenFiles => {
                    let goes = match pane.file() {
                        Some(file) if !std::ptr::eq(*pane, self) => {
                            Goes::There(Target::Place { file: file.to_owned(), place })
                        }
                        _ => Goes::Here(place),
                    };
                    row(one, pane.text(), &format!("{path}:"), goes)
                }
            }
        };
        (listed.into_iter().map(row).collect(), summary)
    }

    /// As a list names a pane's file here: from its checkout's top, and with
    /// the checkout's name when that is another than this one's.
    fn path_of(&self, pane: &Self) -> String {
        let path = match pane.place_in_checkout() {
            Some((top, path)) if self.top.as_ref() == Some(&top) => path,
            Some((top, path)) => {
                let name = top.file_name().unwrap_or(top.as_os_str());
                format!("{}/{path}", name.to_string_lossy())
            }
            None => pane.file().map_or(String::new(), |file| file.display().to_string()),
        };
        on_a_line(&path)
    }

    /// Over the text and the numbers, as they were just drawn.
    pub(crate) fn paint_problems(pane: &Entity<Self>, window: &mut Window, cx: &App) {
        let this = pane.read(cx);
        if this.service.problems.is_empty() {
            return;
        }
        let view = this.view.read(cx);
        let (Some(seen), Some(area), Some(height)) =
            (this.seen(cx), view.text_bounds(), view.line_height())
        else {
            return;
        };
        let text = this.text();
        let is_seen = |place: &Selection| place.start <= seen.end && place.end >= seen.start;
        let problems =
            this.service.problems.iter().map(|one| (drawn(text, &one.range), one.severity));
        let mut problems: Vec<_> = problems.filter(|(place, _)| is_seen(place)).collect();
        // The worst last, over the others.
        problems.sort_by_key(|(_, severity)| Reverse(*severity));
        let from = problems.len().saturating_sub(MARKED);

        let mut lines: BTreeMap<usize, Severity> = BTreeMap::new();
        let mut waves = Vec::new();
        for (place, severity) in problems.drain(from..) {
            lines.insert(position::line(text, place.start), severity);
            for part in parts(text, &(place.start.max(seen.start)..place.end.min(seen.end))) {
                let rows = rows(view, text, &part, area, height);
                waves.extend(rows.into_iter().map(|row| (row, severity)));
            }
        }

        let gutter = view.text_origin_offset().unwrap_or_default();
        if gutter > px(12.) {
            for (line, severity) in lines {
                let Some(row) = view.row_bounds(line) else { continue };
                let mark = Bounds::new(
                    row.origin + point(px(1.), (height - px(5.)) / 2.),
                    size(px(5.), px(5.)),
                );
                window.paint_quad(fill(mark, color(severity, &this.look)).corner_radii(px(2.5)));
            }
        }
        // Not over the numbers when the text is scrolled to the side.
        let area = Bounds::from_corners(area.origin + point(gutter, px(0.)), area.bottom_right());
        window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
            for ((start, width), severity) in waves {
                wave(start + point(px(0.), height - px(4.)), width, severity, &this.look, window);
            }
        });
    }
}

/// The parts of `place` that are on a line each, without its end.
fn parts(text: &Rope, place: &Selection) -> Vec<Selection> {
    let (first, last) = (position::line(text, place.start), position::line(text, place.end));
    let part = |line: usize| {
        let line = Line::numbered(text, line);
        let (start, end) = (line.start.max(place.start), line.text_end.min(place.end));
        (start < end || first == last).then(|| start..end.max(start))
    };
    (first..=last).filter_map(part).collect()
}

/// Where a part of a line is on the screen, and how wide: a piece for each
/// row it is wrapped to.
pub(crate) fn rows(
    view: &EditorState,
    text: &Rope,
    part: &Selection,
    area: Bounds<Pixels>,
    height: Pixels,
) -> Vec<(Point<Pixels>, Pixels)> {
    let at = |place: usize| view.range_to_bounds(&(place..place)).map(|bounds| bounds.origin);
    let (Some(start), Some(end)) = (at(part.start), at(part.end)) else { return Vec::new() };
    // At a line's end there is no letter to be under.
    let letter = height * 0.4;
    if (end.y - start.y).abs() < height / 2. {
        return vec![(point(start.x.min(end.x), start.y), (end.x - start.x).abs().max(letter))];
    }
    let left = area.origin.x + view.text_origin_offset().unwrap_or_default();
    let mut rows = Vec::new();
    let mut row = start;
    while row.y < end.y - height / 2. && row.y < area.bottom() {
        // The last letter that is in this row.
        let edge = point(area.right(), row.y + height / 2.);
        let next = view.index_for_mouse_position(edge).0.min(part.end);
        let last = at(position::letter_before(text, next))
            .filter(|last| (last.y - row.y).abs() < height / 2.);
        let right = last.map_or(row.x, |last| last.x) + letter;
        rows.push((row, (right - row.x).max(letter)));
        row = point(left, row.y + height);
    }
    rows.push((row, (end.x - row.x).max(letter)));
    rows
}

fn wave(start: Point<Pixels>, width: Pixels, severity: Severity, look: &Look, window: &mut Window) {
    let color = color(severity, look);
    if severity == Severity::Hint {
        // Dots: it may well be meant so.
        let mut at = px(0.);
        while at < width {
            window.paint_quad(fill(
                Bounds::new(start + point(at, px(2.)), size(px(1.), px(1.))),
                color,
            ));
            at += px(4.);
        }
        return;
    }
    let style = UnderlineStyle { thickness: px(1.), color: Some(color), wavy: true };
    window.paint_underline(start, width, &style);
}

/// A message as the foot and the list have it.
pub(crate) fn words(problem: &Diagnostic) -> SharedString {
    let message = on_a_line(&problem.message);
    match &problem.source {
        Some(source) => format!("{message} ({source})").into(),
        None => message.into(),
    }
}
