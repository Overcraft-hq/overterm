//! A list to choose from, at the pane's top, with a field to find in it:
//! problems, references, symbols. It has the keyboard while it is there, and
//! gives it back to the text.

use std::cmp::Reverse;
use std::ops::Range;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext as _, BoxShadow, Context, Entity, Focusable as _, FontWeight,
    HighlightStyle, Hsla, KeyDownEvent, MouseButton, Role, ScrollStrategy, SharedString,
    StyledText, Subscription, Task, UniformListScrollHandle, Window, div, point, prelude::*, px,
    uniform_list,
};
use gpui_base::input::{
    Enter, Escape, Input, InputAccessibility, InputEditorStyle, InputEvent, InputState, MoveDown,
    MovePageDown, MovePageUp, MoveUp,
};
use overterm_field::here;
use overterm_text::{Rope, Selection, Splice};

use crate::bridge::{Since, moved};
use crate::files::{Found, Listing};
use crate::look::Look;
use crate::matching::Matcher;
use crate::pane::EditorPane;
use crate::places::{self, Target};
use crate::problems::ProblemsOf;

/// As many are seen at once.
const SEEN: usize = 12;
const ROW: f32 = 26.;

/// What the field does to the rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    /// Those that have every word that is typed, as they were.
    AsGiven,
    /// The same, and more may come as the servers find it.
    Problems(ProblemsOf),
    /// Those whose text what is typed may stand for, the likeliest first.
    Ranked,
    /// What is typed is a line, and the only row is that one.
    Line,
    /// They are the likeliest of a checkout's files, found elsewhere.
    Files,
}

pub(crate) struct Row {
    /// What kind of thing it is, in a word.
    pub badge: SharedString,
    pub color: fn(&Look) -> Hsla,
    pub text: SharedString,
    pub detail: SharedString,
    pub goes: Goes,
}

/// What choosing a row does.
#[derive(Clone, Debug)]
pub(crate) enum Goes {
    /// Selects this in the text.
    Here(Selection),
    /// Into another file, which the owner opens.
    There(Target),
}

/// A row that is shown, and the letters of it that were typed.
struct Shown {
    row: usize,
    letters: Vec<Range<usize>>,
}

pub(crate) struct Picker {
    title: SharedString,
    /// Said where there is nothing.
    empty: SharedString,
    /// What it has, in a few words under it.
    pub summary: String,
    field: Entity<InputState>,
    pub order: Order,
    rows: Vec<Row>,
    shown: Vec<Shown>,
    chosen: usize,
    scroll: UniformListScrollHandle,
    /// The rows are still to come; and what was done to the text since they
    /// were asked for.
    waiting: Option<(Since, Task<()>)>,
    /// Return was pressed before they were here.
    is_picked: bool,
    /// What its rows are of, when they are files.
    pub listing: Option<Arc<Listing>>,
    _events: Subscription,
}

