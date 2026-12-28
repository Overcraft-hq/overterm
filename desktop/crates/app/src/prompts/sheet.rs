//! What waits for a pane's agent, in a sheet: another put behind it, the order changed, a
//! time given, all of it held or thrown away; and why the first of them waits.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, EntityId, EventEmitter, FocusHandle,
    Focusable, FontWeight, IntoElement, KeyDownEvent, Render, SharedString, Subscription, Window,
    div, prelude::*, px,
};
use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _};
use overterm_agents::queue::{LONGEST, MOST, Now, Prompt, when};
use overterm_field::{Field, FieldColors, FieldEvent};
use overterm_window::{ChromeTheme, Icon, button, push, tick};

use super::Prompts;

pub(super) enum SheetEvent {
    Closed,
    /// A field's clipboard, which it leaves to whoever has it.
    Said(Entity<Field>, FieldEvent),
}

pub(super) struct Sheet {
    prompts: Entity<Prompts>,
    pane: EntityId,
    tab: SharedString,
    theme: ChromeTheme,
    text: Entity<Field>,
    time: Entity<Field>,
    /// The one whose time is being given, and whether that is of every day.
    timed: Option<u64>,
    is_daily: bool,
    /// Why what was typed can't be taken.
    error: Option<String>,
    _hears: Vec<Subscription>,
}

impl EventEmitter<SheetEvent> for Sheet {}

impl Focusable for Sheet {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}

/// The next moment that a clock shows this: today, or tomorrow.
pub(super) fn next(typed: &str, now: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
    let time = Time::strptime("%H:%M", typed.trim()).ok()?;
    let today = zone.to_datetime(now).date();
    let at = |day: jiff::civil::Date| {
        Some(day.to_datetime(time).to_zoned_datetime(zone.clone()).ok()?.timestamp())
    };
    at(today).filter(|it| *it > now).or_else(|| at(today.checked_add(1.day()).ok()?))
}

/// `09:00`, `daily, next 09:00`, `due since 09:00`.
pub(super) fn time_words(prompt: &Prompt, now: Timestamp, zone: &TimeZone) -> Option<String> {
    let due = prompt.due?;
    let at = Timestamp::from_second(due.at).ok()?;
    let said = when(at, now, zone);
    Some(match due.daily {
        _ if at <= now => format!("due since {said}"),
        Some(_) => format!("daily, next {said}"),
        None => said,
    })
}

impl Sheet {
    pub(super) fn new(
        prompts: &Entity<Prompts>,
        pane: EntityId,
        tab: String,
        theme: ChromeTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = cx.new(|cx| {
            Field::area("The next prompt. Shift-Return for a new line", 3, 8, cx).stops()
        });
        let time = cx.new(|cx| Field::new("09:00", cx).stops());
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        for field in [&text, &time] {
            field.update(cx, |it, _| it.colors = colors);
        }
        let hears = vec![
            cx.subscribe(&text, Self::hears),
            cx.subscribe(&time, Self::hears),
            cx.observe(prompts, |_, _, cx| cx.notify()),
        ];
        Self {
            prompts: prompts.clone(),
            pane,
            tab: tab.into(),
            theme,
            text,
            time,
            timed: None,
            is_daily: false,
            error: None,
            _hears: hears,
        }
    }

