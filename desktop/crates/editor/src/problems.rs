//! What a language server has against the text: underlined in it, marked
//! beside its lines, said at the foot, and gone through one by one.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use gpui::{
    App, Bounds, ContentMask, Context, Entity, Hsla, Pixels, Point, SharedString, UnderlineStyle,
    Window, fill, point, px, size,
};
use gpui_base::input::EditorState;
use overterm_lsp::{Diagnostic, Severity};
use overterm_text::{Line, Rope, Selection, position};

use crate::keys;
use crate::look::Look;
use crate::pane::EditorPane;
use crate::picker::{Goes, Order, Row};

/// The most that are underlined at once: a screen has no room for more.
const MARKED: usize = 1_000;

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

/// "2 errors, 1 warning"; where there is neither, what there is.
fn count(problems: &[Diagnostic]) -> Option<String> {
    let of = |severity| problems.iter().filter(|one| one.severity == severity).count();
    let words = |count: usize, one: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{count} {one}s")),
    };
    let (errors, warnings) = (of(Severity::Error), of(Severity::Warning));
    let some: Vec<_> =
        [words(errors, "error"), words(warnings, "warning")].into_iter().flatten().collect();
    let rest = problems.len() - errors - warnings;
    if some.is_empty() { words(rest, "note") } else { Some(some.join(", ")) }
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

    /// All of them, as a list to go to one from.
    pub(crate) fn list_problems(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text();
        let mut problems: Vec<_> = self.service.problems.iter().collect();
        problems.sort_by_key(|one| (one.range.start, one.severity));
        let rows = problems.into_iter().map(|one| {
            let line = position::line(text, one.range.start);
            let column = one.range.start - position::line_start(text, line);
            let column = text.slice(one.range.start - column..one.range.start).chars().count();
            let place = format!("Line {}:{}", line + 1, column + 1);
            let source = one.source.as_ref().map(|source| format!(" · {source}"));
            let severity = one.severity;
            Row {
                badge: name(severity).into(),
                color: match severity {
                    Severity::Error => |look| look.error,
                    Severity::Warning => |look| look.caution,
                    Severity::Information => |look| look.note,
                    Severity::Hint => |look| look.dim,
                },
                text: on_a_line(&one.message).into(),
                detail: (place + &source.unwrap_or_default()).into(),
                goes: Goes::Here(one.range.start..one.range.start),
            }
        });
        let rows = rows.collect();
        self.choose_from("Problems", "No problem is known", Order::AsGiven, rows, window, cx);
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
