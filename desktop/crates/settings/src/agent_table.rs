//! Settings ▸ Agents' table (Swift's `AgentCapabilitiesTable`, AGT-N7): what each
//! agent gets from Overterm, side by side, as the app's starts make it
//! ([`crate::Hands::agents`]): the line a start types with the person's arguments
//! in it, and a fact a line.

use gpui::accesskit::Role;
use gpui::{Context, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};

use crate::AgentRow;
use crate::page::SettingsPage;

impl SettingsPage {
    pub(crate) fn agent_table(&self, cx: &Context<Self>) -> Stateful<Div> {
        let theme = self.theme;
        let title = div().pt(px(16.0)).pb(px(4.0)).text_size(px(11.0)).text_color(theme.text2);
        let title = title.font_weight(FontWeight::SEMIBOLD).child("WHAT EACH AGENT GETS");
        let about = self
            .small("Made from what Overterm types to start each one, with your arguments in it.");
        let rows = self.hands.agents(cx).into_iter().map(|row| self.agent_row(row));
        div()
            .id("agent table")
            .role(Role::List)
            .aria_label("What each agent gets")
            .flex()
            .flex_col()
            .child(title)
            .child(about)
            .children(rows)
    }

    fn agent_row(&self, row: AgentRow) -> Stateful<Div> {
        let theme = self.theme;
        let facts = row.facts.iter().map(|(label, value)| {
            div()
                .flex()
                .gap(px(8.0))
                .text_size(px(11.0))
                .child(div().flex_none().w(px(160.0)).text_color(theme.text3).child(*label))
                .child(div().flex_1().min_w_0().child(value.clone()))
        });
        let label = SharedString::from(format!("{}: {}", row.name, row.line));
        div()
            .id(SharedString::from(format!("agent {}", row.id)))
            .role(Role::ListItem)
            .aria_label(label)
            .flex()
            .flex_col()
            .gap(px(4.0))
            .py(px(8.0))
            .border_b_1()
            .border_color(theme.border)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(row.name))
            .child(div().font_family("monospace").text_size(px(11.0)).child(row.line.clone()))
            .children(facts)
    }
}
