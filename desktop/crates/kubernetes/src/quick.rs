//! Space's card over the list: what the row that is chosen is, at a glance. It goes along
//! with the arrows, and any other key closes it.

use std::time::Duration;

use gpui::{AnyElement, Context, Div, FontWeight, Task, div, prelude::*, px};
use overterm_kube::Kept;
use overterm_kube_detail::quick::{Line, PAUSE, Part, Quick, short};
use overterm_kube_rows::row::{Id, RowId};
use overterm_kube_rows::shown::ColumnId;
use overterm_window::{ChromeTheme, color, status};

use crate::clusters::wall;
use crate::detail::events::ago;
use crate::page::{Over, Page};

const HINT: &str = "↑ ↓ the next row · ↩ the detail · any other key closes";

pub struct Card {
    id: RowId,
    /// `Status CrashLoopBackOff`: the row's cells as they were.
    facts: Vec<String>,
    pub quick: Kept<Quick>,
    _runs: Task<()>,
}

impl Page {
    pub fn open_quick(&mut self, at: usize, wait: Duration, cx: &mut Context<Self>) {
        let used = |id: Id, it: ColumnId| match it {
            ColumnId::Used(of) => Some(self.said_of(id, of, cx).words),
            _ => None,
        };
        let facts = self.row(at, |row, now| {
            let columns = row.list().columns();
            let all = self.columns.iter().filter(|it| Some(it.id) != Some(columns.of_name()));
            let fact = |it: &overterm_kube_rows::shown::Shown| {
                let said =
                    short(&used(row.id(), it.id).unwrap_or_else(|| row.text(it.id, now).into()));
                (!said.is_empty()).then(|| format!("{} {said}", it.title))
            };
            (row.id().to_owned(), all.filter_map(fact).collect())
        });
        let (Some((id, facts)), tell) = (facts, self.tell()) else { return };
        let (Some(place), Some(looks)) = (self.place_of_row(&id), &self.looks) else { return };
        let (quick, runs) = looks.client.quick(Quick::new(place, wait), tell);
        let _runs = cx.background_executor().spawn(runs);
        self.over = Some(Over::Quick(Card { id, facts, quick, _runs }));
        cx.notify();
    }

    /// Another row is chosen: the card is of that one, or goes with the last.
    pub fn follow_quick(&mut self, cx: &mut Context<Self>) {
        let Some(Over::Quick(card)) = &self.over else { return };
        let chosen = overterm_resource_list::chosen_names(self).into_iter().next();
        if chosen.as_ref() == Some(&card.id) {
            return;
        }
        self.over = None;
        let at = chosen.and_then(|it| overterm_resource_list::Lists::place(self, &it));
        if let Some(at) = at {
            self.open_quick(at, PAUSE, cx);
        }
        cx.notify();
    }

    /// Whether the key was for the card alone: those that move are the list's, and ↩ too.
    pub fn quick_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if ["up", "down", "pageup", "pagedown", "home", "end"].contains(&key) {
            return false;
        }
        self.over = None;
        cx.notify();
        key != "enter"
    }

    pub fn quick_drawn(&self, card: &Card) -> Div {
        let theme = &self.theme;
        let context = self.looks.as_ref().map(|it| &it.context);
        let is_production = context.is_some_and(|it| it.is_production());
        let context = context.map_or("", |it| it.title());
        let place: Vec<_> = is_production.then_some("PRODUCTION").into_iter().collect();
        let place = place.into_iter().chain([context]).chain(card.id.as_ref().namespace);
        let place = place.collect::<Vec<_>>().join(" · ");
        let ink = if is_production { color(status::FAILED) } else { theme.text3 };
        let small = || div().text_size(px(11.0)).line_height(px(15.0));
        let name = div().min_w_0().truncate().text_size(px(15.0));
        let name = name.font_weight(FontWeight::SEMIBOLD).child(card.id.as_ref().name.to_owned());
        let head = div().flex().items_center().justify_between().gap(px(8.0)).child(name);
        let head = head.child(small().flex_none().text_color(ink).child(place));
        let facts = small().text_color(theme.text2).child(card.facts.join("  ·  "));

        let now = wall();
        let parts = card.quick.read(|it| {
            let events = match &it.events {
                Part::None => Part::None,
                Part::Reading => Part::Reading,
                Part::Said(why) => Part::Said(why.clone()),
                Part::There(all) => Part::There(
                    all.iter()
                        .map(|it| {
                            let times = (it.count > 1).then(|| format!(" ×{}", it.count));
                            let when = it.at().map(|at| format!(", {}", ago(at, now)));
                            let (times, when) =
                                (times.unwrap_or_default(), when.unwrap_or_default());
                            let words = format!("{}{times}{when}: {}", it.reason, it.message);
                            Line { words: short(&words), is_bad: it.is_warning }
                        })
                        .collect(),
                ),
            };
            let log = it.log_title.as_ref().map_or("Log".into(), |it| format!("Log — {it}"));
            [
                part("Why".into(), &it.reasons, "Nothing in its object says it fails.", theme),
                part(log, &it.log, "Its log is empty.", theme),
                part("Events, newest first".into(), &events, "No events.", theme),
            ]
        });
        div()
            .debug_selector(|| "quick".into())
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(8.0))
            .p(px(12.0))
            .when(is_production, |it| it.border_1().border_color(color(status::FAILED)))
            .child(head)
            .children((!card.facts.is_empty()).then_some(facts))
            .children(parts.into_iter().flatten())
            .child(small().text_color(theme.text3).child(HINT))
    }
}

fn part(
    title: String,
    of: &Part<Vec<Line>>,
    or: &'static str,
    theme: &ChromeTheme,
) -> Option<AnyElement> {
    let said = |words: String| vec![div().text_color(theme.text3).child(words)];
    let lines = match of {
        Part::None => return None,
        Part::Reading => said("Reading…".into()),
        Part::Said(why) => said(short(why)),
        Part::There(lines) if lines.is_empty() => said(or.into()),
        Part::There(lines) => {
            let line = |it: &Line| {
                let ink = if it.is_bad { color(status::FAILED) } else { theme.text };
                div().min_w_0().line_clamp(2).text_color(ink).child(it.words.clone())
            };
            lines.iter().map(line).collect()
        }
    };
    let title = div().font_weight(FontWeight::SEMIBOLD).text_color(theme.text3).child(title);
    let part = div().flex().flex_col().gap(px(3.0)).text_size(px(11.0)).line_height(px(15.0));
    Some(part.child(title).children(lines).into_any_element())
}