impl Picker {
    fn filter(&mut self, typed: &str, text: &Rope) {
        let typed = typed.trim();
        if self.order == Order::Line {
            self.rows = places::line_row(typed, text).into_iter().collect();
        }
        let all = self.rows.iter().enumerate();
        self.shown = match self.order {
            Order::AsGiven | Order::Problems(_) => {
                let typed = typed.to_lowercase();
                let has_all = |row: &Row| {
                    let whole = format!("{} {} {}", row.badge, row.detail, row.text);
                    let whole = whole.to_lowercase();
                    typed.split_whitespace().all(|word| whole.contains(word))
                };
                all.filter(|(_, row)| typed.is_empty() || has_all(row))
                    .map(|(row, _)| Shown { row, letters: Vec::new() })
                    .collect()
            }
            Order::Ranked if !typed.is_empty() => {
                let mut matcher = Matcher::new(typed);
                let mut found: Vec<_> = all
                    .filter_map(|(row, one)| {
                        let (score, letters) = matcher.matched(&one.text)?;
                        Some((score, Shown { row, letters }))
                    })
                    .collect();
                found.sort_by_key(|(score, _)| Reverse(*score));
                found.into_iter().map(|(_, shown)| shown).collect()
            }
            Order::Ranked | Order::Line | Order::Files => {
                all.map(|(row, _)| Shown { row, letters: Vec::new() }).collect()
            }
        };
        self.chosen = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    /// Its rows come later, with [`fill`](Self::fill).
    pub fn wait(&mut self, asking: Task<()>) {
        self.waiting = Some((Since::default(), asking));
    }

    pub fn fill(
        &mut self,
        rows: impl FnOnce(&Since) -> Vec<Row>,
        empty: &'static str,
        text: &Rope,
        cx: &App,
    ) {
        let (since, _asked) = self.waiting.take().unzip();
        self.rows = rows(&since.unwrap_or_default());
        self.empty = empty.into();
        let typed = self.typed(cx);
        self.filter(&typed, text);
    }

    /// Other rows in place of these, for what is typed; the chosen one is where
    /// it was in the list.
    pub fn renew(&mut self, rows: Vec<Row>, text: &Rope, cx: &App) {
        let chosen = self.chosen;
        self.rows = rows;
        let typed = self.typed(cx);
        self.filter(&typed, text);
        self.chosen = chosen.min(self.shown.len().saturating_sub(1));
        self.scroll.scroll_to_item(self.chosen, ScrollStrategy::Nearest);
    }

    pub fn type_in(
        &mut self,
        typed: &str,
        text: &Rope,
        window: &mut Window,
        cx: &mut Context<EditorPane>,
    ) {
        self.field.update(cx, |field, cx| {
            field.set_value(typed.to_owned(), window, cx);
        });
        self.filter(typed, text);
    }

    /// These rows, with the letters that were typed; `empty` when there are none.
    pub fn found(&mut self, found: Vec<Found>, empty: impl Into<SharedString>) {
        self.waiting = None;
        self.empty = empty.into();
        let (rows, letters): (Vec<_>, Vec<_>) = found.into_iter().unzip();
        self.rows = rows;
        let shown = letters.into_iter().enumerate();
        self.shown = shown.map(|(row, letters)| Shown { row, letters }).collect();
        self.chosen = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    pub fn typed(&self, cx: &App) -> String {
        self.field.read(cx).text().to_string()
    }

    fn go(&mut self, by: isize, turns: bool) {
        let Some(last) = self.shown.len().checked_sub(1) else { return };
        self.chosen = match self.chosen.checked_add_signed(by) {
            Some(at) if at <= last => at,
            Some(_) if turns => 0,
            None if turns => last,
            Some(_) => last,
            None => 0,
        };
        self.scroll.scroll_to_item(self.chosen, ScrollStrategy::Nearest);
    }

    /// What a screen reader is told of the chosen one.
    fn said(&self) -> SharedString {
        let Some(shown) = self.shown.get(self.chosen) else { return self.empty.clone() };
        let row = &self.rows[shown.row];
        let (at, all) = (self.chosen + 1, self.shown.len());
        format!("{}, {}, {}, {at} of {all}", row.text, row.badge, row.detail).into()
    }

    #[cfg(test)]
    pub fn empty(&self) -> SharedString {
        self.empty.clone()
    }

    /// Each as "badge|text|detail".
    #[cfg(test)]
    pub fn texts(&self) -> Vec<String> {
        let row = |shown: &Shown| {
            let row = &self.rows[shown.row];
            format!("{}|{}|{}", row.badge, row.text, row.detail)
        };
        self.shown.iter().map(row).collect()
    }
}

/// What lies over the text: a box in the look's colours.
pub(crate) fn raised(look: &Look) -> gpui::Div {
    div()
        .occlude()
        .rounded(px(8.))
        .border_1()
        .border_color(look.border)
        .bg(look.raised)
        .shadow(vec![BoxShadow {
            color: gpui::black().opacity(0.35),
            offset: point(px(0.), px(4.)),
            blur_radius: px(14.),
            spread_radius: px(0.),
            inset: false,
        }])
        .text_size(px(12.))
        .line_height(px(18.))
}

/// `text` with some of its letters bold.
pub(crate) fn marked(text: SharedString, letters: &[Range<usize>]) -> StyledText {
    let bold = HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() };
    StyledText::new(text).with_highlights(letters.iter().map(|range| (range.clone(), bold)))
}

impl EditorPane {
    /// Opens a list of `rows`; the one that is chosen is gone to.
    pub(crate) fn choose_from(
        &mut self,
        title: impl Into<SharedString>,
        empty: impl Into<SharedString>,
        order: Order,
        rows: Vec<Row>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_line() {
            return;
        }
        let title = title.into();
        let field = cx.new(|cx| {
            let mut field =
                InputState::new(window, cx).placeholder(title.clone()).context_menu(false);
            field.set_accessibility(
                InputAccessibility::new(Some(Role::SearchInput)).with_label(Some(title.clone())),
            );
            field
        });
        let events =
            here::subscribe(&field, window, cx, |pane, field, event, window, cx| match event {
                InputEvent::Change => {
                    let typed = field.read(cx).text().to_string();
                    let Some(picker) = &mut pane.picker else { return };
                    picker.is_picked = false;
                    if picker.order == Order::Files {
                        pane.rank_files(window, cx);
                    } else {
                        picker.filter(&typed, pane.document.buffer().text());
                        cx.notify();
                    }
                }
                // A click elsewhere; not when the whole window is left.
                InputEvent::Blur if window.is_window_active() => {
                    pane.picker = None;
                    cx.notify();
                }
                InputEvent::Blur | InputEvent::Focus | InputEvent::PressEnter { .. } => {}
            });
        field.update(cx, |field, cx| field.focus(window, cx));
        let mut picker = Picker {
            title,
            empty: empty.into(),
            summary: String::new(),
            field,
            order,
            rows,
            shown: Vec::new(),
            chosen: 0,
            scroll: UniformListScrollHandle::new(),
            waiting: None,
            is_picked: false,
            listing: None,
            _events: events,
        };
        picker.filter("", self.text());
        self.picker = Some(picker);
        cx.notify();
    }

