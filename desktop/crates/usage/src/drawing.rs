//! The limits, the money and where it went.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, SharedString, Stateful, div, prelude::*, px,
};
use jiff::{SignedDuration, Timestamp};
use overterm_activity::agent::Agent as Known;
use overterm_agents::told::ago;
use overterm_resource_list::words;
use overterm_usage::Agent;
use overterm_usage::prices::{Estimate, short_name};
use overterm_usage::quota::{Meter, Quota, State};
use overterm_usage::totals::{Cut, Day, Period, Row, Sum, Totals, is_in_dollars};
use overterm_window::{ChromeTheme, plain, tip};

use crate::known::{Limits, Spent};
use crate::page::{View, ink};

/// Of a list so many are shown, and how many more there are is said.
const ROWS: usize = 8;
const HIGH: f32 = 60.0;

fn small(theme: &ChromeTheme) -> Div {
    div().text_size(px(10.5)).text_color(theme.text3)
}

fn card(theme: &ChromeTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .p(px(10.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(theme.border)
        .bg(theme.tab)
}

/// An amount as every part of the page says it: money, or tokens where none of it has a
/// price.
pub(crate) fn amount(sum: &Sum) -> String {
    let tokens = || format!("{} tokens", sum.words());
    sum.estimate().words().unwrap_or_else(tokens)
}

pub(crate) fn meter(it: &Meter, now: Timestamp, theme: &ChromeTheme) -> Stateful<Div> {
    let tone = ink(it.level(now), theme);
    let money = match it.state(now) {
        State::Used { money: Some(money), .. } => match (money.used, money.limit) {
            (Some(used), Some(limit)) => Some(format!("${used:.2} of ${limit:.2}")),
            _ => None,
        },
        _ => None,
    };
    let line = div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(11.0))
        .child(div().flex_1().min_w_0().truncate().text_color(theme.text2).child(it.name.clone()))
        .children(money.map(|it| small(theme).flex_none().font(plain()).child(it)))
        .child(
            div()
                .flex_none()
                .font(plain())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tone)
                .child(it.reading(now)),
        );
    let bar =
        div().h(px(5.0)).rounded_full().overflow_hidden().bg(theme.icon).child(
            div().h_full().rounded_full().bg(tone).w(gpui::relative(it.fraction(now) as f32)),
        );
    let resets = Some(it.resets(now)).filter(|it| !it.is_empty());
    let says = format!("{}: {}", it.name, it.spoken(now));
    div()
        .id(SharedString::from(it.name.clone()))
        .role(Role::Meter)
        .aria_label(says)
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(line)
        .child(bar)
        .children(resets.map(|it| small(theme).child(it)))
}

/// Why the figures say nothing of now.
pub(crate) fn stale(agent: Agent, quota: &Quota, now: Timestamp) -> Option<String> {
    if quota.meters.is_empty() || !quota.is_stale(now) {
        return None;
    }
    let written = quota.taken.words(now);
    Some(match agent {
        Agent::Claude => format!(
            "Written {written}, and every one of them has ended since. Claude writes them only when it asks: /usage in Claude Code does, and so does the button above."
        ),
        Agent::Codex => format!(
            "Written {written}, and every one of them has begun anew since. Codex writes them as it works."
        ),
    })
}

/// The agents that have no card, and why.
pub(crate) fn unread(limits: &[Limits]) -> Vec<String> {
    let has = |agent: Agent| limits.iter().any(|it| it.agent == agent);
    let line = |it: &Known| {
        let name = it.product();
        match it {
            Known::Claude if has(Agent::Claude) => None,
            Known::Codex if has(Agent::Codex) => None,
            Known::Claude | Known::Codex => {
                Some(format!("{name}: nothing written on this computer yet"))
            }
            Known::Gemini => Some(format!("{name}: its usage is on its own servers alone")),
            Known::Opencode | Known::Pi => Some(format!("{name}: its usage isn’t read")),
        }
    };
    Known::ALL.iter().filter_map(line).collect()
}

/// "Mon", or "14" of a month, where it isn't too narrow for one.
fn day_name(day: &Day, of: usize) -> Option<String> {
    match of {
        ..=8 => Some(day.date.strftime("%a").to_string()),
        _ if day.date.weekday() == jiff::civil::Weekday::Monday => Some(day.date.day().to_string()),
        _ => None,
    }
}

