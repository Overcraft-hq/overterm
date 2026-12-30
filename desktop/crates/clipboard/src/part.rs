//! The history's own part of Settings ▸ Clipboard, under its settings (Swift's
//! `SettingsPage` clipboard section): whether its key is taken, with Try Again, and what
//! it has kept, with Delete History… — asked first, there is no undo.

use gpui::accesskit::Role;
use gpui::{
    AnyView, App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Stateful,
    Subscription, Window, div, prelude::*, px,
};

use crate::{History, KeyState, history};

pub struct SettingsPart {
    history: Entity<History>,
    _follows: Subscription,
}

/// The part, over the app's history; none before there is one.
pub fn settings_part(cx: &mut App) -> Option<AnyView> {
    let history = history(cx)?;
    let part = cx
        .new(|cx| SettingsPart { _follows: cx.observe(&history, |_, _, cx| cx.notify()), history });
    Some(part.into())
}

impl SettingsPart {
    /// The key's line, and whether Try Again is offered.
    pub fn key_line(history: &History) -> Option<(String, bool)> {
        let key = history.options().hot_key.clone().unwrap_or_default();
        match history.key_state() {
            KeyState::Taken(_) => Some((format!("{key} is taken by another app."), true)),
            KeyState::Unusable => Some(("No key opens the history.".to_owned(), false)),
            KeyState::NotHere => {
                Some(("This system takes no key from every app.".to_owned(), false))
            }
            KeyState::Registered => Some((format!("{key} opens the history from any app."), false)),
            KeyState::Off => None,
        }
    }

    /// What it has kept, while its file is there.
    pub fn kept_line(history: &History) -> Option<String> {
        if !history.has_file() {
            return None;
        }
        Some(match history.stored() {
            1 => "1 item kept, in Overterm's folder.".to_owned(),
            count => format!("{count} items kept, in Overterm's folder."),
        })
    }

    fn button(id: &'static str, words: &'static str) -> Stateful<gpui::Div> {
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(words)
            .px(px(8.0))
            .py(px(2.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(gpui::hsla(0.0, 0.0, 0.5, 0.4))
            .cursor_pointer()
            .child(words)
    }
}

impl Render for SettingsPart {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let history = self.history.read(cx);
        let key = Self::key_line(history).map(|(words, again)| {
            let retry =
                again.then(|| {
                    Self::button("clipboard.tryAgain", "Try Again").on_click(cx.listener(
                        |this, _, _, cx| this.history.update(cx, |it, cx| it.retry_key(cx)),
                    ))
                });
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(SharedString::from(words))
                .children(retry)
        });
        let kept = Self::kept_line(history).map(|words| {
            let delete = Self::button("clipboard.deleteHistory", "Delete History…").on_click(
                cx.listener(|this, _, _, cx| {
                    this.history.update(cx, |it, cx| it.ask_to_delete_history(cx));
                }),
            );
            div().flex().items_center().gap(px(8.0)).child(SharedString::from(words)).child(delete)
        });
        div().flex().flex_col().gap(px(8.0)).text_size(px(12.0)).children(key).children(kept)
    }
}
