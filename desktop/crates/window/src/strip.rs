//! The strip of tabs in the title bar. A view of its own that is drawn again
//! only when the window's tabs say so: a program printing in the pane below
//! draws sixty times a second, and none of that is the strip's.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use ghostty_config::Action;
use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, Bounds, BoxShadow, Context, Div, ElementId, Entity, FontWeight, Hsla,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render,
    ScrollHandle, SharedString, Stateful, Subscription, WeakEntity, Window, black, canvas, div,
    prelude::*, px,
};
use overterm_layout::{Frames, Mark, Piece, Span, Tab, TabId, Tabs, grace_words};

use crate::card::{TEXT, button, tip, with_key};
use crate::icons::{Icon, icon};
use crate::keys::{self, NextAttention, ReopenTab};
use crate::theme::{ChromeTheme, color, status};
use crate::tile;
use crate::title_bar::{self, End, Space};
use crate::workspace::Workspace;

const TAB: Pixels = px(36.0);
const RADIUS: Pixels = px(11.0);
/// As wide as its name, between these.
const NARROWEST: Pixels = px(72.0);
const WIDEST: Pixels = px(220.0);
const PINNED: Pixels = px(38.0);
/// A press that moves less than this is a click.
const STILL: f64 = 4.0;

/// Where the strip drew its tabs, for whoever drags one, and for what opens
/// under one.
#[derive(Clone, Default)]
pub(crate) struct Places(Rc<RefCell<HashMap<TabId, Bounds<Pixels>>>>);

impl Places {
    pub fn get(&self, id: TabId) -> Option<Bounds<Pixels>> {
        self.0.borrow().get(&id).copied()
    }

    /// Forgets those that are gone.
    fn keep(&self, tabs: &Tabs) {
        self.0.borrow_mut().retain(|id, _| tabs.index(*id).is_some());
    }

    /// As the rules of dragging take them.
    fn frames(&self) -> Frames {
        let span = |it: &Bounds<Pixels>| Span::new(it.left().into(), it.right().into());
        let tabs = self.0.borrow().iter().map(|(id, it)| (*id, span(it))).collect();
        Frames { tabs, ..Frames::default() }
    }

    /// Notes where the element it is put into is drawn.
    fn note(&self, id: TabId) -> impl IntoElement + use<> {
        let places = self.0.clone();
        let note = move |bounds, _: &mut Window, _: &mut App| {
            places.borrow_mut().insert(id, bounds);
        };
        canvas(note, |_, (), _, _| {}).absolute().top_0().left_0().size_full()
    }
}

/// A tab under a button held down.
struct Press {
    tab: TabId,
    from: Point<Pixels>,
    /// How far into the tab it was taken hold of.
    held: Pixels,
    /// Where the pointer is, once it moved enough to be a drag.
    at: Option<Pixels>,
    /// The second press of two.
    twice: bool,
}

pub(crate) struct Strip {
    workspace: WeakEntity<Workspace>,
    places: Places,
    scroll: ScrollHandle,
    /// The tab last selected, to be scrolled to when it is another.
    shown: Option<TabId>,
    reveal: Rc<Cell<bool>>,
    press: Option<Press>,
    space: Space,
    _observing: [Subscription; 3],
}

