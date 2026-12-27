//! Tab Peek: every tab of the strip at once, each as small as it has to be and
//! as it is now, to go to one of them.
//!
//! GPUI draws nothing smaller than it is, so a terminal draws a small picture of
//! itself (`TerminalSketch`), from the rows that it has shaped anyway. While they
//! are looked at no tab is drawn for itself, and none hears that its room is
//! another: four times a second it is looked whether one shows something else,
//! and only that one is drawn anew.

mod answers;
mod picture;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, DismissEvent, Div, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, Render, SharedString, Stateful, Subscription, Task, WeakEntity,
    Window, black, canvas, div, prelude::*, px,
};
use overterm_field::here;
use overterm_layout::{Focus, Peek as Grid, PeekCard, Rect, SplitTree, Tab, TabId, found};

use answers::Questions;
use picture::Pictures;

use crate::card::{RADIUS, button, card};
use crate::icons::{Icon, icon};
use crate::pane::Content;
use crate::splits::{Area, BAR, bounds, rect};
use crate::theme::{ChromeTheme, color, status};
use crate::tile;
use crate::workspace::Workspace;

/// How often it is looked for something new: enough to see that a program goes
/// on, for as many as there are.
pub(crate) const LOOKS: Duration = Duration::from_millis(250);

/// What was asked of a card.
pub(crate) enum Picked {
    Go(TabId),
    Close(TabId),
}

pub(crate) struct Peek {
    workspace: WeakEntity<Workspace>,
    focus: FocusHandle,
    /// Where the keyboard is.
    at: Option<TabId>,
    /// What was typed. The cards that it doesn't find stay where they are.
    query: String,
    /// The room there is, once drawn.
    area: Area,
    questions: Questions,
    pub(crate) pictures: Pictures,
    _looking: Task<()>,
    _observing: Subscription,
}

impl EventEmitter<DismissEvent> for Peek {}
impl EventEmitter<Picked> for Peek {}

