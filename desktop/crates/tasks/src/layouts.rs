//! The saved layout that is opened beside the task's tab, where there are any.

use gpui::{AnyElement, Context, IntoElement, div, prelude::*, px};
use overterm_window::push;

use crate::NewTask;

impl NewTask {
    fn offers_layout(&self, name: &str) -> bool {
        self.offer.layouts.iter().any(|it| it.0 == name)
    }

    /// A preset's, or none; and what is to be said of one that is gone.
    pub(crate) fn takes_layout(&mut self, layout: Option<String>) -> Option<String> {
        self.layout = layout.clone().filter(|it| self.offers_layout(it));
        let gone = layout.filter(|_| self.layout.is_none())?;
        Some(format!("Its layout “{gone}” is no longer saved."))
    }

    /// As a preset has it from now on. One that is gone stays in it, unless another was
    /// chosen: it may be saved again.
    pub(crate) fn kept_layout(&self, before: Option<String>) -> Option<String> {
        self.layout.clone().or(before.filter(|it| !self.offers_layout(it)))
    }

    /// Not for several agents: each has a worktree of its own.
    pub(crate) fn layout_row(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.offer.layouts.is_empty() || self.trying.is_on {
            return None;
        }
        let none = (None, "None".to_owned());
        let some = self.offer.layouts.iter();
        let some = some.map(|(name, has)| (Some(name.clone()), format!("{name} — {has}")));
        let choices = [none].into_iter().chain(some).enumerate().map(|(at, (name, words))| {
            let is_it = self.layout == name;
            push(words, is_it, &self.theme)
                .id(("a layout", at))
                .debug_selector(|| format!("layout {at}"))
                .aria_selected(is_it)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.layout.clone_from(&name);
                    cx.notify();
                }))
        });
        let choices = div()
            .id("layouts")
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .max_h(px(110.0))
            .overflow_y_scroll()
            .children(choices);
        let says = "Its tabs and panes open in the new worktree beside the task’s tab, all in \
                    one group, once the setup is done.";
        let contained = "Its agents go into the container too. Its commands would run outside \
                         it: they are typed, and Return is yours.";
        let contained = (self.layout.is_some() && self.container().is_some()).then_some(contained);
        let lines = [Some(says), contained].into_iter().flatten();
        let lines = lines.map(|it| self.line(it, false).into_any_element());
        let content = [choices.into_any_element()].into_iter().chain(lines).collect();
        Some(self.row("Layout", content).into_any_element())
    }
}
