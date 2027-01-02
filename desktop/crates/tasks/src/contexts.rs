//! The cluster that the task's terminal goes to: one of the contexts that the app offers, or
//! the person's current one.

use gpui::{AnyElement, Context, IntoElement, div, prelude::*, px};
use overterm_window::push;

use crate::NewTask;

/// What there is to choose from. The app reads it once the sheet is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contexts {
    /// Each one's name, and what it is called.
    pub choices: Vec<(String, String)>,
    /// The repository's own, which is taken unless something else was chosen.
    pub suggested: Option<String>,
    pub note: Option<String>,
}

/// Which one the task's terminal goes to.
#[derive(Default)]
pub(crate) struct Pinned {
    /// None: they aren't read, or there are no clusters here.
    offered: Option<Contexts>,
    context: Option<String>,
    /// By the person, or by a preset.
    is_chosen: bool,
}

impl Pinned {
    fn offers(&self, name: &str) -> bool {
        self.offered.iter().any(|it| it.choices.iter().any(|it| it.0 == name))
    }

    /// Where nothing was read yet it is the one that a preset wants: whoever opens the
    /// terminal looks whether it is there.
    pub fn context(&self) -> Option<&String> {
        self.context.as_ref()
    }

    /// As a preset has it from now on. One that isn't offered here stays in it, unless
    /// another was chosen.
    pub fn kept(&self, before: Option<String>) -> Option<String> {
        let is_known = |it: &String| self.offered.is_none() || !self.offers(it);
        self.context.clone().or(before.filter(is_known))
    }

    /// A preset's, or none; and what is to be said of it.
    pub fn takes(&mut self, context: Option<&String>) -> Option<String> {
        (self.is_chosen, self.context) = (true, context.cloned());
        self.checks()
    }

    fn checks(&mut self) -> Option<String> {
        self.offered.as_ref()?;
        let name = self.context.take_if(|_| true)?;
        if self.offers(&name) {
            self.context = Some(name);
            return None;
        }
        Some(format!(
            "Its Kubernetes context “{name}” isn’t offered here: your current context is used."
        ))
    }
}

impl NewTask {
    /// They were read.
    pub fn set_contexts(&mut self, contexts: Contexts, cx: &mut Context<Self>) {
        let suggested = contexts.suggested.clone();
        self.pinned.offered = Some(contexts);
        if self.pinned.is_chosen {
            let note = self.pinned.checks();
            self.presets.notes.extend(note);
        } else {
            self.pinned.context = suggested;
        }
        cx.notify();
    }

    pub(crate) fn context_row(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let offered = self.pinned.offered.as_ref()?;
        if offered.choices.is_empty() && offered.note.is_none() {
            return None;
        }
        let theme = &self.theme;
        let none = (None, "Your current context".to_owned());
        let some = offered.choices.iter().map(|it| (Some(it.0.clone()), it.1.clone()));
        let choices = [none].into_iter().chain(some).enumerate().map(|(at, (name, words))| {
            let is_it = self.pinned.context == name;
            push(words, is_it, theme)
                .id(("a context", at))
                .debug_selector(|| format!("context {at}"))
                .aria_selected(is_it)
                .on_click(cx.listener(move |this, _, _, cx| {
                    (this.pinned.context, this.pinned.is_chosen) = (name.clone(), true);
                    cx.notify();
                }))
        });
        let choices = div()
            .id("contexts")
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .max_h(px(110.0))
            .overflow_y_scroll()
            .children(choices);
        let says = "Where a plain kubectl, helm or k9s goes in the tab, the agent’s too. Your \
                    current context stays as it is.";
        let lines = [Some(says.to_owned()), offered.note.clone()].into_iter().flatten();
        let lines = lines.map(|it| self.line(it, false).into_any_element());
        let content = [choices.into_any_element()].into_iter().chain(lines).collect();
        Some(self.row("Kubernetes", content).into_any_element())
    }
}
