//! The history's panel: a filter, the items pinned first then newest — or, ⇥, the person's
//! snippets — and the marked one's detail beside them: its text, its picture, a secret one
//! hidden until shown, a snippet's `{{fields}}` to fill. Over the window in front when
//! Overterm is; over every app, without making Overterm the app in front, when its key is
//! pressed elsewhere.

use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::{
    App, AppContext as _, Bounds, Context, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, Global, Image, ImageFormat, KeyDownEvent, MouseDownEvent, ObjectFit, Pixels, Render,
    ScrollHandle, SharedString, Stateful, Subscription, WeakEntity, Window, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, deferred, div, img, prelude::*, px, size,
};
use overterm_clipboard::store::ClipItem;
use overterm_clipboard::{ClipKind, format};
use overterm_e2e::Node;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_snippets::Snippet;
use overterm_terminal::TerminalPane;
use overterm_window::{ChromeTheme, Workspace, over_card, over_field, over_ground, over_keys};

use crate::{History, history, said};

const WIDE: Pixels = px(820.0);
const HIGH: Pixels = px(480.0);
/// The list's share of the width; the detail has the rest.
const LIST: Pixels = px(380.0);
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

/// A snippet's fields, by its placeholders' names.
type Fields = Vec<(String, Entity<Field>)>;

/// Which list the panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    History,
    Snippets,
}

pub struct Picker {
    history: Entity<History>,
    theme: ChromeTheme,
    field: Entity<Field>,
    target: Target,
    mode: Mode,
    /// The marked item, by its id: it stays marked as the rows change.
    marked: Option<i64>,
    /// The marked snippet, by its place in the list.
    snippet_at: usize,
    /// A snippet's `{{name}}` fields, for the one they were made for.
    values: Option<(String, Fields)>,
    /// The secret item shown, by its id.
    revealed: Option<i64>,
    /// The marked image's picture, by its item's id; the one being read.
    image: Option<(i64, Arc<Image>)>,
    reading: Option<i64>,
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
                (this.marked, this.snippet_at) = (None, 0);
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
            mode: Mode::History,
            marked: None,
            snippet_at: 0,
            values: None,
            revealed: None,
            image: None,
            reading: None,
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

    fn snippets(&self, cx: &App) -> Vec<Snippet> {
        self.history.read(cx).snippets(cx)
    }

    fn marked_snippet(&self, cx: &App) -> Option<Snippet> {
        self.snippets(cx).get(self.snippet_at).cloned()
    }

    /// The marked snippet's field for `name`: a test's.
    #[cfg(test)]
    pub(crate) fn field_of(&self, name: &str) -> Option<Entity<Field>> {
        let (_, fields) = self.values.as_ref()?;
        fields.iter().find(|it| it.0 == name).map(|it| it.1.clone())
    }

    /// ⇥: the history, or the snippets.
    pub fn switch_mode(&mut self, cx: &mut Context<Self>) {
        self.mode = match self.mode {
            Mode::History => Mode::Snippets,
            Mode::Snippets => Mode::History,
        };
        self.snippet_at = 0;
        self.values = None;
        cx.notify();
    }

    /// The marked snippet's values, as typed in its fields.
    fn filled(&self, snippet: &Snippet, cx: &App) -> String {
        let values: Vec<(String, String)> = match &self.values {
            Some((id, fields)) if *id == snippet.id => fields
                .iter()
                .map(|(name, field)| (name.clone(), field.read(cx).text().to_owned()))
                .collect(),
            _ => Vec::new(),
        };
        snippet.filled(&values)
    }

    /// The marked snippet's fields, made once it is marked.
    fn ensure_fields(&mut self, cx: &mut Context<Self>) {
        let Some(snippet) = self.marked_snippet(cx).filter(|_| self.mode == Mode::Snippets) else {
            self.values = None;
            return;
        };
        if self.values.as_ref().is_some_and(|it| it.0 == snippet.id) {
            return;
        }
        let colors = FieldColors {
            text: self.theme.text,
            dim: self.theme.text3,
            selection: self.theme.accent.opacity(0.4),
        };
        let fields = snippet
            .placeholders()
            .into_iter()
            .map(|name| {
                let field = cx.new(|cx| Field::new(&name, cx));
                field.update(cx, |it, _| it.colors = colors);
                cx.observe(&field, |_, _, cx| cx.notify()).detach();
                (name, field)
            })
            .collect();
        self.values = Some((snippet.id.clone(), fields));
    }

