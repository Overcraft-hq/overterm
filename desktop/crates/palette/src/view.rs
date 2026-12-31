//! The list as it lies over the window: the field, its tabs, the rows and the
//! keys at its foot.

use std::ops::Range;

use gpui::accesskit::Role;
use gpui::{
    Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    MouseDownEvent, Pixels, Render, ScrollHandle, SharedString, Stateful, Subscription, Task,
    WeakEntity, Window, deferred, div, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_palette::rank::{self, Group};
use overterm_window::{ChromeTheme, Workspace, over_card, over_field, over_ground, over_keys};

use crate::{Does, Entry, Typed};

const WIDE: Pixels = px(680.0);
const HIGH: Pixels = px(460.0);
const ROW: Pixels = px(34.0);
/// Whoever wants what is further down types a letter more.
const MOST: usize = 200;

const MAC: bool = cfg!(target_os = "macos");

/// A row's choices, listed in the place of the rows.
struct Choosing {
    title: SharedString,
    entries: Vec<Entry>,
}

/// What it lists.
pub(crate) struct Rows {
    pub entries: Vec<Entry>,
    /// Added as each comes.
    pub reading: Vec<Task<Vec<Entry>>>,
    pub typed: Option<Typed>,
    /// A line above the keys: the Start card's tip about the palette (T3).
    pub tip: Option<String>,
}

pub struct Palette {
    workspace: WeakEntity<Workspace>,
    theme: ChromeTheme,
    field: Entity<Field>,
    entries: Vec<Entry>,
    typed: Option<Typed>,
    tip: Option<String>,
    /// Those of `entries` that what is typed made.
    of_typed: Range<usize>,
    /// Until there are more of them.
    awaited: Option<Task<()>>,
    choosing: Option<Choosing>,
    /// None: All.
    scope: Option<Group>,
    /// Among those shown.
    at: usize,
    scroll: ScrollHandle,
    _reading: Vec<Task<()>>,
    _hearing: Subscription,
}

impl EventEmitter<DismissEvent> for Palette {}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Palette {
    pub(crate) fn new(
        workspace: WeakEntity<Workspace>,
        theme: ChromeTheme,
        rows: Rows,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Rows { entries, reading, typed, tip } = rows;
        let field = cx.new(|cx| Field::new("Type a command, a tab, a setting…", cx));
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.4),
        };
        field.update(cx, |it, _| it.colors = colors);
        let hearing =
            here::subscribe(&field, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Changed => {
                    this.ask_typed(cx);
                    this.at = 0;
                    this.scroll.scroll_to_item(0);
                    cx.notify();
                }
                FieldEvent::Copied(_) | FieldEvent::Pasted => {
                    let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
                }
                FieldEvent::Entered(_) | FieldEvent::Escaped => {}
            });
        let reading = reading
            .into_iter()
            .map(|task| {
                cx.spawn(async move |this, cx| {
                    let more = task.await;
                    let _ = this.update(cx, |this, cx| {
                        this.entries.extend(more);
                        cx.notify();
                    });
                })
            })
            .collect();
        let mut this = Self {
            workspace,
            theme,
            field,
            of_typed: entries.len()..entries.len(),
            entries,
            typed,
            tip,
            awaited: None,
            choosing: None,
            scope: None,
            at: 0,
            scroll: ScrollHandle::new(),
            _reading: reading,
            _hearing: hearing,
        };
        // What nothing typed makes: the history's newest, last before anything is typed.
        this.ask_typed(cx);
        this
    }

    /// Has the rows of what is typed made anew.
    fn ask_typed(&mut self, cx: &mut Context<Self>) {
        let Some(typed) = self.typed.clone().filter(|_| self.choosing.is_none()) else { return };
        let (made, more) = typed(&self.query(cx), cx);
        self.entries.drain(self.of_typed.clone());
        let from = self.entries.len();
        self.entries.extend(made);
        self.of_typed = from..self.entries.len();
        self.awaited = more.map(|more| {
            cx.spawn(async move |this, cx| {
                more.await;
                let _ = this.update(cx, |this, cx| {
                    this.ask_typed(cx);
                    cx.notify();
                });
            })
        });
    }

    /// What is listed now: the rows, or a row's choices.
    fn list(&self) -> &[Entry] {
        self.choosing.as_ref().map_or(&self.entries, |it| &it.entries)
    }

    fn query(&self, cx: &gpui::App) -> String {
        self.field.read(cx).text().to_owned()
    }

    /// Those shown, best first, as places in [`Self::list`].
    fn shown(&self, cx: &gpui::App) -> Vec<usize> {
        let scope = self.scope.filter(|_| self.choosing.is_none());
        let mut shown = rank::rank(self.list(), &self.query(cx), scope);
        shown.truncate(MOST);
        shown
    }

    /// The field's tabs past All: each group of `Group::SCOPES` with a row.
    fn scopes(&self) -> Vec<Group> {
        let has = |group: &Group| self.entries.iter().any(|it| it.group == *group);
        Group::SCOPES.into_iter().filter(has).collect()
    }

    fn marked(&self, cx: &gpui::App) -> Option<Entry> {
        let at = *self.shown(cx).get(self.at)?;
        self.list().get(at).cloned()
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let last = self.shown(cx).len().saturating_sub(1);
        self.at = self.at.saturating_add_signed(by).min(last);
        self.scroll.scroll_to_item(self.at);
        cx.notify();
    }

    /// From All to the next tab, and around.
    fn step_scope(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.choosing.is_some() {
            return;
        }
        let all: Vec<Option<Group>> =
            std::iter::once(None).chain(self.scopes().into_iter().map(Some)).collect();
        let now = all.iter().position(|it| *it == self.scope).unwrap_or(0);
        let count = isize::try_from(all.len()).unwrap_or(1);
        let next = (isize::try_from(now).unwrap_or(0) + by).rem_euclid(count);
        self.set_scope(all[usize::try_from(next).unwrap_or(0)], cx);
    }

    fn set_scope(&mut self, scope: Option<Group>, cx: &mut Context<Self>) {
        self.scope = scope;
        self.at = 0;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.field.read(cx).is_composing() {
            return;
        }
        let held = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "up" => self.step(-1, cx),
            "down" => self.step(1, cx),
            "pageup" => self.step(-8, cx),
            "pagedown" => self.step(8, cx),
            "tab" if held.shift => self.step_scope(-1, cx),
            "tab" => self.step_scope(1, cx),
            "enter" => self.choose(held.alt, window, cx),
            "escape" if !self.field.read(cx).text().is_empty() => {
                self.field.update(cx, |field, cx| field.set_text("", cx));
                self.ask_typed(cx);
                self.at = 0;
                cx.notify();
            }
            "escape" if self.choosing.is_some() => {
                self.choosing = None;
                self.ask_typed(cx);
                self.at = 0;
                cx.notify();
            }
            "escape" => cx.emit(DismissEvent),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    /// Does the marked row: the list gone first, so that a command is done to
    /// what had the keyboard. A row with choices lists them.
    fn choose(&mut self, alternate: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.marked(cx) else { return };
        let run = match (alternate, entry.alternate, entry.does) {
            (true, Some((_, run)), _) => run,
            (true, None, _) => return,
            (false, _, Does::Run(run)) => run,
            (false, _, Does::Choose(entries)) => {
                self.choosing = Some(Choosing { title: entry.title, entries });
                self.at = 0;
                self.field.update(cx, |field, cx| field.set_text("", cx));
                return cx.notify();
            }
        };
        cx.emit(DismissEvent);
        window.defer(cx, move |window, cx| run(window, cx));
    }

    /// The marked row's Forget: out of the history, and out of the list.
    pub(crate) fn forget_marked(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(forget) = self.marked(cx).and_then(|it| it.forget) else { return false };
        forget(cx);
        self.ask_typed(cx);
        let last = self.shown(cx).len().saturating_sub(1);
        self.at = self.at.min(last);
        cx.notify();
        true
    }

    /// A scenario's press: `palette.forget`, the marked row's Forget.
    pub(crate) fn press(&mut self, id: &str, cx: &mut Context<Self>) -> Option<Result<(), String>> {
        match id {
            "palette.forget" => Some(match self.forget_marked(cx) {
                true => Ok(()),
                false => Err("the marked row has no Forget".into()),
            }),
            _ => None,
        }
    }

    /// What is shown, a line a row, the marked one with `> `.
    #[cfg(test)]
    pub(crate) fn lines(&self, cx: &gpui::App) -> Vec<String> {
        let shown = self.shown(cx).into_iter().enumerate();
        let sign = |at| if at == self.at { "> " } else { "" };
        shown.map(|(at, it)| format!("{}{}", sign(at), self.list()[it].title)).collect()
    }

    /// What a scenario reads: the field, its tab, and the rows shown, each with
    /// its group, where it is and its key; the one Return does selected.
    pub(crate) fn describe(&self, window: &Window, cx: &gpui::App) -> overterm_window::Node {
        use overterm_window::Node;
        let mut field = Node::new("field").id("palette.field").text(self.field.read(cx).text());
        if self.field.focus_handle(cx).contains_focused(window, cx) {
            field = field.state("focused");
        }
        let scope = self.scope.map_or("All", Group::title);
        let mut node = Node::new("palette").id("palette").child(field);
        node = node.child(Node::new("tab").id("palette.scope").text(scope));
        for (at, index) in self.shown(cx).into_iter().enumerate() {
            let entry = &self.list()[index];
            let mut words = format!("{} · {}", entry.title, entry.group.title());
            if let Some(subtitle) = &entry.subtitle {
                words.push_str(&format!(" · {subtitle}"));
            }
            if let Some(key) = &entry.key {
                words.push_str(&format!(" · {key}"));
            }
            let mut row = Node::new("row").id(&format!("palette.row.{}", entry.id)).text(&words);
            if at == self.at {
                row = row.state("selected");
            }
            if entry.is_failed {
                row = row.state("failed");
            }
            node = node.child(row);
        }
        if self.marked(cx).is_some_and(|it| it.forget.is_some()) {
            node = node.child(Node::new("button").id("palette.forget").text("Forget"));
        }
        if let Some(tip) = &self.tip {
            node = node.child(Node::new("text").id("palette.tip").text(tip));
        }
        node
    }

    #[cfg(test)]
    pub(crate) fn scope_titles(&self) -> (Option<&'static str>, Vec<&'static str>) {
        (self.scope.map(Group::title), self.scopes().into_iter().map(Group::title).collect())
    }

    // Drawing.

    fn row(&self, at: usize, entry: &Entry, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let (theme, is_it) = (self.theme, at == self.at);
        let tag = self.scope.is_none().then(|| {
            let tag = div().flex_none().w(px(76.0)).truncate().text_size(px(10.5));
            tag.text_color(theme.text3).child(entry.group.title())
        });
        let failed = entry.is_failed.then(|| {
            let failed = div().flex_none().text_size(px(10.5)).text_color(theme.orange_text);
            failed.child("failed")
        });
        let subtitle = entry.subtitle.clone().map(|it| {
            let subtitle = div().flex_1().min_w_0().truncate().text_size(px(11.0));
            subtitle.text_color(theme.text3).child(it)
        });
        let key = entry.key.clone().map(|it| {
            let key = div().flex_none().text_size(px(11.0)).text_color(theme.text2);
            key.child(it)
        });
        let says = [Some(entry.title.to_string()), entry.subtitle.clone(), entry.key.clone()];
        let says = says.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let says = format!("{}, {says}", entry.group.title());
        div()
            .id(("entry", at))
            .role(Role::ListBoxOption)
            .aria_label(says)
            .aria_selected(is_it)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .h(ROW)
            .px(px(10.0))
            .rounded(px(6.0))
            .when(is_it, |it| it.bg(theme.row_selected))
            .children(tag)
            .child(div().flex_none().max_w(px(300.0)).truncate().child(entry.title.clone()))
            .children(failed)
            .children(subtitle)
            .when(entry.subtitle.is_none(), |it| it.child(div().flex_1()))
            .children(key)
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.at != at {
                    this.at = at;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.at = at;
                this.choose(false, window, cx);
            }))
    }

    /// All, then each group with a row, each with how many the query finds.
    fn tabs(&self, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let theme = self.theme;
        let query = self.query(cx);
        let all = std::iter::once(None).chain(self.scopes().into_iter().map(Some));
        let tabs = all.enumerate().map(|(at, group)| {
            let is_it = self.scope == group;
            let count = rank::count(&self.entries, &query, group);
            let name = group.map_or("All", Group::title);
            div()
                .id(("scope", at))
                .role(Role::Tab)
                .aria_label(format!("{name}, {count}"))
                .aria_selected(is_it)
                .flex()
                .flex_none()
                .gap(px(4.0))
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .text_size(px(11.0))
                .when(is_it, |it| it.bg(theme.row_selected).font_weight(FontWeight::SEMIBOLD))
                .child(name)
                .child(div().text_color(theme.text3).child(count.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| this.set_scope(group, cx)))
        });
        div()
            .id("scopes")
            .role(Role::TabList)
            .flex()
            .flex_none()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(5.0))
            .border_b_1()
            .border_color(theme.border)
            .overflow_x_scroll()
            .children(tabs)
    }

    /// Forget, at the foot's end while a history row is marked.
    fn forget_button(&self, cx: &Context<Self>) -> Option<Stateful<gpui::Div>> {
        self.marked(cx).and_then(|it| it.forget)?;
        let theme = self.theme;
        let words = "Out of Overterm's command history — the shell's own is left alone";
        Some(
            div()
                .id("forget")
                .role(Role::Button)
                .aria_label("Forget")
                .ml_auto()
                .px(px(6.0))
                .rounded(px(4.0))
                .text_color(theme.accent)
                .hover(move |it| it.bg(theme.row_hovered))
                .child("Forget")
                .tooltip(overterm_window::tip(words, &theme))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.forget_marked(cx);
                })),
        )
    }

    fn keys(&self, cx: &Context<Self>) -> Vec<(&'static str, SharedString)> {
        let [enter, alt, tab, escape] = match MAC {
            true => ["↩", "⌥↩", "⇥", "esc"],
            false => ["Enter", "Alt+Enter", "Tab", "Esc"],
        };
        let marked = self.marked(cx);
        let verb: SharedString = match &marked {
            Some(Entry { does: Does::Choose(_), .. }) => "Choose".into(),
            Some(it) => capitalized(it.verb.unwrap_or("open")).into(),
            None => SharedString::default(),
        };
        let mut keys = Vec::new();
        if marked.is_some() {
            keys.push((enter, verb));
        }
        if let Some((words, _)) = marked.as_ref().and_then(|it| it.alternate.as_ref()) {
            keys.push((alt, capitalized(words).into()));
        }
        if self.choosing.is_none() {
            keys.push((tab, "Next Tab".into()));
        }
        let back = if self.choosing.is_some() { "Back" } else { "Close" };
        keys.push((escape, back.into()));
        keys
    }
}

