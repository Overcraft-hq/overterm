//! The chosen row beside the list: what it is, where it belongs and why, what
//! is above and under it, its ports, what it has open and what it uses.

use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, FontWeight, Hsla, SharedString, Stateful, div,
    font, prelude::*, px,
};
use overterm_activity::detail::{Detail, Relative};
use overterm_activity::open::{Kind, Listing};
use overterm_activity::owner::Certainty;
use overterm_activity::ports::{PortKind, PortRow};
use overterm_activity::process::{Id, Os};
use overterm_activity::text::count;
use overterm_chart::Chart;
use overterm_chart_view::ChartView;
use overterm_window::{Icon, button, icon, tip};

use crate::closer::{HERE, Named};
use crate::page::ActivityPage;
use crate::rows::free_title;
use crate::verbs::Does;

const INDENT: f32 = 10.0;
/// More open files than these are a wall; the row above says how many.
const FILES: usize = 200;

/// The open files of the chosen process.
pub(crate) enum Files {
    Reading,
    /// It ended, or they may not be read.
    Gone,
    Read(Listing),
}

/// Where a process belongs, in words.
pub(crate) fn whereabouts(detail: &Detail) -> String {
    let row = &detail.row;
    let Some(title) = &row.title else {
        return match (row.place.is_empty(), row.is_own) {
            (false, _) => row.place.clone(),
            (true, true) => "Yours, outside every tab".to_owned(),
            (true, false) => row.user.to_string(),
        };
    };
    let mut words = vec![format!("in “{}”", title.as_str())];
    words.extend(row.pane.map(|it| format!("pane {it}")));
    words.extend(row.checkout.as_deref().map(str::to_owned));
    if !row.is_agent() {
        let agent = row.owner.as_ref().and_then(|it| it.agent);
        words.extend(agent.map(|(_, it)| format!("started by {}", it.name())));
    }
    words.join(" · ")
}

/// Whose a port is, where no process of it can be shown.
pub(crate) fn unknown_holder(port: &PortRow, os: Os) -> String {
    if let Some(note) = &port.note {
        return note.clone();
    }
    let whose = match &port.user {
        Some(user) => format!("{user}’s"),
        None => "Another user’s".to_owned(),
    };
    match os {
        Os::Linux => format!("{whose}: the system doesn’t say which process has it"),
        _ => format!("{whose}: which process has it isn’t known"),
    }
}