impl Strip {
    pub fn new(
        workspace: &Entity<Workspace>,
        places: Places,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            workspace: workspace.downgrade(),
            places,
            scroll: ScrollHandle::new(),
            shown: None,
            reveal: Rc::default(),
            press: None,
            space: Space::default(),
            _observing: [
                cx.observe(workspace, |_, _, cx| cx.notify()),
                cx.observe_button_layout_changed(window, |_, _, cx| cx.notify()),
                // Full screen has no buttons to leave room for.
                cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
            ],
        }
    }

    fn tell(&self, cx: &mut App, tell: impl FnOnce(&mut Workspace, &mut Context<Workspace>)) {
        let _ = self.workspace.update(cx, tell);
    }

    // The pointer.

    fn pressed(
        &mut self,
        tab: TabId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let held = event.modifiers;
        // As every Mac app has it, and before a mark: ⌃⌘ is a menu too.
        if cfg!(target_os = "macos") && held.control {
            return self.tell(cx, |it, cx| it.tab_menu(tab, event.position, window, cx));
        }
        if held.secondary(cx) {
            return self.tell(cx, |it, cx| {
                it.tabs.toggle_mark(tab);
                cx.notify();
            });
        }
        let from = event.position;
        let start = self.places.get(tab).map_or(from.x, |it| it.left());
        let twice = event.click_count == 2;
        self.press = Some(Press { tab, from, held: from.x - start, at: None, twice });
        cx.notify();
    }

    fn moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.space.moved(window);
        let Some(press) = &mut self.press else { return };
        cx.stop_propagation();
        if event.pressed_button != Some(MouseButton::Left) {
            // Let go of where nobody told us.
            self.press = None;
            return cx.notify();
        }
        let (tab, at) = (press.tab, event.position.x);
        if press.at.is_none() && (event.position - press.from).magnitude() < STILL {
            return;
        }
        let begins = press.at.replace(at).is_none();
        let frames = self.places.frames();
        self.tell(cx, |it, cx| {
            if begins {
                it.select(tab, window, cx);
            }
            let before = it.tabs.index(tab);
            it.tabs.drag_move(tab, at.into(), &frames);
            if it.tabs.index(tab) != before {
                cx.notify();
            }
        });
        cx.notify();
    }

    fn released(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.space.release();
        let Some(press) = self.press.take() else { return };
        cx.stop_propagation();
        cx.notify();
        let (tab, at) = (press.tab, event.position.x);
        let frames = self.places.frames();
        self.tell(cx, |it, cx| match press.at {
            Some(_) => {
                it.tabs.drop_tab(tab, at.into(), &frames);
                it.settle(window, cx);
            }
            None if press.twice => it.begin_rename(tab, window, cx),
            None => it.select(tab, window, cx),
        });
    }

    /// The pointer everywhere in the window, for as long as a button is held:
    /// a drag goes on past the strip's edge.
    fn listen(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                let strip = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        let _ = strip.update(cx, |it, cx| it.moved(event, window, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        let _ = this.update(cx, |it, cx| it.released(event, window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// Scrolls to the selected tab when it is another than before.
    fn reveal(&self, selected: Option<TabId>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (places, scroll, reveal) =
            (self.places.clone(), self.scroll.clone(), self.reveal.clone());
        let this = cx.weak_entity();
        // After the tabs: it knows where they are now.
        let look = move |_, window: &mut Window, cx: &mut App| {
            let place = selected.and_then(|it| places.get(it));
            let Some(place) = place.filter(|_| reveal.replace(false)) else { return };
            let (seen, mut offset) = (scroll.bounds(), scroll.offset());
            if place.left() < seen.left() {
                offset.x += seen.left() - place.left();
            } else if place.right() > seen.right() {
                offset.x -= place.right() - seen.right();
            } else {
                return;
            }
            scroll.set_offset(offset);
            let this = this.clone();
            window.defer(cx, move |_, cx| {
                let _ = this.update(cx, |_, cx| cx.notify());
            });
        };
        canvas(look, |_, (), _, _| {}).absolute().size_0()
    }

    // Drawing.

    fn tab(&self, id: TabId, it: &Workspace, cx: &Context<Self>) -> Option<AnyElement> {
        let tab = it.tabs.get(id)?;
        let dragged = self.press.as_ref().is_some_and(|it| it.tab == id && it.at.is_some());
        let renaming = it.renaming.as_ref().filter(|it| it.tab == id);
        let card = Card::of(tab, it, cx);
        let theme = card.theme;
        let element = card
            .draw(renaming.map(|it| it.field.clone().into_any_element()))
            .child(self.places.note(id))
            // Its place stays empty while its likeness follows the pointer.
            .when(dragged, |it| it.opacity(0.0))
            .when(renaming.is_none(), |element| {
                element.tooltip(tip(card.says(), &theme)).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event, window, cx| this.pressed(id, event, window, cx)),
                )
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.tell(cx, |it, cx| it.tab_menu(id, event.position, window, cx));
                }),
            );
        let close = (!card.pinned && renaming.is_none()).then(|| {
            card.close().on_click(cx.listener(move |this, _, window, cx| {
                this.tell(cx, |it, cx| it.close_tabs(vec![id], window, cx));
            }))
        });
        Some(
            div()
                .flex_none()
                .relative()
                .px(px(2.0))
                .child(element.children(close))
                .into_any_element(),
        )
    }

    /// The dragged tab's likeness, where the pointer has it.
    fn ghost(&self, it: &Workspace, cx: &App) -> Option<impl IntoElement + use<>> {
        let press = self.press.as_ref()?;
        let (at, place) = (press.at?, self.places.get(press.tab)?);
        let card = Card::of(it.tabs.get(press.tab)?, it, cx);
        let shadow = BoxShadow::new(px(0.), px(2.), black().opacity(0.25)).blur_radius(px(6.));
        let likeness = card.draw(None).w(place.size.width).shadow(vec![shadow]);
        let left = at - press.held;
        Some(div().absolute().left(left).top((title_bar::HEIGHT - TAB) / 2.0).child(likeness))
    }

    fn new_tab(&self, it: &Workspace, cx: &Context<Self>) -> impl IntoElement + use<> {
        let key = keys::words_of(&Action::NewTab, &it.settings.keybinds);
        let new = button("new tab", Icon::PLUS, px(28.0), with_key("New Tab", key), &it.theme);
        let more = button("more tabs", Icon::DOWN, px(18.0), "Other ways to open one", &it.theme);
        div()
            .flex()
            .flex_none()
            .items_center()
            .px(px(6.0))
            .child(new.on_click(cx.listener(|this, _, window, cx| {
                this.tell(cx, |it, cx| {
                    it.new_tab(window, cx);
                });
            })))
            .child(more.on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                this.tell(cx, |it, cx| it.new_menu(event.position(), window, cx));
            })))
    }

    /// Tabs that want you, counted: those scrolled out of the strip say
    /// nothing at all by themselves.
    fn attention(&self, it: &Workspace, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let count = |mark| it.tabs.iter().filter(|it| it.activity.mark() == mark).count();
        let kinds =
            [(Mark::Waiting, "waiting"), (Mark::Failed, "failed"), (Mark::Done, "finished")];
        let said = kinds.map(|(mark, word)| (count(mark), word)).into_iter();
        let said: Vec<String> =
            said.filter(|it| it.0 > 0).map(|(count, word)| format!("{count} {word}")).collect();
        if said.is_empty() {
            return None;
        }
        let theme = it.theme;
        let ground = color(status::WAITING).opacity(if theme.is_dark { 0.16 } else { 0.18 });
        let key = keys::words_of_own::<NextAttention>(cx);
        let chip =
            chip("attention", Icon::WAITS, said.join(" · ").into(), theme.orange_text, ground)
                .tooltip(tip(with_key("Tabs that want you", key), &theme))
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    this.tell(cx, |it, cx| it.attention_menu(event.position(), window, cx));
                }));
        Some(chip)
    }

    /// Tabs closed a moment ago, and how long the newest can still come back.
    fn closing(&self, it: &Workspace, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let closing = it.tabs.closing();
        let left = closing.last()?.until.saturating_duration_since(cx.background_executor().now());
        let words = format!("{} closed · {}", closing.len(), grace_words(left));
        let theme = it.theme;
        let key = keys::words_of_own::<ReopenTab>(cx);
        let says = with_key("Closed, still running. Reopen the last one", key);
        let chip = chip("closing", Icon::BACK_IN_TIME, words.into(), theme.text, theme.tab)
            .tooltip(tip(says, &theme))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                this.tell(cx, |it, cx| it.closing_menu(event.position(), window, cx));
            }));
        Some(chip)
    }
}

