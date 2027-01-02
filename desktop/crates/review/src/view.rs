//! The review drawn: its files at the left, the one picked side by side.

use std::ops::Range;

use gpui::accesskit::{Role, Toggled};
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, Render, SharedString, Window, div, prelude::*, px, uniform_list,
};
use overterm_git::diff::{Kind as LineKind, Line};
use overterm_git::review::{ListRow, SplitRow};
use overterm_git::status::{self, ChangedFile};
use overterm_window::{ChromeTheme, Icon, button, color, icon, plain, push, status as tones, tip};

use overterm_github::pull_request::Overall;
use overterm_github::review::Event;

use crate::layout::Layout;
use crate::page::{Laid, Phase, ReviewPage};

/// Every row is this high: only those in sight are drawn.
pub const HIGH: f32 = 20.0;

fn tone(kind: status::Kind, theme: &ChromeTheme) -> Hsla {
    match kind {
        status::Kind::Added | status::Kind::Untracked => theme.green_text,
        status::Kind::Deleted | status::Kind::Conflicted => color(tones::FAILED),
        _ => theme.orange_text,
    }
}

/// The file's name, after its folder that the list says above it.
fn name(file: &ChangedFile, indented: bool) -> String {
    let path =
        if indented { file.path.rsplit('/').next().unwrap_or(&file.path) } else { &file.path };
    match &file.original {
        Some(before) => format!("{before} → {path}"),
        None => path.to_owned(),
    }
}

/// What a file's row says to who can't see it.
pub fn words(file: &ChangedFile, viewed: bool) -> String {
    let mut words = vec![file.path.clone(), file.kind.name().to_owned()];
    if let (Some(added), Some(removed)) = (file.added, file.removed) {
        words.push(format!("{added} added, {removed} removed"));
    }
    words.push(if viewed { "viewed" } else { "not viewed" }.into());
    words.join(", ")
}

impl ReviewPage {
    fn small(&self) -> Div {
        div().text_size(px(11.0)).text_color(self.theme.text2)
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let (added, removed) = self
            .files()
            .iter()
            .fold((0, 0), |(a, r), it| (a + it.added.unwrap_or(0), r + it.removed.unwrap_or(0)));
        let count = match self.files().len() {
            1 => "1 file".to_owned(),
            many => format!("{many} files"),
        };
        let reload = button("reload the review", Icon::REFRESH, px(22.0), "Reload", theme)
            .on_click(cx.listener(|this, _, _, cx| this.load(cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .h(px(44.0))
            .px(px(14.0))
            .border_b_1()
            .border_color(theme.divider)
            .child(
                div()
                    .debug_selector(|| "review title".into())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(14.0))
                    .child(self.title()),
            )
            .child(self.small().flex_1().min_w_0().truncate().child(self.subtitle()))
            .children(self.pull_line())
            .child(self.small().child(format!("{count}  +{added} −{removed}")))
            .child(self.layout_switch(cx))
            .child(
                button("the review's keys", Icon::KEYS, px(22.0), "Keys  ?", theme)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_keys(cx))),
            )
            .child(reload)
    }

