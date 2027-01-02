//! The ports of each new worktree, in the sheet: whether it gets some, how many, and what
//! they are called. Kept for the repository with the rest of its setup.

use gpui::{AnyElement, App, Context, Entity, IntoElement, div, prelude::*, px};
use overterm_field::Field;
use overterm_tasks::ports::Ports;
use overterm_window::{tick, tip};

use crate::NewTask;

pub(crate) struct Fields {
    pub is_on: bool,
    pub size: Entity<Field>,
    pub variables: Entity<Field>,
}

/// What stands in the two fields to begin with.
pub(crate) fn typed(ports: &Ports) -> (String, String) {
    (ports.size.to_string(), ports.variables.join(", "))
}

impl NewTask {
    pub(crate) fn ports(&self, cx: &App) -> Ports {
        let size = self.typed(&self.ports.size, cx).parse();
        Ports {
            is_on: self.ports.is_on,
            // No number is no size, which is said; nobody is asked for one that isn't seen.
            size: match self.ports.is_on {
                true => size.unwrap_or_default(),
                false => size.unwrap_or(self.offer.setup.ports.size),
            },
            variables: Ports::variables(self.ports.variables.read(cx).text()),
        }
    }

    pub(crate) fn port_rows(&self, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let says = "New Task reserves a block of ports for each new checkout; its tabs get PORT, \
                    the block’s first, and the variables named below the next ones. Tools that \
                    read PORT start there instead of their default.";
        let words = "Give each new checkout its own ports";
        let on = tick("ports", words, None, self.ports.is_on, theme)
            .debug_selector(|| "ports".into())
            .tooltip(tip(says, theme))
            .on_click(cx.listener(|this, _, _, cx| {
                this.ports.is_on = !this.ports.is_on;
                cx.notify();
            }));
        let mut content = vec![div().pt(px(4.0)).child(on).into_any_element()];
        if self.ports.is_on {
            let size = self.boxed("port count", &self.ports.size).flex_none().w(px(56.0));
            let size = div().flex().items_center().gap(px(8.0)).child(size);
            content.push(size.child("ports a checkout").into_any_element());
            content.push(self.boxed("port variables", &self.ports.variables).into_any_element());
            let order = "Given the block’s next ports after PORT, in this order.";
            content.push(self.line(order, false).into_any_element());
        }
        self.row("Ports", content).into_any_element()
    }
}
