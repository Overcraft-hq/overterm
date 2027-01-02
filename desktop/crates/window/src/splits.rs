//! A tab's panes: split, gone between, made larger, moved, closed; and how
//! they are drawn, each under a bar of its own, with lines to drag between
//! them. How they share the room is [`overterm_layout::SplitTree`]'s.

use std::cell::Cell;
use std::rc::Rc;

use ghostty_config::{Action, GotoSplit, NewSplit, ResizeSplit};
use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, CursorStyle, Div, Entity, FontWeight, Hsla,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    SharedString, Stateful, StyleRefinement, Window, canvas, deferred, div, point, prelude::*, px,
    size,
};
use overterm_layout::{
    Axis, Direction, Divider, Focus, Mark, Opening, PaneId, PaneTitle, Rect, SplitTree, Tab, TabId,
};

use overterm_field::edit::words;
use overterm_terminal::TerminalPane;

use crate::card::{self, tip};
use crate::commands::{
    AskSelection, Close, CopyMode, EqualizePanes, MovePaneOut, QueuePrompt, RenamePane,
    RotateSplit, SplitBestFit, SplitDown, SplitRight, SwapPanes, ZoomPane,
};
use crate::icons::{Icon, icon};
use crate::keys;
use crate::menu::Entry;
use crate::pane::{Content, Pane, Shade, Word, WordIs};
use crate::theme::{ChromeTheme, color, status};
use crate::workspace::Workspace;

/// The bar of a pane is this high.
pub(crate) const BAR: Pixels = px(38.0);
/// How far from its line, on either side, a divider is held.
const GRAB: f32 = 4.0;

/// Where the panes were last drawn.
pub(crate) type Area = Rc<Cell<Bounds<Pixels>>>;

/// A line between two panes while it is dragged.
pub(crate) struct Held {
    tab: TabId,
    divider: Divider,
    /// The pointer from the line, which stays that far from it.
    grabbed: f32,
}

pub(crate) fn rect(bounds: Bounds<Pixels>) -> Rect {
    let Bounds { origin, size } = bounds;
    Rect::new(origin.x.into(), origin.y.into(), size.width.into(), size.height.into())
}

pub(crate) fn bounds(rect: Rect) -> Bounds<Pixels> {
    Bounds::new(point(px(rect.x), px(rect.y)), size(px(rect.width), px(rect.height)))
}

fn along(axis: Axis, at: Point<Pixels>) -> f32 {
    match axis {
        Axis::Horizontal => at.x.into(),
        Axis::Vertical => at.y.into(),
    }
}

fn direction(of: ghostty_config::Direction) -> Direction {
    use ghostty_config::Direction as Said;
    match of {
        Said::Up => Direction::Up,
        Said::Down => Direction::Down,
        Said::Left => Direction::Left,
        Said::Right => Direction::Right,
    }
}

impl Workspace {
    /// What a key asks about the panes of the tab in front; false for what
    /// isn't about them.
    pub(crate) fn split_action(
        &mut self,
        action: &Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(front) = self.front() else { return false };
        match action {
            Action::NewSplit(to) => {
                let to = match to {
                    NewSplit::Right => Some(Direction::Right),
                    NewSplit::Down => Some(Direction::Down),
                    NewSplit::Left => Some(Direction::Left),
                    NewSplit::Up => Some(Direction::Up),
                    NewSplit::Auto => None,
                };
                self.split(front, to, window, cx);
            }
            Action::GotoSplit(to) => {
                let to = match to {
                    GotoSplit::Previous => Focus::Previous,
                    GotoSplit::Next => Focus::Next,
                    GotoSplit::Up => Focus::Up,
                    GotoSplit::Down => Focus::Down,
                    GotoSplit::Left => Focus::Left,
                    GotoSplit::Right => Focus::Right,
                };
                let next = self.tabs.selected().and_then(|it| it.panes.neighbor(front, to));
                if let Some(next) = next {
                    self.go_to_pane(next, window, cx);
                }
            }
            Action::ResizeSplit(ResizeSplit { direction: to, by }) => {
                let to = direction(*to);
                let area = self.area.get().size;
                let room = along(to.axis(), point(area.width, area.height));
                if room > 0.0 {
                    let by = f32::from(*by) / room;
                    self.arrange(front, |tab| _ = tab.panes.resize(front, to, by), window, cx);
                }
            }
            Action::EqualizeSplits => {
                let equal = |tab: &mut Tab| tab.panes = tab.panes.clone().equalized();
                self.arrange(front, equal, window, cx);
            }
            Action::ToggleSplitZoom => self.toggle_zoom(front, window, cx),
            _ => return false,
        }
        true
    }