impl Focusable for Peek {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Peek {
    fn new(
        workspace: &Entity<Workspace>,
        at: Option<TabId>,
        area: Area,
        cx: &mut Context<Self>,
    ) -> Self {
        let looking = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOKS).await;
                if this.update(cx, |this, cx| this.look(cx)).is_err() {
                    return;
                }
            }
        });
        Self {
            workspace: workspace.downgrade(),
            focus: cx.focus_handle(),
            at,
            query: String::new(),
            area,
            questions: Questions::default(),
            pictures: Pictures::default(),
            _looking: looking,
            _observing: cx.observe(workspace, |_, _, cx| cx.notify()),
        }
    }

    pub(crate) fn look(&mut self, cx: &mut Context<Self>) {
        self.read_questions(cx);
        self.pictures.look(cx);
    }

    /// A picture for each terminal that is shown.
    fn follow_panes(&mut self, workspace: &Entity<Workspace>, cx: &mut Context<Self>) {
        let it = workspace.read(cx);
        let tabs = it.tabs.drawn().into_iter().filter_map(|id| it.tabs.get(id));
        let panes = tabs.flat_map(Tab::shown);
        let panes = panes.filter_map(|id| Some((id, it.panes.get(&id)?.terminal()?.clone())));
        let (panes, part) = (panes.collect(), self.grid(it).part);
        self.pictures.follow(panes, part, cx);
    }

    fn grid(&self, it: &Workspace) -> Grid {
        let area = rect(self.area.get());
        Grid::new(&it.tabs.drawn(), area, (area.width, area.height))
    }

    /// Whether what was typed is in its name, in its folder's or its agent's.
    fn finds(&self, tab: TabId, it: &Workspace) -> bool {
        let Some(tab) = it.tabs.get(tab) else { return false };
        let folder = tab.directory.as_deref().and_then(|it| it.file_name());
        let agents = tab.panes.leaves().into_iter().filter_map(|id| it.panes.get(&id)?.agent());
        let is_found = |text: &str| found(&self.query, text).is_some();
        is_found(tab.title())
            || folder.is_some_and(|it| is_found(&it.to_string_lossy()))
            || agents.map(|it| it.name()).any(is_found)
    }

    /// Those that are found, in the order of the strip.
    pub fn found(&self, it: &Workspace) -> Vec<TabId> {
        it.tabs.drawn().into_iter().filter(|tab| self.finds(*tab, it)).collect()
    }

    #[cfg(test)]
    pub fn at(&self) -> Option<TabId> {
        self.at
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.upgrade() else { return };
        let it = workspace.read(cx);
        let held = event.keystroke.modifiers;
        if held.control || held.platform {
            return;
        }
        let key = event.keystroke.key.as_str();
        let to = match key {
            "left" => Some(Focus::Left),
            "right" => Some(Focus::Right),
            "up" => Some(Focus::Up),
            "down" => Some(Focus::Down),
            "tab" if held.shift => Some(Focus::Previous),
            "tab" => Some(Focus::Next),
            _ => None,
        };
        let found = self.found(it);
        if let Some(to) = to {
            let from = self.at.or(found.first().copied());
            let step = from.and_then(|from| self.grid(it).step(from, to, |it| found.contains(&it)));
            self.at = step.or(self.at);
        } else if key == "enter" || key == "space" {
            if let Some(at) = self.at.filter(|it| found.contains(it)) {
                cx.emit(Picked::Go(at));
            }
        } else if key == "escape" && self.query.is_empty() {
            cx.emit(DismissEvent);
        } else if key == "escape" {
            self.type_in(|query| query.clear(), &workspace, cx);
        } else if key == "backspace" {
            self.type_in(|query| _ = query.pop(), &workspace, cx);
        } else if let Ok(number @ 1..=9) = key.parse::<usize>() {
            if let Some(tab) = found.get(number - 1) {
                cx.emit(Picked::Go(*tab));
            }
        } else if let Some(typed) = event.keystroke.key_char.clone().filter(|_| !held.alt) {
            self.type_in(|query| query.push_str(&typed), &workspace, cx);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The keyboard stays where it is as long as that is found.
    fn type_in(
        &mut self,
        change: impl FnOnce(&mut String),
        workspace: &Entity<Workspace>,
        cx: &mut Context<Self>,
    ) {
        change(&mut self.query);
        let found = self.found(workspace.read(cx));
        if !self.at.is_some_and(|it| found.contains(&it)) {
            self.at = found.first().copied().or(self.at);
        }
    }

    // Drawing.

    /// What the tab shows, `part` of its size: `whole` is the room it has for
    /// itself.
    fn content(
        &self,
        tab: &Tab,
        part: f32,
        whole: Rect,
        it: &Workspace,
        cx: &Context<Self>,
    ) -> Div {
        let theme = it.theme;
        let tree = tab.zoomed.map_or_else(|| tab.panes.clone(), SplitTree::Leaf);
        let (places, _) = tree.layout(Rect::new(0.0, 0.0, whole.width, whole.height));
        let panes = places.into_iter().filter_map(|(id, place)| {
            let pane = it.panes.get(&id)?;
            // Its own bar is only so much of the card's ground.
            let bar = f32::from(BAR);
            let under =
                Rect::new(place.x, place.y + bar, place.width, (place.height - bar).max(0.0));
            let small = |one: Rect| {
                Rect::new(one.x * part, one.y * part, one.width * part, one.height * part)
            };
            let ground = div().absolute().bg(theme.card);
            let top = bounds(small(Rect { height: bar, ..place }));
            let ground =
                ground.left(top.left()).top(top.top()).w(top.size.width).h(top.size.height);
            let place = bounds(small(under));
            let shown: AnyElement = match &pane.content {
                Content::Terminal(_) => self.pictures.of(id)?.into_any_element(),
                _ => {
                    let name = div().truncate().child(pane.runs_words(cx));
                    let shown = div().size_full().flex().flex_col().items_center().justify_center();
                    let shown = shown.gap(px(6.0)).text_color(theme.text2);
                    shown
                        .child(icon(Icon::FILE, px(26.0), theme.text3))
                        .child(name)
                        .into_any_element()
                }
            };
            let pane = div().absolute().left(place.left()).top(place.top()).overflow_hidden();
            let pane = pane.w(place.size.width).h(place.size.height).bg(theme.term);
            Some([ground, pane.child(shown)])
        });
        let panes: Vec<Div> = panes.flatten().collect();
        // The lines between two panes are the ground between them.
        div().relative().flex_1().min_h_0().bg(theme.divider).children(panes)
    }

    fn card(
        &self,
        of: &PeekCard,
        part: f32,
        whole: Rect,
        it: &Workspace,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (theme, tab) = (it.theme, it.tabs.get(of.tab)?);
        let (id, group) = (tab.id, SharedString::from(format!("peek {}", of.tab.number())));
        let is_found = self.finds(id, it);
        let is_at = self.at == Some(id);
        let waits = tab.activity.mark() == overterm_layout::Mark::Waiting;
        let edge = match () {
            () if is_at => theme.accent,
            () if waits => color(status::WAITING).opacity(0.7),
            () => theme.text3.opacity(0.35),
        };
        let question = tab.activity.question();
        let (name, ink) = match &question {
            Some(asked) => (asked.clone(), theme.orange_text),
            None => (tab.title().to_owned(), theme.text),
        };
        let tint = tab.color.map(|it| color(it.rgb()));
        let tiles = tile::tiles(&it.tiles(tab), tint, is_at, &theme).relative();
        let close = button(("close", id.number()), Icon::CLOSE, px(18.0), "Close Tab", &theme)
            .invisible()
            .group_hover(group.clone(), |style| style.visible())
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(Picked::Close(id));
            }));
        let split = tab.is_split().then(|| icon(Icon::SPLIT_RIGHT, px(10.0), theme.text3));
        let muted = tab.muted.then(|| icon(Icon::MUTED, px(10.0), theme.text3));
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.0))
            .h(px(Grid::BAR))
            .px(px(6.0))
            .bg(theme.card)
            .child(tiles.children(tile::badge(&tab.activity, theme.card)))
            .child(div().flex_1().min_w_0().truncate().text_color(ink).child(name))
            .children(muted)
            .children(split)
            .child(close);
        let area = self.area.get();
        let place = bounds(of.frame);
        let over = || div().absolute().top_0().left_0().size_full().rounded(RADIUS);
        let shown = div().size_full().flex().flex_col().child(bar);
        let shown = shown.child(self.content(tab, part, whole, it, cx));
        let says = format!("{}, {}", tab.title(), tab.activity.words());
        let drawn = div()
            .id(("card", id.number()))
            .group(group)
            .role(Role::ListBoxOption)
            .aria_label(says)
            .aria_selected(is_at)
            .absolute()
            .left(place.left() - area.left())
            .top(place.top() - area.top())
            .w(place.size.width)
            .h(place.size.height)
            .child(card(&theme, theme.term, shown).size_full())
            .when(!is_found, |it| it.child(over().bg(black().opacity(0.55))))
            .child(over().border_color(edge).border(if is_at { px(2.0) } else { px(1.0) }))
            .children(self.answers(id, place.size, &theme, cx).filter(|_| is_found))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(Picked::Go(id));
            }));
        Some(drawn)
    }

    fn title(&self, it: &Workspace, theme: &ChromeTheme) -> Div {
        let front = it.tabs.selected();
        let top = front.and_then(|tab| it.checkouts.get(&tab.id)).map(|it| it.top.clone());
        let name = top.as_deref().and_then(|it| it.file_name());
        let name = name.map_or_else(|| "Tabs".to_owned(), |it| it.to_string_lossy().into_owned());
        let hint = div().text_color(theme.text3);
        let says = match self.query.is_empty() {
            true => hint.child("Type to filter · 1–9 to pick"),
            false => hint.text_color(theme.text).child(format!("Filter: {}", self.query)),
        };
        let name = div().font_weight(FontWeight::SEMIBOLD).child(name);
        div().absolute().top(px(14.0)).left(px(16.0)).flex().gap(px(10.0)).child(name).child(says)
    }
}