impl ActivityPage {
    pub(crate) fn beside(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let closer = self.closer.as_ref().filter(|_| self.shows_detail);
        let ended = self.chosen_ended().filter(|_| self.shows_detail);
        let blocks: Vec<AnyElement> = match (closer, ended) {
            (Some(it), _) => {
                let port = it.port.as_ref();
                let of_port = port.map(|port| self.port_block(port, it.process.is_none(), cx));
                let process = it.process.as_ref().map(|it| self.process_blocks(it, port, cx));
                let of_port = of_port.map(IntoElement::into_any_element);
                of_port.into_iter().chain(process.into_iter().flatten()).collect()
            }
            (None, Some(ended)) => self.ended_blocks(ended, cx),
            (None, None) => return None,
        };
        let close = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.show_detail(false, cx);
            window.focus(&this.focus, cx);
        });
        let shut = button("close the detail", Icon::CLOSE, px(20.0), "Close  Esc", &self.theme);
        Some(
            div()
                .relative()
                .size_full()
                .bg(self.theme.card)
                .child(
                    div()
                        .id("detail")
                        .role(Role::Group)
                        .aria_label("Detail")
                        .size_full()
                        .overflow_y_scroll()
                        .p(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .children(blocks),
                )
                .child(div().absolute().top(px(8.0)).right(px(8.0)).child(shut.on_click(close)))
                .into_any_element(),
        )
    }

    pub(crate) fn block(&self, title: &str) -> Div {
        let title = div()
            .text_size(px(10.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.theme.text3)
            .child(title.to_uppercase());
        div().flex().flex_none().flex_col().gap(px(5.0)).text_size(px(11.0)).child(title)
    }

    pub(crate) fn quiet(&self, words: impl Into<SharedString>) -> Div {
        div().text_color(self.theme.text3).child(words.into())
    }

    /// What it is called and a line below.
    pub(crate) fn title(&self, title: String, below: String) -> Div {
        let title = div()
            .pr(px(24.0))
            .truncate()
            .text_size(px(15.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title);
        let below = self.quiet(below).text_size(px(11.0));
        div().flex().flex_none().flex_col().gap(px(3.0)).child(title).child(below)
    }

    fn line(&self, name: &'static str, value: String, color: Hsla) -> Div {
        let value = div().min_w_0().truncate().child(value);
        let value = div().flex_1().min_w_0().flex().justify_end().text_color(color).child(value);
        div().flex().gap(px(8.0)).child(self.quiet(name).flex_none()).child(value)
    }

    /// A small button with words on it.
    pub(crate) fn press(
        &self,
        id: impl Into<gpui::ElementId>,
        words: impl Into<SharedString>,
    ) -> Stateful<Div> {
        let (words, theme) = (words.into(), &self.theme);
        let hovered = theme.row_hovered;
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(words.clone())
            .flex_none()
            .h(px(20.0))
            .px(px(8.0))
            .flex()
            .items_center()
            .rounded(px(5.0))
            .border_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .text_color(theme.text2)
            .hover(move |style| style.bg(hovered))
            .child(words)
    }

    // A port.

    fn said_port(&self, port: &PortRow, cx: &Context<Self>) -> String {
        match port.kind {
            PortKind::Unix => self.short(&port.address, cx),
            _ => format!(":{} {}", port.port, port.said_protocol()),
        }
    }

    /// `~/work` for what is in the person's folder.
    fn short(&self, path: &str, cx: &Context<Self>) -> String {
        let short = self.window.read_with(cx, |it, _| it.tilde(path.as_ref()));
        short.unwrap_or_else(|_| path.to_owned())
    }

    fn port_block(&self, port: &PortRow, is_alone: bool, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let shade = if port.is_exposed() { theme.orange_text } else { theme.text2 };
        let or_dash = |words: &str| {
            let words = if words.is_empty() { overterm_activity::column::MISSING } else { words };
            words.to_owned()
        };
        let mut lines = vec![self.line("Reachable from", port.said_reach(), shade)];
        if port.kind != PortKind::Unix {
            let address = format!("{} {}", port.address, port.said_families());
            lines.push(self.line("Address", address.trim().to_owned(), theme.text2));
        }
        lines.push(self.line("Whose", or_dash(&port.owner_text), theme.text2));
        if let Some(target) = &port.target {
            lines.push(self.line("Leads to", target.clone(), theme.text2));
        }
        if port.kind == PortKind::Listener && !is_alone {
            let clients = count(port.clients, "connection of yours", "connections of yours");
            lines.push(self.line("Clients", clients, theme.text2));
        }
        if let Some((waiting, room)) = port.backlog {
            let shade = if port.is_full() { theme.orange_text } else { theme.text2 };
            lines.push(self.line("Waiting", format!("{waiting} of {room}"), shade));
        }
        if !port.sharing.is_empty() {
            let pids: Vec<_> = port.sharing.iter().map(|it| it.pid.to_string()).collect();
            lines.push(self.line("Shared with pid", pids.join(", "), theme.text2));
        }
        let note = port.note.clone().filter(|_| !is_alone).map(|note| {
            let shade = if port.collisions.is_empty() { theme.text3 } else { theme.orange_text };
            div().text_color(shade).child(note)
        });
        let who = is_alone.then(|| self.quiet(unknown_holder(port, Os::HERE)));
        let free = (port.kind == PortKind::Listener).then(|| {
            let held = port.clone();
            let free = cx.listener(move |this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.free(held.clone(), window, cx);
            });
            let title = free_title(port);
            self.press("free the port", title.clone())
                .tooltip(tip(format!("{title}  f"), theme))
                .on_click(free)
        });
        let url = port.url.clone().map(|url| {
            let open = cx.listener(|this, _: &ClickEvent, _, cx| this.open_url(false, cx));
            let open = self.press("open the port", "Open").on_click(open);
            let help = format!("{url} in the browser  o");
            open.tooltip(tip(help, theme))
        });
        let does = div().flex().flex_wrap().gap(px(6.0)).children(free).children(url);
        self.block("Port")
            .child(self.title(self.said_port(port, cx), port.process.clone()))
            .children(lines)
            .children(note)
            .children(who)
            .child(does)
    }

    // A process.

    /// `port` is what is said of already, above.
    fn process_blocks(
        &self,
        detail: &Detail,
        port: Option<&PortRow>,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let row = &detail.row;
        let is_new = |it: &&PortRow| port.is_none_or(|port| port.id != it.id);
        let ports: Vec<_> = detail.listeners.iter().filter(is_new).collect();
        let mut all = vec![
            self.title(row.name().to_owned(), detail.subtitle())
                .child(self.verb_buttons(row.id(), cx))
                .into_any_element(),
            self.command(detail, cx).into_any_element(),
            self.belongs(detail, cx).into_any_element(),
            self.kin(detail, cx).into_any_element(),
        ];
        if !ports.is_empty() || detail.connections > 0 {
            all.push(self.listens(&ports, detail.connections, cx).into_any_element());
        }
        if row.is_own {
            all.push(self.open_files(detail, cx).into_any_element());
        }
        all.push(self.uses(detail).into_any_element());
        all
    }

    /// What is done to it most, and behind the last button the rest.
    fn verb_buttons(&self, id: Id, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let offers = self.closer.as_ref().map(|it| it.offers.clone()).unwrap_or_default();
        let buttons = offers.iter().filter(|it| it.is_button).enumerate().map(|(at, offer)| {
            let key = offer.key.map(|it| format!("  {it}")).unwrap_or_default();
            let help = match &offer.why {
                Some(why) => why.clone(),
                None => format!("{}{key}", offer.title),
            };
            let button = self.press(("verb", at), offer.title.clone()).tooltip(tip(help, theme));
            match offer.does {
                Does::Wish(wish) if offer.why.is_none() => {
                    button.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        this.act(wish, id, window, cx);
                    }))
                }
                _ => button.text_color(theme.text3).opacity(0.6),
            }
        });
        let more = (!offers.is_empty()).then(|| {
            let all = offers.clone();
            let open = cx.listener(move |this, event: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                let (entries, at) = (this.entries(id, &all, cx), event.position());
                this.with_window(window, cx, move |it, window, cx| {
                    it.open_menu(entries, at, window, cx);
                });
            });
            self.press("more verbs", "More…")
                .tooltip(tip("Everything that can be done to it  m", theme))
                .on_click(open)
        });
        div().pt(px(4.0)).flex().flex_wrap().gap(px(6.0)).children(buttons).children(more)
    }

    fn command(&self, detail: &Detail, cx: &Context<Self>) -> Div {
        let (row, theme) = (&detail.row, &self.theme);
        let missing =
            if row.is_own { "Not read yet" } else { "Another user’s: it isn’t readable" };
        let command = match row.command() {
            Some(command) => div()
                .font(font(overterm_fonts::TEXT))
                .text_color(theme.text)
                .child(command.to_owned()),
            None => self.quiet(missing),
        };
        let path = row.path().map(|path| {
            let path = self.short(path, cx);
            self.quiet(path.clone()).id("path").truncate().tooltip(tip(path, theme))
        });
        let folder = match detail.folder() {
            Ok(path) => self.short(path, cx),
            Err(why) => why.to_owned(),
        };
        let folder = row.is_own.then(|| {
            div()
                .id("folder")
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(icon(Icon::FOLDER, px(12.0), theme.text3))
                .child(self.quiet(folder).min_w_0().truncate())
                .tooltip(tip("The folder it works in", theme))
        });
        self.block("Command").child(command).children(path).children(folder)
    }

    fn belongs(&self, detail: &Detail, cx: &Context<Self>) -> Div {
        let row = &detail.row;
        let place = whereabouts(detail);
        let owner = row.owner.as_ref();
        let reason = owner.and_then(|it| it.reason.as_deref()).filter(|it| !place.starts_with(it));
        let is_probable = owner.is_some_and(|it| it.certainty == Certainty::Probably);
        let guess = is_probable.then_some("probably: from its lineage or folder, not a tag");
        let go = row.shown_tab().filter(|_| !row.is_ended).map(|_| {
            let go = cx.listener(|this, _: &ClickEvent, _, cx| this.go_to_its_tab(cx));
            let go = self.press("go to its tab", "Go to Its Tab").on_click(go);
            div().flex().child(go.tooltip(tip("Go to its tab  g", &self.theme)))
        });
        self.block("Where and why")
            .child(div().text_size(px(12.0)).text_color(self.theme.text2).child(place))
            .children(reason.map(|it| self.quiet(it.to_owned())))
            .children(guess.map(|it| self.quiet(it)))
            .children(go)
    }

    /// What it runs under and what runs under it: a press leads there.
    fn kin(&self, detail: &Detail, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let line = |name: &str, id: Id, color: Hsla| {
            let pid = self.quiet(id.pid.to_string()).flex_none().font(font(overterm_fonts::TEXT));
            let name = div().min_w_0().truncate().text_color(color).child(name.to_owned());
            div().flex().gap(px(6.0)).child(name).child(pid)
        };
        let indent = |depth: usize| px(depth.min(10) as f32 * INDENT);
        let relative = |it: &Relative, depth: usize, color: Hsla, whose: &str| {
            let id = it.id;
            let says = format!("Show “{}” (pid {}), {whose}, in Processes", it.name, id.pid);
            div()
                .id(SharedString::from(format!("kin {}.{}", id.pid, id.start)))
                .role(Role::Button)
                .aria_label(says.clone())
                .pl(indent(depth))
                .py(px(1.0))
                .rounded(px(4.0))
                .hover(move |style| style.bg(theme.row_hovered))
                .child(line(&it.name, id, color))
                .tooltip(tip(says, &theme))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.reveal(id, cx);
                }))
        };
        let depth = detail.ancestors.len();
        let above = detail.ancestors.iter().rev().enumerate();
        let above = above.map(|(at, it)| relative(it, at, theme.text3, "an ancestor"));
        let below = detail.children.iter();
        let below = below.map(|it| relative(it, depth + 1, theme.text2, "a child"));
        let own = line(detail.row.name(), detail.row.id(), theme.text);
        let own = own.pl(indent(depth)).py(px(1.0)).font_weight(FontWeight::SEMIBOLD);
        let more = detail.more_children;
        let more = (more > 0).then(|| self.quiet(format!("+{more} more")).pl(indent(depth + 1)));
        self.block("Tree").gap(px(1.0)).children(above).child(own).children(below).children(more)
    }

    fn listens(&self, ports: &[&PortRow], connections: usize, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let ports = ports.iter().enumerate().map(|(at, port)| {
            let shade = if port.is_exposed() { theme.orange_text } else { theme.text3 };
            let name = div()
                .flex_none()
                .font(font(overterm_fonts::TEXT))
                .text_color(theme.text)
                .child(self.said_port(port, cx));
            let reach = div().flex_1().min_w_0().truncate().text_color(shade);
            let open = port.url.clone().map(|url| {
                let help = format!("{url} in the browser");
                let (hands, tab) = (self.reads.hands.clone(), port.tab);
                let open = move |_: &ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
                    hands.open(&url, tab, cx);
                };
                self.press(("open", at), "Open").tooltip(tip(help, theme)).on_click(open)
            });
            let line = div().flex().items_center().gap(px(8.0)).child(name);
            line.child(reach.child(port.said_reach())).children(open)
        });
        let connections =
            (connections > 0).then(|| self.quiet(count(connections, "connection", "connections")));
        self.block("Listening").children(ports).children(connections)
    }

    fn open_files(&self, detail: &Detail, cx: &Context<Self>) -> Div {
        let (block, theme) = (self.block("Files"), &self.theme);
        let listing = match &self.files {
            None => {
                let show = cx.listener(|this, _: &ClickEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.show_files(cx);
                });
                let button = self.press("show its files", "Show Open Files and Sockets");
                let button = button.tooltip(tip("Read once, now  l", theme)).on_click(show);
                return block.child(div().flex().child(button));
            }
            Some(Files::Reading) => return block.child(self.quiet("Reading…")),
            Some(Files::Gone) => {
                let why = if detail.row.is_ended { "It has ended" } else { "They can’t be read" };
                return block.child(self.quiet(why));
            }
            Some(Files::Read(listing)) => listing,
        };
        let of = |kind| listing.entries.iter().filter(|it| it.kind == kind).count();
        let (files, sockets) = (of(Kind::File), of(Kind::Socket));
        let files = count(files, "file", "files");
        let said =
            format!("{} open: {files}, {}", listing.total, count(sockets, "socket", "sockets"));
        let entries = listing.entries.iter().take(FILES).enumerate().map(|(at, entry)| {
            let is_file = entry.kind == Kind::File;
            let words = if is_file { self.short(&entry.text, cx) } else { entry.text.clone() };
            let number = self.quiet(entry.number.to_string()).flex_none().w(px(28.0));
            let shade = if is_file { theme.text2 } else { theme.text3 };
            div()
                .id(("file", at))
                .flex()
                .gap(px(6.0))
                .child(number.text_right().font(font(overterm_fonts::TEXT)))
                .child(div().flex_1().min_w_0().truncate().text_color(shade).child(words))
                .tooltip(tip(entry.text.clone(), theme))
        });
        let more = listing.entries.len().saturating_sub(FILES);
        let more = (more > 0).then(|| self.quiet(format!("+{more} more")));
        let cut = listing.cut.clone();
        let cut = cut.map(|it| div().text_color(theme.orange_text).child(format!("Not all: {it}")));
        block.child(self.quiet(said)).children(entries).children(more).children(cut)
    }

    fn uses(&self, detail: &Detail) -> Div {
        let theme = &self.theme;
        let usage = detail.usage().into_iter();
        let usage = usage.map(|(name, value)| self.line(name, value, theme.text2));
        let hour = detail.history.as_ref().and_then(|it| it.said_hour());
        let hour = hour.map(|it| self.quiet(it));
        let has_none = detail.history.is_some() && self.charts.is_empty();
        let none = "No history yet: it is read while the page or its tab shows";
        let under = (!self.under.is_empty()).then(|| {
            let title = self.quiet("With everything under it");
            title.pt(px(4.0)).font_weight(FontWeight::SEMIBOLD)
        });
        self.block("Usage")
            .children(usage)
            .children(hour)
            .children(has_none.then(|| self.quiet(none)))
            .children(self.charts.iter().map(|it| self.chart(it)))
            .children(under)
            .children(self.under.iter().map(|it| self.chart(it)))
    }

    /// Its name and what it is now, over the picture.
    pub(crate) fn chart(&self, drawn: &Drawn) -> Div {
        let chart = &drawn.chart;
        let now = chart.series.iter().filter_map(|it| Some(chart.unit.say(it.last()?)));
        let now = now.collect::<Vec<_>>().join(" · ");
        let high = if drawn.id.ends_with(".cpu") { 100.0 } else { 78.0 };
        let title = div()
            .flex()
            .child(self.quiet(chart.title.clone()).flex_1())
            .child(div().text_color(self.theme.text2).child(now));
        let picture = div().h(px(high)).w_full().child(drawn.view.clone());
        div().flex().flex_none().flex_col().gap(px(3.0)).pt(px(4.0)).child(title).child(picture)
    }

    /// One of the computer's in the page's side: a line alone.
    pub(crate) fn small_chart(&self, drawn: &Drawn) -> Div {
        div().h(px(30.0)).w_full().flex_none().child(drawn.view.clone())
    }

    /// The charts that are drawn are now these. One that was there stays, with
    /// what the person did to it.
    pub(crate) fn drawn(
        &self,
        before: Vec<Drawn>,
        next: &[Named],
        is_bare: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Drawn> {
        let mut before = before;
        let of = |named: &Named| {
            let (id, chart) = (named.id.clone(), named.chart.clone());
            if let Some(at) = before.iter().position(|it| it.id == id) {
                let drawn = before.swap_remove(at);
                drawn.view.update(cx, |it, cx| it.set_chart(chart.clone(), cx));
                return Drawn { chart, ..drawn };
            }
            let (pointer, theme) = (self.pointer.clone(), self.theme);
            let view = cx.new(|cx| {
                let view = ChartView::new(chart.clone(), pointer, HERE, &theme, cx);
                if is_bare { view.bare() } else { view }
            });
            Drawn { id, chart, view }
        };
        next.iter().map(of).collect()
    }
}

/// A chart on the page.
pub(crate) struct Drawn {
    id: String,
    chart: Arc<Chart>,
    pub view: Entity<ChartView>,
}
