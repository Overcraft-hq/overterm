//! The history's panel: a filter, the items pinned first then newest, and what can be done
//! with the marked one. Over the window in front when Overterm is; over every app, without
//! making Overterm the app in front, when its key is pressed elsewhere.

use gpui::accesskit::Role;
use gpui::{
    App, AppContext as _, Bounds, Context, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, Global, KeyDownEvent, MouseDownEvent, Pixels, Render, ScrollHandle, SharedString,
    Stateful, Subscription, WeakEntity, Window, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, deferred, div, prelude::*, px, size,
};
use overterm_clipboard::store::ClipItem;
use overterm_e2e::Node;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_terminal::TerminalPane;
use overterm_window::{ChromeTheme, Workspace, over_card, over_field, over_ground, over_keys};

use crate::{History, history, said};

const WIDE: Pixels = px(620.0);
const HIGH: Pixels = px(440.0);
const ROW: Pixels = px(30.0);

const MAC: bool = cfg!(target_os = "macos");

/// Where a pick goes, decided as the panel opens.
#[derive(Clone)]
pub enum Target {
    /// The terminal pane that had the keyboard: through its own paste.
    Terminal(WeakEntity<TerminalPane>),
    /// Another app, by its identifier: put on the clipboard for its own paste.
    App(String),
    /// Only onto the clipboard.
    Copy,
}

pub struct Picker {
    history: Entity<History>,
    theme: ChromeTheme,
    field: Entity<Field>,
    target: Target,
    /// The marked item, by its id: it stays marked as the rows change.
    marked: Option<i64>,
    scroll: ScrollHandle,
    /// Its own window, over other apps: closed rather than put away.
    floating: bool,
    _hearing: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for Picker {}

impl Focusable for Picker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

/// Lays the panel over the window; again, while it lies there, it goes.
pub fn toggle(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(history) = history(cx) else { return };
    let before = workspace.laid_over().and_then(|it| it.clone().downcast::<Picker>().ok());
    if before.is_some() {
        return workspace.end_over(window, cx);
    }
    let target =
        workspace.front_terminal().map_or(Target::Copy, |it| Target::Terminal(it.downgrade()));
    let theme = *workspace.theme();
    let view = cx.new(|cx| Picker::new(history, theme, target, false, window, cx));
    workspace.lay_over(&view, window, cx);
    let described = view.downgrade();
    workspace.describe_over(move |_, cx| {
        described
            .upgrade()
            .map_or_else(|| Node::new("clipboard").id("clipboard"), |it| it.read(cx).describe(cx))
    });
}

/// The panel in a window of its own, over other apps.
struct Floating(Option<WindowHandle<Picker>>);

impl Global for Floating {}

/// What its key does: the panel over Overterm's window in front, or, with another app in
/// front, over that app; pressed again, it goes.
pub fn from_key(cx: &mut App) {
    let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
    if let Some(front) = front {
        let _ = front.update(cx, toggle);
        return;
    }
    let open = cx.try_global::<Floating>().and_then(|it| it.0);
    if let Some(open) = open {
        cx.set_global(Floating(None));
        let _ = open.update(cx, |_, window, _| window.remove_window());
        return;
    }
    let Some(history) = history(cx) else { return };
    let app = history.read(cx).board.front_app().0;
    let theme = overterm_window::windows(cx)
        .first()
        .and_then(|it| it.read(cx).ok().map(|it| *it.theme()))
        .unwrap_or_default();
    let options = WindowOptions {
        kind: WindowKind::PopUp,
        titlebar: None,
        focus: true,
        show: true,
        is_movable: false,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(WIDE, HIGH), cx))),
        ..WindowOptions::default()
    };
    let opening = cx.open_window(options, move |window, cx| {
        cx.new(|cx| Picker::new(history, theme, Target::App(app), true, window, cx))
    });
    cx.spawn(async move |cx| {
        let Ok(handle) = opening.await else { return };
        cx.update(|cx| {
            cx.set_global(Floating(Some(handle)));
            let _ = handle.update(cx, |it, window, cx| {
                window.focus(&it.field.focus_handle(cx), cx);
                // Another app taken to the front: it goes, as a menu does.
                let closes = cx.observe_window_activation(window, |_, window, cx| {
                    if !window.is_window_active() {
                        cx.set_global(Floating(None));
                        window.remove_window();
                    }
                });
                it._hearing.push(closes);
            });
        });
    })
    .detach();
}

