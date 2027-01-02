//! New Task as an agent's proposal opens it ([`overterm_tasks::proposal`]): filled in, whose
//! idea it is over the fields, and the agent's words as its own until the person makes them
//! his. All of the rest is as in any other: what the agent can't choose begins as it does
//! there, and what the person picks goes by its own rules.
//!
//! The words are read before they are sent. They stand in a block that scrolls, Create
//! waits until its end was in sight, and only then can they be changed. Return makes
//! nothing here: one that was typed to a terminal may land in the sheet.

use std::time::Duration;

use gpui::{AnyElement, App, Context, Focusable as _, ScrollHandle, canvas, div, prelude::*, px};
use overterm_activity::agent::Agent;
use overterm_agents::isolation::own_sandbox;
use overterm_agents::start::words;
use overterm_tasks::Proposer;
use overterm_tasks::proposal::{Left, Proposed};
use overterm_window::{push, tip};

use crate::NewTask;

/// How long the end of the words is in sight before they count as read: a second click on
/// the card that opened the sheet is none on Create.
const MOMENT: Duration = Duration::from_millis(500);

/// That a task comes of an agent's proposal, and what the person made of that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub proposer: Proposer,
    /// By name: what stands there now is the person's.
    pub changed: Vec<&'static str>,
}

pub(crate) struct Proposal {
    proposed: Proposed,
    proposer: Proposer,
    scroll: ScrollHandle,
    /// Its end is in sight, or was.
    is_seen: bool,
    is_read: bool,
    /// The person wants to change the words: they are in the field.
    is_edited: bool,
}

impl NewTask {
    /// Opens it as an agent proposed it.
    pub fn propose(&mut self, proposed: Proposed, proposer: Proposer, cx: &mut Context<Self>) {
        self.branch.update(cx, |it, cx| it.set_text(&proposed.branch, cx));
        self.text.update(cx, |it, cx| it.set_text(&proposed.text, cx));
        self.agent = Some(proposed.agent);
        // No weaker than who proposed it, where its agent can be held at all.
        self.is_isolated = proposed.is_isolated && self.refusal().is_none();
        let base = proposed.base.clone();
        self.proposal = Some(Proposal {
            proposed,
            proposer,
            scroll: ScrollHandle::new(),
            is_seen: false,
            is_read: false,
            is_edited: false,
        });
        self.begin_at(&base, cx);
        self.look_for_brief(cx);
    }

    /// Whether the agent's words stand there as it wrote them.
    fn has_its_words(&self, cx: &App) -> bool {
        self.proposal.as_ref().is_some_and(|it| it.proposed.text == self.text.read(cx).text())
    }

    /// `{{branch}}` is a preset's word. In an agent's it stays as the person read it.
    pub(crate) fn is_filled(&self, cx: &App) -> bool {
        self.proposal.is_none() || (self.presets.picked.is_some() && !self.has_its_words(cx))
    }

    pub(crate) fn unread(&self, cx: &App) -> Option<String> {
        let it = self.proposal.as_ref()?;
        let text = self.text.read(cx).text();
        it.proposed
            .holds_create(text, !self.starts().is_empty(), it.is_read)
            .then(|| "Read the task’s text to its end first".to_owned())
    }

    /// What the request says of it.
    pub(crate) fn origin(&self, cx: &App) -> Option<Origin> {
        let it = self.proposal.as_ref()?;
        let (branch, base) = (self.typed(&self.branch, cx), self.typed(&self.base, cx));
        let agent = self.agent.filter(|_| !self.trying.is_on);
        let left = Left { branch: &branch, base: &base, agent, text: self.text.read(cx).text() };
        let changed = it.proposed.changes(&left);
        Some(Origin { proposer: it.proposer.clone(), changed })
    }

    pub(crate) fn proposal_note(&self) -> Option<AnyElement> {
        let it = self.proposal.as_ref()?;
        let note = self.line(it.proposed.note(), false).text_color(self.theme.text2);
        Some(note.debug_selector(|| "who proposed it".into()).into_any_element())
    }

