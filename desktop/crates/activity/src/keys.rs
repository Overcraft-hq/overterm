//! The page's own keys: each once, with what it does and how the sheet says it.
//! What every list has (arrows, Return, the menu's) is the list's.

use std::time::Duration;

use gpui::accesskit::Role;
use gpui::{App, ClickEvent, Context, FontWeight, KeyDownEvent, Window, div, font, prelude::*, px};
use overterm_activity::column::Column;
use overterm_activity::context::TabId;
use overterm_activity::filter::WORDS;
use overterm_activity::list::Grouping;
use overterm_activity::page::{Census, Section};
use overterm_activity::policy::Verb;
use overterm_activity::process::Id;
use overterm_activity::subject::Subject;
use overterm_field::{edit, here};
use overterm_resource_list::{self as resource_list, Bar, BarEvent, Place, Sort, typed};
use overterm_window::{Icon, button, go_to_tab};

use crate::closer::Closer;
use crate::page::ActivityPage;
use crate::rows::Col;
use crate::verbs::{self, Offer, Wish, rests, runs_behind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Does {
    Show(Section),
    GoTo,
    Filter,
    Command,
    Keys,
    Tree,
    Group,
    Narrower,
    Wider,
    Follow,
    Pause,
    Everyone,
    Connections,
    Sort(Column),
    Invert,
    Open,
    Files,
    Act(Wish),
    /// Suspends, or resumes what is suspended.
    Rest,
    /// Into the background, or out of it.
    Behind,
    /// Asks which signal, or how much lower.
    Signals,
    Priorities,
    Free,
}

pub(crate) struct Key {
    /// What the keyboard in use writes. A capital is another key.
    pub sign: &'static str,
    pub does: Does,
    group: &'static str,
    title: &'static str,
}

const fn key(group: &'static str, sign: &'static str, does: Does, title: &'static str) -> Key {
    Key { sign, does, group, title }
}

/// The sections by their names, for `:`.
const PLACES: [Place<Section>; 3] = [
    Place { id: Section::Processes, name: "processes", title: "Processes", aliases: &["process"] },
    Place { id: Section::Listening, name: "listening", title: "Listening", aliases: &[] },
    Place {
        id: Section::LeftBehind,
        name: "leftbehind",
        title: "Left Behind",
        aliases: &["left", "left-behind"],
    },
];

const SECTIONS: &str = "Sections";
const NAVIGATION: &str = "Navigation";
const LIST: &str = "The list";
const ROW: &str = "The row";

pub(crate) const KEYS: [Key; 29] = [
    key(SECTIONS, "1", Does::Show(Section::Processes), "Processes"),
    key(SECTIONS, "2", Does::Show(Section::Listening), "Listening"),
    key(
        SECTIONS,
        "3",
        Does::Show(Section::LeftBehind),
        "Left Behind: what outlived its tab, its agent or an earlier Overterm",
    ),
    key(NAVIGATION, "g", Does::GoTo, "Go to its tab — a port: its process’s row"),
    key(
        NAVIGATION,
        "/",
        Does::Filter,
        "Filter — name:node|bun cpu:>50 mem:>1g age:<5m port:3000 is:agent -user:root",
    ),
    key(
        NAVIGATION,
        ":",
        Does::Command,
        "A section by name, then a filter — :listening port:3000, :left, :/node the section shown",
    ),
    key(NAVIGATION, "?", Does::Keys, "These keys"),
    key(ROW, "o", Does::Open, "Open its address in the browser"),
    key(ROW, "l", Does::Files, "What it has open: files and sockets, in its detail"),
    key(ROW, "k", Does::Act(Wish::End), "Stop: whatever ends it with the least harm (⌫ too)"),
    key(ROW, "K", Does::Act(Wish::Verb(Verb::ForceQuit)), "Force Quit"),
    key(ROW, "x", Does::Signals, "Send a signal"),
    key(ROW, "p", Does::Rest, "Suspend, or resume"),
    key(ROW, "b", Does::Behind, "Run in the background, or normally again"),
    key(ROW, "n", Does::Priorities, "Lower its priority"),
    key(ROW, "f", Does::Free, "Listening: free the port"),
    key(LIST, "t", Does::Tree, "Tree or flat"),
    key(LIST, "G", Does::Group, "Group by checkout, tab, agent, app, user or none"),
    key(LIST, "[", Does::Narrower, "Narrower: all tabs, the checkout, the tab"),
    key(LIST, "]", Does::Wider, "Wider, back to the whole computer"),
    key(LIST, "F", Does::Follow, "Follow the selection as it moves"),
    key(LIST, "Z", Does::Pause, "Pause updates"),
    key(LIST, "u", Does::Everyone, "Yours only, or everyone’s"),
    key(
        LIST,
        "c",
        Does::Connections,
        "Listening: your established connections too, paired end to end",
    ),
    key(LIST, "P", Does::Sort(Column::Cpu), "Sort by CPU"),
    key(LIST, "M", Does::Sort(Column::Memory), "Sort by memory"),
    key(LIST, "T", Does::Sort(Column::Time), "Sort by CPU time"),
    key(LIST, "N", Does::Sort(Column::Pid), "Sort by PID"),
    key(LIST, "I", Does::Invert, "Invert the sort"),
];

/// The keys that are every list's, for the sheet.
const OF_THE_LIST: [(&str, &str); 4] = [
    ("← →", "Fold or unfold the row"),
    ("⇧↑ ⇧↓", "Choose more of them"),
    ("m", "What can be done with it (⇧F10 too)"),
    ("↑ ↓", "To another row"),
];

/// What every list's keys do to a row here.
const OF_THE_ROW: [(&str, &str); 3] = [
    ("↩", "Its detail"),
    ("Space", "The detail beside the list, or not"),
    ("Esc", "Close the detail"),
];

const NOTE: &str = "t, F, Z, u and the sorts P M T N I are htop’s letters, kept on purpose: the one \
                    place a page’s letters differ from Docker’s and Kubernetes’, since they are the \
                    keys people here already know.";

pub(crate) const NOTHING_CHOSEN: &str = "Select a row first";
pub(crate) const SEVERAL_CHOSEN: &str = "Select one row: it acts on one";
pub(crate) const ONE_ROW: &str = "Select one row: it acts on one — k, K and p act on several";
pub(crate) const NO_PROCESS_OF_YOURS: &str =
    "Not for this row: it names no process of yours to act on";
pub(crate) const NO_PROCESS: &str = "It is no process of its own";
pub(crate) const NO_TAB: &str = "It runs in no tab";

/// `every 2 s`.
pub(crate) fn seconds(time: Duration) -> String {
    format!("{} s", time.as_secs())
}

/// To a tab in whichever window it is; `false` where it is in none any more. No
/// window may be at work meanwhile.
pub(crate) fn to_tab(tab: TabId, cx: &mut App) -> bool {
    let found = overterm_window::windows(cx).into_iter().find_map(|it| {
        let it = it.read(cx).ok()?;
        it.tabs().iter().map(|it| it.id).find(|it| it.number() == tab.0)
    });
    if let Some(tab) = found {
        go_to_tab(tab, cx);
    }
    found.is_some()
}

impl ActivityPage {
    pub(crate) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focus.is_focused(window) {
            return;
        }
        let is_escape = event.keystroke.key == "escape" && !event.keystroke.modifiers.modified();
        if self.shows_keys && (is_escape || typed(event) == Some("?")) {
            self.shows_keys = false;
            cx.stop_propagation();
            return cx.notify();
        }
        let has_detail = self.closer.is_some() || self.chosen_ended().is_some();
        if is_escape && self.shows_detail && has_detail {
            self.show_detail(false, cx);
            return cx.stop_propagation();
        }
        let key = &event.keystroke;
        let is_away = matches!(key.key.as_str(), "backspace" | "delete");
        let sign = if is_away && !key.modifiers.modified() { Some("k") } else { typed(event) };
        let own = sign.and_then(|sign| KEYS.iter().find(|it| it.sign == sign));
        if let Some(own) = own {
            self.said = None;
            self.does(own.does, window, cx);
            cx.stop_propagation();
            cx.notify();
        } else if resource_list::key(self, event, window, cx) {
            cx.notify();
        }
    }

    fn open_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (hint, theme) = ("a section, then a filter — / the filter alone", self.theme);
        let bar = cx.new(|cx| Bar::new(&PLACES, hint, &theme, cx));
        window.focus(&gpui::Focusable::focus_handle(&bar, cx), cx);
        let hearing = here::subscribe(&bar, window, cx, |this, bar, event, window, cx| {
            match event {
                BarEvent::Field(event) => {
                    let field = bar.read(cx).field().clone();
                    let _ = this.window.update(cx, |it, cx| it.field_said(&field, event, cx));
                    return;
                }
                BarEvent::Asked(command) => {
                    if let Some(section) = command.section {
                        this.go(section, cx);
                    }
                    if let Some(filter) = &command.filter {
                        this.set_filter(filter, cx);
                    }
                }
                BarEvent::Closed => {}
            }
            this.bar = None;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        self.bar = Some((bar, hearing));
    }

    pub(crate) fn does(&mut self, does: Does, window: &mut Window, cx: &mut Context<Self>) {
        let section = self.section;
        match does {
            Does::Show(section) => self.go(section, cx),
            Does::GoTo => self.go_to(cx),
            Does::Open => self.open_url(cx),
            Does::Files => self.turn_files(cx),
            Does::Act(wish) => self.wish(wish, window, cx),
            Does::Rest | Does::Behind => {
                let is_rest = does == Does::Rest;
                let shown = self.single().and_then(|id| self.subject(id));
                let verb = match shown {
                    Some(it) if is_rest => rests(&it).0,
                    Some(it) => runs_behind(&it).0,
                    None if is_rest => Verb::Suspend,
                    None => Verb::Background,
                };
                self.wish(Wish::Verb(verb), window, cx);
            }
            Does::Signals => self.choose_of("x", window, cx),
            Does::Priorities => self.choose_of("n", window, cx),
            Does::Free if section != Section::Listening => {
                self.refuse("f frees a port: select it in Listening (2)", cx);
            }
            Does::Free => self.free_chosen(window, cx),
            Does::Filter => {
                window.focus(&gpui::Focusable::focus_handle(&self.filter, cx), cx);
                self.filter.update(cx, |field, cx| field.select_all(cx));
            }
            Does::Command => self.open_bar(window, cx),
            Does::Keys => self.shows_keys = true,
            Does::Tree | Does::Group if section != Section::Processes => {
                let sign = if does == Does::Tree { "t" } else { "G" };
                let listed = match section {
                    Section::Listening => "Listening lists ports",
                    _ => "Left Behind is grouped by checkout",
                };
                self.refuse(format!("{sign} arranges Processes (1): {listed}"), cx);
            }
            Does::Tree => {
                self.is_tree = !self.is_tree;
                self.ask(cx);
            }
            Does::Group => {
                let all = Grouping::ALL;
                let at = all.iter().position(|it| *it == self.grouping).unwrap_or_default();
                self.set_grouping(all[(at + 1) % all.len()], cx);
            }
            Does::Narrower => self.step_scope(false, cx),
            Does::Wider => self.step_scope(true, cx),
            Does::Follow => {
                self.follows = !self.follows;
                let chosen = self.part().listing.chosen.single().cloned();
                let at = chosen.and_then(|it| self.made()?.places.get(&it).copied());
                if let Some(at) = at.filter(|_| self.follows) {
                    self.part().listing.show(at);
                }
            }
            Does::Pause => self.pause(cx),
            Does::Everyone => self.set_everyone(!self.everyone, cx),
            Does::Connections if section != Section::Listening => {
                self.refuse("c shows connections in Listening (2)", cx);
            }
            Does::Connections => {
                self.connections = !self.connections;
                self.ask(cx);
            }
            Does::Sort(_) | Does::Invert if section == Section::Listening => {
                self.refuse("Listening sorts by its column headers: P M T N I sort processes", cx);
            }
            Does::Sort(column) => {
                let is_descending = column != Column::Pid;
                let sort = Sort { column: Col::Process(column), is_descending };
                self.part_mut().listing.sort = Some(sort);
                self.ask(cx);
            }
            Does::Invert => match &mut self.part_mut().listing.sort {
                Some(sort) => {
                    sort.is_descending = !sort.is_descending;
                    self.ask(cx);
                }
                None => self.refuse("No sort to invert: pick one with P, M, T or N", cx),
            },
        }
    }

    /// To the tab that the chosen process runs in; from a port to its process.
    pub(crate) fn go_to(&mut self, cx: &mut Context<Self>) {
        if self.part().listing.chosen.len() > 1 {
            return self.refuse(SEVERAL_CHOSEN, cx);
        }
        let chosen = self.chosen();
        let Some(id) = chosen.first().copied() else {
            let is_none = self.part().listing.chosen.is_empty();
            let why = if is_none { NOTHING_CHOSEN } else { NO_PROCESS };
            return self.refuse(why, cx);
        };
        if self.section == Section::Listening {
            return self.reveal(id, cx);
        }
        self.go_to_tab_of(id, cx);
    }

    /// The tab of the process that is looked at closely.
    pub(crate) fn go_to_its_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.closer.as_ref().and_then(Closer::id) {
            self.go_to_tab_of(id, cx);
        }
    }

    fn turn_files(&mut self, cx: &mut Context<Self>) {
        let process = self.closer.as_ref().and_then(|it| it.process.as_ref());
        let is_own = process.map(|it| it.row.is_own);
        match is_own {
            _ if self.part().listing.chosen.is_empty() => self.refuse(NOTHING_CHOSEN, cx),
            None if self.part().listing.chosen.len() > 1 => self.refuse(SEVERAL_CHOSEN, cx),
            None => self.refuse(NO_PROCESS, cx),
            Some(false) => self.refuse("Another user’s: its open files aren’t read", cx),
            Some(true) if self.files.is_some() && self.shows_detail => self.files = None,
            Some(true) => self.show_files(cx),
        }
    }

    fn go_to_tab_of(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(tab) = self.row(id).and_then(|it| it.shown_tab()) else {
            return self.refuse(NO_TAB, cx);
        };
        self.go_to_this_tab(tab, cx);
    }

    pub(crate) fn go_to_this_tab(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        // It may be in another window, and this one can't be read while it is at
        // work.
        cx.defer(move |cx| {
            if !to_tab(tab, cx) {
                drop(page.update(cx, |it, cx| it.refuse("Its tab is closed", cx)));
            }
        });
    }

    /// The one process that is chosen.
    fn single(&self) -> Option<Id> {
        let chosen = self.chosen();
        (self.part().listing.chosen.len() == 1).then(|| chosen.first().copied())?
    }

    fn subject(&self, id: Id) -> Option<Subject> {
        let Census { snapshot, owners, context, known, .. } = &**self.census()?;
        Subject::read(id, snapshot, owners, context, known)
    }

    /// The menu behind that key, below the row. One in which nothing can be
    /// chosen says why instead.
    fn choose_of(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.single() else {
            let why = match self.part().listing.chosen.len() {
                0 => NOTHING_CHOSEN,
                1 => NO_PROCESS_OF_YOURS,
                _ => ONE_ROW,
            };
            return self.refuse(why, cx);
        };
        let offers = self.offers(id).into_iter().find(|it| it.key == Some(key));
        let Some(Offer { does: verbs::Does::More(all), .. }) = offers else {
            return self.refuse("It has ended", cx);
        };
        if let Some(why) = all.first().and_then(|it| it.why.clone())
            && all.iter().all(|it| it.why.is_some())
        {
            return self.refuse(why, cx);
        }
        let Some(at) = resource_list::below_lead(self) else { return };
        let entries = self.entries(id, &all, cx);
        self.with_window(window, cx, move |it, window, cx| it.open_menu(entries, at, window, cx));
    }

    fn free_chosen(&mut self, window: &Window, cx: &mut Context<Self>) {
        let chosen = &self.part().listing.chosen;
        let port = chosen.single().and_then(|it| self.port(it)).cloned();
        match port {
            Some(port) => self.free(port, window, cx),
            None if chosen.is_empty() => self.refuse(NOTHING_CHOSEN, cx),
            None if chosen.len() > 1 => self.refuse(SEVERAL_CHOSEN, cx),
            None => self.refuse("Select a port: a heading is none", cx),
        }
    }

    /// The chosen rows as text, a line each.
    pub(crate) fn copy(&mut self, _: &edit::Copy, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.text_of_chosen();
        if !text.is_empty() {
            let _ = self.window.update(cx, |it, cx| it.copy(text, cx));
        }
    }

    /// Every key, over the page until one is pressed.
    pub(crate) fn sheet(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme;
        let line = |sign: &str, title: &str| {
            let sign = div()
                .flex_none()
                .w(px(56.0))
                .font(font(overterm_fonts::TEXT))
                .text_color(theme.text)
                .child(sign.to_owned());
            let title = div().flex_1().min_w_0().text_color(theme.text2).child(title.to_owned());
            div().flex().gap(px(8.0)).text_size(px(11.0)).child(sign).child(title)
        };
        let heading = |title: &str| {
            div()
                .pt(px(8.0))
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text3)
                .child(title.to_uppercase())
        };
        let column = || div().flex_1().min_w_0().flex().flex_col().gap(px(4.0));
        let groups = |all: &[&str]| {
            all.iter()
                .flat_map(|group| {
                    let keys = KEYS.iter().filter(|it| it.group == *group);
                    let more = match *group {
                        LIST => &OF_THE_LIST[..],
                        ROW => &OF_THE_ROW,
                        _ => &[],
                    };
                    let keys = keys.map(|it| line(it.sign, it.title));
                    let more = more.iter().map(|(sign, title)| line(sign, title));
                    std::iter::once(heading(group)).chain(keys).chain(more).collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        let words = WORDS.iter().map(|it| {
            let name = div()
                .flex_none()
                .w(px(72.0))
                .font(font(overterm_fonts::TEXT))
                .text_color(theme.text)
                .child(format!("{}:", it.names[0]));
            let says = div().flex_1().min_w_0().text_color(theme.text2).child(it.line());
            div().flex().gap(px(8.0)).text_size(px(11.0)).child(name).child(says)
        });
        let close = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.shows_keys = false;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        let title = div()
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Keys on the Activity page"),
            )
            .child(button("close", Icon::CLOSE, px(22.0), "Close  Esc", &theme).on_click(close));
        let body = div()
            .flex()
            .gap(px(24.0))
            .child(column().children(groups(&[SECTIONS, NAVIGATION, ROW, LIST])))
            .child(column().child(heading("Words of the filter")).children(words));
        let card = div()
            .id("keys")
            .role(Role::Dialog)
            .aria_label("Keys on the Activity page")
            .occlude()
            .w(px(860.0))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .rounded(px(10.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .child(title)
            .child(body)
            .child(div().pt(px(8.0)).text_size(px(11.0)).text_color(theme.text3).child(NOTE));
        let away = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.shows_keys = false;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        div()
            .id("behind the keys")
            .absolute()
            .inset_0()
            .occlude()
            .p(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.win.opacity(0.5))
            .on_click(away)
            .child(card.on_click(|_, _, cx| cx.stop_propagation()))
    }
}
