//! The strip of tabs in the title bar. A view of its own that is drawn again
//! only when the window's tabs say so: a program printing in the pane below
//! draws sixty times a second, and none of that is the strip's.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::accesskit::{Role, Toggled};
use gpui::{
    AnyElement, App, Bounds, BoxShadow, Context, Div, ElementId, Entity, FontWeight, Hsla,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render,
    ScrollEvent, ScrollHandle, SharedString, Stateful, Subscription, WeakEntity, Window, black,
    canvas, div, prelude::*, px,
};
use overterm_layout::{Frames, GroupId, Mark, Piece, Span, Tab, TabId, Tabs, grace_words};

use crate::card::{TEXT, button, keeps_keyboard, tip, with_key};
use crate::commands::{NewTab, NextAttention, ReopenTab};
use crate::hover::Hover;
use crate::icons::{Icon, icon};
use crate::island;
use crate::keys;
use crate::panel::{About, Panel, Stands};
use crate::theme::{ChromeTheme, color, status};
use crate::tile;
use crate::title_bar::{self, End, Space};
use crate::workspace::Workspace;

/// A tab's height and its corners', and those of one inside an island, which
/// is as high as a tab with this much around what is in it.
const TAB: (Pixels, Pixels) = (px(36.0), px(11.0));
pub(crate) const INSET: Pixels = px(3.0);
pub(crate) const NESTED: (Pixels, Pixels) = (px(30.0), px(8.0));
/// As wide as its name, between these.
const NARROWEST: Pixels = px(72.0);
const WIDEST: Pixels = px(220.0);
const PINNED: Pixels = px(38.0);
/// A press that moves less than this is a click.
const STILL: f64 = 4.0;

/// What of the strip is meant: pressed, dragged, given a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    Tab(TabId),
    /// An island, by its chip.
    Group(GroupId),
}

impl From<TabId> for Part {
    fn from(id: TabId) -> Self {
        Self::Tab(id)
    }
}

impl From<GroupId> for Part {
    fn from(id: GroupId) -> Self {
        Self::Group(id)
    }
}

/// Where the strip drew its tabs and its islands' chips, for whoever drags
/// one, and for what opens under one.
#[derive(Clone, Default)]
pub(crate) struct Places(Rc<RefCell<HashMap<Part, Bounds<Pixels>>>>);

impl Places {
    pub fn get(&self, part: impl Into<Part>) -> Option<Bounds<Pixels>> {
        self.0.borrow().get(&part.into()).copied()
    }

    /// Forgets those that aren't drawn any more: a tab of an island that was
    /// collapsed is nowhere, not where it last was.
    fn keep(&self, tabs: &Tabs) {
        let drawn = tabs.drawn();
        let strip = tabs.focused_strip();
        self.0.borrow_mut().retain(|part, _| match part {
            Part::Tab(id) => drawn.contains(id),
            Part::Group(id) => {
                strip.iter().any(|it| matches!(it, Piece::Group(group, _) if group == id))
            }
        });
    }

    /// As the rules of dragging take them.
    fn frames(&self) -> Frames {
        let mut frames = Frames::default();
        for (part, it) in &*self.0.borrow() {
            let span = Span::new(it.left().into(), it.right().into());
            match part {
                Part::Tab(id) => frames.tabs.insert(*id, span).map(|_| ()),
                Part::Group(id) => frames.chips.insert(*id, span).map(|_| ()),
            };
        }
        frames
    }

    /// Notes where the element it is put into is drawn.
    pub fn note(&self, part: Part) -> impl IntoElement + use<> {
        let places = self.0.clone();
        let note = move |bounds, _: &mut Window, _: &mut App| {
            places.borrow_mut().insert(part, bounds);
        };
        canvas(note, |_, (), _, _| {}).absolute().top_0().left_0().size_full()
    }
}

/// A tab or an island under a button held down.
struct Press {
    part: Part,
    from: Point<Pixels>,
    /// How far into it it was taken hold of.
    held: Pixels,
    /// Where the pointer is, once it moved enough to be a drag.
    at: Option<Pixels>,
    /// The island a dragged tab is over.
    over: Option<GroupId>,
    /// The tab that was in front: one is dropped onto its panes.
    front: Option<TabId>,
    /// It is over one of them, and not in the strip.
    is_out: bool,
    /// The second press of two.
    twice: bool,
}