    /// Changes how a tab's panes stand, which are the same before and after.
    fn arrange(
        &mut self,
        pane: PaneId,
        change: impl FnOnce(&mut Tab),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = self.tabs.of_pane(pane).map(|it| it.id);
        if let Some(tab) = tab.and_then(|it| self.tabs.get_mut(it)) {
            change(tab);
        }
        self.settle(window, cx);
    }

    /// A terminal beside a pane, in its folder; along the longer side where
    /// it isn't said which.
    pub(crate) fn split(
        &mut self,
        at: PaneId,
        to: Option<Direction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.of_pane(at).is_none() {
            return;
        }
        let to = to.unwrap_or_else(|| self.best_fit(at));
        let directory = self.panes.get(&at).and_then(|it| it.directory.clone());
        let new = self.new_pane(directory, window, cx);
        self.arrange(at, |tab| tab.split(at, new, to), window, cx);
    }

    /// By the room the pane has among the others, its bar and all: zoomed, it
    /// is as large as the tab.
    fn best_fit(&self, pane: PaneId) -> Direction {
        let tab = self.tabs.of_pane(pane);
        let panes = tab.map(|it| it.panes.layout(rect(self.area.get())).0).unwrap_or_default();
        let room = panes.into_iter().find(|it| it.0 == pane).map(|it| it.1);
        room.map_or(Direction::Right, |it| Direction::best_fit(it.width, it.height))
    }

    /// To a pane, wherever its tab is, with the keyboard.
    pub fn go_to_pane(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.of_pane(pane).map(|it| it.id) else { return };
        if let Some(tab) = self.tabs.get_mut(tab) {
            tab.go_to(pane);
        }
        self.go_to(tab, window, cx);
        // Also when it was the one in front, and the sidebar had it.
        self.focus_front(window, cx);
    }

    fn toggle_zoom(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        self.arrange(pane, |tab| tab.toggle_zoom(pane), window, cx);
    }

    /// The pane and the next as they are read trade places; the keyboard
    /// stays with it.
    pub(crate) fn swap_pane(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let swap = |tab: &mut Tab| {
            if let Some(next) = tab.panes.neighbor(pane, Focus::Next) {
                tab.panes.swap(pane, next);
                tab.zoomed = None;
            }
        };
        self.arrange(pane, swap, window, cx);
    }

    pub(crate) fn rotate_split(
        &mut self,
        pane: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rotate = |tab: &mut Tab| {
            tab.panes.rotate(pane);
            tab.zoomed = None;
        };
        self.arrange(pane, rotate, window, cx);
    }

    /// Out of its split into a tab of its own, placed as any new one is, with
    /// what runs in it.
    pub(crate) fn move_pane_out(
        &mut self,
        id: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let split = self.tabs.of_pane(id).filter(|it| it.is_split()).map(|it| it.id);
        let Some(from) = split else { return };
        let Some(directory) = self.panes.get(&id).map(|it| it.directory.clone()) else { return };
        if let Some(tab) = self.tabs.get_mut(from) {
            tab.without(id);
            let rest = tab.focused;
            self.retitle(rest, window, cx);
        }
        let placement = self.tabs.placement(Opening::Here, Some(from), directory.as_deref());
        self.add_tab(Tab::new(id, directory), placement, Some(from), window, cx);
    }

    // The lines between them.

    fn hold(&mut self, tab: TabId, divider: Divider, at: Point<Pixels>, cx: &mut Context<Self>) {
        let line = bounds(divider.line).origin;
        let grabbed = along(divider.axis, at) - along(divider.axis, line);
        self.held = Some(Held { tab, divider, grabbed });
        cx.notify();
    }

