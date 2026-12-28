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
use overterm_window::{ChromeTheme, Icon, button, color, icon, plain, status as tones, tip};

use crate::page::{Phase, ReviewPage};

/// Every row is this high: only those in sight are drawn.
pub const HIGH: f32 = 20.0;
/// The file list's width.
const LIST: f32 = 290.0;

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
            .child(self.small().child(format!("{count}  +{added} −{removed}")))
            .child(reload)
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

    fn side(&self, line: Option<&Line>, is_old: bool) -> Div {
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
        let text: SharedString = line.map(|it| it.text.clone()).unwrap_or_default().into();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .overflow_hidden()
            .when_some(ground, |it, ground| it.bg(ground))
            .child(
                div()
                    .flex_none()
                    .w(px(40.0))
                    .text_right()
                    .text_color(theme.text3)
                    .child(number.map(|it| it.to_string()).unwrap_or_default()),
            )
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

    fn diff_rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        _: &mut Context<Self>,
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
                .child(self.side(row.left.as_ref(), true))
                .child(div().flex_none().w(px(1.0)).h_full().bg(theme.divider))
                .child(self.side(row.right.as_ref(), false))
                .into_any_element()
        };
        let rows = sides.rows.get(range.clone()).unwrap_or_default();
        rows.iter().enumerate().map(|(at, it)| row(range.start + at, it)).collect()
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
        if event.keystroke.modifiers.modified() || !self.focus.is_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "j" | "down" => self.select_file(1, cx),
            "k" | "up" => self.select_file(-1, cx),
            "n" => self.move_to_change(1, cx),
            "p" => self.move_to_change(-1, cx),
            "v" => self.toggle_viewed(None, cx),
            "/" => self.focus_filter(window, cx),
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
            Some(Ok(sides)) => sides.rows.len(),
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
            .flex()
            .flex_col()
            .flex_none()
            .w(px(LIST))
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
            );
        let diff = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .children(note)
            .child(
                uniform_list("review diff", count, cx.processor(Self::diff_rows))
                    .track_scroll(&self.diff_scroll)
                    .flex_1()
                    .min_h_0(),
            )
            .children(cut);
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
            .child(div().flex().flex_1().min_h_0().child(list).child(diff))
    }
}
