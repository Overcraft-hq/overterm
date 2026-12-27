//! What an agent asks, over the picture of its tab, and its choices: answered
//! without going there. A picture is too small to read a command in, so the lines
//! are written out over it, and a yes is there only where all of them fit.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, Pixels, Size, Task, div, prelude::*, px};
use overterm_agents::question::{Asks, Question};
use overterm_agents::screen::Screen;
use overterm_layout::{Mark, PaneId, TabId};

use super::Peek;
use crate::answering::Answered;
use crate::asked::{Sight, about, choice};
use crate::theme::ChromeTheme;

/// A screen that changes all the time isn't read at every look.
const APART: Duration = Duration::from_millis(500);
/// In less there is no room for a question and its choices.
const LEAST: Size<Pixels> = Size { width: px(250.0), height: px(190.0) };

/// Of the tabs that wait.
#[derive(Default)]
pub(super) struct Questions(HashMap<TabId, Asked>);

struct Asked {
    pane: PaneId,
    /// So much had been printed when its screen was read last, and when that was.
    looked: Option<(u64, Instant)>,
    reading: Option<Task<()>>,
    question: Option<Question>,
    sight: Rc<RefCell<Sight>>,
    /// An answer is on its way.
    going: Option<Task<()>>,
    says: Option<&'static str>,
}

impl Asked {
    fn new(pane: PaneId) -> Self {
        Self {
            pane,
            looked: None,
            reading: None,
            question: None,
            sight: Rc::default(),
            going: None,
            says: None,
        }
    }

    /// What its screen asks by now.
    fn take(&mut self, asks: Asks) {
        let question = match asks {
            // What Terraform asks for is answered in its pane alone.
            Asks::Question(it) if it.terraform.is_none() => Some(it),
            _ => None,
        };
        let is_same = match (&self.question, &question) {
            (Some(one), Some(other)) => one.is(other),
            (one, other) => one.is_none() && other.is_none(),
        };
        if !is_same {
            self.sight = Rc::default();
        }
        self.question = question;
    }
}

impl Peek {
    /// Reads the screens of those that wait, where something was printed since.
    pub(super) fn read_questions(&mut self, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.upgrade() else { return };
        let it = workspace.read(cx);
        let waiting = it.tabs.drawn().into_iter().filter_map(|id| it.tabs.get(id));
        let waiting: Vec<(TabId, PaneId)> = waiting
            .filter(|tab| tab.activity.mark() == Mark::Waiting)
            .map(|tab| (tab.id, tab.told_by()))
            .collect();
        let now = cx.background_executor().now();
        let before = self.questions.0.len();
        self.questions.0.retain(|id, _| waiting.iter().any(|it| it.0 == *id));
        let is_answered = self.questions.0.len() < before;
        for (tab, pane) in waiting {
            let asked = self.questions.0.entry(tab).or_insert_with(|| Asked::new(pane));
            if asked.pane != pane {
                *asked = Asked::new(pane);
            }
            let Some(terminal) = it.panes.get(&pane).and_then(|it| it.terminal()) else { continue };
            let terminal = terminal.read(cx);
            let prints = terminal.prints();
            let is_known = asked.looked.is_some_and(|(before, at)| {
                before == prints || now.saturating_duration_since(at) < APART
            });
            if is_known || asked.reading.is_some() {
                continue;
            }
            asked.looked = Some((prints, now));
            let shows = terminal.shows();
            let read = async move {
                let (text, columns) = shows();
                Screen::new(&text, columns).asks()
            };
            let read = cx.background_executor().spawn(read);
            asked.reading = Some(cx.spawn(async move |this, cx| {
                let asks = read.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(it) = this.questions.0.get_mut(&tab) {
                        it.reading = None;
                        it.take(asks);
                        cx.notify();
                    }
                });
            }));
        }
        if is_answered {
            cx.notify();
        }
    }

    fn choose(&mut self, tab: TabId, number: u8, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.upgrade() else { return };
        let Some(asked) = self.questions.0.get_mut(&tab).filter(|it| it.going.is_none()) else {
            return;
        };
        let Some(question) = asked.question.clone() else { return };
        let (pane, shown) = (asked.pane, asked.sight.borrow().count());
        let answer =
            workspace.update(cx, |it, cx| it.answer_agent(pane, &question, number, shown, cx));
        asked.says = None;
        asked.going = Some(cx.spawn(async move |this, cx| {
            let answered = answer.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(it) = this.questions.0.get_mut(&tab) {
                    it.going = None;
                    // What stands there now is to be read, whatever came of it.
                    it.looked = None;
                    it.says = match answered {
                        Answered::Unseen => Some("Not all of it fits here: read it in its tab."),
                        other => other.says(),
                    };
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// Over the lower part of a card that has room for it.
    pub(super) fn answers(
        &self,
        tab: TabId,
        room: Size<Pixels>,
        theme: &ChromeTheme,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let asked = self.questions.0.get(&tab)?;
        let question = asked.question.as_ref()?;
        if room.width < LEAST.width || room.height < LEAST.height {
            return None;
        }
        let shown = asked.sight.borrow().count();
        let this = cx.weak_entity();
        let news = move |cx: &mut gpui::App| drop(this.update(cx, |_, cx| cx.notify()));
        let all = question.about.len();
        let lines = about(question, all, &asked.sight, theme, news).text_size(px(11.0));
        // What has no room is cut, and counts as not seen.
        let lines = div().flex_shrink(1.0).min_h_0().overflow_hidden().child(lines);
        let choices = question.choices.iter().map(|it| {
            let number = it.number;
            let can = asked.going.is_none() && question.may_take(number, shown);
            choice(it, None, can, theme)
                .debug_selector(move || format!("peek choice {} {number}", tab.number()))
                .flex_none()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.choose(tab, number, cx);
                }))
        });
        let choices: Vec<_> = choices.collect();
        let says = asked.says.map(|it| div().flex_none().text_color(theme.orange_text).child(it));
        let over = div()
            .absolute()
            .left(px(6.0))
            .right(px(6.0))
            .bottom(px(6.0))
            .max_h(room.height - px(36.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .p(px(8.0))
            .rounded(px(7.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.menu)
            .text_size(px(11.5))
            // A press beside a choice is none on the card.
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(lines)
            .children(choices)
            .children(says);
        Some(over.into_any_element())
    }
}