impl View {
    pub(crate) fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let usage = self.usage.read(cx);
        let (now, prices) = (Timestamp::now(), usage.options(cx).prices);
        let Some(limits) = usage.limits.clone() else {
            return small(&theme)
                .p(px(12.0))
                .child("Reading what the agents wrote down…")
                .into_any();
        };
        let period = usage.period;
        let spent = usage.spent(now).cloned();
        let missing = unread(&limits);
        let mut parts: Vec<AnyElement> = Vec::new();
        if limits.is_empty() {
            let says = "No agent whose usage is read has run on this computer yet.";
            parts.push(div().text_color(theme.text2).child(says).into_any_element());
        }
        parts.extend(limits.iter().map(|it| self.agent(it, now).into_any_element()));
        if prices && !limits.is_empty() {
            parts.push(self.money(period, spent.as_deref(), cx).into_any_element());
        }
        if !missing.is_empty() {
            let title = small(&theme).font_weight(FontWeight::SEMIBOLD).child("Not shown here");
            let lines = missing.into_iter().map(|it| small(&theme).child(it));
            let all = div().flex().flex_col().gap(px(4.0)).child(title).children(lines);
            parts.push(all.into_any_element());
        }
        if !limits.is_empty() {
            let says = "The percentages are the agents’ own, as old as each says.";
            let note = prices.then(|| {
                let sum = spent.as_ref().map(|it| it.totals.sum());
                sum.map_or_else(|| Estimate::default().note(), |it| it.estimate().note())
            });
            let says = [Some(says.to_owned()), note].into_iter().flatten().collect::<Vec<_>>();
            parts.push(small(&theme).child(says.join(" ")).into_any_element());
        }
        div().flex().flex_col().gap(px(12.0)).p(px(12.0)).children(parts).into_any_element()
    }

    fn agent(&self, it: &Limits, now: Timestamp) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let agent = it.agent;
        let none = it.quotas.iter().all(|it| it.meters.is_empty()).then(|| {
            let says = match agent {
                Agent::Claude => "No limits written down yet. Claude Code writes them once it has asked; an API key has none.",
                Agent::Codex => "No limits written down yet. Codex writes them as it works; an API key has none.",
            };
            small(theme).child(says)
        });
        let quota = |(at, quota): (usize, &Quota)| {
            let plan = quota.plan.as_ref().map(|it| {
                let mut letters = it.chars();
                let first = letters.next().map(|it| it.to_uppercase().to_string());
                div()
                    .flex_none()
                    .px(px(6.0))
                    .rounded_full()
                    .bg(theme.icon)
                    .text_size(px(10.0))
                    .text_color(theme.text2)
                    .child(first.unwrap_or_default() + letters.as_str())
            });
            let taken = (!quota.meters.is_empty()).then(|| {
                let says = "When the agent wrote this down. It does while it runs.";
                let taken = small(theme).id("taken").flex_none().child(quota.taken.words(now));
                taken.tooltip(tip(says, theme))
            });
            let name = match &quota.name {
                None => agent.name().to_owned(),
                Some(name) if at == 0 => format!("{} · {name}", agent.name()),
                Some(name) => name.clone(),
            };
            let name = div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(name);
            let head = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(name)
                .children(plan)
                .child(div().flex_1())
                .children(taken);
            div()
                .id(("quota", at))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(head)
                .children(quota.meters.iter().map(|it| meter(it, now, theme)))
                .children(stale(agent, quota, now).map(|it| small(theme).child(it)))
        };
        let head = it
            .quotas
            .is_empty()
            .then(|| div().font_weight(FontWeight::SEMIBOLD).child(agent.name()));
        card(theme)
            .id(agent.name())
            .debug_selector(move || format!("limits {}", agent.name()))
            .children(head)
            .children(it.quotas.iter().enumerate().map(quota))
            .children(none)
    }

    /// What was used in the time that is chosen, and where it went.
    fn money(
        &self,
        period: Period,
        spent: Option<&Spent>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = self.theme;
        let picked = |it: Stateful<Div>, is_on: bool| {
            it.aria_selected(is_on).when(is_on, |it| {
                it.bg(theme.row_selected).text_color(theme.text).font_weight(FontWeight::SEMIBOLD)
            })
        };
        let periods = Period::ALL.into_iter().zip(["1", "2", "3"]).map(|(it, key)| {
            let title = it.title();
            let help = format!("What the logs say was used  {key}");
            let one = words(title, title, help, &theme).debug_selector(move || title.into());
            let press = cx.listener(move |this, _, _, cx| this.set_period(it, cx));
            picked(one, it == period).on_click(press)
        });
        let periods: Vec<_> = periods.collect();
        let periods = div().flex().flex_wrap().gap(px(2.0)).children(periods);
        let all = card(&theme).child(periods);
        let Some(Spent { totals, roots, .. }) = spent else {
            return all.child(small(&theme).child("Reading the logs…"));
        };
        let left_out = totals.missing().into_iter().map(|it| small(&theme).child(it));
        let left_out: Vec<_> = left_out.collect();
        if totals.is_empty() {
            let says = match left_out.is_empty() {
                true => "Nothing was used.",
                false => "Nothing that could be read.",
            };
            return all.child(small(&theme).child(says)).children(left_out);
        }
        let whole = self.whole(totals);
        let cut = self.cut(period);
        let cuts: Vec<_> = period
            .cuts()
            .iter()
            .map(|it| {
                let title = it.title();
                let one = words(title, title, "Where it went  c", &theme);
                let one = one.debug_selector(move || title.into());
                let press = cx.listener(move |this, _, _, cx| this.set_cut(*it, cx));
                picked(one, *it == cut).on_click(press)
            })
            .collect();
        let cuts = div().flex().flex_wrap().gap(px(2.0)).children(cuts);
        let rows = match cut {
            Cut::Day => None,
            Cut::Project => Some(totals.by_project(roots)),
            Cut::Session => Some(totals.by_session(roots)),
            Cut::Model => Some(totals.by_model()),
        };
        let went = match rows {
            None => self.days(&totals.by_day()).into_any_element(),
            Some(rows) => self.rows(&rows, cx).into_any_element(),
        };
        all.child(whole).children(left_out).child(cuts).child(went)
    }

    /// All of it, and each agent's part.
    fn whole(&self, totals: &Totals) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let line = |name: &'static str, sum: &Sum, is_whole: bool| {
            let models: Vec<String> =
                sum.models.iter().filter_map(|it| it.model.as_deref()).map(short_name).collect();
            let tokens = format!("{} tokens", sum.words());
            let price = sum.estimate().words();
            let priced = price.is_some();
            let price = div()
                .flex_none()
                .font(plain())
                .when(is_whole, |it| it.font_weight(FontWeight::SEMIBOLD).text_size(px(13.0)))
                .child(price.unwrap_or_else(|| tokens.clone()));
            let tokens = priced.then(|| small(theme).flex_none().child(tokens));
            div()
                .id(name)
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().flex_none().text_color(theme.text2).child(name))
                .child(small(theme).flex_1().min_w_0().truncate().child(models.join(", ")))
                .children(tokens)
                .child(price)
        };
        let of = [Agent::Claude, Agent::Codex].map(|it| (it.name(), totals.of_agent(it)));
        let of: Vec<_> = of.iter().filter(|it| !it.1.models.is_empty()).collect();
        let parts = of.iter().map(|(name, sum)| line(name, sum, false));
        let whole = (of.len() > 1).then(|| line("Together", &totals.sum(), true));
        div().flex().flex_col().gap(px(4.0)).children(parts).children(whole)
    }

    fn rows(&self, rows: &[Row], _: &App) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let one = |(at, row): (usize, &Row)| {
            let detail = row.detail(&self.home);
            let last = row.sum.last.map(|it| {
                let since = Timestamp::now().duration_since(it).max(SignedDuration::ZERO);
                ago(since.unsigned_abs())
            });
            let says = [detail.clone(), last.map(|it| format!("Last used {it}"))];
            let says = says.into_iter().flatten().collect::<Vec<_>>().join("\n");
            let name =
                div().flex_1().min_w_0().child(div().truncate().child(row.title())).children(
                    detail.map(|it| {
                        small(theme).whitespace_nowrap().text_ellipsis_middle().child(it)
                    }),
                );
            div()
                .id(("went", at))
                .debug_selector(move || format!("went {at}"))
                .flex()
                .items_start()
                .gap(px(8.0))
                .text_size(px(11.0))
                .child(name)
                .child(div().flex_none().font(plain()).child(amount(&row.sum)))
                .when(!says.is_empty(), |it| it.tooltip(tip(says, theme)))
        };
        let more = rows.len().saturating_sub(ROWS);
        let more = (more > 0).then(|| small(theme).child(format!("and {more} more")));
        let rows = rows.iter().take(ROWS).enumerate().map(one);
        div().flex().flex_col().gap(px(6.0)).children(rows).children(more)
    }

    /// A bar for each day, as high as what it cost, or as its tokens where one has no price.
    fn days(&self, days: &[Day]) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let in_dollars = is_in_dollars(days);
        let value = |it: &Day| match in_dollars {
            true => it.sum.estimate().dollars.map_or(0.0, |it| it.amount()),
            false => it.sum.tokens().total() as f64,
        };
        let top = days.iter().map(value).fold(0.0, f64::max);
        let bars = days.iter().enumerate().map(|(at, day)| {
            let part = if top > 0.0 { value(day) / top } else { 0.0 };
            let is_empty = day.sum.models.is_empty();
            let says = format!(
                "{}: {}",
                day.date.strftime("%A, %B %-d"),
                match is_empty {
                    true if day.sum.is_at_least => "not known".to_owned(),
                    true => "nothing".to_owned(),
                    false => amount(&day.sum),
                }
            );
            let high = (part as f32 * HIGH).max(2.0);
            let bar = div().w_full().h(px(high)).rounded(px(2.0));
            let bar = bar.bg(if is_empty { theme.icon } else { theme.accent });
            div()
                .id(("day", at))
                .role(Role::ListItem)
                .aria_label(says.clone())
                .tooltip(tip(says, theme))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(div().h(px(HIGH)).flex().flex_col().justify_end().child(bar))
                .child(
                    small(theme)
                        .h(px(12.0))
                        .text_size(px(9.0))
                        .flex()
                        .justify_center()
                        .whitespace_nowrap()
                        .children(day_name(day, days.len())),
                )
        });
        let gap = if days.len() > 8 { 2.0 } else { 6.0 };
        let says = match in_dollars {
            true => "Each day at list prices.",
            false => "Each day in tokens: some have no price here.",
        };
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(div().flex().gap(px(gap)).children(bars.collect::<Vec<_>>()))
            .child(small(theme).child(says))
    }
}
