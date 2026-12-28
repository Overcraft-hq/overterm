//! The page: the agents, and the tasks. Whoever opens it looks for who waits for him
//! first, so the cards are what it opens with; `t` leads to the tasks and back.

use std::rc::Rc;

use gpui::{
    AnyView, App, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, Render, Subscription,
    Task, WeakEntity, Window, div, prelude::*, px,
};
use overterm_info::{Logs, Readings};
use overterm_resource_list::words;
use overterm_tasks_view::{BOARD, Board};
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Row, Stands, Workspace};

use crate::cards::{Cards, Source};

/// Its name in what is remembered is the board's, which had the page to itself: the key
/// that a person gave it, and the button at the rail, stay what they are.
pub static AGENTS: About = About {
    id: BOARD.id,
    name: "Agents",
    icon: Icon::GRID,
    key: BOARD.key,
    stands: Stands::Over,
    commands: &[],
};

/// What the cards are read with, one of each for the app.
#[derive(Clone)]
pub struct Reads {
    pub readings: Entity<Readings>,
    pub logs: Logs,
    pub source: Rc<dyn Source>,
}

/// The page as a window has it.
pub struct Agents(pub(crate) Entity<Page>);

impl Agents {
    pub fn new(reads: Reads, board: Board, cx: &mut Context<Workspace>) -> Self {
        let workspace = cx.weak_entity();
        let known = board.known(cx);
        Self(cx.new(|cx| {
            let page: WeakEntity<Page> = cx.weak_entity();
            let cards = cx.new(|cx| Cards::new(workspace, page, reads, known, cx));
            Page {
                _following: cx.observe(&cards, |_, _, cx| cx.notify()),
                cards,
                board,
                shows_tasks: false,
                is_shown: false,
                theme: ChromeTheme::default(),
            }
        }))
    }
}

impl Panel for Agents {
    fn about(&self) -> &'static About {
        &AGENTS
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus(cx)
    }

    fn set_shown(&self, shown: bool, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.is_shown = shown;
            it.tell(window, cx);
        });
    }

    fn look_at(&self, front: &Front, window: &mut Window, cx: &mut App) {
        // Whose repository the tasks are of. The cards are of every window.
        self.0.update(cx, |it, cx| it.board.look_at(front, window, cx));
    }

    fn rows(&self, front: &Front, cx: &mut App) -> Option<Task<Vec<Row>>> {
        // The tasks, whichever of the two is shown. The agents are in the tabs' rows.
        self.0.update(cx, |it, cx| it.board.rows(front, cx))
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            it.board.apply(theme, cx);
            it.cards.update(cx, |it, cx| it.apply(theme, cx));
            cx.notify();
        });
    }
}

pub(crate) struct Page {
    pub cards: Entity<Cards>,
    board: Board,
    /// As the person left it.
    pub shows_tasks: bool,
    is_shown: bool,
    theme: ChromeTheme,
    _following: Subscription,
}

impl Page {
    fn focus(&self, cx: &App) -> FocusHandle {
        match self.shows_tasks {
            true => self.board.focus_handle(cx),
            false => self.cards.read(cx).focus.clone(),
        }
    }

    /// The one that isn't on screen reads nothing.
    fn tell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (is_shown, tasks) = (self.is_shown, self.shows_tasks);
        self.board.set_shown(is_shown && tasks, window, cx);
        self.cards.update(cx, |it, cx| it.set_shown(is_shown && !tasks, cx));
    }

    pub fn show(&mut self, tasks: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.shows_tasks != tasks {
            self.shows_tasks = tasks;
            self.tell(window, cx);
        }
        window.focus(&self.focus(cx), cx);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "t" && !event.keystroke.modifiers.modified() {
            self.show(!self.shows_tasks, window, cx);
            cx.stop_propagation();
        }
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let view = |name: &'static str, help: &'static str, tasks: bool| {
            let is_on = self.shows_tasks == tasks;
            words(name, name, help, &theme)
                .debug_selector(move || format!("view {name}"))
                .aria_selected(is_on)
                .text_size(px(13.0))
                .when(is_on, |it| {
                    let it = it.bg(theme.row_selected).text_color(theme.text);
                    it.font_weight(FontWeight::SEMIBOLD)
                })
                .on_click(cx.listener(move |this, _, window, cx| this.show(tasks, window, cx)))
        };
        let summary = (!self.shows_tasks).then(|| self.cards.read(cx).summary()).flatten();
        let summary = div().flex_1().min_w_0().truncate().children(summary);
        let keys = match self.shows_tasks {
            true => "j k move · ↩ open · t agents · Esc close",
            false => "h j k l move · ↩ or 1–9 to the tab · t tasks · Esc close",
        };
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .px(px(16.0))
            .pt(px(14.0))
            .text_size(px(12.0))
            .text_color(theme.text2)
            .child(view("Agents", "Every window’s tabs, who waits for you first  t", false))
            .child(view("Tasks", "The worktrees of this repository, by what each needs  t", true))
            .child(div().w(px(6.0)))
            .child(summary)
            .child(div().flex_none().text_size(px(11.0)).text_color(theme.text3).child(keys));
        let body: AnyView = match self.shows_tasks {
            true => self.board.view(),
            false => self.cards.clone().into(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(Self::key))
            .child(head)
            .child(div().flex_1().min_h_0().child(body))
    }
}
