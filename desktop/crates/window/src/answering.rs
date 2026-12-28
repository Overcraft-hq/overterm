//! The one way by which an agent is answered from outside its pane: from a list
//! of what waits, a notice, a picture of its tab. A key pressed there allows what
//! stands on the screen at that moment, whatever the person had read. So
//!
//! - the screen is read anew as the key is to be pressed, and the key is only
//!   pressed when the very same question stands there (`overterm_agents::answer`);
//! - what follows it is decided on the screen that comes after it;
//! - **nobody allows what he wasn't shown**: a choice that may be a yes is taken
//!   only when all that it is about was in sight;
//! - one answer goes at a time, and none into a pane whose programs are stopped.
//!
//! What came of it is always said: whoever gave the answer shows that.

use std::cell::Cell;
use std::rc::Rc;

use futures::channel::oneshot;
use ghostty_vt::{Key, Modifiers};
use gpui::{App, AsyncApp, Context, Entity, Task};
use overterm_agents::answer::{Next, Press, Reply};
use overterm_agents::question::Question;
use overterm_agents::screen::Screen;
use overterm_layout::PaneId;
use overterm_terminal::TerminalPane;

use crate::pane::{Moment, Pane};
use crate::workspace::Workspace;

/// What came of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answered {
    /// It was taken.
    Done,
    /// Something else stands there by now. Nothing was pressed.
    Changed,
    /// Not all of what it would allow had been shown. Nothing was pressed.
    Unseen,
    /// The one before it is still on its way.
    Busy,
    Suspended,
    /// No agent runs there any more, or the pane is gone.
    Gone,
    /// The words are typed, and don't show: no Return was pressed.
    Unsent,
    /// It takes no paste as one, and the words have several lines: each would have been
    /// sent by itself. Nothing was typed.
    ByLines,
}

impl Answered {
    /// For the person, where it isn't what he wanted.
    pub fn says(self) -> Option<&'static str> {
        Some(match self {
            Self::Done => return None,
            Self::Changed => "It asks something else by now. Nothing was pressed.",
            Self::Unseen => "Read all of it first. Nothing was pressed.",
            Self::Busy => "The answer before this one is still on its way.",
            Self::Suspended => "Its tab is suspended. Resume it to answer.",
            Self::Gone => "No agent runs there any more.",
            Self::ByLines => "It takes only one line at a time. Nothing was typed.",
            Self::Unsent => "Your words were typed there and not sent: look in the tab.",
        })
    }
}

/// Held while an answer goes, wherever its pane goes meanwhile.
struct Going(Rc<Cell<bool>>);

impl Drop for Going {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl Workspace {
    /// Takes a choice of the question that an agent holds a pane open for.
    /// `shown`: so many lines of what it is about were in sight.
    pub fn answer_agent(
        &mut self,
        pane: PaneId,
        question: &Question,
        number: u8,
        shown: usize,
        cx: &mut Context<Self>,
    ) -> Task<Answered> {
        let (terminal, going) = match self.answerable(pane) {
            Ok(it) => it,
            Err(why) => return Task::ready(why),
        };
        if question.choices.iter().all(|it| it.number != number) {
            return Task::ready(Answered::Changed);
        }
        if !question.may_take(number, shown) {
            return Task::ready(Answered::Unseen);
        }
        let Some(mut answer) = question.answer(number, &screen(&terminal, cx)) else {
            return Task::ready(Answered::Changed);
        };
        press(&terminal, answer.press(), cx);
        go(going, cx, async move |cx| {
            loop {
                cx.background_executor().timer(answer.wait()).await;
                match answer.look(&later(&terminal, cx).await) {
                    Next::Look => {}
                    Next::Return => {
                        cx.update(|cx| press(&terminal, Press::Return, cx));
                        return Answered::Done;
                    }
                    Next::Done => return Answered::Done,
                }
            }
        })
    }

    /// Words for an agent that waits for some, on one line.
    pub fn reply(&mut self, pane: PaneId, words: &str, cx: &mut Context<Self>) -> Task<Answered> {
        self.types(pane, |now| Reply::new(words, now), cx)
    }