    /// Whether there was a list to close.
    pub(crate) fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.picker.take().is_none() {
            return false;
        }
        window.focus(&self.view.focus_handle(cx), cx);
        cx.notify();
        true
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.picker else { return };
        // What was typed is to be found first.
        picker.is_picked = picker.waiting.is_some();
        if picker.is_picked {
            return;
        }
        let Some(shown) = picker.shown.get(picker.chosen) else { return };
        let goes = picker.rows[shown.row].goes.clone();
        self.close_picker(window, cx);
        self.go_as(goes, cx);
    }

    /// The rows are here, and Return came before them.
    pub(crate) fn pick_if_told(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.as_ref().is_some_and(|picker| picker.is_picked) {
            self.pick(window, cx);
        }
    }

    /// The text changed while a list of its places is open.
    pub(crate) fn picker_follows(&mut self, splices: &[Splice]) {
        let Some(picker) = &mut self.picker else { return };
        if let Some((since, _)) = &mut picker.waiting {
            since.push(splices);
        }
        for row in &mut picker.rows {
            if let Goes::Here(place) = &mut row.goes {
                let start = moved(splices, place.start, false);
                *place = start..moved(splices, place.end, true).max(start);
            }
        }
    }

    fn move_in_picker(&mut self, by: isize, turns: bool, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.picker {
            picker.go(by, turns);
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(crate) fn picker_box(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.picker.as_ref()?;
        let look = &self.look;
        picker.field.update(cx, |field, _| field.set_editor_style(field_style(look)));
        let (count, said) = (picker.shown.len(), picker.said());
        let at = if count == 0 { 0 } else { picker.chosen + 1 };
        let of = (picker.order != Order::Line).then(|| format!("{at}/{count}").into());
        let list = uniform_list(
            "rows",
            count,
            cx.processor(|pane, range: Range<usize>, _, cx| {
                range.filter_map(|index| pane.picker_row(index, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&picker.scroll)
        .flex_shrink_1()
        .min_h_0()
        .h(px(ROW * count.min(SEEN) as f32));
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(7.))
            .child(div().flex_1().min_w_0().overflow_hidden().child(Input::new(&picker.field)))
            .child(
                div()
                    .id("chosen")
                    .role(Role::Status)
                    .aria_label(said)
                    .flex_none()
                    .text_color(look.dim)
                    .children(of as Option<SharedString>),
            );
        let list = div()
            .id("list")
            .role(Role::ListBox)
            .aria_label(picker.title.clone())
            .flex()
            .flex_col()
            .min_h_0()
            .border_t_1()
            .border_color(look.border)
            .map(|area| match count {
                0 => area.px(px(10.)).py(px(6.)).text_color(look.dim).child(
                    if picker.rows.is_empty() { picker.empty.clone() } else { "No results".into() },
                ),
                _ => area.child(list),
            });
        let below = match picker.order {
            Order::Problems(of) => Some(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(4.))
                    .border_t_1()
                    .border_color(look.border)
                    .text_color(look.dim)
                    .child(div().flex_1().min_w_0().truncate().child(picker.summary.clone()))
                    .child(
                        self.button(
                            "other",
                            format!("{} (Tab)", of.other().name()),
                            of.other().name(),
                        )
                        .flex_none()
                        .on_click(cx.listener(|pane, _, window, cx| {
                            pane.list_other_problems(window, cx);
                        })),
                    ),
            ),
            _ => None,
        };
        Some(
            div()
                .absolute()
                .top(px(8.))
                .bottom(px(8.))
                .left(px(12.))
                .right(px(12.))
                .flex()
                .justify_center()
                .items_start()
                .child(
                    raised(look)
                        .flex()
                        .flex_col()
                        .w_full()
                        .max_w(px(620.))
                        .max_h_full()
                        .overflow_hidden()
                        .capture_action(cx.listener(|pane, _: &MoveUp, _, cx| {
                            pane.move_in_picker(-1, true, cx);
                        }))
                        .capture_action(cx.listener(|pane, _: &MoveDown, _, cx| {
                            pane.move_in_picker(1, true, cx);
                        }))
                        .capture_action(cx.listener(|pane, _: &MovePageUp, _, cx| {
                            pane.move_in_picker(-(SEEN as isize), false, cx);
                        }))
                        .capture_action(cx.listener(|pane, _: &MovePageDown, _, cx| {
                            pane.move_in_picker(SEEN as isize, false, cx);
                        }))
                        .capture_action(cx.listener(|pane, _: &Enter, window, cx| {
                            cx.stop_propagation();
                            pane.pick(window, cx);
                        }))
                        .capture_action(cx.listener(|pane, _: &Escape, window, cx| {
                            cx.stop_propagation();
                            pane.close_picker(window, cx);
                        }))
                        .capture_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                            let key = &event.keystroke;
                            if key.key == "tab" && !key.modifiers.modified() {
                                cx.stop_propagation();
                                pane.list_other_problems(window, cx);
                            }
                        }))
                        .child(head)
                        .child(list)
                        .children(below),
                )
                .into_any_element(),
        )
    }

    fn picker_row(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (picker, look) = (self.picker.as_ref()?, &self.look);
        let shown = picker.shown.get(index)?;
        let row = &picker.rows[shown.row];
        let is_chosen = index == picker.chosen;
        Some(
            div()
                .id(index)
                .role(Role::ListBoxOption)
                .aria_label(SharedString::from(format!("{}, {}", row.text, row.detail)))
                .aria_selected(is_chosen)
                .aria_position_in_set(index + 1)
                .aria_size_of_set(picker.shown.len())
                .flex()
                .items_center()
                .gap(px(8.))
                .w_full()
                .h(px(ROW))
                .px(px(10.))
                .when(is_chosen, |row| row.bg(look.selection))
                // The field keeps the keyboard.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |pane, _, window, cx| {
                    if let Some(picker) = &mut pane.picker {
                        picker.chosen = index;
                    }
                    pane.pick(window, cx);
                }))
                .when(!row.badge.is_empty(), |all| {
                    all.child(
                        div()
                            .flex_none()
                            .w(px(60.))
                            .truncate()
                            .text_color((row.color)(look))
                            .child(row.badge.clone()),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(marked(row.text.clone(), &shown.letters)),
                )
                .child(
                    div()
                        .flex_shrink_1()
                        .min_w_0()
                        .truncate()
                        .text_color(look.dim)
                        .child(row.detail.clone()),
                )
                .into_any_element(),
        )
    }
}

/// A field's in what lies over the text.
pub(crate) fn field_style(look: &Look) -> InputEditorStyle {
    InputEditorStyle {
        foreground: look.text,
        muted_foreground: look.dim,
        background: look.raised,
        selection: look.selection,
        caret: look.caret,
        ..Default::default()
    }
}
