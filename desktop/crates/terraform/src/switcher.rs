//! Every open checkout's roots over any tab, to go to one by a few letters: to its card, to a
//! terminal in its folder, or to a plan of it.

use gpui::accesskit::Role;
use gpui::{
    Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    MouseDownEvent, Pixels, Render, ScrollHandle, SharedString, Stateful, Subscription, WeakEntity,
    Window, deferred, div, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_terraform_run::Scope;
use overterm_window::{ChromeTheme, Workspace, over_card, over_field, over_ground, over_keys};

use crate::card::badge;
use crate::every::{Every, Key, OneRoot};
use crate::hands::Does;
use crate::panel::{ROOTS, RootsPanel};

const WIDE: Pixels = px(620.0);
const HIGH: Pixels = px(420.0);
const ROW: Pixels = px(30.0);

/// What Return does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum For {
    Showing,
    Terminal,
    Planning,
}

impl For {
    fn hint(self) -> &'static str {
        match self {
            Self::Showing => "A Terraform root",
            Self::Terminal => "A Terraform root for a terminal",
            Self::Planning => "A Terraform root to plan",
        }
    }

    fn says(self) -> &'static str {
        match self {
            Self::Showing => "Terraform Switcher",
            Self::Terminal => "Terminal in Terraform Root",
            Self::Planning => "Plan Terraform Root",
        }
    }

    /// And with Alt, what else is wanted most.
    fn both(self) -> [(Does, &'static str); 2] {
        let show = (Does::Show, "Show it");
        let terminal = (Does::Terminal, "Terminal in it");
        match self {
            Self::Showing => [show, terminal],
            Self::Terminal => [terminal, show],
            Self::Planning => [(Does::Plan(Scope::All), "Plan it"), show],
        }
    }
}

pub(crate) struct Switcher {
    panel: WeakEntity<RootsPanel>,
    workspace: WeakEntity<Workspace>,
    every: Entity<Every>,
    theme: ChromeTheme,
    field: Entity<Field>,
    what: For,
    /// Which of those found the keys are at, by its name: others come while it is read.
    at: Option<Key>,
    scroll: ScrollHandle,
    _hearing: [Subscription; 2],
}

impl EventEmitter<DismissEvent> for Switcher {}