fn chip(
    id: impl Into<ElementId>,
    picture: Icon,
    words: SharedString,
    ink: Hsla,
    ground: Hsla,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(words.clone())
        .occlude()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.0))
        .h(px(28.0))
        .mr(px(6.0))
        .px(px(10.0))
        .rounded_full()
        .bg(ground)
        .text_color(ink)
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon(picture, px(12.0), ink))
        .child(words)
}

/// A tab as it is drawn, taken from the window's.
struct Card {
    id: TabId,
    theme: ChromeTheme,
    title: SharedString,
    /// What it asks, shown in the title's place.
    question: Option<SharedString>,
    folder: Option<SharedString>,
    state: &'static str,
    tiles: Vec<overterm_layout::Tile>,
    activity: overterm_layout::Activity,
    color: Option<Hsla>,
    pinned: bool,
    muted: bool,
    selected: bool,
    marked: bool,
    unsaved: bool,
}

impl Card {
    fn of(tab: &Tab, it: &Workspace, cx: &App) -> Self {
        let mut panes = tab.panes.leaves().into_iter().filter_map(|id| it.panes.get(&id));
        Self {
            id: tab.id,
            theme: it.theme,
            title: tab.title().to_owned().into(),
            question: tab.activity.question().map(Into::into),
            folder: tab.directory.as_ref().map(|it| it.display().to_string().into()),
            state: tab.activity.words(),
            tiles: it.tiles(tab),
            activity: tab.activity.clone(),
            color: tab.color.map(|it| color(it.rgb())),
            pinned: tab.is_pinned(),
            muted: tab.muted,
            selected: it.tabs.selected_id() == Some(tab.id),
            marked: it.tabs.is_marked(tab.id),
            unsaved: panes.any(|it| it.item().is_some_and(|it| it.is_unsaved(cx))),
        }
    }