    /// The same of words as they are, whole and with their lines.
    pub fn reply_with_lines(
        &mut self,
        pane: PaneId,
        words: &str,
        cx: &mut Context<Self>,
    ) -> Task<Answered> {
        self.types(pane, |now| Reply::with_lines(words, now), cx)
    }

    fn types(
        &mut self,
        pane: PaneId,
        reply: impl FnOnce(&Screen) -> Option<Reply>,
        cx: &mut Context<Self>,
    ) -> Task<Answered> {
        let (terminal, going) = match self.answerable(pane) {
            Ok(it) => it,
            Err(why) => return Task::ready(why),
        };
        let Some(mut reply) = reply(&screen(&terminal, cx)) else {
            return Task::ready(Answered::Changed);
        };
        if reply.is_by_lines() && !terminal.read(cx).takes_a_paste() {
            return Task::ready(Answered::ByLines);
        }
        self.agent_is_at(Moment::BeforePrompt, pane, cx);
        terminal.update(cx, |it, cx| it.paste_text(reply.line(), cx));
        go(going, cx, async move |cx| {
            loop {
                cx.background_executor().timer(reply.wait()).await;
                match reply.look(&later(&terminal, cx).await) {
                    Next::Look => {}
                    Next::Return => {
                        cx.update(|cx| press(&terminal, Press::Return, cx));
                        return Answered::Done;
                    }
                    Next::Done => return Answered::Unsent,
                }
            }
        })
    }

    /// Whether an agent runs in a pane.
    pub fn has_agent(&self, pane: PaneId) -> bool {
        self.panes.get(&pane).is_some_and(|it| it.agent().is_some())
    }

    /// The one of the tab in front that an agent runs in: where the keyboard is, else the
    /// first.
    pub(crate) fn agents_pane(&self) -> Option<PaneId> {
        let tab = self.tabs.selected()?;
        let panes = [tab.focused].into_iter().chain(tab.panes.leaves());
        panes.into_iter().find(|it| self.has_agent(*it))
    }

    /// The terminal that an answer may go to, held for it.
    fn answerable(&self, pane: PaneId) -> Result<(Entity<TerminalPane>, Going), Answered> {
        let pane = self.panes.get(&pane).ok_or(Answered::Gone)?;
        if pane.is_suspended() {
            return Err(Answered::Suspended);
        }
        // In a shell the words would be a command.
        let terminal = pane.terminal().filter(|_| pane.agent().is_some());
        let terminal = terminal.ok_or(Answered::Gone)?.clone();
        match pane.is_answered() {
            true => Err(Answered::Busy),
            false => {
                pane.answering.set(true);
                Ok((terminal, Going(pane.answering.clone())))
            }
        }
    }
}

impl Pane {
    /// An answer is on its way there.
    pub fn is_answered(&self) -> bool {
        self.answering.get()
    }
}

/// It goes on when nobody waits for what comes of it: a choice that is only
/// marked would stay so.
fn go(
    going: Going,
    cx: &mut Context<Workspace>,
    work: impl AsyncFnOnce(&mut AsyncApp) -> Answered + 'static,
) -> Task<Answered> {
    let (tell, told) = oneshot::channel();
    let app: &mut App = cx;
    app.spawn(async move |cx| {
        let answered = work(cx).await;
        drop(going);
        let _ = tell.send(answered);
    })
    .detach();
    cx.background_executor().spawn(async move { told.await.unwrap_or(Answered::Gone) })
}

/// What the program shows at this moment: between this and a key that is pressed
/// in the same breath nothing else gets a word in.
fn screen(terminal: &Entity<TerminalPane>, cx: &App) -> Screen {
    let (text, columns) = terminal.read(cx).shows()();
    Screen::new(&text, columns)
}

async fn later(terminal: &Entity<TerminalPane>, cx: &mut AsyncApp) -> Screen {
    let shows = cx.update(|cx| terminal.read(cx).shows());
    let read = async move {
        let (text, columns) = shows();
        Screen::new(&text, columns)
    };
    cx.background_executor().spawn(read).await
}

fn press(terminal: &Entity<TerminalPane>, key: Press, cx: &mut App) {
    terminal.update(cx, |it, cx| match key {
        Press::Return => it.press(Key::Enter, Modifiers::NONE, cx),
        Press::Digit(digit) => it.press_digit(digit, cx),
    });
}
