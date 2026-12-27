//! What ran in the tabs and ended in the last quarter of an hour, under the list
//! of processes: how each ended, where that is known, and what it used.

use std::ops::Range;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Window, div, font, prelude::*, px, uniform_list,
};
use jiff::Timestamp;
use overterm_activity::context::TabId;
use overterm_activity::ended::{Ended, Parent, duration};
use overterm_activity::filter::Filter;
use overterm_activity::page::Section;
use overterm_activity::process::Id;
use overterm_activity::text::size as bytes;
use overterm_window::{Icon, icon, tip};

use crate::page::ActivityPage;
use crate::rows::bars_of;

/// So many are in sight; the rest is scrolled to.
const SEEN: usize = 4;
const ROW: f32 = 40.0;
const STRIP: (f32, f32) = (84.0, 16.0);

/// `(5)`, or `(3 of 5)` where the filter leaves some out.
pub(crate) fn how_many(shown: usize, all: usize) -> String {
    if shown == all { format!("({all})") } else { format!("({shown} of {all})") }
}

fn how(ended: &Ended) -> String {
    ended.ending.as_ref().map_or_else(|| "how it ended: reading".to_owned(), |it| it.words())
}

fn ran(ended: &Ended) -> String {
    let time = ended.at.duration_since(ended.process.started).try_into().unwrap_or_default();
    duration(time)
}

/// `ran 3 min 20 s · exited with code 2`.
fn line(ended: &Ended) -> String {
    format!("ran {} · {}", ran(ended), how(ended))
}

fn fails(ended: &Ended) -> bool {
    ended.ending.as_ref().is_some_and(|it| it.is_failure())
}

impl ActivityPage {
    /// Those that the filter leaves, newest first.
    pub(crate) fn ended(&self) -> Vec<&Ended> {
        let Some(census) = self.census() else { return Vec::new() };
        let filter = Filter::new(&self.parts[Section::Processes as usize].filter);
        let now = census.snapshot.now.wall;
        census.ended.iter().filter(|it| filter.fits_ended(it, now)).collect()
    }

    /// The one that is looked at closely, in the place of a row of the list.
    pub(crate) fn chosen_ended(&self) -> Option<&Ended> {
        let id = self.chosen_ended.filter(|_| self.section == Section::Processes)?;
        self.census()?.ended.iter().find(|it| it.process.id == id)
    }

    pub(crate) fn choose_ended(&mut self, id: Id, cx: &mut Context<Self>) {
        let is_other = self.chosen_ended != Some(id);
        self.part_mut().listing.chosen.clear();
        self.chosen_ended = is_other.then_some(id);
        self.shows_detail |= is_other;
        self.chose_ended(cx);
    }