    fn group(&self) -> SharedString {
        format!("tab {}", self.id.number()).into()
    }

    /// Over the tab: its whole name, where it is, how it is.
    fn says(&self) -> SharedString {
        let state = (self.state != "Idle").then_some(self.state);
        let note = self.activity.note().or(state);
        let muted = self.muted.then_some("Muted");
        let lines = [Some(self.title.as_ref()), note, muted, self.folder.as_deref()];
        lines.into_iter().flatten().collect::<Vec<_>>().join("\n").into()
    }

    fn draw(&self, field: Option<AnyElement>) -> Stateful<Div> {
        let theme = self.theme;
        let group = self.group();
        let ground = if self.selected { theme.tab } else { theme.card };
        let raised = BoxShadow::new(px(0.), px(1.), theme.tab_shadow).blur_radius(px(1.5));
        let edge = |color, width| {
            let edge = div().absolute().top_0().left_0().size_full().rounded(RADIUS);
            edge.border_color(color).border(width)
        };
        div()
            .id(("tab", self.id.number()))
            .role(Role::Tab)
            .aria_label(format!("{}, {}", self.title, self.state))
            .aria_selected(self.selected)
            .group(group)
            .relative()
            .occlude()
            .flex()
            .items_center()
            .h(TAB)
            .rounded(RADIUS)
            .text_size(TEXT)
            .when(self.selected, |it| it.bg(theme.tab).shadow(vec![raised]))
            .when(!self.selected, |it| {
                let wash = self.color.map(|it| it.opacity(0.14));
                it.when_some(wash, Styled::bg).hover(move |style| style.bg(theme.row_hovered))
            })
            .map(|it| match self.pinned {
                true => it.w(PINNED).justify_center().child(self.pinned_icon()),
                false => it
                    .min_w(NARROWEST)
                    .max_w(WIDEST)
                    .gap(px(7.0))
                    .pl(px(6.0))
                    .pr(px(6.0))
                    .child(
                        tile::tiles(&self.tiles, self.color, self.selected, &theme)
                            .relative()
                            .children(tile::badge(&self.activity, ground)),
                    )
                    .child(match field {
                        Some(field) => div().flex_auto().min_w(px(90.0)).child(field),
                        None => self.name(),
                    })
                    .when(self.muted, |it| it.child(icon(Icon::MUTED, px(11.0), theme.text3)))
                    // The ×'s room, which is drawn over it.
                    .child(div().flex_none().size(px(16.0))),
            })
            .when(self.selected, |it| it.child(edge(theme.tab_edge, px(0.5))))
            .when(self.marked, |it| it.child(edge(color(status::SIGNAL).opacity(0.9), px(1.5))))
            .children(self.foot())
    }

    fn name(&self) -> Div {
        let theme = &self.theme;
        let name = div().flex_auto().min_w_0().overflow_hidden().whitespace_nowrap();
        let name = name.when(self.selected, |it| it.font_weight(FontWeight::MEDIUM));
        match &self.question {
            Some(question) => {
                name.text_ellipsis().text_color(theme.orange_text).child(question.clone())
            }
            None => {
                let ink = if self.selected { theme.text } else { theme.text2 };
                name.text_ellipsis_middle().text_color(ink).child(self.title.clone())
            }
        }
    }

