//! What is told of a tab, drawn.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::accesskit::Role;
use gpui::{
    App, ClickEvent, ClipboardItem, Context, Div, Entity, FontWeight, Hsla, Pixels, Render,
    SharedString, Stateful, Subscription, Task, Window, div, prelude::*, px,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_activity::agent::Agent;
use overterm_activity::column::MISSING;
use overterm_activity::context::TabId;
use overterm_activity::ports::Listening;
use overterm_activity::process::Id;
use overterm_activity::row::Calendar;
use overterm_activity::sampler::Want;
use overterm_activity::snapshot::{Demand, Level, Snapshot};
use overterm_activity::sockets::Protocol;
use overterm_activity::tab::{Line, PaneRuns, TabRuns};
use overterm_activity::text::size;
use overterm_usage::notices::Budget;
use overterm_usage::prices::short_name;
use overterm_usage::tokens;
use overterm_window::{ChromeTheme, Icon, icon, tip};

use crate::readings::Readings;
use crate::sessions::{Logs, Question, Session, Used};

/// How often its tab is read, and the logs of the agents in it.
const EVERY: Duration = Duration::from_secs(1);
const LOGS_EVERY: Duration = Duration::from_secs(3);
const WIDE: Pixels = px(480.0);
const ROW: Pixels = px(20.0);
/// The most rows at once; then they scroll.
const ROWS: f32 = 12.0;
const CPU: Pixels = px(60.0);
const MEMORY: Pixels = px(80.0);

/// What the window knows of the tab.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub title: SharedString,
    /// Where it is, as it is written for a person.
    pub folder: Option<SharedString>,
    pub branch: Option<SharedString>,
    /// The ports that its worktree has as its own, and what they are there for.
    pub ports: Option<SharedString>,
    /// Whether it is in a checkout, whose space can be shown.
    pub has_disk: bool,
    /// Its panes by the names their programs carry, and what each is called.
    pub panes: Vec<(Arc<str>, SharedString)>,
    /// The port forwards that were begun from it, a line each.
    pub forwards: Vec<SharedString>,
    /// The person's own folder, called `~` in a command line.
    pub home: Option<SharedString>,
    pub theme: Option<ChromeTheme>,
    /// What one conversation is to cost at most, if the person said so.
    pub budget: Budget,
}

/// What of a tab is looked at more closely elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// All that runs in it.
    Tab,
    Process(Id),
    Port(u16, Protocol),
    /// The same, to be let go of. It is asked about first.
    Free(u16, Protocol),
    /// What takes space in its checkout.
    Disk,
}

type Shows = Rc<dyn Fn(Shown, &mut Window, &mut App)>;

pub struct TabInfo {
    tab: TabId,
    readings: Entity<Readings>,
    /// Asked at each drawing: the tab goes on while this is open.
    seen: Rc<dyn Fn(&App) -> Seen>,
    /// `None` until its tab was read.
    runs: Option<TabRuns>,
    /// The reading they are of.
    snapshot: Option<Arc<Snapshot>>,
    focus: HashSet<Id>,
    /// While this is there its tab is read.
    want: Want,
    logs: Logs,
    /// What its agents have used. `None` until that was read.
    sessions: Option<Vec<Session>>,
    /// Whose logs were read last, and when that began.
    asked: Option<(Question, Instant)>,
    reading: Option<Task<()>>,
    /// It is gone: a long log needn't be read to its end.
    is_gone: Arc<AtomicBool>,
    /// Where there is more of it to see.
    shows: Option<Shows>,
    _observing: Subscription,
}

impl TabInfo {
    pub fn new(
        tab: TabId,
        readings: &Entity<Readings>,
        logs: Logs,
        seen: impl Fn(&App) -> Seen + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let want = readings.read(cx).sampler().want(demand(tab, HashSet::new()), EVERY);
        Self {
            tab,
            readings: readings.clone(),
            seen: Rc::new(seen),
            runs: None,
            snapshot: None,
            focus: HashSet::new(),
            want,
            logs,
            sessions: None,
            asked: None,
            reading: None,
            is_gone: Arc::default(),
            shows: None,
            _observing: cx.observe(readings, |this, _, cx| this.read(cx)),
        }
    }

