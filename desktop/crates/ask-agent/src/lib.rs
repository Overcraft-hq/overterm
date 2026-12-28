//! Ask an Agent (#162): a sheet over the window for what the person hands an agent to look
//! at, a selection or what a page has put together ([`Brief`]). It says where that goes,
//! what goes with it, and shows on request the very text that is sent.
//!
//! The rules are `overterm-agents`' `brief`, the one mask among them: the text leaves here
//! by [`AskEvent::Sends`] alone, made by [`Brief::prompt`]. Who hears that sends it by
//! `Workspace::reply_with_lines`, and nothing is typed from here.
//!
//! Others open it with `Workspace::ask_agent` and need only their own words.

mod drawing;
#[cfg(test)]
mod tests;

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    ScrollHandle, Subscription, Window,
};
use overterm_agents::brief::{Brief, MOST, Prompt, With};
use overterm_agents::card::Agent;
use overterm_field::{Field, FieldColors, FieldEvent};
use overterm_layout::PaneId;
use overterm_window::ChromeTheme;

/// An agent that runs already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub pane: PaneId,
    /// Its tab's.
    pub name: String,
    /// Which one it is and what it does: `Claude, working`.
    pub is: String,
    /// It asks something, and takes no words until that is answered.
    pub asks: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goes {
    To(PaneId),
    /// To one that is started for it, in a tab of its own.
    New,
}

pub enum AskEvent {
    Closed,
    /// Its field copied, or wants what was.
    Said(Entity<Field>, FieldEvent),
    Sends {
        text: String,
        goes: Goes,
        /// The person stays where he is.
        stays: bool,
    },
}

pub struct AskAgent {
    brief: Brief,
    with: With,
    targets: Vec<Target>,
    /// Who is started where a new one is wanted.
    new: Agent,
    goes: Goes,
    stays: bool,
    /// The text that is sent is in sight.
    shows: bool,
    question: Entity<Field>,
    theme: ChromeTheme,
    scroll: ScrollHandle,
    _listening: Subscription,
}

impl EventEmitter<AskEvent> for AskAgent {}

impl Focusable for AskAgent {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.question.focus_handle(cx)
    }
}

impl AskAgent {
    /// The first of `targets` that can take words is where it goes, unless the person says
    /// otherwise.
    pub fn new(
        brief: Brief,
        targets: Vec<Target>,
        new: Agent,
        theme: ChromeTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let question = cx.new(|cx| {
            let mut field = Field::area("What should it do with this?", 1, 5, cx).stops();
            field.set_text(&brief.question, cx);
            let selection = theme.accent.opacity(0.4);
            field.colors = FieldColors { text: theme.text, dim: theme.text3, selection };
            field
        });
        let listening = cx.subscribe(&question, |this, field, event, cx| match event {
            FieldEvent::Entered(false) => this.send(cx),
            FieldEvent::Entered(true) => field.update(cx, |it, cx| it.insert("\n", cx)),
            FieldEvent::Escaped => cx.emit(AskEvent::Closed),
            FieldEvent::Changed => cx.notify(),
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                cx.emit(AskEvent::Said(field, event.clone()));
            }
        });
        let goes = targets.iter().find(|it| !it.asks).map_or(Goes::New, |it| Goes::To(it.pane));
        Self {
            shows: brief.is_made,
            brief,
            with: With::default(),
            targets,
            new,
            goes,
            stays: false,
            question,
            theme,
            scroll: ScrollHandle::new(),
            _listening: listening,
        }
    }

    pub fn goes(&self) -> Goes {
        self.goes
    }

    /// What is sent, as it is now.
    pub fn prompt(&self, cx: &App) -> Prompt {
        self.brief.prompt(self.question.read(cx).text(), self.with)
    }

    /// Why it can't be sent.
    fn lacks(&self, prompt: &Prompt) -> Option<String> {
        prompt.is_too_long().then(|| format!("More than {MOST} letters can’t be sent at once"))
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let prompt = self.prompt(cx);
        if self.lacks(&prompt).is_some() {
            return;
        }
        let stays = self.stays && self.goes != Goes::New;
        cx.emit(AskEvent::Sends { text: prompt.text, goes: self.goes, stays });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => cx.emit(AskEvent::Closed),
            "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            // A letter that is stopped here never gets into its field.
            _ => return,
        }
        cx.stop_propagation();
    }
}