pub(crate) struct Strip {
    pub(crate) workspace: WeakEntity<Workspace>,
    pub(crate) places: Places,
    scroll: ScrollHandle,
    /// The tab last selected, to be scrolled to when it is another.
    shown: Option<TabId>,
    reveal: Rc<Cell<bool>>,
    press: Option<Press>,
    pub(crate) hover: Option<Hover>,
    /// When the last card went.
    pub(crate) hid: Option<Instant>,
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
            hover: None,
            hid: None,
            space: Space::default(),
            _observing: [
                cx.observe(workspace, |_, _, cx| cx.notify()),
                cx.observe_button_layout_changed(window, |_, _, cx| cx.notify()),
                // Full screen has no buttons to leave room for.
                cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
            ],
        }
    }

    pub(crate) fn tell(
        &self,
        cx: &mut App,
        tell: impl FnOnce(&mut Workspace, &mut Context<Workspace>),
    ) {
        let _ = self.workspace.update(cx, tell);
    }

    // The pointer.

    pub(crate) fn pressed(
        &mut self,
        part: Part,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let held = event.modifiers;
        // As every Mac app has it, and before a mark: ⌃⌘ is a menu too.
        if cfg!(target_os = "macos") && held.control {
            return self.tell(cx, |it, cx| it.part_menu(part, event.position, window, cx));
        }
        if let (Part::Tab(tab), true) = (part, held.secondary(cx)) {
            return self.tell(cx, |it, cx| {
                it.tabs.toggle_mark(tab);
                cx.notify();
            });
        }
        let from = event.position;
        let start = self.places.get(part).map_or(from.x, |it| it.left());
        let twice = event.click_count == 2;
        let front = self.workspace.upgrade().and_then(|it| it.read(cx).tabs.selected_id());
        self.press = Some(Press {
            part,
            from,
            held: from.x - start,
            at: None,
            over: None,
            front,
            is_out: false,
            twice,
        });
        cx.notify();
    }

    fn moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.space.moved(window);
        let Some(press) = &mut self.press else { return };
        cx.stop_propagation();
        if event.pressed_button != Some(MouseButton::Left) {
            // Let go of where nobody told us.
            self.press = None;
            self.tell(cx, |it, _| it.dropping = None);
            return cx.notify();
        }
        let (part, at, front) = (press.part, event.position.x, press.front);
        if press.at.is_none() && (event.position - press.from).magnitude() < STILL {
            return;
        }
        let begins = press.at.replace(at).is_none();
        let frames = self.places.frames();
        let (mut over, mut is_out) = (None, false);
        self.tell(cx, |it, cx| {
            if let (true, Part::Tab(tab)) = (begins, part) {
                it.go_to(tab, window, cx);
            }
            if let Part::Tab(tab) = part {
                is_out = it.drag_over(tab, front, event.position, window, cx);
                if is_out {
                    return;
                }
            }
            let before = it.tabs.strip();
            match part {
                Part::Tab(tab) => over = it.tabs.drag_tab(tab, at.into(), &frames),
                Part::Group(group) => it.tabs.drag_group(group, at.into(), &frames),
            }
            if it.tabs.strip() != before {
                cx.notify();
            }
        });
        if let Some(press) = &mut self.press {
            (press.over, press.is_out) = (over, is_out);
        }
        cx.notify();
    }

    fn released(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.space.release();
        let Some(press) = self.press.take() else { return };
        cx.stop_propagation();
        cx.notify();
        let at = event.position.x;
        let frames = self.places.frames();
        self.tell(cx, |it, cx| match (press.part, press.at) {
            _ if it.drop_dragged(window, cx) => {}
            (Part::Tab(tab), Some(_)) => {
                it.tabs.drop_tab(tab, at.into(), &frames);
                it.settle(window, cx);
            }
            (Part::Group(_), Some(_)) => it.settle(window, cx),
            (Part::Tab(tab), None) if !press.twice => it.go_to(tab, window, cx),
            // The first press of two folded an island or opened it: the second
            // puts it back.
            (Part::Group(group), None) => {
                it.fold(group, window, cx);
                if press.twice {
                    it.begin_rename(group, window, cx);
                }
            }
            (Part::Tab(tab), None) => it.begin_rename(tab, window, cx),
        });
    }

    /// What was dragged stays where it is.
    pub(crate) fn let_go(&mut self, cx: &mut Context<Self>) {
        self.press = None;
        cx.notify();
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
                let strip = this.clone();
                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                    if phase.capture() {
                        let _ = strip.update(cx, Self::unhover);
                    }
                });
                let strip = this.clone();
                window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                    if phase.capture() {
                        let _ = strip.update(cx, Self::unhover);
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

    /// Whether the empty space is held, for the window to be moved by.
    #[cfg(all(test, not(windows)))]
    pub fn moves_window(&self) -> bool {
        self.space != Space::default()
    }

    /// The part of the bar the tabs are seen in.
    #[cfg(test)]
    pub fn seen(&self) -> Bounds<Pixels> {
        self.scroll.bounds()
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

    /// Whether it follows the pointer: its place stays empty meanwhile.
    pub(crate) fn is_dragged(&self, part: impl Into<Part>) -> bool {
        let part = part.into();
        self.press.as_ref().is_some_and(|it| it.part == part && it.at.is_some())
    }

    /// Whether a tab that is dragged would be in this island if let go now.
    pub(crate) fn takes(&self, group: GroupId) -> bool {
        self.press.as_ref().is_some_and(|it| it.over == Some(group))
    }

    pub(crate) fn tab(&self, id: TabId, it: &Workspace, cx: &Context<Self>) -> Option<AnyElement> {
        let tab = it.tabs.get(id)?;
        let dragged = self.is_dragged(id);
        let renaming = it.name_of(id);
        let card = Card::of(tab, it, cx);
        let theme = card.theme;
        // A pinned one is an icon: its name is asked under it.
        let (inside, under) = if card.pinned { (None, renaming) } else { (renaming, None) };
        let element = card
            .draw(inside.map(|it| it.clone().into_any_element()))
            .child(self.places.note(id.into()))
            // Its place stays empty while its likeness follows the pointer.
            .when(dragged, |it| it.opacity(0.0))
            .when(renaming.is_none(), |element| {
                let hovered = cx.listener(move |this, inside, _, cx| this.hovered(id, *inside, cx));
                element.on_hover(hovered).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event, window, cx| {
                        this.pressed(id.into(), event, window, cx);
                    }),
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
                .children(under.map(|it| self.naming(it, &theme, cx)))
                .children(self.info(id, it, cx))
                .into_any_element(),
        )
    }

    /// The likeness of what is dragged, where the pointer has it.
    fn ghost(&self, it: &Workspace, cx: &App) -> Option<impl IntoElement + use<>> {
        let press = self.press.as_ref().filter(|it| !it.is_out)?;
        let at = press.at?;
        let shadow = BoxShadow::new(px(0.), px(2.), black().opacity(0.25)).blur_radius(px(6.));
        let (likeness, height, inset) = match press.part {
            Part::Tab(id) => {
                let place = self.places.get(id)?;
                let card = Card::of(it.tabs.get(id)?, it, cx);
                let (height, _) = card.measures();
                (card.draw(None).w(place.size.width), height, px(0.0))
            }
            Part::Group(id) => (island::likeness(id, it, cx)?, TAB.0, INSET),
        };
        let left = at - press.held - inset;
        let top = (title_bar::HEIGHT - height) / 2.0;
        Some(div().absolute().left(left).top(top).child(likeness.shadow(vec![shadow])))
    }

    fn new_tab(&self, it: &Workspace, cx: &Context<Self>) -> impl IntoElement + use<> {
        let says = it.says::<NewTab>(false, cx);
        let new = button("new tab", Icon::PLUS, px(28.0), says, &it.theme);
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

    /// The tabs whose programs are stopped: they are soon forgotten.
    fn suspended(&self, it: &Workspace, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let count = it.suspended().len();
        if count == 0 {
            return None;
        }
        let theme = it.theme;
        let ground = theme.text2.opacity(0.14);
        let chip = chip("suspended", Icon::PAUSED, count.to_string().into(), theme.text2, ground)
            .aria_label(format!("{count} suspended"))
            .tooltip(tip("Suspended tabs: what runs in them is stopped", &theme))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                this.tell(cx, |it, cx| it.suspended_menu(event.position(), window, cx));
            }));
        Some(chip)
    }

    /// The islands put away: nothing else in the strip says that they are
    /// there, and that they run on.
    fn stashed(&self, it: &Workspace, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let count = it.tabs.stashed().count();
        if count == 0 {
            return None;
        }
        let theme = it.theme;
        let ground = theme.text2.opacity(0.14);
        let words = if count == 1 { "1 stashed group" } else { &format!("{count} stashed groups") };
        let chip = chip("stashed", Icon::SHELF, count.to_string().into(), theme.text2, ground)
            .aria_label(words.to_owned())
            .tooltip(tip("Stashed groups: what runs in them runs on", &theme))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                this.tell(cx, |it, cx| it.shelf_menu(event.position(), window, cx));
            }));
        Some(chip)
    }

    /// All the app's menus, where the system has no bar for them.
    fn menus(&self, it: &Workspace, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        if it.host.menus().is_empty() {
            return None;
        }
        let menus = button("menus", Icon::MENU, px(28.0), "Menu", &it.theme).mr(px(6.0));
        Some(menus.on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
            this.tell(cx, |it, cx| it.menus_menu(event.position(), window, cx));
        })))
    }

    /// That the branch in front has a note, and how much is open in it.
    fn branch_note(&self, it: &Workspace, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let (repository, branch) = it.front_branch()?;
        let note = it.branch_note(repository, branch, cx).filter(|it| it.in_strip)?;
        let theme = it.theme;
        let count = (!note.open.is_empty()).then(|| {
            let count = div().text_size(px(12.0)).text_color(theme.text2);
            count.flex_none().child(note.open.len().to_string())
        });
        let button = button("branch note", Icon::NOTES, px(28.0), note.says, &theme)
            .debug_selector(|| "branch note".into())
            .when_some(count, |button, it| button.w_auto().px(px(6.0)).gap(px(4.0)).child(it))
            .mr(px(2.0));
        Some(button.on_click(cx.listener(move |this, _, window, cx| {
            this.tell(cx, |it, cx| {
                it.open_file(&note.file, window, cx);
            });
        })))
    }

    /// What can stand at the right of the window, a button each.
    fn asides(&self, it: &Workspace, cx: &Context<Self>) -> Option<Div> {
        let shown = it.shown_aside().map(|it| it.about().id);
        let one = |about: &'static About| {
            let key = keys::words_of_panel(about, cx);
            let is_shown = shown == Some(about.id);
            let panel = it.panel(about.id);
            let gauge = panel.and_then(|it| it.gauge(cx));
            let badge = panel.and_then(|it| it.badge(cx));
            let says =
                gauge.as_ref().map_or_else(|| SharedString::from(about.name), |it| it.says.clone());
            let words = gauge.map(|it| (it.words, it.ink));
            let words = words.or_else(|| Some((badge?, it.theme.text2)));
            button(about.id, about.icon, px(28.0), with_key(&says, key), &it.theme)
                .when_some(words, |button, (words, ink)| {
                    let words = div().text_size(px(12.0)).text_color(ink).child(words);
                    button.w_auto().px(px(6.0)).gap(px(4.0)).child(words.flex_none())
                })
                .debug_selector(|| format!("aside {}", about.id))
                .when(is_shown, |button| button.bg(it.theme.row_selected))
                .aria_toggled(if is_shown { Toggled::True } else { Toggled::False })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.tell(cx, |it, cx| it.press_icon(about.id, window, cx));
                }))
        };
        let is_offered =
            |it: &&Rc<dyn Panel>| it.about().stands == Stands::Right && it.is_offered(cx);
        let all: Vec<_> = it.panels.iter().filter(is_offered).map(|it| one(it.about())).collect();
        (!all.is_empty()).then(|| div().flex().flex_none().gap(px(2.0)).mr(px(6.0)).children(all))
    }

    /// Tabs that want you, counted: those scrolled out of the strip say
    /// nothing at all by themselves.
    fn attention(&self, it: &Workspace, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        // What is held until focus is left says nothing here either.
        let news = || it.tabs.iter().filter(|tab| !it.tabs.is_held(tab));
        let count = |mark| news().filter(|it| it.activity.mark() == mark).count();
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
        let key = it.key_of::<NextAttention>(cx);
        let chip =
            chip("attention", Icon::WAITS, said.join(" · ").into(), theme.orange_text, ground)
                .tooltip(tip(with_key("Tabs that want you", key), &theme))
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    this.tell(cx, |it, cx| it.attention_menu(event.position(), window, cx));
                }));
        Some(chip)
    }

    /// The app's own word: a newer version.
    fn notice(&self, it: &Workspace, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let notice = crate::notice(cx)?.clone();
        let theme = it.theme;
        let ground = theme.accent.opacity(if theme.is_dark { 0.18 } else { 0.14 });
        let (id, press) = (notice.id, notice.press.clone());
        let cross = notice.dismiss.clone().map(|dismiss| {
            div()
                .id("notice dismiss")
                .role(Role::Button)
                .aria_label("Put it away")
                .debug_selector(move || format!("notice {id} dismiss"))
                .child(icon(Icon::CLOSE, px(9.0), theme.text2))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    dismiss(window, cx);
                })
        });
        let chip = chip(id, Icon::REFRESH, notice.words.clone(), theme.text, ground)
            .aria_label(notice.says.clone())
            .debug_selector(move || format!("notice {id}"))
            .tooltip(tip(notice.says, &theme))
            .on_click(move |_, window, cx| press(window, cx))
            .children(cross);
        Some(chip)
    }

    /// That the app ends once its agents have finished.
    fn quitting(&self, it: &Workspace, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let (words, is_held) = Workspace::waits_to_quit(cx)?;
        let theme = it.theme;
        let ground = color(status::WAITING).opacity(if theme.is_dark { 0.16 } else { 0.18 });
        let (picture, ink, ground) = match is_held {
            true => (Icon::WAITS, theme.orange_text, ground),
            false => (Icon::BACK_IN_TIME, theme.text, theme.tab),
        };
        let says = format!("{words}. Press for who they are, Quit Now and Don’t Quit");
        // A tab's title may be as long as it likes.
        let chip = chip("quitting", picture, words, ink, ground)
            .max_w(px(210.0))
            .debug_selector(|| "quitting".into())
            .tooltip(tip(says, &theme))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                this.tell(cx, |it, cx| it.quitting_menu(event.position(), window, cx));
            }));
        Some(chip)
    }

    /// Tabs closed a moment ago, and how long the newest can still come back.
    fn closing(&self, it: &Workspace, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let closing = it.tabs.closing();
        let left = closing.last()?.until.saturating_duration_since(cx.background_executor().now());
        let words = format!("{} closed · {}", closing.len(), grace_words(left));
        let theme = it.theme;
        let key = it.key_of::<ReopenTab>(cx);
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
        .child(div().min_w_0().truncate().child(words))
}