    fn drag_held(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(Held { tab, divider, grabbed }) = &self.held else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.held = None;
            return cx.notify();
        }
        let Rect { x, y, width, height } = divider.area;
        let (from, room) = match divider.axis {
            Axis::Horizontal => (x, width),
            Axis::Vertical => (y, height),
        };
        let at = along(divider.axis, event.position) - grabbed - from;
        let ratio = at / (room - SplitTree::<PaneId>::DIVIDER).max(1.0);
        if let Some(tab) = self.tabs.get_mut(*tab) {
            tab.panes.set_ratio(ratio, &divider.path);
        }
        cx.notify();
    }

    /// Over the whole window while a line is held, so that nothing else hears
    /// of the pointer.
    pub(crate) fn line_held(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let held = self.held.as_ref()?;
        let up = |this: &mut Self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
            this.held = None;
            cx.notify();
        };
        let over = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .cursor(cursor(held.divider.axis))
            .on_mouse_move(cx.listener(Self::drag_held))
            .on_mouse_up(MouseButton::Left, cx.listener(up));
        Some(deferred(over).with_priority(1))
    }

    // The menu.

    /// What is done with a pane, for the one it is asked on, which gets the
    /// keyboard as by a press on it.
    pub(crate) fn pane_menu(
        &mut self,
        pane: PaneId,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pane_focused(pane, window, cx);
        self.focus_front(window, cx);
        let entries = self.pane_entries(pane, cx);
        self.open_menu(entries, at, window, cx);
    }

    fn pane_entries(&self, id: PaneId, cx: &Context<Self>) -> Vec<Entry> {
        let Some(tab) = self.tabs.of_pane(id) else { return Vec::new() };
        let Some(pane) = self.panes.get(&id) else { return Vec::new() };
        let key = |action: &Action| keys::words_of(action, &self.settings.keybinds);
        let mut entries: Vec<Entry> = Vec::new();
        if let Some(terminal) = pane.terminal() {
            let has_selection = terminal.read(cx).selected_text().is_some();
            let of = terminal.clone();
            let copy = Self::line(words::COPY, cx, move |_, window, cx| {
                of.update(cx, |it, cx| it.copy(window, cx))
            });
            let of = terminal.clone();
            let paste = Self::line(words::PASTE, cx, move |_, window, cx| {
                of.update(cx, |it, cx| it.paste(window, cx));
            });
            let of = terminal.clone();
            let all = Self::line(words::SELECT_ALL, cx, move |_, _, cx| {
                of.update(cx, |it, cx| it.select_all(cx));
            });
            let asks = self.line_for::<AskSelection>(false, cx, move |it, window, cx| {
                it.ask_about(id, window, cx);
            });
            entries.extend([
                copy.key(key(&Action::Copy(ghostty_config::CopyFormat::Mixed)))
                    .enabled(has_selection)
                    .into(),
                paste.key(key(&Action::Paste)).into(),
                all.key(key(&Action::SelectAll)).into(),
                Entry::Line,
                asks.enabled(has_selection).into(),
                Entry::Line,
            ]);
        }
        let is_split = tab.is_split();
        let right = self.line_for::<SplitRight>(false, cx, move |it, window, cx| {
            it.split(id, Some(Direction::Right), window, cx);
        });
        let down = self.line_for::<SplitDown>(false, cx, move |it, window, cx| {
            it.split(id, Some(Direction::Down), window, cx);
        });
        let best = self.line_for::<SplitBestFit>(false, cx, move |it, window, cx| {
            it.split(id, None, window, cx);
        });
        let is_zoomed = tab.zoomed.is_some();
        let zoom = self.line_for::<ZoomPane>(is_zoomed, cx, move |it, window, cx| {
            it.toggle_zoom(id, window, cx);
        });
        let equal = self.line_for::<EqualizePanes>(false, cx, move |it, window, cx| {
            it.perform(&Action::EqualizeSplits, window, cx);
        });
        let swap = self.line_for::<SwapPanes>(false, cx, move |it, window, cx| {
            it.swap_pane(id, window, cx);
        });
        let rotate = self.line_for::<RotateSplit>(false, cx, move |it, window, cx| {
            it.rotate_split(id, window, cx);
        });
        let out = self.line_for::<MovePaneOut>(false, cx, move |it, window, cx| {
            it.move_pane_out(id, window, cx);
        });
        entries.extend([
            right.into(),
            down.into(),
            best.into(),
            Entry::Line,
            zoom.enabled(is_split).into(),
            equal.enabled(is_split).into(),
            swap.enabled(is_split).into(),
            rotate.enabled(is_split).into(),
            out.enabled(is_split).into(),
            Entry::Line,
        ]);
        let rename = self.line_for::<RenamePane>(false, cx, move |it, window, cx| {
            it.begin_rename(id, window, cx);
        });
        entries.push(rename.into());
        if self.has_agent(id) {
            let queue = self.line_for::<QueuePrompt>(false, cx, move |it, window, cx| {
                it.host.clone().queue_prompt(id, it, window, cx);
            });
            entries.push(queue.into());
        }
        if let Some(terminal) = pane.terminal().cloned() {
            let clear = Self::line("Clear the Screen", cx, move |_, window, cx| {
                terminal.update(cx, |it, cx| it.clear(window, cx));
            });
            entries.push(clear.key(key(&Action::ClearScreen)).into());
            let it = pane.terminal().filter(|_| !pane.is_suspended()).map(|it| it.read(cx));
            let (is_on, can) =
                it.map_or((false, false), |it| (it.is_in_copy_mode(), it.can_copy_mode()));
            let copies = self.line_for::<CopyMode>(is_on, cx, move |it, window, cx| {
                it.go_to_pane(id, window, cx);
                it.toggle_copy_mode(window, cx);
            });
            entries.push(copies.enabled(can).into());
        }
        let close = self.line_for::<Close>(is_split, cx, move |it, window, cx| {
            it.close_pane(id, window, cx);
        });
        entries.extend([Entry::Line, close.into()]);
        entries
    }

    // Drawing.

    /// The panes of a tab in their places, or the one that is zoomed.
    pub(crate) fn panes(&self, tab: &Tab, cx: &Context<Self>) -> impl IntoElement + use<> {
        let shown = tab.shown().into_iter();
        let drawn: Vec<(PaneId, AnyElement)> =
            shown.filter_map(|id| Some((id, self.pane(tab, id, cx)?))).collect();
        let tree = tab.zoomed.map_or_else(|| tab.panes.clone(), SplitTree::Leaf);
        let (this, area, tab, ink) = (cx.entity(), self.area.clone(), tab.id, self.theme.divider);
        canvas(
            move |all, window, cx| {
                area.set(all);
                let (places, lines) = tree.layout(rect(all));
                let place = |id| places.iter().find(|it| it.0 == id).map(|it| bounds(it.1));
                let mut parts = Vec::new();
                for (id, mut pane) in drawn {
                    let Some(place) = place(id) else { continue };
                    pane.prepaint_as_root(place.origin, place.size.into(), window, cx);
                    parts.push(pane);
                }
                for (index, line) in lines.into_iter().enumerate() {
                    let place = held_at(&line);
                    let mut line = divider(index, tab, line, ink, &this);
                    line.prepaint_as_root(place.origin, place.size.into(), window, cx);
                    parts.push(line);
                }
                parts
            },
            |_, parts, window, cx| {
                for mut part in parts {
                    part.paint(window, cx);
                }
            },
        )
        .size_full()
    }

    fn pane(&self, tab: &Tab, id: PaneId, cx: &Context<Self>) -> Option<AnyElement> {
        let pane = self.panes.get(&id)?;
        let whole = StyleRefinement::default().size_full();
        let content = match &pane.content {
            Content::Terminal(terminal) => terminal.clone().cached(whole).into_any_element(),
            Content::Item(item) => item.view().into_any_element(),
            Content::Failure(words) => {
                let words = div().p(px(16.0)).text_color(self.theme.text2).child(words.clone());
                words.into_any_element()
            }
        };
        // Over its bar too.
        let dim = (tab.zoomed.is_none() && tab.focused != id).then(|| {
            let over = div().absolute().top_0().left_0().size_full();
            over.debug_selector(move || format!("dim {}", id.number()))
                .bg(self.theme.term.opacity(self.host.wishes(cx).dim))
        });
        let drawn = div()
            .debug_selector(move || format!("pane {}", id.number()))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(self.theme.term)
            .flex()
            .flex_col()
            .child(self.bar(tab, id, pane, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .track_focus(&pane.focus)
                    .when(pane.is_suspended(), |it| {
                        it.on_key_down(cx.listener(move |this, event, window, cx| {
                            this.key_unheard(id, event, window, cx);
                        }))
                    })
                    .child(content)
                    .children(self.cover(tab.id, id, cx)),
            )
            .children(dim)
            .children(self.over(id));
        Some(drawn.into_any_element())
    }

    /// The bar over a pane: what runs there and where, how it stands, and
    /// what can be done with it.
    fn bar(
        &self,
        tab: &Tab,
        id: PaneId,
        pane: &Pane,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let has_keyboard = tab.focused == id;
        let of_tab = tab.custom_title.as_deref().filter(|_| !tab.is_split());
        let given = pane.name.as_deref().or(of_tab);
        let PaneTitle { name, folder } = pane.words(given, self.home.as_deref(), cx);
        let field = self.name_of(id).cloned();
        let is_named = field.is_some();
        let island = tab.group().and_then(|it| self.tabs.group(it)).map(|it| it.name.clone());
        // An island is usually called what its folder is.
        let island = island.filter(|it| Some(it) != folder.as_ref());
        let label: SharedString = name.into();
        let name = match field {
            Some(field) => div().flex_auto().min_w(px(60.0)).max_w(px(220.0)).child(field),
            None => {
                let name = div().min_w(px(24.0)).truncate().font_weight(FontWeight::SEMIBOLD);
                name.text_color(if has_keyboard { theme.text } else { theme.text2 })
                    .child(label.clone())
            }
        };
        let beside = |words: String| {
            div().flex_shrink(1.0).min_w_0().truncate().text_color(theme.text3).child(words)
        };
        let group: SharedString = format!("bar {}", id.number()).into();
        let press = cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            // Not the window's, which would take the keyboard to itself.
            cx.stop_propagation();
            window.prevent_default();
            if event.click_count == 2 {
                this.begin_rename(id, window, cx);
            } else {
                this.pane_focused(id, window, cx);
                this.focus_front(window, cx);
            }
        });
        let menu = cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            this.pane_menu(id, event.position, window, cx);
        });
        let said = pane.terminal().map(|it| self.said_in_bar(it, cx));
        let in_copy_mode = pane.terminal().filter(|it| it.read(cx).is_in_copy_mode()).cloned();
        let is_guarded = pane.terminal().is_some_and(|it| it.read(cx).is_guarded());
        div()
            .id(("bar", id.number()))
            .debug_selector(move || format!("bar {}", id.number()))
            .group(group.clone())
            .role(Role::Group)
            .aria_label(label)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(BAR)
            .pl(px(12.0))
            .pr(px(6.0))
            .bg(theme.card)
            .border_b_1()
            .border_color(theme.border)
            .when(!is_named, |it| it.on_mouse_down(MouseButton::Left, press))
            .on_mouse_down(MouseButton::Right, menu)
            .child(name)
            .children(folder.map(beside))
            .children(island.map(beside))
            .child(div().flex_1())
            .children(said.filter(|it| !it.is_empty()).map(|said| {
                // Where there is no room they give way, never the buttons.
                let said = div().children(said).flex().items_center().gap(px(6.0));
                said.min_w_0().overflow_hidden()
            }))
            .children(is_guarded.then(|| {
                let says = "Secure Keyboard Entry is on: no other app can read what you type here";
                let lock = div().id("guarded").debug_selector(|| "guarded".into()).flex_none();
                lock.role(Role::Image)
                    .aria_label(says)
                    .child(icon(Icon::LOCK, px(12.0), theme.text2))
                    .tooltip(tip(says, theme))
            }))
            .children(in_copy_mode.map(|terminal| {
                let says = "Copy mode: keys move and select here, none reach the shell \
                            — click to leave";
                let ink = theme.orange_text;
                div()
                    .id("in copy mode")
                    .debug_selector(|| "in copy mode".into())
                    .role(Role::Button)
                    .aria_label(says)
                    .flex_none()
                    .px(px(6.0))
                    .rounded(px(4.0))
                    .text_color(ink)
                    .font_weight(FontWeight::MEDIUM)
                    .hover(move |style| style.bg(ink.opacity(0.14)))
                    .child("Copy Mode")
                    .tooltip(tip(says, theme))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            window.prevent_default();
                            terminal.update(cx, |it, cx| it.leave_copy_mode(cx));
                            this.go_to_pane(id, window, cx);
                        }),
                    )
            }))
            .children(self.stands(tab, id))
            .child(self.bar_buttons(tab, id, cx).map(|it| match has_keyboard {
                true => it,
                // Clear and not left out: nothing moves as they come.
                false => it.opacity(0.0).group_hover(group, |it| it.opacity(1.0)),
            }))
    }

    /// The app's words of a terminal.
    fn said_in_bar(&self, terminal: &Entity<TerminalPane>, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let one = |(at, word): (usize, Word)| {
            let words = div()
                .id(("what the app says of it", at))
                .debug_selector(|| "said in the bar".into())
                .flex_shrink(1.0)
                .min_w_0()
                .truncate()
                .child(word.word.clone())
                .tooltip(tip(word.says.clone(), &theme));
            let words = match word.is {
                WordIs::Quiet => return words.text_color(theme.text3).into_any_element(),
                WordIs::Warns => {
                    let words = words.text_color(theme.legible(status::FAILED));
                    return words.font_weight(gpui::FontWeight::SEMIBOLD).into_any_element();
                }
                WordIs::Told(shade) => return pill(words, shade, &theme).into_any_element(),
                WordIs::Pill(shade) => {
                    let ink = shaded(shade, &theme);
                    pill(words, shade, &theme).hover(move |style| style.bg(ink.opacity(0.26)))
                }
                WordIs::Pressed => words
                    .px(px(6.0))
                    .rounded(px(4.0))
                    .text_color(theme.legible(status::FAILED))
                    .hover(move |style| style.bg(theme.row_hovered)),
                WordIs::Opens => words
                    .px(px(6.0))
                    .rounded(px(4.0))
                    .text_color(theme.text2)
                    .hover(move |style| style.bg(theme.row_hovered)),
            };
            let terminal = terminal.clone();
            words
                .role(Role::Button)
                .aria_label(format!("{}. {}", word.word, word.says))
                // Not the bar's: a press on it leaves the keyboard where it is.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    let (host, terminal, word) =
                        (this.host.clone(), terminal.clone(), word.clone());
                    if matches!(word.is, WordIs::Pill(_)) && !event.modifiers().secondary(cx) {
                        let lines = host.word_lines(&terminal, &word, cx);
                        if !lines.is_empty() {
                            this.open_menu(lines, event.position(), window, cx);
                        }
                        return;
                    }
                    // It may look at this window, which is at work now.
                    cx.defer(move |cx| host.word_pressed(&terminal, &word, cx));
                }))
                .into_any_element()
        };
        self.host.says_of(terminal, cx).bar.into_iter().enumerate().map(one).collect()
    }

    /// What its tab's mark is about, on the pane it is of.
    fn stands(&self, tab: &Tab, id: PaneId) -> Option<impl IntoElement + use<>> {
        if tab.told_by() != id {
            return None;
        }
        let theme = &self.theme;
        let activity = &tab.activity;
        let said = |or: &str| -> SharedString {
            activity.note().map_or_else(|| or.to_owned(), str::to_owned).into()
        };
        let words = div().min_w_0().truncate().text_size(px(11.0));
        Some(match activity.mark() {
            Mark::Waiting => words
                .px(px(8.0))
                .py(px(3.0))
                .rounded_full()
                .bg(color(status::WAITING).opacity(0.18))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.orange_text)
                .child(said("Waiting for you")),
            Mark::Failed => words.text_color(theme.legible(status::FAILED)).child(said("Failed")),
            Mark::Done => words.text_color(theme.green_text).child(said("Finished")),
            Mark::None if activity.is_working() => words.text_color(theme.text2).child("Working"),
            Mark::None => return None,
        })
    }

    fn bar_buttons(&self, tab: &Tab, id: PaneId, cx: &Context<Self>) -> gpui::Div {
        let theme = &self.theme;
        let number = id.number();
        let button = |name: &'static str, picture: Icon, says: SharedString| {
            let button = card::button((name, number), picture, px(24.0), says, theme);
            // Not the bar's: a press on one leaves the keyboard where it is.
            button.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let right = self.says::<SplitRight>(false, cx);
        let right = button("split right", Icon::SPLIT_RIGHT, right).on_click(
            cx.listener(move |it, _, window, cx| it.split(id, Some(Direction::Right), window, cx)),
        );
        let down = self.says::<SplitDown>(false, cx);
        let down = button("split down", Icon::SPLIT_DOWN, down).on_click(
            cx.listener(move |it, _, window, cx| it.split(id, Some(Direction::Down), window, cx)),
        );
        let zoom = tab.is_split().then(|| {
            let picture = if tab.zoomed.is_some() { Icon::UNZOOM } else { Icon::ZOOM };
            button("zoom", picture, self.says::<ZoomPane>(tab.zoomed.is_some(), cx))
                .on_click(cx.listener(move |it, _, window, cx| it.toggle_zoom(id, window, cx)))
        });
        let says = self.says::<Close>(tab.is_split(), cx);
        let close = button("close pane", Icon::CLOSE_WINDOW, says)
            .on_click(cx.listener(move |it, _, window, cx| it.close_pane(id, window, cx)));
        div().flex().flex_none().items_center().child(right).child(down).children(zoom).child(close)
    }
}