    fn hears(&mut self, field: Entity<Field>, event: &FieldEvent, cx: &mut Context<Self>) {
        let is_time = field == self.time;
        match event {
            FieldEvent::Changed => self.error = None,
            FieldEvent::Entered(_) if is_time => self.sets_time(cx),
            FieldEvent::Escaped if is_time => self.timed = None,
            FieldEvent::Entered(_) => self.adds(cx),
            FieldEvent::Escaped => cx.emit(SheetEvent::Closed),
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                cx.emit(SheetEvent::Said(field, event.clone()));
            }
        }
        cx.notify();
    }

    fn adds(&mut self, cx: &mut Context<Self>) {
        let text = self.text.read(cx).text().to_owned();
        if text.trim().is_empty() {
            return;
        }
        let letters = text.chars().count();
        if letters > LONGEST {
            self.error = Some(format!("{letters} letters are too many: {LONGEST} at most."));
        } else if self.changes(|it| it.add_lines(&text), cx) == Some(true) {
            self.text.update(cx, |it, cx| it.set_text("", cx));
        } else {
            self.error = Some(format!("{MOST} wait already, and no more are kept."));
        }
        cx.notify();
    }

    fn changes<R>(
        &self,
        change: impl FnOnce(&mut overterm_agents::queue::Queue) -> R,
        cx: &mut Context<Self>,
    ) -> Option<R> {
        self.prompts.update(cx, |it, cx| it.change(self.pane, change, cx))
    }

    /// Opens a prompt's time, or closes it.
    fn times(&mut self, prompt: &Prompt, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.timed = (self.timed != Some(prompt.id)).then_some(prompt.id);
        self.is_daily = prompt.due.is_some_and(|it| it.daily.is_some());
        let at = prompt.due.and_then(|it| Timestamp::from_second(it.at).ok());
        let at = at.map(|it| TimeZone::system().to_datetime(it).strftime("%H:%M").to_string());
        self.time.update(cx, |it, cx| {
            it.set_text(&at.unwrap_or_default(), cx);
            it.select_all(cx);
        });
        let field = if self.timed.is_some() { &self.time } else { &self.text };
        window.focus(&field.focus_handle(cx), cx);
        cx.notify();
    }

    fn sets_time(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.timed else { return };
        let (zone, clock) = (TimeZone::system(), Timestamp::now());
        let Some(at) = next(self.time.read(cx).text(), clock, &zone) else {
            self.error = Some("A time is written as 09:00.".into());
            return cx.notify();
        };
        let now = Now { clock, at: cx.background_executor().now() };
        let is_daily = self.is_daily;
        self.changes(|it| it.due(id, Some(at), is_daily, now, &zone), cx);
        self.timed = None;
        cx.notify();
    }

    fn no_time(&mut self, id: u64, cx: &mut Context<Self>) {
        let now = Now { clock: Timestamp::now(), at: cx.background_executor().now() };
        self.changes(|it| it.due(id, None, false, now, &TimeZone::system()), cx);
        self.timed = None;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" => cx.emit(SheetEvent::Closed),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn small(&self, words: impl Into<SharedString>) -> Div {
        div().text_size(px(11.0)).text_color(self.theme.text3).child(words.into())
    }

    fn boxed(&self, field: &Entity<Field>) -> Div {
        let theme = &self.theme;
        div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.term)
            .child(field.clone())
    }

    fn row(&self, at: usize, prompt: &Prompt, many: usize, cx: &Context<Self>) -> AnyElement {
        let (theme, id) = (&self.theme, prompt.id);
        let goes = |icon: Icon, name: &'static str, by: isize| {
            let is_there = if by < 0 { at > 0 } else { at + 1 < many };
            let key: SharedString = format!("{name} {id}").into();
            button(key, icon, px(20.0), name, theme).when(!is_there, |it| it.opacity(0.3)).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.changes(|it| it.go(id, by), cx);
                }),
            )
        };
        let one = prompt.clone();
        let time = button(
            SharedString::from(format!("time {id}")),
            Icon::BACK_IN_TIME,
            px(20.0),
            "Give it a time…",
            theme,
        )
        .debug_selector(move || format!("time {id}"))
        .on_click(cx.listener(move |this, _, window, cx| this.times(&one, window, cx)));
        let gone = SharedString::from(format!("remove {id}"));
        let remove = button(gone, Icon::CLOSE, px(20.0), "Remove", theme)
            .debug_selector(move || format!("remove {id}"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.changes(|it| it.remove(id), cx);
            }));
        let words = time_words(prompt, Timestamp::now(), &TimeZone::system());
        let line = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(self.small(format!("{}.", at + 1)).flex_none().w(px(20.0)))
            .child(
                div().flex_1().min_w_0().line_clamp(2).text_ellipsis().child(prompt.text.clone()),
            )
            .children(words.map(|it| self.small(it).flex_none()))
            .child(time)
            .child(goes(Icon::UP, "Up", -1))
            .child(goes(Icon::DOWN, "Down", 1))
            .child(remove);
        let timing = (self.timed == Some(id)).then(|| self.timing(prompt, cx));
        div()
            .id(("a prompt", at))
            .role(Role::ListItem)
            .aria_label(prompt.text.clone())
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.0))
            .child(line)
            .children(timing)
            .into_any_element()
    }

    fn timing(&self, prompt: &Prompt, cx: &Context<Self>) -> Div {
        let (theme, id) = (&self.theme, prompt.id);
        let daily = tick("every day", "Every day", None, self.is_daily, theme)
            .debug_selector(|| "every day".into())
            .on_click(cx.listener(|this, _, _, cx| {
                this.is_daily = !this.is_daily;
                cx.notify();
            }));
        let set = push("Set", true, theme)
            .debug_selector(|| "set the time".into())
            .on_click(cx.listener(|this, _, _, cx| this.sets_time(cx)));
        let none = prompt.due.is_some().then(|| {
            push("No Time", false, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.no_time(id, cx)))
        });
        let line = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child("Not before")
            .child(self.boxed(&self.time).w(px(70.0)))
            .child(daily)
            .child(div().flex_1())
            .children(none)
            .child(set);
        let says = "From then on it goes by the same rules: once the turn is over and nothing is \
                    asked.";
        div().flex().flex_col().gap(px(4.0)).pl(px(24.0)).child(line).child(self.small(says))
    }
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, size) = (self.theme, window.viewport_size());
        let waiting = self.prompts.read(cx).queue(self.pane);
        let prompts = waiting.map(|it| it.queue.prompts().to_vec()).unwrap_or_default();
        let is_paused = waiting.is_some_and(|it| it.queue.is_paused);
        let why = waiting.and_then(super::Waiting::why);
        let late = waiting.and_then(|it| it.late.clone());
        let many = prompts.len();
        let title = format!("Prompts for the Agent in {}", self.tab);
        let title = div().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).child(title);
        let about = "Each is typed and sent when the agent’s turn is over and it asks nothing: \
                     never into a question, and never into a shell.";
        let rows: Vec<_> =
            prompts.iter().enumerate().map(|(at, it)| self.row(at, it, many, cx)).collect();
        let pause = push(if is_paused { "Resume" } else { "Pause" }, false, &theme)
            .debug_selector(|| "pause".into())
            .on_click(cx.listener(|this, _, _, cx| {
                this.changes(|it| it.is_paused = !it.is_paused, cx);
            }));
        let clear = push("Clear", false, &theme).debug_selector(|| "clear".into()).on_click(
            cx.listener(|this, _, _, cx| {
                this.changes(|it| it.clear(), cx);
            }),
        );
        let done = push("Done", false, &theme)
            .debug_selector(|| "done".into())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SheetEvent::Closed)));
        let add = push("Queue", true, &theme)
            .debug_selector(|| "queue it".into())
            .on_click(cx.listener(|this, _, _, cx| this.adds(cx)));
        let all = div().flex().flex_none().items_center().gap(px(8.0));
        let all = all.when(many > 0, |it| it.child(pause).child(clear));
        let error = self.error.clone();
        div()
            .id("the queue")
            .debug_selector(|| "the queue".into())
            .role(Role::Dialog)
            .aria_label("Queue a Prompt")
            .tab_group()
            .on_key_down(cx.listener(Self::key))
            .w(px(520.0))
            .max_w(size.width - px(48.0))
            .max_h(size.height - px(64.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(16.0))
            .rounded(px(12.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(div().flex_none().child(title).child(self.small(about)))
            .child(self.boxed(&self.text).flex_none())
            .child(
                div()
                    .id("what waits")
                    .role(Role::List)
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(4.0))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .children(error.map(|it| self.small(it).flex_none().text_color(theme.orange_text)))
            .children(late.map(|it| self.small(it).flex_none()))
            .children(why.map(|it| self.small(format!("Now: {it}")).flex_none()))
            .child(all.child(div().flex_1()).child(done).child(add))
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod pictures;

#[cfg(test)]
mod tests {
    use overterm_agents::queue::Due;

    use super::*;

    #[test]
    fn a_time_is_the_next_that_a_clock_shows() {
        let zone = TimeZone::get("Europe/Istanbul").unwrap();
        let now: Timestamp = "2026-12-27T09:30:00+03:00".parse().unwrap();
        let at = |typed: &str| next(typed, now, &zone).map(|it| when(it, now, &zone));
        assert_eq!(at(" 10:15 ").as_deref(), Some("10:15"));
        assert_eq!(at("9:30").as_deref(), Some("tomorrow 09:30"));
        for odd in ["", "10", "25:00", "10:60", "10:15 am", "soon"] {
            assert_eq!(at(odd), None, "{odd}");
        }
    }

    #[test]
    fn a_time_is_said_in_a_word() {
        let now: Timestamp = "2026-12-27T09:30:00Z".parse().unwrap();
        let said = |minutes: i64, daily: Option<i32>| {
            let due = Some(Due { at: now.as_second() + minutes * 60, daily });
            time_words(&Prompt { id: 1, text: "a".into(), due }, now, &TimeZone::UTC)
        };
        assert_eq!(said(30, None).as_deref(), Some("10:00"));
        assert_eq!(said(30, Some(36_000)).as_deref(), Some("daily, next 10:00"));
        assert_eq!(said(-30, None).as_deref(), Some("due since 09:00"));
        let without = Prompt { id: 1, text: "a".into(), due: None };
        assert_eq!(time_words(&without, now, &TimeZone::UTC), None);
    }
}
