//! Settings ▸ General ▸ Security settings history (Swift's
//! `SecuritySettingsHistoryView`, SET-N3): every change to a security setting
//! — an outside edit kept or reverted, or a change made in the app and where —,
//! newest first. Read from the file only while it is on screen, again when
//! something changes then; nothing kept once it goes. Read only: nothing here
//! changes a setting.

use gpui::accesskit::Role;
use gpui::{Context, Div, FontWeight, SharedString, div, prelude::*, px};
use overterm_settings::history::{Event, Reading};
use overterm_settings::schema::Section;

use crate::page::SettingsPage;

/// How many events show before Show All.
pub(crate) const FIRST_SHOWN: usize = 30;

/// The list's state while it is on screen.
#[derive(Default)]
pub(crate) struct History {
    pub(crate) reading: Option<Reading>,
    pub(crate) shows_all: bool,
    task: Option<gpui::Task<()>>,
}

impl SettingsPage {
    /// Whether the list is on screen: General shown, nothing looked for.
    pub(crate) fn shows_history(&self, cx: &gpui::App) -> bool {
        self.is_shown() && self.section == Section::General && !self.searching(cx)
    }

    /// Read now if it is on screen, else forgotten.
    pub(crate) fn follow_history(&mut self, cx: &mut Context<Self>) {
        if !self.shows_history(cx) {
            self.history = History::default();
            return;
        }
        let read = self.hands.history(cx);
        self.history.task = Some(cx.spawn(async move |this, cx| {
            let reading = read.await;
            let _ = this.update(cx, |this, cx| {
                this.history.reading = Some(reading);
                cx.notify();
            });
        }));
    }

    pub(crate) fn show_all_history(&mut self, cx: &mut Context<Self>) {
        self.history.shows_all = true;
        cx.notify();
    }

    /// The events shown, newest first, and how many there are.
    pub(crate) fn history_shown(&self) -> (Vec<&Event>, usize) {
        let events = self.history.reading.as_ref().map_or(&[][..], |it| &it.events[..]);
        let most = if self.history.shows_all { events.len() } else { FIRST_SHOWN };
        (events.iter().take(most).collect(), events.len())
    }

    pub(crate) fn history_part(&self, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let theme = self.theme;
        let title = div().pt(px(16.0)).pb(px(4.0)).text_size(px(11.0)).text_color(theme.text2);
        let title = title.font_weight(FontWeight::SEMIBOLD).child("SECURITY SETTINGS HISTORY");
        let about = self.small(
            "Every change to a setting held when settings.json is edited outside Overterm: kept or reverted from the question, or changed here and where. Newest first; the last 1,000 are kept in settings-history.jsonl beside settings.json.",
        );
        let problem = self.history.reading.as_ref().and_then(|it| it.problem.clone()).map(|it| {
            div().text_size(px(11.0)).text_color(theme.orange_text).child(format!("⚠ {it}"))
        });
        let (shown, count) = self.history_shown();
        let empty =
            (self.history.reading.is_some() && count == 0).then(|| self.small("No change yet."));
        let rows = shown.into_iter().enumerate().map(|(at, event)| self.history_row(at, event));
        let more = (!self.history.shows_all && count > FIRST_SHOWN).then(|| {
            self.button("history all", format!("Show All {count}"))
                .on_click(cx.listener(|this, _, _, cx| this.show_all_history(cx)))
        });
        div()
            .id("security history")
            .role(Role::List)
            .aria_label("Security settings history")
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(title)
            .child(about)
            .children(problem)
            .children(empty)
            .children(rows)
            .children(more)
    }

    fn history_row(&self, at: usize, event: &Event) -> gpui::Stateful<Div> {
        let theme = self.theme;
        let mono = |text: &str| {
            div()
                .font_family("monospace")
                .text_size(px(11.0))
                .text_color(theme.text3)
                .child(text.to_owned())
        };
        let head = div()
            .flex()
            .gap(px(8.0))
            .child(div().font_family("monospace").child(event.key.clone()))
            .child(div().flex_1().child(event.said()))
            .child(self.small(local(&event.date)));
        let label = SharedString::from(format!(
            "{} {}, {}: {} → {}",
            event.key,
            event.said(),
            local(&event.date),
            event.from,
            event.to
        ));
        div()
            .id(("history", at))
            .role(Role::ListItem)
            .aria_label(label)
            .flex()
            .flex_col()
            .gap(px(2.0))
            .py(px(5.0))
            .border_b_1()
            .border_color(theme.border)
            .child(head)
            .child(mono(&format!("{} → {}", event.from, event.to)))
            .children(event.changes.iter().map(|it| mono(it)))
    }
}

/// An event's date in the computer's own time zone, to the second.
pub(crate) fn local(date: &str) -> String {
    let Ok(at) = date.parse::<jiff::Timestamp>() else { return date.to_owned() };
    at.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%b %-d, %Y %H:%M:%S").to_string()
}