fn shaded(shade: Shade, theme: &ChromeTheme) -> Hsla {
    match shade {
        Shade::Good => theme.green_text,
        Shade::Waits => theme.orange_text,
        Shade::Quiet => theme.text2,
    }
}

/// A port is short and is to be read; what became of it may be cut after that.
fn pill(words: Stateful<Div>, shade: Shade, theme: &ChromeTheme) -> Stateful<Div> {
    let ink = shaded(shade, theme);
    let words = match shade {
        Shade::Waits => words.min_w(px(58.0)),
        Shade::Good | Shade::Quiet => words.flex_none(),
    };
    words
        .px(px(8.0))
        .py(px(3.0))
        .rounded_full()
        .bg(ink.opacity(0.16))
        .text_color(ink)
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
}

fn cursor(axis: Axis) -> CursorStyle {
    match axis {
        Axis::Horizontal => CursorStyle::ResizeLeftRight,
        Axis::Vertical => CursorStyle::ResizeUpDown,
    }
}

/// A line is one pixel, and is held from a little beside it.
fn held_at(divider: &Divider) -> Bounds<Pixels> {
    let Rect { x, y, width, height } = divider.line;
    bounds(match divider.axis {
        Axis::Horizontal => Rect::new(x - GRAB, y, width + 2.0 * GRAB, height),
        Axis::Vertical => Rect::new(x, y - GRAB, width, height + 2.0 * GRAB),
    })
}

fn divider(
    index: usize,
    tab: TabId,
    divider: Divider,
    ink: gpui::Hsla,
    this: &Entity<Workspace>,
) -> AnyElement {
    let this = this.clone();
    let axis = divider.axis;
    let line = div().flex_none().bg(ink);
    let line = match axis {
        Axis::Horizontal => line.w(px(1.0)).h_full(),
        Axis::Vertical => line.h(px(1.0)).w_full(),
    };
    div()
        .id(("divider", index))
        .debug_selector(move || format!("divider {index}"))
        .role(Role::Splitter)
        .size_full()
        .flex()
        .when(axis == Axis::Vertical, |it| it.flex_col())
        .items_center()
        .justify_center()
        .occlude()
        .cursor(cursor(axis))
        .child(line)
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx: &mut App| {
            cx.stop_propagation();
            window.prevent_default();
            this.update(cx, |it, cx| it.hold(tab, divider.clone(), event.position, cx));
        })
        .into_any_element()
}