    /// Whether all the agents that would be started are held: each in its sandbox, or the
    /// one in a container.
    fn is_held(&self, cx: &App) -> bool {
        if self.container().is_some() {
            return true;
        }
        let can_be = |agent: &Agent| {
            let mut all = self.offer.agents.iter();
            all.any(|it| it.0 == *agent && it.1.is_none())
        };
        // A word that can't be read is asked about as the agent starts.
        let typed = self.typed(&self.arguments, cx);
        let his = words(&typed, cfg!(windows), |_| None).unwrap_or_default();
        let is_undone = |agent: &Agent| !self.trying.is_on && own_sandbox(*agent, &his).is_some();
        self.is_isolated && self.starts().iter().all(|it| can_be(it) && !is_undone(it))
    }

    pub(crate) fn weaker_note(&self, cx: &App) -> Option<AnyElement> {
        let it = self.proposal.as_ref().filter(|_| !self.starts().is_empty())?;
        let note = self.line(it.proposed.weaker_note(self.is_held(cx))?, true);
        let note = note.debug_selector(|| "weaker".into()).into_any_element();
        Some(self.row("", vec![note]).into_any_element())
    }

    /// The task's text: the field, or an agent's words while nobody has changed them.
    pub(crate) fn text_rows(&self, whom: &str, cx: &Context<Self>) -> Vec<AnyElement> {
        let field = || self.boxed("text", &self.text).into_any_element();
        let Some(it) = &self.proposal else { return vec![field()] };
        let note = it.proposed.words_note(self.text.read(cx).text(), whom, it.is_read);
        let note = self.line(note, !it.is_read && self.has_its_words(cx));
        let note = note.debug_selector(|| "whose words".into());
        if it.is_edited || !self.has_its_words(cx) {
            return vec![field(), note.into_any_element()];
        }
        let theme = &self.theme;
        let this = cx.entity();
        let end = canvas(
            move |place, window, cx| {
                // As much of it as no scrolling hides, the sheet's own neither.
                if window.content_mask().bounds.intersect(&place) == place {
                    this.update(cx, |it, cx| it.sees_the_end(cx));
                }
            },
            |_, (), _, _| {},
        );
        let block = div()
            .id("the agent's words")
            .debug_selector(|| "proposed text".into())
            .track_scroll(&it.scroll)
            .max_h(px(170.0))
            .overflow_y_scroll()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.icon)
            // A line's indentation is the agent's too.
            .children(
                it.proposed
                    .text
                    .split('\n')
                    .map(|line| div().min_h(px(16.0)).child(line.to_owned())),
            )
            .child(end.w_full().h(px(1.0)));
        let edit = push("Edit", false, theme)
            .debug_selector(|| "edit the words".into())
            .when(!it.is_read, |it| it.opacity(0.5))
            .when(!it.is_read, |it| it.tooltip(tip("Once you read it to its end", theme)))
            .on_click(cx.listener(|this, _, window, cx| {
                let Some(it) = this.proposal.as_mut().filter(|it| it.is_read) else { return };
                it.is_edited = true;
                window.focus(&this.text.focus_handle(cx), cx);
                cx.notify();
            }));
        let line = div().flex().items_center().gap(px(8.0));
        let line = line.child(note.flex_1().min_w_0()).child(edit);
        vec![block.into_any_element(), line.into_any_element()]
    }

    /// Called as it is drawn.
    fn sees_the_end(&mut self, cx: &mut Context<Self>) {
        let Some(it) = self.proposal.as_mut().filter(|it| !it.is_seen) else { return };
        it.is_seen = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MOMENT).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(it) = &mut this.proposal {
                    it.is_read = true;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Scrolled to its end, as a person would: where nothing says where it is drawn.
    pub fn reads_to_the_end(&mut self, cx: &mut Context<Self>) {
        if let Some(it) = &self.proposal {
            it.scroll.scroll_to_bottom();
            cx.notify();
        }
    }
}