    /// Leads from what is told here to where more of it is.
    pub fn showing(mut self, shows: impl Fn(Shown, &mut Window, &mut App) + 'static) -> Self {
        self.shows = Some(Rc::new(shows));
        self
    }

    fn leads(&self, to: Shown) -> Option<impl Fn(&ClickEvent, &mut Window, &mut App) + use<>> {
        let shows = self.shows.clone()?;
        Some(move |_: &ClickEvent, window: &mut Window, cx: &mut App| shows(to, window, cx))
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let sampler = self.readings.read(cx).sampler().clone();
        let Some(snapshot) = sampler.latest() else { return };
        // One made for somebody else says nothing of this tab.
        if !snapshot.demand.covers(&demand(self.tab, HashSet::new())) {
            return;
        }
        let runs = TabRuns::of(self.tab, &snapshot).unwrap_or_default();
        let focus = runs.focus();
        if focus != self.focus {
            // The new one first: between the two somebody still looks.
            self.want = sampler.want(demand(self.tab, focus.clone()), EVERY);
            self.focus = focus;
        }
        self.read_logs(Question::of(&runs, &snapshot), cx);
        self.snapshot = Some(snapshot);
        self.runs = Some(runs);
        cx.notify();
    }

    /// Not each time that its tab is, and one after the other.
    fn read_logs(&mut self, question: Question, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let is_known = |(asked, at): &(Question, Instant)| {
            asked.agents == question.agents && now.saturating_duration_since(*at) < LOGS_EVERY
        };
        if self.reading.is_some() || self.asked.as_ref().is_some_and(is_known) {
            return;
        }
        if question.agents.is_empty() {
            (self.sessions, self.asked) = (None, None);
            return;
        }
        self.asked = Some((question.clone(), now));
        let (logs, is_gone) = (self.logs.clone(), self.is_gone.clone());
        let read = move || logs.read(&question, Timestamp::now(), &is_gone);
        let read = cx.background_executor().spawn(async move { read() });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let sessions = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                this.sessions = sessions.or(this.sessions.take());
                cx.notify();
            });
        }));
    }

    #[cfg(test)]
    pub fn runs(&self) -> Option<&TabRuns> {
        self.runs.as_ref()
    }

    // Drawing.

    /// What is over a row: its command line, where it works, since when.
    pub(crate) fn says(&self, line: &Line, seen: &Seen) -> String {
        let home = seen.home.as_deref().unwrap_or_default();
        let shorter = |text: &str| match home.is_empty() {
            true => text.to_owned(),
            false => overterm_activity::text::with_home(home, text),
        };
        let command = line.command.as_deref().filter(|it| !it.is_empty()).unwrap_or(&line.name);
        let started = self.snapshot.as_ref().map(|it| {
            let calendar = Calendar::new(TimeZone::system(), it.now.wall);
            format!("Started {}", calendar.started(it.wall_of(line.id)))
        });
        let resident = line.usage.map(|it| format!("Real memory {}", size(it.resident)));
        let left = line.has_left.then(|| "It left its terminal: it runs on without it".to_owned());
        let lines = [Some(shorter(command)), line.folder.as_deref().map(shorter), left, started];
        lines.into_iter().chain([resident]).flatten().collect::<Vec<_>>().join("\n")
    }

    fn row(&self, line: &Line, seen: &Seen, theme: &ChromeTheme) -> Stateful<Div> {
        let quiet = if line.is_shell { theme.text3 } else { theme.text };
        let is_busy = line.cpu.is_some_and(|it| it >= 50.0);
        let cpu = if is_busy { theme.orange_text } else { quiet };
        let memory = line.usage.map_or_else(|| MISSING.to_owned(), |it| size(it.memory));
        let sign = match (line.has_left, line.depth) {
            (true, 0) => Some("↗"),
            (_, 1..) => Some("└"),
            _ => None,
        };
        let sign = sign.map(|it| div().flex_none().text_color(theme.text3).child(it));
        let says = self.says(line, seen);
        let spoken = format!("{}, {}, {memory}", line.name, percent(line.cpu));
        let name = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .flex_1()
            .min_w_0()
            .pl(px(14.0) * line.depth.saturating_sub(1) as f32)
            .children(sign)
            .child(div().min_w_0().truncate().text_color(quiet).child(line.name.clone()))
            .child(small(theme).flex_none().child(line.id.pid.to_string()));
        numbers(name, (percent(line.cpu), cpu), (memory, quiet))
            .id(("process", line.id.pid))
            .role(Role::ListItem)
            .aria_label(spoken)
            .h(ROW)
            .flex_none()
            .tooltip(tip(says, theme))
            .when_some(self.leads(Shown::Process(line.id)), |it, leads| {
                let hovered = theme.row_hovered;
                it.cursor_pointer().hover(move |it| it.bg(hovered)).on_click(leads)
            })
    }

    fn running(&self, seen: &Seen, theme: &ChromeTheme) -> Div {
        let quiet = theme.text3;
        let all = self.leads(Shown::Tab).map(|it| {
            let says = "All that runs in this tab, on the Activity page";
            push(("activity", 0), "Show in Activity", theme).tooltip(tip(says, theme)).on_click(it)
        });
        let head = heading("Running", theme).flex_1();
        let head = head.flex().items_center().gap(px(8.0)).children(all);
        let head = numbers(head, ("CPU".into(), quiet), ("Memory".into(), quiet));
        let empty = SharedString::default();
        let runs = self.runs.as_ref();
        let panes = runs.map(|it| &it.panes[..]).unwrap_or_default();
        let mut rows = Vec::new();
        for pane in panes {
            // Of one alone there is nothing to tell apart.
            if panes.len() > 1 {
                let name = seen.panes.iter().find(|it| it.0 == pane.tag).map_or(&empty, |it| &it.1);
                rows.push(self.label(name, theme).into_any_element());
            }
            rows.extend(pane.lines.iter().map(|it| self.row(it, seen, theme).into_any_element()));
            rows.extend(more(pane).map(|it| small(theme).h(ROW).child(it).into_any_element()));
        }
        if rows.is_empty() {
            let says = if runs.is_some() { "Nothing runs here" } else { "Reading…" };
            rows.push(small(theme).h(ROW).child(says).into_any_element());
        }
        let list = div()
            .id("processes")
            .role(Role::List)
            .aria_label("Processes")
            .flex()
            .flex_col()
            .max_h(ROW * ROWS)
            .overflow_y_scroll()
            .children(rows);
        let sum = runs.map(|it| {
            let memory = if it.panes.is_empty() { MISSING.to_owned() } else { size(it.memory) };
            let all = div().flex_1().child("Total");
            numbers(all, (percent(it.cpu), theme.text), (memory, theme.text))
                .id("total")
                .font_weight(FontWeight::SEMIBOLD)
                .pt(px(4.0))
                .border_t_1()
                .border_color(theme.border)
                .tooltip(tip(format!("Real memory {}", size(it.resident)), theme))
        });
        section().child(head.text_size(px(11.0))).child(list).children(sum)
    }

    fn label(&self, name: &SharedString, theme: &ChromeTheme) -> Div {
        small(theme)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .h(ROW)
            .font_weight(FontWeight::SEMIBOLD)
            .child(icon(Icon::SPLIT_RIGHT, px(10.0), theme.text3))
            .child(div().min_w_0().truncate().child(name.clone()))
    }

    /// What each of its agents has used in its conversation so far.
    fn used(&self, seen: &Seen, theme: &ChromeTheme) -> Vec<Div> {
        let Some((question, _)) = &self.asked else { return Vec::new() };
        let Some(sessions) = &self.sessions else {
            let agent = question.agents[0].agent;
            let head = heading(format!("{} session", agent.name()), theme);
            return vec![section().child(head).child(small(theme).child("Reading its log…"))];
        };
        let of_several = sessions.len() > 1;
        let one = |it: &Session| {
            let pane = seen.panes.iter().find(|pane| pane.0 == it.tag).filter(|_| of_several);
            session(it, pane.map(|it| it.1.clone()), &seen.budget, theme)
        };
        sessions.iter().map(one).collect()
    }

    #[cfg(test)]
    pub(crate) fn sessions(&self) -> Option<&[Session]> {
        self.sessions.as_deref()
    }

    fn listening(&self, theme: &ChromeTheme) -> Option<Div> {
        let ports = self.runs.as_ref().map(|it| &it.ports[..]).unwrap_or_default();
        if ports.is_empty() {
            return None;
        }
        let rows = ports.iter().enumerate().map(|(at, it)| {
            let shows = self.leads(Shown::Port(it.port, it.protocol)).map(|leads| {
                let says = format!("Show :{} in Activity", it.port);
                push(("show", at), "Show", theme).tooltip(tip(says, theme)).on_click(leads)
            });
            let frees = self.leads(Shown::Free(it.port, it.protocol)).map(|leads| {
                let says = format!("Free :{}, once you were asked", it.port);
                push(("free", at), "Free…", theme).tooltip(tip(says, theme)).on_click(leads)
            });
            port(at, it, theme).children(shows).children(frees)
        });
        Some(section().child(heading("Listening", theme)).children(rows))
    }
}

