//! Commands Run in This Pane, laid over the window: a filter, failures only, the rows
//! newest first, and what can be done with the marked one.

use gpui::accesskit::Role;
use gpui::{
    App, AppContext as _, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, MouseDownEvent, Pixels, Render, ScrollHandle, SharedString, Stateful,
    Subscription, WeakEntity, Window, deferred, div, prelude::*, px,
};
use overterm_blocks::CommandBlock;
use overterm_blocks::list::rows;
use overterm_e2e::Node;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_terminal::TerminalPane;
use overterm_window::{ChromeTheme, Workspace, over_card, over_field, over_ground, over_keys};

use crate::Record;

const WIDE: Pixels = px(620.0);
const HIGH: Pixels = px(420.0);
const ROW: Pixels = px(30.0);

const MAC: bool = cfg!(target_os = "macos");

/// What the marked row is done with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verb {
    Rerun,
    CopyOutput,
    AskAgent,
}

pub struct CommandList {
    workspace: WeakEntity<Workspace>,
    theme: ChromeTheme,
    terminal: Entity<TerminalPane>,
    record: Record,
    field: Entity<Field>,
    failures_only: bool,
    /// The marked row's command, by its id: it stays marked as the rows change.
    marked: Option<i64>,
    scroll: ScrollHandle,
    _hearing: Subscription,
}

impl EventEmitter<DismissEvent> for CommandList {}

impl Focusable for CommandList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

/// Lays the list over the window; again, while it lies there, it goes.
pub(crate) fn toggle(
    workspace: &mut Workspace,
    terminal: Entity<TerminalPane>,
    record: Record,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let before = workspace.laid_over().and_then(|it| it.clone().downcast::<CommandList>().ok());
    if before.is_some() {
        return workspace.end_over(window, cx);
    }
    let (theme, this) = (*workspace.theme(), cx.weak_entity());
    let view = cx.new(|cx| CommandList::new(this, theme, terminal, record, window, cx));
    workspace.lay_over(&view, window, cx);
    let described = view.downgrade();
    workspace.describe_over(move |window, cx| {
        described.upgrade().map_or_else(
            || Node::new("commands").id("commands"),
            |it| it.read(cx).describe(window, cx),
        )
    });
}