impl Render for Peek {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(workspace) = self.workspace.upgrade() else { return div().into_any_element() };
        self.follow_panes(&workspace, cx);
        let it = workspace.read(cx);
        let theme = it.theme;
        let (grid, whole) = (self.grid(it), rect(self.area.get()));
        let cx: &Context<Self> = cx;
        let cards = grid.cards.iter().filter_map(|card| self.card(card, grid.part, whole, it, cx));
        let cards: Vec<_> = cards.collect();
        // The room is known as it is drawn: the first time, and in a window that
        // was made larger, the cards are laid out once more.
        let (area, this) = (self.area.clone(), cx.weak_entity());
        let measures = canvas(
            move |now, window, cx| {
                if area.get() != now {
                    area.set(now);
                    let this = this.clone();
                    window.defer(cx, move |_, cx| drop(this.update(cx, |_, cx| cx.notify())));
                }
            },
            |_, (), _, _| {},
        );
        div()
            .id("peek")
            .role(Role::ListBox)
            .aria_label("Tab Peek")
            .relative()
            .size_full()
            .bg(theme.win)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            // Beside the cards.
            .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .child(measures.absolute().size_full())
            .child(self.title(it, &theme))
            .children(cards)
            .into_any_element()
    }
}

/// It while it is open, and what is heard of it.
pub(crate) struct Peeking {
    pub view: Entity<Peek>,
    /// The tab that was in front: with another one there it is over.
    pub was: Option<TabId>,
    _listening: [Subscription; 3],
}

impl Workspace {
    pub(crate) fn can_peek(&self) -> bool {
        self.peek.is_some() || self.tabs.drawn().len() > 1
    }

    pub(crate) fn toggle_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.peek.is_some() || !self.can_peek() {
            return self.end_peek(window, cx);
        }
        let was = self.tabs.selected_id();
        let (this, area) = (cx.entity(), Rc::new(Cell::new(self.area.get())));
        let view = cx.new(|cx| Peek::new(&this, was, Rc::clone(&area), cx));
        let focus = view.focus_handle(cx);
        let listening = [
            here::subscribe(&view, window, cx, |this, _, _: &DismissEvent, window, cx| {
                this.end_peek(window, cx);
            }),
            here::subscribe(&view, window, cx, |this, _, picked: &Picked, window, cx| {
                this.end_peek(window, cx);
                match *picked {
                    Picked::Go(tab) => this.go_to(tab, window, cx),
                    Picked::Close(tab) => this.close_tabs(vec![tab], window, cx),
                }
            }),
            // Something else in the window has the keyboard now. Behind another
            // window it stays, to be looked at from there.
            cx.on_focus_out(&focus, window, |this, _, window, cx| {
                if window.is_window_active() && this.peek.take().is_some() {
                    this.settle(window, cx);
                }
            }),
        ];
        window.focus(&focus, cx);
        self.peek = Some(Peeking { view, was, _listening: listening });
        // No tab is drawn for itself meanwhile.
        self.settle(window, cx);
    }

    pub(crate) fn end_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.peek.take().is_some() {
            self.settle(window, cx);
            self.focus_front(window, cx);
        }
    }
}
