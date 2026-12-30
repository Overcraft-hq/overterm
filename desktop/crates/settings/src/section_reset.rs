//! Reset Section… (Swift's SET-G7): beside UI | JSON over a section drawn as
//! rows of settings, asked over the window with every setting it takes back
//! named — and the security settings it leaves, which it never resets —,
//! then taken out of settings.json in one write. Nothing set: greyed, and
//! nothing asked. What it takes and says is `overterm_settings::section_reset`.

use gpui::{App, Context, Div, Stateful, Window, prelude::*};
use overterm_settings::schema::{Section, Spec};
use overterm_settings::section_reset::{kept, offered, question, resettable};
use overterm_window::{Confirmation, tip};

use crate::json::Mode;
use crate::page::SettingsPage;

impl SettingsPage {
    /// What Reset would take back in `section`, and what it leaves.
    pub(crate) fn section_reset(
        &self,
        section: Section,
        cx: &App,
    ) -> (Vec<&'static Spec>, Vec<&'static Spec>) {
        let is_set = |key: &str| self.hands.is_set(key, cx) || self.hands.is_held(key, cx);
        (resettable(section, is_set), kept(section, is_set))
    }

    /// Whether the header has Reset Section… now: the controls, of a section
    /// that offers it.
    pub(crate) fn offers_section_reset(&self) -> bool {
        self.mode == Mode::Controls && offered(self.section)
    }

    /// Reset Section…, greyed while every setting here is at its default.
    pub(crate) fn section_reset_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        if !self.offers_section_reset() {
            return None;
        }
        let count = self.section_reset(self.section, cx).0.len();
        let button = self.button("reset section", "Reset Section…");
        let theme = self.theme;
        Some(match count {
            0 => button.opacity(0.5).tooltip(tip("Every setting here is at its default", &theme)),
            count => button
                .tooltip(tip(
                    format!(
                        "Put the {count} settings changed here back to their defaults — asked first"
                    ),
                    &theme,
                ))
                .on_click(cx.listener(|this, _, window, cx| this.ask_section_reset(window, cx))),
        })
    }

    /// Asked over the window, every setting named, then taken back in one write.
    pub(crate) fn ask_section_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let section = self.section;
        let (reset, left) = self.section_reset(section, cx);
        if reset.is_empty() || !offered(section) {
            return;
        }
        let named = |all: &[&Spec]| all.iter().map(|it| (it.title, it.key)).collect::<Vec<_>>();
        let asked = question(section.title(), &named(&reset), &named(&left));
        let keys: Vec<&'static str> = reset.iter().map(|it| it.key).collect();
        let asks = Confirmation {
            title: asked.title.into(),
            lines: asked.detail.split('\n').map(|it| it.to_owned().into()).collect(),
            button: "Reset".into(),
            is_destructive: true,
            ..Default::default()
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            if !yes {
                return;
            }
            let _ = page.update(cx, |it, cx| {
                it.hands.reset(keys, cx);
                cx.notify();
            });
        };
        // Not inside the window's own update: a press from a scenario comes through it.
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
        });
    }
}