fn capitalized(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map(|it| it.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let query = self.query(cx);
        let shown = self.shown(cx);
        let nothing = shown.is_empty().then(|| {
            let words = if query.trim().is_empty() {
                "Nothing here".to_owned()
            } else {
                format!("Nothing matches “{}”", query.trim())
            };
            div().p(px(12.0)).text_color(theme.text3).child(words)
        });
        let cx: &Context<Self> = cx;
        let list = self.list();
        let rows: Vec<_> =
            shown.into_iter().enumerate().map(|(at, it)| self.row(at, &list[it], cx)).collect();
        let heading = self.choosing.as_ref().map(|it| {
            let heading = div().flex_none().px(px(12.0)).py(px(6.0)).text_size(px(11.0));
            heading
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text2)
                .child(it.title.clone())
        });
        let rows = div()
            .id("entries")
            .role(Role::ListBox)
            .aria_label("Commands")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .children(nothing);
        let tabs = self.choosing.is_none().then(|| self.tabs(cx));
        // The Start card's T3: where the old meaning of the palette's key went. No
        // button; it goes after the third showing.
        let tip = self.tip.clone().map(|tip| {
            div()
                .id("palette.tip")
                .flex_none()
                .px(px(16.0))
                .pt(px(8.0))
                .text_size(px(11.0))
                .text_color(theme.text2)
                .child(tip)
        });
        let card = over_card("Command Palette", (WIDE, HIGH), window, &theme)
            .text_size(px(12.5))
            .child(over_field(&self.field, &theme))
            .children(tabs)
            .children(heading)
            .child(rows)
            .children(tip)
            .child(over_keys(self.keys(cx), &theme).children(self.forget_button(cx)));
        let ground = over_ground(card).capture_key_down(cx.listener(Self::key)).on_any_mouse_down(
            cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }),
        );
        deferred(ground).with_priority(1)
    }
}