    /// A pinned tab is its icon alone; its marks are in the corners.
    fn pinned_icon(&self) -> Div {
        let theme = &self.theme;
        let mark = match self.activity.mark() {
            Mark::Waiting => Some(tile::waiting(px(5.0)).into_any_element()),
            _ => tile::mark(&self.activity, px(9.0)),
        };
        let glyph = match self.tiles.first().filter(|_| self.activity.is_working()) {
            Some(tile) => tile::breathing(tile),
            None => tile::bare(&self.tiles, self.color, self.selected, theme).into_any_element(),
        };
        let muted = self.muted.then(|| icon(Icon::MUTED, px(9.0), theme.text3));
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .child(glyph)
            .children(mark.map(|it| div().absolute().top(px(3.0)).right(px(3.0)).child(it)))
            .children(muted.map(|it| div().absolute().bottom(px(3.0)).right(px(3.0)).child(it)))
    }

    fn foot(&self) -> Option<Div> {
        let foot = div().absolute().left_0().w_full();
        if self.activity.is_working() {
            let bar = tile::bar(self.activity.percent());
            return Some(foot.bottom(px(1.0)).px(px(6.0)).child(bar));
        }
        let color = self.color.filter(|_| self.selected)?;
        let line = div().w_full().h(px(2.0)).rounded_full().bg(color);
        Some(foot.bottom_0().px(px(8.0)).child(line))
    }

    /// Seen on the selected tab and on the one under the pointer; a file with
    /// something unsaved shows a dot there meanwhile.
    fn close(&self) -> Stateful<Div> {
        let (theme, group) = (self.theme, self.group());
        let always = self.selected && !self.unsaved;
        let place =
            || div().absolute().top_0().left_0().size_full().flex().items_center().justify_center();
        let cross = place().child(icon(Icon::CLOSE, px(9.0), theme.text3));
        let cross = match always {
            true => cross,
            false => cross.invisible().group_hover(group.clone(), Styled::visible),
        };
        let dot = place().child(icon(Icon::DISC, px(7.0), theme.text2));
        let dot = self.unsaved.then(|| dot.group_hover(group, Styled::invisible));
        div()
            .id(("close", self.id.number()))
            .role(Role::Button)
            .aria_label(format!("Close {}", self.title))
            .absolute()
            .right(px(6.0))
            .size(px(16.0))
            .rounded(px(4.0))
            .hover(move |style| style.bg(theme.row_selected))
            .children(dot)
            .child(cross)
            // Not the tab's: a press on it doesn't select or drag.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }
}

impl Render for Strip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(workspace) = self.workspace.upgrade() else { return div().into_any_element() };
        let selected = workspace.read(cx).tabs.selected_id();
        if std::mem::replace(&mut self.shown, selected) != selected {
            self.reveal.set(true);
        }
        let cx: &Context<Self> = cx;
        let it = workspace.read(cx);
        self.places.keep(&it.tabs);
        let theme = it.theme;
        let tabs = it.tabs.focused_strip().into_iter().flat_map(|piece| match piece {
            Piece::Loose(tab) => vec![tab],
            Piece::Group(_, tabs) => tabs,
        });
        let tabs: Vec<AnyElement> = tabs.filter_map(|id| self.tab(id, it, cx)).collect();
        let row = div()
            .id("tabs")
            .role(Role::TabList)
            .flex()
            .flex_1()
            .items_center()
            .min_w_0()
            .h_full()
            .overflow_x_scroll()
            .track_scroll(&self.scroll)
            .children(tabs);
        let buttons = |end| {
            let this = self.workspace.clone();
            let close = move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |it, cx| it.close_window(window, cx));
            };
            title_bar::buttons(end, &theme, close, window, cx)
        };
        let press = cx.listener(|this, event: &MouseDownEvent, window, _| {
            this.space.press(event.click_count, window);
        });
        let strip = div()
            .id("strip")
            .relative()
            .flex()
            .items_center()
            .size_full()
            .bg(theme.card)
            .on_mouse_down(MouseButton::Left, press)
            .on_mouse_down(MouseButton::Right, |event, window, _| {
                Space::menu(event.position, window);
            })
            .children(buttons(End::Left))
            .child(div().flex_none().w(title_bar::lead(window)))
            .child(row)
            .child(self.reveal(selected, cx))
            .child(self.new_tab(it, cx))
            .children(self.closing(it, cx))
            .children(self.attention(it, cx))
            .children(buttons(End::Right))
            .children(self.ghost(it, cx))
            .child(self.listen(cx));
        title_bar::caption(strip, window).into_any_element()
    }
}