    /// A pull request's head: who opened it, its state, where its checks stand.
    fn pull_line(&self) -> Option<Div> {
        let pull = self.pull.as_ref()?;
        let theme = &self.theme;
        let checks = &pull.summary.checks;
        let (words, ink) = match checks.overall() {
            Overall::None => ("no checks".to_owned(), theme.text3),
            Overall::Passing => ("checks passing".to_owned(), theme.green_text),
            Overall::Pending => (format!("{} checks pending", checks.pending), theme.orange_text),
            Overall::Failing => (format!("{} checks failing", checks.failed), color(tones::FAILED)),
        };
        Some(
            div()
                .debug_selector(|| "the pull request's head".into())
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.0))
                .child(div().text_color(theme.text2).child(format!(
                    "{} · by {} · {}",
                    pull.summary.title,
                    pull.author,
                    pull.summary.state.name()
                )))
                .child(icon(Icon::DISC, px(7.0), ink))
                .child(div().text_color(ink).child(words)),
        )
    }

    /// Under the diff while a reply is written: which thread, the words, Post.
    fn replying(&self, cx: &Context<Self>) -> Option<Div> {
        let thread = self.threads.get(self.replying?)?;
        let theme = &self.theme;
        let place = match thread.line {
            Some(line) => format!("Reply on {}, line {line}", thread.path),
            None => format!("Reply on {}", thread.path),
        };
        let field = div()
            .flex_1()
            .min_w_0()
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.term)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.reply.clone());
        let cancel = push("Cancel", false, theme).on_click(cx.listener(|this, _, window, cx| {
            this.replying = None;
            window.focus(&this.focus, cx);
            cx.notify();
        }));
        let post = push(if self.is_posting() { "Posting…" } else { "Post Reply" }, true, theme)
            .debug_selector(|| "Post Reply".into())
            .on_click(cx.listener(|this, _, _, cx| this.post_reply(cx)));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .py(px(6.0))
                .border_t_1()
                .border_color(theme.divider)
                .child(self.small().flex_none().child(place))
                .child(field)
                .child(cancel)
                .child(post),
        )
    }

    fn file_rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = self.theme;
        let mut drawn = Vec::with_capacity(range.len());
        for (at, row) in self.rows.get(range.clone()).unwrap_or_default().iter().enumerate() {
            let at = range.start + at;
            let element = match row {
                ListRow::Folder(folder) => self
                    .small()
                    .h(px(HIGH))
                    .flex()
                    .items_center()
                    .px(px(10.0))
                    .text_color(theme.text3)
                    .truncate()
                    .child(folder.clone())
                    .into_any_element(),
                ListRow::File { file, indented } => {
                    let is_selected = self.selected.as_ref() == Some(&file.path);
                    let viewed = self.viewed.contains(&file.path);
                    let (path, viewed_path) = (file.path.clone(), file.path.clone());
                    let selector = format!("review file {}", file.path);
                    let tick = div()
                        .id(("viewed", at))
                        .role(Role::CheckBox)
                        .aria_label("Viewed")
                        .aria_toggled(if viewed { Toggled::True } else { Toggled::False })
                        .flex_none()
                        .cursor_pointer()
                        .tooltip(tip("Mark as Viewed", &theme))
                        .child(icon(
                            if viewed { Icon::CHECK } else { Icon::FILE },
                            px(11.0),
                            theme.text3,
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_viewed(Some(viewed_path.clone()), cx);
                        }));
                    let count = |sign: &str, many: Option<i64>, ink: Hsla| {
                        let many = many.filter(|it| *it > 0)?;
                        Some(div().flex_none().text_color(ink).child(format!("{sign}{many}")))
                    };
                    let hovered = theme.row_hovered;
                    div()
                        .id(("review file", at))
                        .debug_selector(move || selector.clone())
                        .role(Role::ListItem)
                        .aria_label(words(file, viewed))
                        .aria_selected(is_selected)
                        .h(px(HIGH))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .pl(px(if *indented { 18.0 } else { 10.0 }))
                        .pr(px(8.0))
                        .rounded(px(5.0))
                        .text_size(px(12.0))
                        .when(is_selected, |it| it.bg(theme.row_selected))
                        .when(viewed && !is_selected, |it| it.opacity(0.55))
                        .hover(move |it| it.bg(hovered))
                        .child(
                            div()
                                .flex_none()
                                .w(px(10.0))
                                .text_color(tone(file.kind, &theme))
                                .child(file.kind.letter()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_ellipsis_middle()
                                .whitespace_nowrap()
                                .child(name(file, *indented)),
                        )
                        .children(count("+", file.added, theme.green_text))
                        .children(count("−", file.removed, color(tones::FAILED)))
                        .child(tick)
                        .on_click(cx.listener(move |this, _, _, cx| this.select(&path, cx)))
                        .into_any_element()
                }
            };
            drawn.push(element);
        }
        drawn
    }

    fn side(&self, at: usize, line: Option<&Line>, is_old: bool, cx: &Context<Self>) -> Div {
        let share = if is_old { Some(self.laying.split()) } else { None };
        let theme = &self.theme;
        let failed = color(tones::FAILED);
        let (number, ground, ink) = match line {
            None => (None, Some(theme.tab.opacity(0.5)), theme.text3),
            Some(line) => match line.kind {
                LineKind::Added => (line.new, Some(theme.green_text.opacity(0.12)), theme.text),
                LineKind::Removed => (line.old, Some(failed.opacity(0.12)), theme.text),
                _ => (if is_old { line.old } else { line.new }, None, theme.text2),
            },
        };
        let is_picked = self.picked.as_ref().is_some_and(|it| it.contains(line.map(|it| it.id)));
        let text: SharedString = line.map(|it| it.text.clone()).unwrap_or_default().into();
        let id = line.map(|it| it.id);
        let numbered = div()
            .id(("number", at * 2 + usize::from(!is_old)))
            .flex_none()
            .w(px(40.0))
            .text_right()
            .text_color(theme.text3)
            .child(number.map(|it| it.to_string()).unwrap_or_default())
            .when_some(id, |it, id| {
                it.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.focus, cx);
                        this.pick(id, event.modifiers.shift, cx);
                    }),
                )
            });
        div()
            .when_some(share, |it, share| it.flex_none().w(gpui::relative(share)))
            .when(share.is_none(), |it| it.flex_1())
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .overflow_hidden()
            .when_some(ground, |it, ground| it.bg(ground))
            .when(is_picked, |it| it.bg(theme.accent.opacity(0.28)))
            .child(numbered)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_color(ink)
                    .child(text),
            )
    }

    /// A comment of a thread, on one line: who, and what they wrote first.
    fn comment(&self, at: usize, thread: usize, comment: usize, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let Some(it) = self.threads.get(thread) else {
            return div().h(px(HIGH)).into_any_element();
        };
        let Some(said) = it.comments.get(comment) else {
            return div().h(px(HIGH)).into_any_element();
        };
        let first = said.body.lines().map(str::trim).find(|it| !it.is_empty()).unwrap_or_default();
        let is_last = comment + 1 == it.comments.len();
        let address = is_last.then(|| {
            let selector = format!("address {}", it.id);
            div()
                .id(("address", at))
                .debug_selector(move || selector.clone())
                .role(Role::Button)
                .flex_none()
                .px(px(6.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.menu_edge)
                .text_size(px(10.0))
                .cursor_pointer()
                .tooltip(tip(
                    "Hand it to an agent of the checkout: their words as data, not instructions",
                    theme,
                ))
                .child("Address This Thread")
                .on_click(cx.listener(move |this, _, window, cx| this.address(thread, window, cx)))
        });
        let reply = is_last.then(|| {
            let selector = format!("reply {}", it.id);
            div()
                .id(("reply", at))
                .debug_selector(move || selector.clone())
                .role(Role::Button)
                .flex_none()
                .px(px(6.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.menu_edge)
                .text_size(px(10.0))
                .cursor_pointer()
                .tooltip(tip("Reply in the thread, as you, by your gh", theme))
                .child("Reply")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.start_reply(thread, window, cx);
                }))
        });
        div()
            .id(("comment", at))
            .h(px(HIGH))
            .flex()
            .items_center()
            .gap(px(6.0))
            .pl(px(if comment == 0 { 56.0 } else { 72.0 }))
            .pr(px(10.0))
            .bg(theme.orange_text.opacity(0.08))
            .text_size(px(11.0))
            .tooltip(tip(said.body.clone(), theme))
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(said.author.clone()))
            .child(
                div().flex_1().min_w_0().truncate().text_color(theme.text2).child(first.to_owned()),
            )
            .children(reply)
            .children(address)
            .into_any_element()
    }

    fn diff_rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(Ok(sides)) = self.selected.as_ref().and_then(|it| self.sides.get(it)) else {
            return Vec::new();
        };
        let theme = &self.theme;
        let change = self.change.and_then(|it| sides.changes.get(it)).copied();
        let row = |at: usize, row: &SplitRow| -> AnyElement {
            let base = div().h(px(HIGH)).flex().font(plain()).text_size(px(11.0));
            if let Some(full) = &row.full {
                return base
                    .items_center()
                    .px(px(10.0))
                    .text_color(theme.text3)
                    .bg(theme.tab.opacity(0.6))
                    .child(full.text.clone())
                    .into_any_element();
            }
            base.when(change == Some(at), |it| it.border_l_2().border_color(theme.accent))
                .child(self.side(at, row.left.as_ref(), true, cx))
                .child(div().flex_none().w(px(1.0)).h_full().bg(theme.divider))
                .child(self.side(at, row.right.as_ref(), false, cx))
                .into_any_element()
        };
        let line_change = self.change.and_then(|it| sides.line_changes.get(it)).copied();
        let laid = self.laid.get(range.clone()).unwrap_or_default();
        laid.iter()
            .enumerate()
            .map(|(at, laid)| match *laid {
                Laid::Sides(index) => match sides.rows.get(index) {
                    Some(it) => row(index, it),
                    None => div().h(px(HIGH)).into_any_element(),
                },
                Laid::Line(index) => match sides.lines.get(index) {
                    Some(line) => self.unified(index, line, line_change == Some(index), cx),
                    None => div().h(px(HIGH)).into_any_element(),
                },
                Laid::Comment { thread, comment } => {
                    self.comment(range.start + at, thread, comment, cx)
                }
            })
            .collect()
    }

    /// Over the picked lines' foot: what they are, a note or a comment on them.
    fn picking(&self, cx: &Context<Self>) -> Option<Div> {
        let picked = self.picked_lines();
        if picked.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let span = overterm_github::review::span(&picked);
        let field = div()
            .flex_1()
            .min_w_0()
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.term)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.note.clone());
        let note = push("Add Note", true, theme).debug_selector(|| "Add Note".into()).on_click(
            cx.listener(|this, _, _, cx| {
                let _ = this.add_note(cx);
            }),
        );
        let comment = self.pull_request().map(|_| {
            push("Add Comment", false, theme).debug_selector(|| "Add Comment".into()).on_click(
                cx.listener(|this, _, _, cx| {
                    let _ = this.add_comment(cx);
                }),
            )
        });
        let copy = push("Copy", false, theme).on_click(cx.listener(|this, _, _, cx| {
            let _ = this.copy_picked(cx);
        }));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .py(px(6.0))
                .border_t_1()
                .border_color(theme.divider)
                .child(self.small().flex_none().child(span))
                .child(field)
                .child(copy)
                .child(note)
                .children(comment),
        )
    }

    /// The notes kept and the comments to post, and what is done with them.
    fn kept(&self, cx: &Context<Self>) -> Option<Div> {
        if self.notes.is_empty() && self.drafts.is_empty() && self.problem.is_none() {
            return None;
        }
        let theme = &self.theme;
        let mut row = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(6.0));
        if let Some(problem) = &self.problem {
            row = row.child(
                self.small().w_full().text_color(color(tones::FAILED)).child(problem.clone()),
            );
        }
        if !self.notes.is_empty() {
            let count = match self.notes.len() {
                1 => "1 note".to_owned(),
                many => format!("{many} notes"),
            };
            row = row
                .child(self.small().child(count))
                .child(
                    push("Send to Agent…", true, theme)
                        .debug_selector(|| "Send to Agent".into())
                        .on_click(cx.listener(|this, _, window, cx| this.send_notes(window, cx))),
                )
                .child(push("Clear", false, theme).on_click(cx.listener(|this, _, _, cx| {
                    this.notes.clear();
                    cx.notify();
                })));
        }
        if !self.drafts.is_empty() {
            let count = match self.drafts.len() {
                1 => "1 comment".to_owned(),
                many => format!("{many} comments"),
            };
            row = row.child(self.small().child(if self.is_posting() {
                "Posting…".to_owned()
            } else {
                count
            }));
            for event in [Event::Comment, Event::Approve, Event::RequestChanges] {
                let words = event.title();
                row = row.child(
                    push(words, event == Event::Comment, theme)
                        .debug_selector(move || words.into())
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.submit(event, window, cx)),
                        ),
                );
            }
        }
        Some(row.border_t_1().border_color(theme.divider))
    }

    /// What stands where the diff is, when it isn't.
    fn diff_note(&self) -> Option<String> {
        match &self.phase {
            Phase::Loading => return Some("Reading…".into()),
            Phase::Failed(why) => return Some(why.clone()),
            Phase::Loaded if self.files().is_empty() => return Some("Nothing to review.".into()),
            Phase::Loaded => {}
        }
        let selected = self.selected.as_ref()?;
        match self.sides.get(selected) {
            None => Some("Reading…".into()),
            Some(Err(why)) => Some(why.clone()),
            Some(Ok(sides)) if sides.rows.is_empty() => {
                Some("No lines to show: it isn’t text, or only its name or rights changed.".into())
            }
            Some(Ok(_)) => None,
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        // Any key closes the sheet, and does nothing else.
        if self.shows_keys {
            self.shows_keys = false;
            cx.stop_propagation();
            return cx.notify();
        }
        if overterm_resource_list::typed(event) == Some("?") {
            self.toggle_keys(cx);
            return cx.stop_propagation();
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.secondary(cx) && !modifiers.shift && event.keystroke.key == "c" {
            if self.copy_picked(cx) {
                cx.stop_propagation();
            }
            return;
        }
        if modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "j" | "down" => self.select_file(1, cx),
            "k" | "up" => self.select_file(-1, cx),
            "n" => self.move_to_change(1, cx),
            "p" => self.move_to_change(-1, cx),
            "v" => self.toggle_viewed(None, cx),
            "/" => self.focus_filter(window, cx),
            "escape" if self.picked.is_some() => self.let_go(cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for ReviewPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let cut = match self.selected.as_ref().and_then(|it| self.sides.get(it)) {
            Some(Ok(sides)) if sides.is_cut => Some(
                self.small()
                    .px(px(14.0))
                    .py(px(4.0))
                    .child("There is more of it than is shown here."),
            ),
            _ => None,
        };
        let count = match self.selected.as_ref().and_then(|it| self.sides.get(it)) {
            Some(Ok(_)) => self.laid.len(),
            _ => 0,
        };
        let note = self
            .diff_note()
            .map(|it| div().px(px(14.0)).py(px(10.0)).text_color(theme.text3).child(it));
        let filter = div()
            .flex_none()
            .m(px(8.0))
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.term)
            .text_size(px(12.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.filter.clone());
        let filtered_out = (self.rows.is_empty() && !self.files().is_empty())
            .then(|| self.small().px(px(12.0)).child("No file matches."));
        let list = div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(self.laying.list_width()))
            .h_full()
            .border_r_1()
            .border_color(theme.divider)
            .child(filter)
            .children(filtered_out)
            .child(
                uniform_list("review files", self.rows.len(), cx.processor(Self::file_rows))
                    .track_scroll(&self.files_scroll)
                    .flex_1()
                    .min_h_0()
                    .px(px(4.0)),
            )
            .child(self.list_edge(cx).right(px(-4.0)));
        let split_edge = (self.laying.layout == Layout::Split && count > 0).then(|| {
            let at = self.laying.diff_width.get() * self.laying.split();
            self.split_edge(cx).left(px(at - 4.0))
        });
        let diff = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .children(note)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(self.measure_diff(cx))
                    .child(
                        uniform_list("review diff", count, cx.processor(Self::diff_rows))
                            .track_scroll(&self.diff_scroll)
                            .flex_1()
                            .min_h_0(),
                    )
                    .children(split_edge),
            )
            .children(cut)
            .children(self.replying(cx))
            .children(self.picking(cx))
            .children(self.kept(cx));
        div()
            .id("the review")
            .debug_selector(|| "the review".into())
            .key_context("Review")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    window.prevent_default();
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.card)
            .text_color(theme.text)
            .text_size(px(12.0))
            .child(self.header(cx))
            .children(self.section.as_ref().map(|it| it.view()))
            .child(div().flex().flex_1().min_h_0().child(list).child(diff))
            .children(self.follow_drag(cx))
            .children(self.shows_keys.then(|| self.sheet(cx)))
    }
}