/// They aren't its programs', and go on without it.
fn forwarding(seen: &Seen, theme: &ChromeTheme) -> Option<Div> {
    let line = |it: &SharedString| div().text_color(theme.text2).child(it.clone());
    let lines = seen.forwards.iter().map(line);
    let all = section().debug_selector(|| "forwarded".into());
    let all = all.child(heading("Forwarded from here", theme)).children(lines);
    (!seen.forwards.is_empty()).then_some(all)
}

fn demand(tab: TabId, focus: HashSet<Id>) -> Demand {
    Demand::of(&[Level::Panes(Some([tab].into())), Level::Focus(focus)])
}

/// 100 is one core. A first reading has no rate, and says so.
fn percent(cpu: Option<f64>) -> String {
    cpu.map_or_else(|| MISSING.to_owned(), |it| format!("{it:.1}%"))
}

fn more(pane: &PaneRuns) -> Option<String> {
    (pane.waiting > 0).then(|| format!("and {} more, not read yet", pane.waiting))
}

fn section() -> Div {
    div().flex().flex_col().gap(px(4.0))
}

fn small(theme: &ChromeTheme) -> Div {
    div().text_size(px(11.0)).text_color(theme.text3)
}

fn heading(words: impl Into<SharedString>, theme: &ChromeTheme) -> Div {
    small(theme).font_weight(FontWeight::SEMIBOLD).child(words.into())
}