impl Picker {
    fn new(
        history: Entity<History>,
        theme: ChromeTheme,
        target: Target,
        floating: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| Field::new("Search the clipboard history", cx));
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.4),
        };
        field.update(cx, |it, _| it.colors = colors);
        let typed = here::subscribe(&field, window, cx, |this, field, event, _, cx| {
            if matches!(event, FieldEvent::Changed) {
                let query = field.read(cx).text().to_owned();
                this.marked = None;
                this.history.update(cx, |it, cx| it.set_query(&query, cx));
            }
        });
        let follows = cx.observe(&history, |_, _, cx| cx.notify());
        history.update(cx, |it, cx| {
            it.note = None;
            it.set_query("", cx);
            // The limits applied as it opens.
            it.trim(cx);
        });
        Self {
            history,
            theme,
            field,
            target,
            marked: None,
            scroll: ScrollHandle::new(),
            floating,
            _hearing: vec![typed, follows],
        }
    }

    fn items(&self, cx: &App) -> Vec<ClipItem> {
        self.history.read(cx).items().to_vec()
    }

    fn at(&self, items: &[ClipItem]) -> Option<usize> {
        let picked = self.marked.and_then(|id| items.iter().position(|it| it.id == id));
        picked.or_else(|| (!items.is_empty()).then_some(0))
    }

    fn marked_item(&self, cx: &App) -> Option<ClipItem> {
        let items = self.items(cx);
        self.at(&items).map(|at| items[at].clone())
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let items = self.items(cx);
        if items.is_empty() {
            return;
        }
        let now = self.at(&items).unwrap_or(0).cast_signed();
        let next = (now + by).clamp(0, items.len().cast_signed() - 1).cast_unsigned();
        self.marked = Some(items[next].id);
        self.scroll.scroll_to_item(next);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.floating {
            cx.set_global(Floating(None));
            window.remove_window();
        } else {
            cx.emit(DismissEvent);
        }
    }

    /// The marked item pasted where the panel was opened from, the panel gone first.
    pub fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.marked_item(cx) else { return };
        let target = self.target.clone();
        self.history.update(cx, |it, cx| it.pick(&item, target, cx));
        self.close(window, cx);
    }

    pub fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.marked_item(cx) else { return };
        self.history.update(cx, |it, cx| it.copy(&item, cx));
        self.close(window, cx);
    }

    fn pin(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = self.marked_item(cx) {
            self.history.update(cx, |it, cx| it.toggle_pin(&item, cx));
        }
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = self.marked_item(cx) {
            self.marked = None;
            self.history.update(cx, |it, cx| it.delete(&item, cx));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.field.read(cx).is_composing() {
            return;
        }
        let held = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "up" => self.step(-1, cx),
            "down" => self.step(1, cx),
            "enter" => self.choose(window, cx),
            "c" if held.secondary(cx) => self.copy(window, cx),
            "p" if held.secondary(cx) => self.pin(cx),
            "backspace" if held.secondary(cx) => self.delete(cx),
            "escape" => self.close(window, cx),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    /// What the panel says under its rows, where it says anything.
    fn note(&self, cx: &App) -> Option<String> {
        let history = self.history.read(cx);
        if !history.is_on() {
            return Some("Clipboard history is off — Settings ▸ Clipboard turns it on.".to_owned());
        }
        if history.board.kind() == "none" {
            return Some("This system's clipboard isn't watched yet.".to_owned());
        }
        history.note().map(str::to_owned)
    }

    pub(crate) fn describe(&self, cx: &App) -> Node {
        let field = Node::new("field").id("clipboard.field").text(self.field.read(cx).text());
        let mut node = Node::new("clipboard").id("clipboard").child(field);
        let items = self.items(cx);
        let at = self.at(&items).map(|it| items[it].id);
        for mut child in self.history.read(cx).nodes() {
            if child.id == "clipboard.note" {
                continue;
            }
            if at.is_some_and(|id| child.id == format!("clipboard.row.{id}")) {
                child = child.state("selected");
            }
            node = node.child(child);
        }
        if let Some(note) = self.note(cx) {
            node = node.child(Node::new("note").id("clipboard.note").text(&note));
        }
        let target = match &self.target {
            Target::Terminal(_) => "terminal".to_owned(),
            Target::App(app) => format!("app {app}"),
            Target::Copy => "copy".to_owned(),
        };
        node.child(Node::new("target").id("clipboard.target").text(&target))
    }

    // Drawing.

    fn row(
        &self,
        index: usize,
        item: &ClipItem,
        is_it: bool,
        cx: &Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = self.theme;
        let line = said(item);
        let id = item.id;
        let pin = if item.pinned { "📌" } else { "" };
        let from = item.app_name.clone();
        div()
            .id(("clip", index))
            .role(Role::ListBoxOption)
            .aria_label(format!("{}, {line}", item.kind.label()))
            .aria_selected(is_it)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(ROW)
            .px(px(10.0))
            .rounded(px(6.0))
            .when(is_it, |it| it.bg(theme.row_selected))
            .child(div().flex_none().w(px(16.0)).text_color(theme.text3).child(item.kind.symbol()))
            .child(div().flex_1().min_w_0().truncate().child(line))
            .child(div().flex_none().text_size(px(11.0)).child(pin))
            .child(div().flex_none().text_size(px(11.0)).text_color(theme.text3).child(from))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.marked = Some(id);
                this.choose(window, cx);
            }))
    }

    fn keys(&self) -> Vec<(&'static str, SharedString)> {
        let [enter, copy, pin, delete, escape] = match MAC {
            true => ["↩", "⌘C", "⌘P", "⌘⌫", "esc"],
            false => ["Enter", "Ctrl+C", "Ctrl+P", "Ctrl+Backspace", "Esc"],
        };
        let paste = match self.target {
            Target::Terminal(_) => "Paste",
            Target::App(_) | Target::Copy => "Copy",
        };
        vec![
            (enter, paste.into()),
            (copy, "Copy".into()),
            (pin, "Pin".into()),
            (delete, "Delete".into()),
            (escape, "Close".into()),
        ]
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let items = self.items(cx);
        let at = self.at(&items);
        let note = self.note(cx);
        let cx: &Context<Self> = cx;
        let nothing = (items.is_empty() && note.is_none())
            .then(|| div().p(px(12.0)).text_color(theme.text3).child("Nothing copied yet"));
        let rows: Vec<_> = items
            .iter()
            .enumerate()
            .map(|(index, it)| self.row(index, it, Some(index) == at, cx))
            .collect();
        let list = div()
            .id("clipboard")
            .role(Role::ListBox)
            .aria_label("Clipboard History")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .children(nothing);
        let note = note.map(|it| {
            div()
                .flex_none()
                .px(px(14.0))
                .py(px(6.0))
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(11.5))
                .text_color(theme.text3)
                .child(it)
        });
        let card = match self.floating {
            true => div()
                .id("Clipboard History")
                .role(Role::Dialog)
                .aria_label("Clipboard History")
                .flex()
                .flex_col()
                .size_full()
                .bg(theme.menu)
                .text_color(theme.text),
            false => over_card("Clipboard History", (WIDE, HIGH), window, &theme),
        };
        let card = card
            .text_size(px(12.5))
            .child(over_field(&self.field, &theme))
            .child(list)
            .children(note)
            .child(over_keys(self.keys(), &theme))
            .capture_key_down(cx.listener(Self::key));
        if self.floating {
            return card.into_any_element();
        }
        let ground =
            over_ground(card).on_any_mouse_down(cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }));
        deferred(ground).with_priority(1).into_any_element()
    }
}
