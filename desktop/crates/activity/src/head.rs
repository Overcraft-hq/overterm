//! Over the list: how much there is, what is shown of it and how it is
//! arranged. Under it: what is to be said of it now. In its place: why it is
//! empty.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, SharedString, Stateful, div, prelude::*, px,
};
use overterm_activity::list::{Grouping, Scope};
use overterm_activity::page::{Section, Summary, thousands};
use overterm_activity::text::count;
use overterm_window::{Entry, Icon, MenuItem, button, icon, tip};

use crate::keys::{Does, seconds};
use crate::page::ActivityPage;

/// `1,297 processes · 864 yours · 23 listening · 2 zombies`.
pub(crate) fn counts(summary: &Summary, ended: usize) -> String {
    let mut words = vec![
        format!("{} processes", thousands(summary.processes)),
        format!("{} yours", thousands(summary.own)),
        format!("{} listening", thousands(summary.listening)),
    ];
    let zombies = summary.zombies;
    words.extend((zombies > 0).then(|| count(zombies, "zombie", "zombies")));
    words.extend((ended > 0).then(|| format!("{} ended in 15 min", thousands(ended))));
    words.join(" · ")
}

/// Not everything is known yet: a new process is named shortly, and what one
/// uses a second takes two readings.
pub(crate) fn is_reading(summary: &Summary) -> bool {
    summary.unread > 0 || !summary.has_rates
}

/// Why a list has nothing in it, true of what was read.
pub(crate) fn why_empty(section: Section, filter: &str, scope: &Scope, everyone: bool) -> String {
    let filter = filter.trim();
    if !filter.is_empty() {
        return format!("Nothing matches “{filter}”.");
    }
    let whose = if everyone { "" } else { " of yours" };
    match (section, scope) {
        (Section::Processes, Scope::Computer) => format!("No process{whose} to show."),
        (Section::Processes, _) => format!("No process{whose} runs here."),
        (Section::Listening, _) => "Nothing of yours listens on a port.".to_owned(),
        (Section::LeftBehind, _) => {
            "Nothing was left behind: no closed tab’s, ended agent’s or earlier Overterm’s process \
             runs."
                .to_owned()
        }
    }
}