/// A row with its two numbers at the right, each under those above it.
fn numbers(first: Div, cpu: (String, Hsla), memory: (String, Hsla)) -> Div {
    let cell = |wide, (words, ink): (String, Hsla)| {
        div().flex().flex_none().justify_end().w(wide).text_color(ink).child(words)
    };
    let row = div().flex().items_center().gap(px(8.0));
    row.child(first).child(cell(CPU, cpu)).child(cell(MEMORY, memory))
}

/// A button with a word, for the keyboard as well.
fn push(id: (&'static str, usize), word: &'static str, theme: &ChromeTheme) -> Stateful<Div> {
    let (hovered, ring) = (theme.row_selected, theme.accent);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(word)
        .tab_index(0)
        .focus_visible(move |style| style.border_color(ring))
        .flex_none()
        .px(px(7.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(gpui::transparent_black())
        .bg(theme.icon)
        .hover(move |style| style.bg(hovered))
        .text_size(px(11.0))
        .child(word)
}

fn port(at: usize, it: &Listening, theme: &ChromeTheme) -> Div {
    let families = match (it.families.v4, it.families.v6) {
        (true, true) => "v4 + v6",
        (true, false) => "v4",
        (false, true) => "v6",
        (false, false) => "",
    };
    let about = [it.protocol.to_string(), families.to_owned(), it.said_reach()];
    let about = about.into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(" · ");
    let url = it.url();
    let address = url.clone().unwrap_or_else(|| it.endpoint());
    let open = url.map(|url| {
        push(("open", at), "Open", theme)
            .tooltip(tip(url.clone(), theme))
            .on_click(move |_, _, cx| cx.open_url(&url))
    });
    let copy =
        push(("copy", at), "Copy", theme).tooltip(tip(format!("Copy {address}"), theme)).on_click(
            move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(address.clone())),
        );
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .h(px(22.0))
        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(format!(":{}", it.port)))
        .child(div().min_w_0().truncate().text_color(theme.text2).child(it.process.clone()))
        .child(small(theme).flex_1().min_w_0().truncate().child(about))
        .children(open)
        .child(copy)
}

fn session(it: &Session, pane: Option<SharedString>, budget: &Budget, theme: &ChromeTheme) -> Div {
    let agent = it.agent;
    let said = |words: String| small(theme).child(words);
    let (model, about) = match &it.used {
        Used::Unread => {
            let says = "isn’t read: only Claude Code’s and Codex’s own logs are";
            (None, vec![said(format!("What {} uses {says}.", agent.product())).into_any_element()])
        }
        Used::Unknown => {
            let says = "No log of this conversation was found yet.".to_owned();
            (None, vec![said(says).into_any_element()])
        }
        Used::So { model, replies, sum } => {
            let tokens = sum.tokens();
            let one = |name: &'static str, count: u64| {
                let number = div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD);
                let number = number.child(tokens::words(count));
                div().flex().flex_col().flex_1().child(number).child(small(theme).child(name))
            };
            let written = tokens.cache_write_5m + tokens.cache_write_1h;
            let kinds = [
                Some(one("input", tokens.input)),
                Some(one("output", tokens.output)),
                Some(one("cache read", tokens.cache_read)),
                // Codex says nothing of it.
                (agent == Agent::Claude).then(|| one("cache write", written)),
            ];
            let kinds = div().flex().gap(px(8.0)).children(kinds.into_iter().flatten());
            let estimate = sum.estimate();
            let replies =
                if *replies == 1 { "1 reply".into() } else { format!("{replies} replies") };
            let all = format!("{} tokens in all", sum.words());
            let all = [Some(replies), Some(all), estimate.words()].into_iter().flatten();
            let all = said(all.collect::<Vec<_>>().join(" · "));
            let all = all
                .id(SharedString::from(format!("used {}", it.tag)))
                .tooltip(tip(estimate.note(), theme));
            let model = model.as_deref().map(short_name);
            // What is told of a budget counts its last seven days, and this all of it.
            let budget = budget.of_task(&estimate).map(|words| {
                let tag = it.tag.clone();
                said(words).debug_selector(move || format!("budget {tag}")).into_any_element()
            });
            let lines = [Some(kinds.into_any_element()), Some(all.into_any_element()), budget];
            (model, lines.into_iter().flatten().collect())
        }
    };
    let head = heading(format!("{} session", agent.name()), theme).flex_none();
    let beside = |words: SharedString| small(theme).min_w_0().truncate().child(words);
    let head = div()
        .flex()
        .gap(px(8.0))
        .child(head)
        .children(pane.map(beside))
        .child(div().flex_1())
        .children(model.map(|it| beside(it.into()).flex_none()));
    section().child(head).children(about)
}