/// A tab as it is drawn, taken from the window's.
pub(crate) struct Card {
    id: TabId,
    theme: ChromeTheme,
    /// What it lies on, when it isn't raised: the strip, or its island.
    ground: Hsla,
    nested: bool,
    title: SharedString,
    /// What it asks, shown in the title's place.
    question: Option<SharedString>,
    /// Said by the selected one alone.
    branch: Option<SharedString>,
    state: &'static str,
    tiles: Vec<overterm_layout::Tile>,
    activity: overterm_layout::Activity,
    color: Option<Hsla>,
    pinned: bool,
    muted: bool,
    suspended: bool,
    selected: bool,
    marked: bool,
    unsaved: bool,
}

impl Card {
    pub fn of(tab: &Tab, it: &Workspace, cx: &App) -> Self {
        let mut panes = tab.panes.leaves().into_iter().filter_map(|id| it.panes.get(&id));
        let ground = tab.group().and_then(|group| island::ground(group, it));
        let selected = it.tabs.selected_id() == Some(tab.id);
        let branch = it.branch(tab).filter(|_| selected);
        Self {
            id: tab.id,
            theme: it.theme,
            ground: ground.unwrap_or(it.theme.card),
            nested: tab.group().is_some(),
            title: tab.title().to_owned().into(),
            question: tab.activity.question().map(Into::into),
            branch: branch.map(|it| it.to_owned().into()),
            state: if it.is_suspended(tab) { "Suspended" } else { tab.activity.words() },
            tiles: it.tiles(tab),
            activity: tab.activity.clone(),
            color: tab.color.map(|it| color(it.rgb())),
            pinned: tab.is_pinned(),
            muted: tab.muted,
            suspended: it.is_suspended(tab),
            selected,
            marked: it.tabs.is_marked(tab.id),
            unsaved: panes.any(|it| it.item().is_some_and(|it| it.is_unsaved(cx))),
        }
    }