    /// The marked image's picture, read once it is marked.
    fn read_image(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.marked_item(cx).filter(|it| it.kind == ClipKind::Image) else {
            return;
        };
        let id = item.id;
        if self.image.as_ref().is_some_and(|it| it.0 == id) || self.reading == Some(id) {
            return;
        }
        self.reading = Some(id);
        let answered = self.history.update(cx, |it, cx| it.image_data(id, cx));
        cx.spawn(async move |this, cx| {
            let png = answered.await.ok().flatten();
            let _ = this.update(cx, |this, cx| {
                if this.reading == Some(id) {
                    this.reading = None;
                }
                if let Some(png) = png {
                    this.image = Some((id, Arc::new(Image::from_bytes(ImageFormat::Png, png))));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.mode == Mode::Snippets {
            let count = self.snippets(cx).len();
            if count > 0 {
                let next = (self.snippet_at.cast_signed() + by).clamp(0, count.cast_signed() - 1);
                self.snippet_at = next.cast_unsigned();
                self.scroll.scroll_to_item(self.snippet_at);
            }
            return cx.notify();
        }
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
        if self.mode == Mode::Snippets {
            let Some(snippet) = self.marked_snippet(cx) else { return };
            let text = self.filled(&snippet, cx);
            let target = self.target.clone();
            self.history.update(cx, |it, cx| it.paste_text(text, target, cx));
            return self.close(window, cx);
        }
        let Some(item) = self.marked_item(cx) else { return };
        let target = self.target.clone();
        self.history.update(cx, |it, cx| it.pick(&item, target, cx));
        self.close(window, cx);
    }

    pub fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == Mode::Snippets {
            let Some(snippet) = self.marked_snippet(cx) else { return };
            let text = self.filled(&snippet, cx);
            self.history.update(cx, |it, cx| it.paste_text(text, Target::Copy, cx));
            return self.close(window, cx);
        }
        let Some(item) = self.marked_item(cx) else { return };
        self.history.update(cx, |it, cx| it.copy(&item, cx));
        self.close(window, cx);
    }

    /// A secret item shown, or hidden again.
    pub fn reveal(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.marked_item(cx).filter(|it| it.secret) else { return };
        self.revealed = if self.revealed == Some(item.id) { None } else { Some(item.id) };
        cx.notify();
    }

    fn pin(&mut self, cx: &mut Context<Self>) {
        if self.mode == Mode::Snippets {
            return;
        }
        if let Some(item) = self.marked_item(cx) {
            self.history.update(cx, |it, cx| it.toggle_pin(&item, cx));
        }
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        if self.mode == Mode::Snippets {
            return;
        }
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
            "tab" => self.switch_mode(cx),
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
        let mode = match self.mode {
            Mode::History => "history",
            Mode::Snippets => "snippets",
        };
        let mut node = Node::new("clipboard").id("clipboard").child(field);
        node = node.child(Node::new("mode").id("clipboard.mode").text(mode));
        let items = self.items(cx);
        let at = self.at(&items).map(|it| items[it].id);
        for mut child in self.history.read(cx).nodes() {
            let is_row = child.id.starts_with("clipboard.row.");
            if child.id == "clipboard.note" || is_row && self.mode == Mode::Snippets {
                continue;
            }
            if at.is_some_and(|id| child.id == format!("clipboard.row.{id}")) {
                child = child.state("selected");
            }
            node = node.child(child);
        }
        if self.mode == Mode::Snippets {
            for (index, snippet) in self.snippets(cx).iter().enumerate() {
                let id = format!("clipboard.snippet.{index}");
                let mut row = Node::new("row").id(&id).text(&snippet.name);
                if index == self.snippet_at {
                    row = row.state("selected");
                }
                node = node.child(row);
            }
        }
        node = node.child(self.detail_node(cx));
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

    /// What the detail says of the marked one.
    fn detail_node(&self, cx: &App) -> Node {
        let node = Node::new("detail").id("clipboard.detail");
        if self.mode == Mode::Snippets {
            let Some(snippet) = self.marked_snippet(cx) else {
                return node.text("Nothing selected");
            };
            let mut node = node.text(&self.filled(&snippet, cx));
            for name in snippet.placeholders() {
                let typed = match &self.values {
                    Some((id, fields)) if *id == snippet.id => fields
                        .iter()
                        .find(|it| it.0 == name)
                        .map(|it| it.1.read(cx).text().to_owned())
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                let id = format!("clipboard.snippet.value.{name}");
                node = node.child(Node::new("field").id(&id).text(&typed));
            }
            return node;
        }
        let Some(item) = self.marked_item(cx) else { return node.text("Nothing selected") };
        if item.secret && self.revealed != Some(item.id) {
            return node.text(format::HIDDEN).state("hidden");
        }
        let node = node.text(&item.text).state(item.kind.name());
        match &self.image {
            Some((id, _)) if *id == item.id => node.state("picture"),
            _ => node,
        }
    }

    // Drawing.

    fn snippet_row(
        &self,
        index: usize,
        snippet: &Snippet,
        cx: &Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = self.theme;
        let is_it = index == self.snippet_at;
        let line = format::line(&snippet.command, 80);
        div()
            .id(("snippet", index))
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(snippet.name.clone()))
            .aria_selected(is_it)
            .flex()
            .flex_col()
            .flex_none()
            .justify_center()
            .h(px(38.0))
            .px(px(10.0))
            .rounded(px(6.0))
            .when(is_it, |it| it.bg(theme.row_selected))
            .child(div().truncate().child(snippet.name.clone()))
            .child(div().truncate().text_size(px(11.0)).text_color(theme.text3).child(line))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                this.snippet_at = index;
                match event.click_count() {
                    2.. => this.choose(window, cx),
                    _ => cx.notify(),
                }
            }))
    }

    fn fact(&self, label: &'static str, value: String) -> gpui::Div {
        let theme = self.theme;
        div()
            .flex()
            .gap(px(8.0))
            .text_size(px(11.0))
            .child(div().text_color(theme.text3).child(label))
            .child(div().flex_1().min_w_0().truncate().child(value))
    }

    fn detail(&self, cx: &Context<Self>) -> gpui::AnyElement {
        let theme = self.theme;
        let shell = div().flex().flex_col().gap(px(8.0)).flex_1().min_w_0().p(px(12.0));
        let nothing = || shell_text("Nothing selected", theme.text3);
        if self.mode == Mode::Snippets {
            let Some(snippet) = self.marked_snippet(cx) else {
                return nothing().into_any_element();
            };
            let fields: Vec<gpui::Div> = match &self.values {
                Some((id, fields)) if *id == snippet.id => fields
                    .iter()
                    .map(|(name, field)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(div().w(px(90.0)).text_color(theme.text3).child(name.clone()))
                            .child(div().flex_1().child(over_field(field, &theme)))
                    })
                    .collect(),
                _ => Vec::new(),
            };
            return shell
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(snippet.name.clone()))
                .children(fields)
                .child(
                    div()
                        .id("clipboard.snippet.filled")
                        .flex_1()
                        .overflow_y_scroll()
                        .font_family("monospace")
                        .child(self.filled(&snippet, cx)),
                )
                .into_any_element();
        }
        let Some(item) = self.marked_item(cx) else { return nothing().into_any_element() };
        let hidden = item.secret && self.revealed != Some(item.id);
        let mut head = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().text_color(theme.text3).child(item.kind.symbol()))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(item.kind.label()));
        if item.secret {
            let words = if hidden { "Show" } else { "Hide" };
            let reveal = div()
                .id("clipboard.reveal")
                .role(Role::Button)
                .aria_label(words)
                .ml_auto()
                .px(px(8.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(theme.border)
                .child(words)
                .on_click(cx.listener(|this, _, _, cx| this.reveal(cx)));
            head = head
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text3)
                        .child("Looks like a password or a token"),
                )
                .child(reveal);
        }
        let body: gpui::AnyElement = if hidden {
            div()
                .font_family("monospace")
                .text_color(theme.text3)
                .child(format::HIDDEN)
                .into_any_element()
        } else if item.kind == ClipKind::Image {
            match &self.image {
                Some((id, picture)) if *id == item.id => img(picture.clone())
                    .max_w_full()
                    .max_h(px(260.0))
                    .object_fit(ObjectFit::Contain)
                    .rounded(px(6.0))
                    .into_any_element(),
                _ => div().text_color(theme.text3).child(item.text.clone()).into_any_element(),
            }
        } else {
            div()
                .id("clipboard.detail.text")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .when(item.kind == ClipKind::File, |it| it.font_family("monospace"))
                .child(item.text.clone())
                .into_any_element()
        };
        let mut facts = div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .border_t_1()
            .border_color(theme.border)
            .pt(px(6.0));
        if !item.app_name.is_empty() {
            facts = facts.child(self.fact("Copied in", item.app_name.clone()));
        }
        if item.kind != ClipKind::Image && !hidden {
            let size = format!(
                "{} characters · {}",
                item.text.chars().count(),
                format::bytes(item.text.len() as i64)
            );
            facts = facts.child(self.fact("Size", size));
        }
        shell
            .child(head)
            .child(div().flex_1().min_h_0().child(body))
            .child(facts)
            .into_any_element()
    }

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
            // One press marks it, two paste it.
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                this.marked = Some(id);
                match event.click_count() {
                    2.. => this.choose(window, cx),
                    _ => cx.notify(),
                }
            }))
    }

    fn keys(&self) -> Vec<(&'static str, SharedString)> {
        let [enter, copy, pin, delete, tab, escape] = match MAC {
            true => ["↩", "⌘C", "⌘P", "⌘⌫", "⇥", "esc"],
            false => ["Enter", "Ctrl+C", "Ctrl+P", "Ctrl+Backspace", "Tab", "Esc"],
        };
        let paste = match self.target {
            Target::Terminal(_) => "Paste",
            Target::App(_) | Target::Copy => "Copy",
        };
        let other = match self.mode {
            Mode::History => "Snippets",
            Mode::Snippets => "History",
        };
        let mut keys = vec![(enter, paste.into()), (copy, "Copy".into())];
        if self.mode == Mode::History {
            keys.extend([(pin, "Pin".into()), (delete, "Delete".into())]);
        }
        keys.extend([(tab, other.into()), (escape, "Close".into())]);
        keys
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        self.ensure_fields(cx);
        self.read_image(cx);
        let items = self.items(cx);
        let at = self.at(&items);
        let note = self.note(cx);
        let snippets = self.snippets(cx);
        let cx: &Context<Self> = cx;
        let (rows, nothing): (Vec<_>, _) = match self.mode {
            Mode::History => {
                let rows = items
                    .iter()
                    .enumerate()
                    .map(|(index, it)| self.row(index, it, Some(index) == at, cx))
                    .collect();
                (rows, (items.is_empty() && note.is_none()).then_some("Nothing copied yet"))
            }
            Mode::Snippets => {
                let rows = snippets
                    .iter()
                    .enumerate()
                    .map(|(index, it)| self.snippet_row(index, it, cx))
                    .collect();
                let empty = match self.field.read(cx).text().is_empty() {
                    true => "No snippets yet. Overterm's Snippets panel makes them.",
                    false => "No snippet matches.",
                };
                (rows, snippets.is_empty().then_some(empty))
            }
        };
        let nothing = nothing.map(|it| div().p(px(12.0)).text_color(theme.text3).child(it));
        let list = div()
            .id("clipboard")
            .role(Role::ListBox)
            .aria_label("Clipboard History")
            .flex()
            .flex_col()
            .flex_none()
            .w(LIST)
            .h_full()
            .p(px(6.0))
            .border_r_1()
            .border_color(theme.border)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .children(nothing);
        let list = div().flex().flex_1().min_h_0().child(list).child(self.detail(cx));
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

fn shell_text(words: &'static str, color: gpui::Hsla) -> gpui::Div {
    div().flex().flex_1().items_center().justify_center().text_color(color).child(words)
}
