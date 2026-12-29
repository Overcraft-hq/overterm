//! An agent's question on a card, wherever the card is: what it is about, its choices,
//! and why one wasn't taken. An answer goes by `Workspace::answer_agent`, and only as
//! `Question::may_take` lets it: nobody allows what he wasn't shown.

use std::cell::RefCell;
use std::rc::Rc;

use futures::channel::oneshot;
use gpui::accesskit::Role;
use gpui::{App, Context, EventEmitter, Render, Task, Window, div, prelude::*, px};
use overterm_agents::inbox::Answer;
use overterm_agents::question::{Choice, Question};
use overterm_layout::{PaneId, TabId};
use overterm_window::{Answered, ChromeTheme, Sight, Workspace, about, choice, tip, window_of};

/// What a card is told of an answer that was given on it.
pub struct WasAnswered(pub Answered);

pub struct Asked {
    /// Whose names on the screen its parts have.
    tab: TabId,
    pane: PaneId,
    question: Question,
    /// The choices that a key takes, and what is written of that.
    keys: Vec<(u8, &'static str)>,
    /// So many lines of what it is about are there at first.
    first: usize,
    /// How much of it was in sight, and whether the person has opened all of it.
    sight: Rc<RefCell<Sight>>,
    is_open: bool,
    /// An answer is on its way.
    answering: Option<Task<()>>,
    /// Why the last one wasn't taken.
    says: Option<&'static str>,
    theme: ChromeTheme,
}

impl EventEmitter<WasAnswered> for Asked {}

/// Gives an answer to the window that the pane is in by now, once this one is done with
/// the press.
pub(crate) fn give(
    pane: PaneId,
    answer: impl FnOnce(&mut Workspace, &mut Context<Workspace>) -> Task<Answered> + 'static,
    cx: &mut App,
) -> Task<Answered> {
    let (tell, told) = oneshot::channel();
    cx.defer(move |cx| {
        let window = window_of(pane, cx);
        let task = window.and_then(|it| it.update(cx, |it, _, cx| answer(it, cx)).ok());
        let _ = tell.send(task);
    });
    cx.spawn(async move |_| match told.await.ok().flatten() {
        Some(task) => task.await,
        None => Answered::Gone,
    })
}

/// What a card says of a question that can't be answered on it.
pub fn elsewhere(answer: &Answer) -> Option<&'static str> {
    match answer {
        Answer::Tool => Some("Its yes and no are in its tab."),
        Answer::InPane => Some("What it asks can’t be answered from here: look in its tab."),
        Answer::None | Answer::Question(_) | Answer::Words(_) => None,
    }
}

impl Asked {
    pub fn new(
        (tab, pane): (TabId, PaneId),
        question: Question,
        first: usize,
        theme: &ChromeTheme,
    ) -> Self {
        Self {
            tab,
            pane,
            question,
            keys: Vec::new(),
            first,
            sight: Rc::default(),
            is_open: false,
            answering: None,
            says: None,
            theme: *theme,
        }
    }

    /// What the pane asks by now. Another question was seen by nobody yet; why the last
    /// answer wasn't taken is to be read still.
    pub fn ask(&mut self, pane: PaneId, question: &Question, cx: &mut Context<Self>) {
        self.pane = pane;
        if self.question.is(question) {
            if self.question == *question {
                return;
            }
        } else {
            (self.sight, self.is_open) = (Rc::default(), false);
        }
        self.question = question.clone();
        cx.notify();
    }