impl Drop for TabInfo {
    fn drop(&mut self) {
        self.is_gone.store(true, Ordering::Relaxed);
    }
}

impl Render for TabInfo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let seen = (self.seen)(cx);
        let Some(theme) = seen.theme else { return div() };
        let line = |picture: Icon, words: SharedString| {
            let words = div().min_w_0().overflow_hidden().whitespace_nowrap().child(words);
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .child(icon(picture, px(12.0), theme.text3))
                .child(words.text_ellipsis_middle())
        };
        let folder = seen.folder.clone().map(|it| line(Icon::FOLDER, it));
        let branch = seen.branch.clone().map(|it| line(Icon::BRANCH, it));
        let ports = seen.ports.clone().map(|it| {
            let says = "The ports that New Task reserved for this worktree. Its tabs start with \
                        these variables.";
            line(Icon::GLOBE, it)
                .id("ports")
                .debug_selector(|| "ports".into())
                .tooltip(tip(says, &theme))
        });
        let place = section().flex_1().min_w_0().children(folder).children(branch).children(ports);
        let disk = self.leads(Shown::Disk).filter(|_| seen.has_disk).map(|it| {
            let says = "What takes space in this tab’s checkout, on the Disk page";
            push(("disk", 0), "Show in Disk", &theme).tooltip(tip(says, &theme)).on_click(it)
        });
        let place = div().flex().items_start().gap(px(8.0)).child(place).children(disk);
        let place = place.text_color(theme.text2);
        let title = div().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).truncate();
        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .w(WIDE)
            .p(px(16.0))
            .text_size(px(12.0))
            .text_color(theme.text)
            .child(title.child(seen.title.clone()))
            .child(place)
            .child(self.running(&seen, &theme))
            .children(self.listening(&theme))
            .children(forwarding(&seen, &theme))
            .children(self.used(&seen, &theme))
    }
}