    fn group(&self) -> SharedString {
        format!("tab {}", self.id.number()).into()
    }

    /// The branch it says, or nothing.
    #[cfg(test)]
    pub fn branch(&self) -> &str {
        self.branch.as_deref().unwrap_or_default()
    }

    fn measures(&self) -> (Pixels, Pixels) {
        if self.nested { NESTED } else { TAB }
    }

    pub fn draw(&self, field: Option<AnyElement>) -> Stateful<Div> {
        let theme = self.theme;
        let group = self.group();
        let ground = if self.selected { theme.tab } else { self.ground };
        let (height, radius) = self.measures();
        let raised = BoxShadow::new(px(0.), px(1.), theme.tab_shadow).blur_radius(px(1.5));
        let edge = |color, width| {
            let edge = div().absolute().top_0().left_0().size_full().rounded(radius);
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
            .h(height)
            .rounded(radius)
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
                    .when(self.suspended, |it| it.child(icon(Icon::PAUSED, px(12.0), theme.text3)))
                    .when(self.muted, |it| it.child(icon(Icon::MUTED, px(11.0), theme.text3)))
                    .children(self.branch.clone().map(|branch| {
                        // Short of room, it gives way before the name does.
                        div()
                            .flex_initial()
                            .flex_shrink(1000.0)
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis_start()
                            .font_family(overterm_fonts::TEXT)
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(branch)
                    }))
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
                let ink = match (self.suspended, self.selected) {
                    (true, _) => theme.text3,
                    (_, true) => theme.text,
                    _ => theme.text2,
                };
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
        let muted = match self.suspended {
            true => Some(icon(Icon::PAUSED, px(10.0), theme.text2)),
            false => self.muted.then(|| icon(Icon::MUTED, px(9.0), theme.text3)),
        };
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
        let pieces = it.tabs.focused_strip().into_iter().filter_map(|piece| match piece {
            Piece::Loose(tab) => self.tab(tab, it, cx),
            Piece::Group(group, tabs) => self.island(group, &tabs, it, cx),
        });
        let pieces: Vec<AnyElement> = pieces.collect();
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
            .children(pieces);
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
            .map(keeps_keyboard)
            .on_mouse_down(MouseButton::Left, press)
            .on_mouse_down(MouseButton::Right, |event, window, _| {
                Space::menu(event.position, window);
            })
            .children(buttons(End::Left))
            .child(div().flex_none().w(title_bar::lead(window)))
            .child(row)
            .child(self.reveal(selected, cx))
            .child(self.new_tab(it, cx))
            .children(self.notice(it, cx))
            .children(self.quitting(it, cx))
            .children(self.closing(it, cx))
            .children(self.attention(it, cx))
            .children(self.suspended(it, cx))
            .children(self.stashed(it, cx))
            .children(self.branch_note(it, cx))
            .children(self.asides(it, cx))
            .children(self.menus(it, cx))
            .children(buttons(End::Right))
            .children(self.ghost(it, cx))
            .children(self.hover_card(it, cx))
            .child(self.listen(cx));
        title_bar::caption(strip, window).into_any_element()
    }
}