impl CommandList {
    fn new(
        workspace: WeakEntity<Workspace>,
        theme: ChromeTheme,
        terminal: Entity<TerminalPane>,
        record: Record,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| Field::new("Filter", cx));
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.4),
        };
        field.update(cx, |it, _| it.colors = colors);
        let hearing =
            here::subscribe(&field, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Changed => {
                    this.marked = None;
                    cx.notify();
                }
                FieldEvent::Copied(_) | FieldEvent::Pasted => {
                    let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
                }
                FieldEvent::Entered(_) | FieldEvent::Escaped => {}
            });
        Self {
            workspace,
            theme,
            terminal,
            record,
            field,
            failures_only: false,
            marked: None,
            scroll: ScrollHandle::new(),
            _hearing: hearing,
        }
    }

    fn rows(&self, cx: &App) -> Vec<CommandBlock> {
        rows(self.record.blocks(), self.failures_only, self.field.read(cx).text())
    }

    /// Where the marked row is: the one picked, else the newest that finished.
    fn at(&self, rows: &[CommandBlock]) -> Option<usize> {
        let picked = self.marked.and_then(|id| rows.iter().position(|it| it.id == id));
        picked.or_else(|| rows.iter().position(|it| !it.is_running()))
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        if rows.is_empty() {
            return;
        }
        let now = self.at(&rows).unwrap_or(0).cast_signed();
        let next = (now + by).clamp(0, rows.len().cast_signed() - 1).cast_unsigned();
        self.marked = Some(rows[next].id);
        self.scroll.scroll_to_item(next);
        cx.notify();
    }

    pub(crate) fn set_failures_only(&mut self, on: bool, cx: &mut Context<Self>) {
        self.failures_only = on;
        self.marked = None;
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
            "tab" => self.set_failures_only(!self.failures_only, cx),
            "enter" if held.alt => self.choose(Verb::CopyOutput, window, cx),
            "enter" if held.shift => self.choose(Verb::AskAgent, window, cx),
            "enter" => self.choose(Verb::Rerun, window, cx),
            "escape" => cx.emit(DismissEvent),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    /// Done once the list is gone, to the pane it is about. One that still runs has nothing
    /// to be done with yet.
    pub(crate) fn choose(&mut self, verb: Verb, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let Some(block) = self.at(&rows).map(|at| rows[at].clone()) else { return };
        if block.is_running() {
            return;
        }
        let (workspace, terminal, record) =
            (self.workspace.clone(), self.terminal.clone(), self.record.clone());
        cx.emit(DismissEvent);
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| match verb {
                Verb::Rerun => crate::rerun(it, &terminal, &block, window, cx),
                Verb::CopyOutput => crate::copy_output(&terminal, &record, block, window, cx),
                Verb::AskAgent => crate::ask_agent(it, &terminal, &record, block, window, cx),
            });
        });
    }

    /// The rows as lines, the marked one with `> `.
    #[cfg(test)]
    pub(crate) fn lines(&self, cx: &App) -> Vec<String> {
        let rows = self.rows(cx);
        let at = self.at(&rows);
        let line = |(index, it): (usize, &CommandBlock)| {
            let sign = if Some(index) == at { "> " } else { "" };
            format!("{sign}{} — {}", it.command, it.detail())
        };
        rows.iter().enumerate().map(line).collect()
    }

    pub(crate) fn describe(&self, window: &Window, cx: &App) -> Node {
        let mut field = Node::new("field").id("commands.field").text(self.field.read(cx).text());
        if self.field.focus_handle(cx).contains_focused(window, cx) {
            field = field.state("focused");
        }
        let mut failures = Node::new("switch").id("commands.failures").text("Failures only");
        if self.failures_only {
            failures = failures.state("on");
        }
        let mut node = Node::new("commands").id("commands").child(field).child(failures);
        let rows = self.rows(cx);
        let at = self.at(&rows);
        for (index, block) in rows.iter().enumerate() {
            let words = format!("{} · {}", block.command, block.detail());
            let mut row = Node::new("row").id(&format!("commands.row.{}", block.id)).text(&words);
            if Some(index) == at {
                row = row.state("selected");
            }
            if block.failed() {
                row = row.state("failed");
            }
            node = node.child(row);
        }
        node
    }

    // Drawing.

    fn row(
        &self,
        index: usize,
        block: &CommandBlock,
        is_it: bool,
        cx: &Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = self.theme;
        let ink = if block.failed() { theme.orange_text } else { theme.text3 };
        let sign = if block.is_running() {
            "…"
        } else if block.failed() {
            "✕"
        } else {
            "✓"
        };
        let id = block.id;
        div()
            .id(("command", index))
            .role(Role::ListBoxOption)
            .aria_label(format!("{}, {}", block.command, block.detail()))
            .aria_selected(is_it)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(ROW)
            .px(px(10.0))
            .rounded(px(6.0))
            .when(is_it, |it| it.bg(theme.row_selected))
            .child(div().flex_none().w(px(14.0)).text_color(ink).child(sign))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family("monospace")
                    .child(block.command.clone()),
            )
            .child(div().flex_none().text_size(px(11.0)).text_color(ink).child(block.detail()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.marked = Some(id);
                this.choose(Verb::Rerun, window, cx);
            }))
    }

    fn keys(&self) -> Vec<(&'static str, SharedString)> {
        let [enter, alt, shift, tab, escape] = match MAC {
            true => ["↩", "⌥↩", "⇧↩", "⇥", "esc"],
            false => ["Enter", "Alt+Enter", "Shift+Enter", "Tab", "Esc"],
        };
        vec![
            (enter, "Rerun".into()),
            (alt, "Copy Output".into()),
            (shift, "Ask an Agent".into()),
            (tab, "Failures Only".into()),
            (escape, "Close".into()),
        ]
    }
}

impl Render for CommandList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let rows = self.rows(cx);
        let at = self.at(&rows);
        let cx: &Context<Self> = cx;
        let failed = self.record.blocks().iter().filter(|it| it.failed()).count();
        let count = format!("{failed} failed of {}", self.record.blocks().len());
        let toggle = div()
            .id("failures")
            .role(Role::CheckBox)
            .aria_label("Failures only")
            .aria_toggled(self.failures_only.into())
            .flex_none()
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .text_size(px(11.0))
            .when(self.failures_only, |it| {
                it.bg(theme.row_selected).font_weight(FontWeight::SEMIBOLD)
            })
            .child("Failures only")
            .on_click(
                cx.listener(|this, _, _, cx| this.set_failures_only(!this.failures_only, cx)),
            );
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(8.0))
            .py(px(5.0))
            .border_b_1()
            .border_color(theme.border)
            .child(toggle)
            .child(div().flex_1())
            .child(div().text_size(px(11.0)).text_color(theme.text3).child(count));
        let nothing = rows
            .is_empty()
            .then(|| div().p(px(12.0)).text_color(theme.text3).child("No command matches"));
        let list: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(index, it)| self.row(index, it, Some(index) == at, cx))
            .collect();
        let list = div()
            .id("commands")
            .role(Role::ListBox)
            .aria_label("Commands Run in This Pane")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(list)
            .children(nothing);
        let card = over_card("Commands Run in This Pane", (WIDE, HIGH), window, &theme)
            .text_size(px(12.5))
            .child(over_field(&self.field, &theme))
            .child(bar)
            .child(list)
            .child(over_keys(self.keys(), &theme));
        let ground = over_ground(card).capture_key_down(cx.listener(Self::key)).on_any_mouse_down(
            cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }),
        );
        deferred(ground).with_priority(1)
    }
}