    /// Under the list. None where there is none.
    pub(crate) fn ended_list(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let shown = self.ended().len();
        if self.section != Section::Processes || self.made().is_none() || shown == 0 {
            return None;
        }
        let theme = &self.theme;
        let all = self.census().map_or(0, |it| it.ended.len());
        let picture = if self.folds_ended { Icon::MORE } else { Icon::DOWN };
        let help = "What ran in your tabs and ended in the last 15 minutes while the page was \
                    read: how long, how it ended where that can be known, and what it used. It is \
                    kept in memory alone; is:ended lists only these";
        let hovered = theme.row_hovered;
        let count = how_many(shown, all);
        let head = div()
            .id("ended")
            .role(Role::Button)
            .aria_label(format!("Ended in the last 15 min {count}"))
            .aria_expanded(!self.folds_ended)
            .h(px(24.0))
            .px(px(12.0))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .text_size(px(11.0))
            .hover(move |it| it.bg(hovered))
            .child(icon(picture, px(9.0), theme.text3))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text2)
                    .child("Ended in the last 15 min"),
            )
            .child(div().text_color(theme.text3).child(count))
            .tooltip(tip(help, theme))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.folds_ended = !this.folds_ended;
                cx.notify();
            }));
        let rows = (!self.folds_ended).then(|| {
            let rows = uniform_list("ended rows", shown, cx.processor(Self::ended_rows));
            rows.h(px(ROW * shown.min(SEEN) as f32)).w_full()
        });
        Some(div().flex().flex_none().flex_col().child(head).children(rows).into_any_element())
    }

    fn ended_rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let cx: &Context<Self> = cx;
        let all = self.ended();
        let rows = all.get(range.start..range.end.min(all.len())).unwrap_or_default();
        rows.iter().map(|it| self.ended_row(it, cx)).collect()
    }

    fn ended_row(&self, ended: &Ended, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let process = &ended.process;
        let id = process.id;
        let is_chosen = self.chosen_ended == Some(id);
        let title = process.title.as_ref().map(|it| format!("“{}”", it.as_str()));
        let quiet = |words: String| div().flex_none().text_color(theme.text3).child(words);
        let name = div()
            .flex()
            .gap(px(6.0))
            .child(div().flex_none().text_size(px(12.0)).child(process.name.to_string()))
            .child(quiet(format!("pid {}", id.pid)).font(font(overterm_fonts::TEXT)))
            .children(title.map(|it| div().min_w_0().truncate().text_color(theme.text2).child(it)));
        let shade = if fails(ended) { theme.orange_text } else { theme.text2 };
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(name)
            .child(div().truncate().text_color(shade).child(line(ended)));
        let strip = |cells: &Option<Vec<Option<f64>>>, whole: Option<f64>| {
            let cells = cells.clone()?;
            let (wide, high) = STRIP;
            Some(div().flex_none().w(px(wide)).h(px(high)).child(bars_of(cells, whole, theme)))
        };
        let hovered = theme.row_hovered;
        let summary = self.census().map(|it| ended.summary(&it.calendar));
        div()
            .id(gpui::SharedString::from(format!("ended {}.{}", id.pid, id.start)))
            .role(Role::Button)
            .aria_label(format!("{}, pid {}, {}", process.name, id.pid, line(ended)))
            .aria_selected(is_chosen)
            .h(px(ROW))
            .w_full()
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .text_size(px(11.0))
            .hover(move |it| it.bg(hovered))
            .when(is_chosen, |it| it.bg(theme.row_selected))
            .child(words)
            .children(strip(&ended.cpu, Some(100.0)))
            .children(strip(&ended.memory, None))
            .when_some(summary, |it, summary| it.tooltip(tip(summary, theme)))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.choose_ended(id, cx);
            }))
            .into_any_element()
    }

    /// It in the place of the chosen row's detail.
    pub(crate) fn ended_blocks(&self, ended: &Ended, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let process = &ended.process;
        let clock = |it: Timestamp| {
            self.census().map_or_else(String::new, |census| census.calendar.clock(it))
        };
        let mut life = vec![format!(
            "started {}, ran {}, gone by {}",
            clock(process.started),
            ran(ended),
            clock(ended.at)
        )];
        life.extend(process.most_cpu.map(|it| format!("CPU at most {it:.1}%")));
        life.extend(process.most_memory.map(|it| format!("memory at most {}", bytes(it))));
        let shade = if fails(ended) { theme.orange_text } else { theme.text };
        let how = self
            .block("How it ended")
            .child(div().text_size(px(12.0)).text_color(shade).child(how(ended)))
            .child(div().text_color(theme.text2).child(life.join(" · ")));
        let title = process.title.as_ref().map(|it| it.as_str()).unwrap_or_default();
        let parent = match &process.parent {
            Parent::Other(None) => None,
            Parent::Other(Some(name)) => Some(format!("Its parent: {name}")),
            Parent::Shell | Parent::ShellItself | Parent::ShellInBackground => {
                Some("Its parent: the pane’s shell".to_owned())
            }
        };
        let place = self
            .block("Where")
            .child(div().text_size(px(12.0)).text_color(theme.text2).child(format!("in “{title}”")))
            .children(parent.map(|it| self.quiet(it)))
            .child(div().flex().child(self.goes_to_tab(process.tab, cx)));
        let none = "Nothing of it is kept: only what was read while the page or its tab showed is";
        let charts = self
            .block("Its last 15 minutes")
            .children(self.charts.is_empty().then(|| self.quiet(none)))
            .children(self.charts.iter().map(|it| self.chart(it)));
        let name = self.title(process.name.to_string(), format!("pid {} · ended", process.id.pid));
        [name, how, place, charts].into_iter().map(IntoElement::into_any_element).collect()
    }

    fn goes_to_tab(&self, tab: TabId, cx: &Context<Self>) -> impl IntoElement + use<> {
        let go = cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to_this_tab(tab, cx));
        self.press("go to the tab of the ended", "Go to Its Tab").on_click(go)
    }
}