impl ActivityPage {
    /// Words that are pressed.
    fn words(
        &self,
        id: &'static str,
        words: impl Into<SharedString>,
        help: &'static str,
        does: Does,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let (words, hovered) = (words.into(), theme.row_hovered);
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(words.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .h(px(22.0))
            .px(px(6.0))
            .rounded(px(6.0))
            .text_size(px(11.0))
            .text_color(theme.text2)
            .hover(move |style| style.bg(hovered))
            .child(words)
            .tooltip(tip(help, theme))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.said = None;
                this.does(does, window, cx);
                cx.notify();
            }))
    }

    pub(crate) fn head(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let made = self.shown.as_ref();
        let counts = made.map(|it| counts(&it.page.summary, it.census.ended.len()));
        let scope = self.scope_title().map(|title| self.scope_chip(title, cx));
        let is_processes = self.section == Section::Processes;
        let grouping = is_processes.then(|| self.grouping_menu(cx));
        let tree = is_processes.then(|| {
            let words = if self.is_tree { "Tree" } else { "Flat" };
            let help = "A tree of parents and children, or flat and sorted  t";
            self.words("tree", words, help, Does::Tree, cx)
        });
        let connections = (self.section == Section::Listening).then(|| {
            let help = "Your established TCP connections too, each paired end to end where both \
                        ends are yours  c";
            let is_on = self.connections;
            self.words("connections", "Connections", help, Does::Connections, cx)
                .when(is_on, |it| it.bg(theme.row_selected).text_color(theme.text))
        });
        let everyone = if self.everyone { "All" } else { "Yours" };
        let help = "Every user’s processes, or yours only  u";
        let everyone = self.words("everyone", everyone, help, Does::Everyone, cx);
        let (says, help) = if self.is_paused {
            ("paused".to_owned(), "Paused: nothing is read. Go on  Z")
        } else {
            let every = format!("every {}", seconds(self.every));
            (every, "How often the computer is read while the page shows. Pause  Z")
        };
        let pause = self
            .words("pause", says, help, Does::Pause, cx)
            .text_color(if self.is_paused { theme.orange_text } else { theme.text3 });
        let keys = button("keys button", Icon::KEYS, px(24.0), "Keys  ?", theme).on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.shows_keys = true;
                cx.notify();
            }),
        );
        let title = div().flex_none().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD);
        // The first to give way in a narrow window.
        let counts = counts.map(|it| div().truncate().text_color(theme.text2).child(it));
        div()
            .flex_none()
            .h(px(56.0))
            .pl(px(20.0))
            .pr(px(12.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(title.child("Activity"))
            .child(div().flex_1().min_w_0().pl(px(4.0)).children(counts))
            .children(scope)
            .children(connections)
            .children(grouping)
            .children(tree)
            .child(everyone)
            .child(self.filter_box())
            .child(self.filters_button(cx))
            .child(pause)
            .child(keys)
    }

    fn filter_box(&self) -> impl IntoElement + use<> {
        let theme = &self.theme;
        div()
            .id("filter")
            .flex_shrink(1.0)
            .min_w(px(90.0))
            .w(px(200.0))
            .h(px(24.0))
            .px(px(8.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.card)
            .child(icon(Icon::SEARCH, px(12.0), theme.text3))
            .child(div().flex_1().min_w_0().child(self.filter.clone()))
            .tooltip(tip(
                "name:node|bun cpu:>50 mem:>1g age:<5m port:3000 is:agent -user:root\nEvery word: ?",
                theme,
            ))
    }

    fn scope_chip(&self, title: String, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let away = cx.listener(|this, _: &ClickEvent, window, cx| {
            window.focus(&this.focus, cx);
            this.set_scope(Scope::Computer, cx);
        });
        let help = "Back to the whole computer  ]";
        div()
            .flex()
            .flex_none()
            .items_center()
            .max_w(px(220.0))
            .h(px(22.0))
            .pl(px(8.0))
            .pr(px(3.0))
            .gap(px(2.0))
            .rounded(px(11.0))
            .bg(theme.row_selected)
            .text_size(px(11.0))
            .child(div().min_w_0().truncate().child(title))
            .child(button("scope", Icon::CLOSE, px(16.0), help, theme).on_click(away))
    }

    fn grouping_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let words: SharedString = format!("Group: {}", self.grouping.title()).into();
        let hovered = theme.row_hovered;
        let open = cx.listener(|this, event: &ClickEvent, window, cx| {
            window.focus(&this.focus, cx);
            let page = cx.entity().downgrade();
            let entries: Vec<Entry> = Grouping::ALL
                .into_iter()
                .map(|grouping| {
                    let page = page.clone();
                    let does = move |_: &mut gpui::Window, cx: &mut gpui::App| {
                        let _ = page.update(cx, |it, cx| it.set_grouping(grouping, cx));
                    };
                    let item = MenuItem::new(grouping.title(), does);
                    item.checked(grouping == this.grouping).into()
                })
                .collect();
            let at = event.position();
            this.with_window(window, cx, move |it, window, cx| {
                it.open_menu(entries, at, window, cx);
            });
        });
        div()
            .id("grouping")
            .role(Role::Button)
            .aria_label(words.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(3.0))
            .h(px(22.0))
            .px(px(6.0))
            .rounded(px(6.0))
            .text_size(px(11.0))
            .text_color(theme.text2)
            .hover(move |style| style.bg(hovered))
            .child(words)
            .child(icon(Icon::DOWN, px(9.0), theme.text3))
            .tooltip(tip(
                "Group by checkout, tab, agent, app, user or none — G steps to the next",
                theme,
            ))
            .on_click(open)
    }

    /// A sentence in the line below, on more than one where it is long.
    fn sentence(&self, id: &'static str, words: &str) -> Stateful<Div> {
        let words: SharedString = words.to_owned().into();
        let it = div().id(id).role(Role::Status).aria_label(words.clone());
        it.min_w_0().flex_shrink(1.0).child(words)
    }

    pub(crate) fn empty(&self) -> AnyElement {
        let words = match self.made() {
            None if !self.is_on => "Activity is off: Settings ▸ Activity.".to_owned(),
            None if self.is_paused => "Paused: nothing is read.".to_owned(),
            None => "Reading…".to_owned(),
            Some(_) => {
                let part = self.part();
                let is_below = self.section == Section::Processes && !self.ended().is_empty();
                if is_below && !part.filter.trim().is_empty() {
                    let filter = part.filter.trim();
                    format!("Nothing that runs matches “{filter}”: what ended is below.")
                } else {
                    why_empty(self.section, &part.filter, &part.scope, self.everyone)
                }
            }
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .text_color(self.theme.text3)
            .child(div().max_w(px(480.0)).text_center().child(words))
            .into_any_element()
    }

    /// What there is to say of the list now; none, and it has the room.
    pub(crate) fn status(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let theme = &self.theme;
        let summary = self.page().map(|it| &it.summary);
        let mut said: Vec<AnyElement> = Vec::new();
        let words = |id: &'static str, words: String, help: &'static str, warns: bool| {
            let shade = if warns { theme.orange_text } else { theme.text2 };
            let it = div().id(id).flex_none().text_color(shade).child(words);
            it.tooltip(tip(help, theme)).into_any_element()
        };
        if let Some(why) = &self.said {
            said.push(self.sentence("said", why).text_color(theme.text).into_any_element());
        }
        if let Some(done) = &self.done {
            said.push(self.sentence("done", done).text_color(theme.text).into_any_element());
        }
        let held = self.reads.holding.read(cx).members().len();
        if held > 0 {
            let resume = cx.listener(|this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.resume_all(window, cx);
            });
            let help = "What you suspended from this page. All of them go on";
            let words = div().id("resume all").role(Role::Button).flex_none();
            said.push(
                words
                    .text_color(theme.orange_text)
                    .child(format!("{held} suspended here — Resume All"))
                    .tooltip(tip(help, theme))
                    .on_click(resume)
                    .into_any_element(),
            );
        }
        let watching = self.reads.watching.read(cx).all();
        if !watching.is_empty() {
            let all: Vec<_> = watching.iter().map(|it| it.wait.said()).collect();
            let help = format!(
                "Waiting for {} — looked at every 5 s while Activity shows, every 15 s while not. \
                 Press to stop one",
                all.join("; ")
            );
            let words = div().id("watching").role(Role::Button).flex_none();
            said.push(
                words
                    .text_color(theme.text2)
                    .child(format!("watching {}", watching.len()))
                    .tooltip(tip(help, theme))
                    .on_click(cx.listener(Self::watches_menu))
                    .into_any_element(),
            );
        }
        if summary.is_some_and(is_reading) && !self.is_paused {
            let help =
                "Some processes are named, and what each uses is known, with the next reading";
            said.push(words("reading", "Reading…".into(), help, false));
        }
        if self.is_held() {
            let help = "The rows keep their places while you work the list; values still change. \
                        It lets go once the pointer rests 5 s.";
            said.push(words("held", "order held".into(), help, false));
        }
        if self.follows {
            let help = "The selection stays in view as it moves  F";
            said.push(words("following", "following".into(), help, false));
        }
        let stopped = summary.map_or(0, |it| it.stopped.len());
        if stopped > 0 {
            let list = cx.listener(|this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.go(Section::Processes, cx);
                this.set_filter("state:stopped", cx);
            });
            let help = "Stopped processes of your tabs and Left Behind. Lists them (state:stopped)";
            let words = div().id("stopped").role(Role::Button).flex_none();
            said.push(
                words
                    .text_color(theme.orange_text)
                    .child(format!("{stopped} stopped in tabs"))
                    .tooltip(tip(help, theme))
                    .on_click(list)
                    .into_any_element(),
            );
        }
        if let Some(limit) = summary.and_then(|it| it.near_limit()) {
            let help =
                "Near the most processes that one user may have: a new one may fail to start";
            said.push(words("limit", limit, help, true));
        }
        let untold = summary.filter(|_| self.section == Section::LeftBehind);
        if let Some(untold) = untold.and_then(|it| it.untold_words()) {
            said.push(
                div().min_w_0().truncate().text_color(theme.text3).child(untold).into_any_element(),
            );
        }
        if self.section == Section::Listening
            && let Some(page) = self.page()
        {
            let dropped = match page.dropped {
                0 => String::new(),
                count => format!(" {} more connections aren’t listed.", thousands(count)),
            };
            let others = self
                .made()
                .and_then(|it| it.others.sentence())
                .unwrap_or_else(|| "Other users’ listeners aren’t read".to_owned());
            let what = if self.connections { "listeners and connections" } else { "listeners" };
            let note = format!("Your processes’ {what}. {others}.{dropped}");
            said.push(
                div().min_w_0().truncate().text_color(theme.text3).child(note).into_any_element(),
            );
        }
        (!said.is_empty()).then(|| {
            div()
                .id("status")
                .min_h(px(26.0))
                .px(px(12.0))
                .py(px(4.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .overflow_hidden()
                .text_size(px(11.0))
                .children(said)
        })
    }
}