    pub(crate) fn set_keys(&mut self, keys: Vec<(u8, &'static str)>, cx: &mut Context<Self>) {
        if self.keys != keys {
            self.keys = keys;
            cx.notify();
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        cx.notify();
    }

    pub fn question(&self) -> &Question {
        &self.question
    }

    /// So many lines of what it is about were before the person.
    pub fn shown(&self) -> usize {
        self.sight.borrow().count()
    }

    /// Whether what came of a choice isn't known yet: until then it is held on to.
    pub fn is_answering(&self) -> bool {
        self.answering.is_some()
    }

    pub fn says(&self) -> Option<&'static str> {
        self.says
    }

    fn may(&self, number: u8) -> bool {
        self.question.may_take(number, self.shown())
    }

    /// All of what it is about, in place.
    fn open(&mut self, cx: &mut Context<Self>) {
        (self.is_open, self.says) = (true, None);
        cx.notify();
    }

    /// Takes a choice of it, if this one may be taken by now.
    pub fn choose(&mut self, number: u8, cx: &mut Context<Self>) {
        if self.answering.is_some() {
            return;
        }
        cx.notify();
        if !self.may(number) {
            // As much as is missing is opened: then it can be read.
            self.is_open = true;
            self.says = Some(match self.question.begins_above {
                true => "Its beginning isn’t on the screen: allow it in its tab.",
                false => "Read all of it first. Nothing was pressed.",
            });
            return;
        }
        self.says = None;
        let (pane, question, shown) = (self.pane, self.question.clone(), self.shown());
        let answer = move |it: &mut Workspace, cx: &mut Context<Workspace>| {
            it.answer_agent(pane, &question, number, shown, cx)
        };
        let given = give(pane, answer, cx);
        self.answering = Some(cx.spawn(async move |this, cx| {
            let answered = given.await;
            let _ = this.update(cx, |this, cx| {
                (this.answering, this.says) = (None, answered.says());
                cx.emit(WasAnswered(answered));
                cx.notify();
            });
        }));
    }

    /// The command or the change: its first lines, and all as the person asks.
    fn about(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (theme, tab, question) = (&self.theme, self.tab, &self.question);
        let all = &question.about;
        if all.is_empty() && !question.begins_above {
            return None;
        }
        let shown = if self.is_open { all.len() } else { all.len().min(self.first) };
        let small = || div().text_size(px(11.0)).text_color(theme.text3);
        let above = "It begins above what its screen shows";
        let above = question.begins_above.then(|| small().child(above));
        let this = cx.weak_entity();
        let news = move |cx: &mut App| drop(this.update(cx, |_, cx| cx.notify()));
        let lines = about(question, shown, &self.sight, theme, news).text_size(px(11.5));
        let more = (all.len() > shown).then(|| {
            let count = all.len() - shown;
            let words =
                if count == 1 { "1 more line".into() } else { format!("{count} more lines") };
            div()
                .id(("more", tab.number()))
                .debug_selector(move || format!("more {}", tab.number()))
                .role(Role::Button)
                .aria_label(words.clone())
                .tab_index(0)
                .pt(px(4.0))
                .text_color(theme.accent_text)
                .cursor_pointer()
                .child(words)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open(cx);
                }))
        });
        let block = div().p(px(8.0)).rounded(px(6.0)).bg(theme.term);
        Some(block.children(above).child(lines).children(more))
    }
}

impl Render for Asked {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, tab) = (self.theme, self.tab);
        let is_going = self.answering.is_some();
        let one = |it: &Choice| {
            let number = it.number;
            let key = self.keys.iter().find(|it| it.0 == number).map(|it| it.1);
            let can = self.may(number) && !is_going;
            let says = if is_going { "The answer is on its way" } else { "Read all of it first" };
            choice(it, key, can, &theme)
                .debug_selector(move || format!("choice {} {number}", tab.number()))
                .when(!can, |it| it.tooltip(tip(says, &theme)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    // The card's own press leads elsewhere.
                    cx.stop_propagation();
                    this.choose(number, cx);
                }))
        };
        // The agent's own choices, each whole.
        let choices: Vec<_> = self.question.choices.iter().map(one).collect();
        let says = self.says.map(|says| {
            div().text_size(px(11.5)).text_color(theme.orange_text).child(says).id("says")
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children(self.about(cx))
            .child(div().flex().flex_col().gap(px(4.0)).children(choices))
            .children(says)
    }
}