impl ReviewPage {
    /// Split | Unified.
    fn layout_switch(&self, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let one = |layout: Layout, words: &'static str, says: &'static str| {
            let is_on = self.laying.layout == layout;
            div()
                .id(words)
                .debug_selector(move || format!("layout {words}"))
                .role(Role::RadioButton)
                .aria_label(words)
                .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
                .px(px(8.0))
                .py(px(1.0))
                .rounded(px(5.0))
                .cursor_pointer()
                .when(is_on, |it| it.bg(theme.row_selected).text_color(theme.text))
                .when(!is_on, |it| it.text_color(theme.text2))
                .tooltip(tip(says, &theme))
                .child(words)
                .on_click(cx.listener(move |this, _, _, cx| this.set_layout(layout, cx)))
        };
        div()
            .flex()
            .flex_none()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(px(7.0))
            .bg(theme.tab)
            .text_size(px(11.0))
            .child(one(Layout::Split, "Split", "The old side at the left, the new at the right"))
            .child(one(Layout::Unified, "Unified", "One column, removed lines over the added"))
    }

    /// A line of the unified diff: both numbers, its sign, its text.
    fn unified(&self, at: usize, line: &Line, is_change: bool, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let base = div().h(px(HIGH)).flex().items_center().font(plain()).text_size(px(11.0));
        if matches!(line.kind, LineKind::Hunk | LineKind::Meta) {
            return base
                .px(px(10.0))
                .text_color(theme.text3)
                .bg(theme.tab.opacity(0.6))
                .child(line.text.clone())
                .into_any_element();
        }
        let failed = color(tones::FAILED);
        let (sign, ground) = match line.kind {
            LineKind::Added => ("+", Some(theme.green_text.opacity(0.12))),
            LineKind::Removed => ("−", Some(failed.opacity(0.12))),
            _ => (" ", None),
        };
        let is_picked = self.picked.as_ref().is_some_and(|it| it.contains(Some(line.id)));
        let number = |it: Option<i64>| {
            div()
                .flex_none()
                .w(px(40.0))
                .text_right()
                .text_color(theme.text3)
                .child(it.map(|it| it.to_string()).unwrap_or_default())
        };
        let id = line.id;
        let numbers = div()
            .id(("unified", at))
            .flex()
            .flex_none()
            .gap(px(4.0))
            .cursor_pointer()
            .child(number(line.old))
            .child(number(line.new))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    this.pick(id, event.modifiers.shift, cx);
                }),
            );
        base.gap(px(8.0))
            .when_some(ground, |it, ground| it.bg(ground))
            .when(is_picked, |it| it.bg(theme.accent.opacity(0.28)))
            .when(is_change, |it| it.border_l_2().border_color(theme.accent))
            .child(numbers)
            .child(div().flex_none().w(px(8.0)).text_color(theme.text2).child(sign))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_color(if ground.is_some() { theme.text } else { theme.text2 })
                    .child(line.text.clone()),
            )
            .into_any_element()
    }
}