impl Focusable for Switcher {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Switcher {
    fn new(
        panel: WeakEntity<RootsPanel>,
        workspace: WeakEntity<Workspace>,
        every: Entity<Every>,
        theme: ChromeTheme,
        what: For,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| Field::new(what.hint(), cx));
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        field.update(cx, |it, _| it.colors = colors);
        let hearing = [
            cx.observe(&every, |_, _, cx| cx.notify()),
            here::subscribe(&field, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Changed => {
                    this.at = None;
                    this.scroll.scroll_to_item(0);
                    cx.notify();
                }
                FieldEvent::Copied(_) | FieldEvent::Pasted => {
                    let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
                }
                // Heard before the field is.
                FieldEvent::Entered(_) | FieldEvent::Escaped => {}
            }),
        ];
        every.update(cx, Every::read);
        let scroll = ScrollHandle::new();
        Self { panel, workspace, every, theme, field, what, at: None, scroll, _hearing: hearing }
    }

    fn found(&self, cx: &gpui::App) -> Vec<OneRoot> {
        let typed = self.field.read(cx).text();
        self.every.read(cx).roots.iter().filter(|it| it.is_meant(typed)).cloned().collect()
    }

    fn place(&self, found: &[OneRoot]) -> usize {
        let at = self.at.as_ref();
        at.and_then(|at| found.iter().position(|it| it.key() == *at)).unwrap_or(0)
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let found = self.found(cx);
        let last = found.len().saturating_sub(1);
        let to = self.place(&found).saturating_add_signed(by).min(last);
        self.at = found.get(to).map(OneRoot::key);
        self.scroll.scroll_to_item(to);
        cx.notify();
    }

    /// Before the field, whose arrows would walk in what is typed.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // An input method has its own list to walk.
        if self.field.read(cx).is_composing() {
            return;
        }
        match event.keystroke.key.as_str() {
            "up" => self.step(-1, cx),
            "down" => self.step(1, cx),
            "pageup" => self.step(-8, cx),
            "pagedown" => self.step(8, cx),
            "enter" => self.go(usize::from(event.keystroke.modifiers.alt), window, cx),
            "escape" if !self.field.read(cx).text().is_empty() => {
                self.field.update(cx, |field, cx| field.set_text("", cx));
                self.at = None;
                cx.notify();
            }
            "escape" => cx.emit(DismissEvent),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    /// The first or the second of what it does, with the one that the keys are at.
    fn go(&mut self, which: usize, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.found(cx);
        let Some(root) = found.get(self.place(&found)).cloned() else { return };
        let [first, second] = self.what.both().map(|it| it.0);
        let does = if which == 0 { first } else { second };
        cx.emit(DismissEvent);
        let panel = self.panel.clone();
        // The window is asked, which is putting this away.
        window.defer(cx, move |window, cx| {
            let _ = panel.update(cx, |it, cx| it.does(does, &root, window, cx));
        });
    }

    #[cfg(test)]
    pub fn lines(&self, cx: &gpui::App) -> Vec<String> {
        let found = self.found(cx);
        let at = self.place(&found);
        let sign = |it| if it == at { "> " } else { "" };
        let all = found.iter().enumerate();
        all.map(|(at, it)| format!("{}{} · {}", sign(at), it.checkout, it.name())).collect()
    }

    // Drawing.

    fn row(
        &self,
        at: usize,
        root: &OneRoot,
        is_it: bool,
        cx: &Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = self.theme;
        let about = format!("{} · {} · {}", root.checkout, root.workspace(), root.state);
        let marked = root.badge.map(|it| format!(", {it}")).unwrap_or_default();
        let (key, pressed) = (root.key(), root.key());
        div()
            .id(("root", at))
            .debug_selector(move || format!("switch to {at}"))
            .role(Role::ListBoxOption)
            .aria_label(format!("{}{marked}, {about}", root.name()))
            .aria_selected(is_it)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .h(ROW)
            .px(px(10.0))
            .rounded(px(6.0))
            .when(is_it, |it| it.bg(theme.row_selected))
            .child(div().flex_none().max_w(px(260.0)).truncate().child(root.name()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.0))
                    .text_color(theme.text3)
                    .child(about),
            )
            .children(root.badge.map(|it| badge(it, &theme)))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.at.as_ref() != Some(&key) {
                    this.at = Some(key.clone());
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                this.at = Some(pressed.clone());
                this.go(usize::from(event.modifiers().alt), window, cx);
            }))
    }
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let found = self.found(cx);
        let typed = self.field.read(cx).text().trim();
        let every = self.every.read(cx);
        let nothing = found.is_empty().then(|| {
            let words = match (every.is_reading(), typed.is_empty()) {
                (true, _) => "Reading the open checkouts…".to_owned(),
                (_, true) => "No Terraform root in a checkout that a tab is in.".to_owned(),
                (_, false) => format!("No root matches “{typed}”"),
            };
            div().p(px(12.0)).text_color(theme.text3).child(words)
        });
        let at = self.place(&found);
        let cx: &Context<Self> = cx;
        let rows = found.iter().enumerate().map(|(row, it)| self.row(row, it, row == at, cx));
        let rows: Vec<_> = rows.collect();
        let list = div()
            .id("roots to choose from")
            .role(Role::ListBox)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .children(nothing);
        let [enter, alt, escape] = match cfg!(target_os = "macos") {
            true => ["↩", "⌥↩", "esc"],
            false => ["Enter", "Alt+Enter", "Esc"],
        };
        let [first, second] = self.what.both().map(|it| SharedString::from(it.1));
        let keys = [(enter, first), (alt, second), (escape, "Close".into())];
        let card = over_card(self.what.says(), (WIDE, HIGH), window, &theme)
            .text_size(px(12.5))
            .child(over_field(&self.field, &theme))
            .child(list)
            .child(over_keys(keys, &theme));
        let ground = over_ground(card).capture_key_down(cx.listener(Self::key)).on_any_mouse_down(
            cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }),
        );
        deferred(ground).with_priority(1)
    }
}

impl RootsPanel {
    /// Lays the switcher over the window, whatever is in front there; its key again puts it
    /// away.
    pub fn switch(&mut self, what: For, window: &mut Window, cx: &mut Context<Self>) {
        if !self.app.read(cx).is_on {
            // The panel says that it is off.
            return self.ask(window, cx, |it, window, cx| {
                if it.shown_panel().is_none_or(|it| it.about().id != ROOTS.id) {
                    it.show_panel(ROOTS.id, window, cx);
                }
            });
        }
        let (panel, app, theme) = (cx.weak_entity(), self.app.clone(), self.theme);
        self.ask(window, cx, move |it, window, cx| {
            let before = it.laid_over().and_then(|it| it.clone().downcast::<Switcher>().ok());
            if before.is_some_and(|it| it.read(cx).what == what) {
                return it.end_over(window, cx);
            }
            let workspace = cx.weak_entity();
            let every = cx.new(|_| Every::new(&app, &workspace));
            let view = cx.new(|cx| Switcher::new(panel, workspace, every, theme, what, window, cx));
            it.lay_over(&view, window, cx);
        });
    }
}
