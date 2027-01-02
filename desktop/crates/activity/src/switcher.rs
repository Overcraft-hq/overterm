//! The ports and the busiest processes over any tab, to go to one by its number
//! or a few letters: to its row on the page, to its address or its tab, or to
//! what frees or stops it, which asks as it does on the page.

use std::time::Duration;

use gpui::accesskit::Role;
use gpui::{
    Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    MouseDownEvent, Pixels, Render, ScrollHandle, SharedString, Stateful, Subscription, Task,
    WeakEntity, Window, deferred, div, prelude::*, px,
};
use overterm_activity::page::{Section, View};
use overterm_activity::ports::expected;
use overterm_activity::process::Os;
use overterm_activity::sampler::Want;
use overterm_activity::snapshot::Demand;
use overterm_activity::sockets::Protocol;
use overterm_activity::switcher::{Entry, Target};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_window::{ChromeTheme, Workspace, over_card, over_field, over_ground, over_keys};

use crate::keys::to_tab;
use crate::links::{Link, show};
use crate::making::Job;
use crate::page::ActivityPage;
use crate::reads::Reads;

const WIDE: Pixels = px(620.0);
const HIGH: Pixels = px(420.0);
const ROW: Pixels = px(30.0);
/// How often it is read, and only until its rates are there: a list that is
/// chosen from doesn't move.
const EVERY: Duration = Duration::from_secs(1);

const MAC: bool = cfg!(target_os = "macos");

pub(crate) struct Switcher {
    page: WeakEntity<ActivityPage>,
    workspace: WeakEntity<Workspace>,
    reads: Reads,
    theme: ChromeTheme,
    field: Entity<Field>,
    /// Only the ports, and Return frees one.
    frees: bool,
    /// The person wants to see what others listen on.
    others: bool,
    want: Option<Want>,
    /// `None` until the computer was read.
    entries: Option<Vec<Entry>>,
    os: Os,
    /// The reading they are of.
    number: u64,
    /// The reading at hand when it opened: one that is as old hasn't what was just
    /// started.
    after: u64,
    /// Which of those found the keys are at.
    at: usize,
    scroll: ScrollHandle,
    /// Why the last key did nothing.
    said: Option<String>,
    making: Option<Task<()>>,
    _hearing: [Subscription; 2],
}

/// What it has of the page, which needn't be on screen.
pub(crate) struct Of {
    page: WeakEntity<ActivityPage>,
    workspace: WeakEntity<Workspace>,
    reads: Reads,
    theme: ChromeTheme,
    others: bool,
}

impl EventEmitter<DismissEvent> for Switcher {}

impl Focusable for Switcher {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

/// What tells an entry from the others, in one reading and the next.
fn name(entry: &Entry) -> String {
    match &entry.target {
        Target::Port(row) => row.id.clone(),
        Target::Process(id) => format!("{}@{}", id.pid, id.start),
    }
}

impl Switcher {
    pub fn new(of: Of, frees: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Of { page, workspace, reads, theme, others } = of;
        let hint = if frees { "A port to free" } else { "A port or a process" };
        let field = cx.new(|cx| Field::new(hint, cx));
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        field.update(cx, |it, _| it.colors = colors);
        let hearing = [
            cx.observe(&reads.readings, |this, _, cx| this.read(cx)),
            here::subscribe(&field, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Changed => {
                    (this.at, this.said) = (0, None);
                    this.scroll.scroll_to_item(0);
                    cx.notify();
                }
                FieldEvent::Copied(_) | FieldEvent::Pasted => {
                    let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
                }
                // Heard before the field is.
                FieldEvent::Entered(_) | FieldEvent::Escaped => {}
            }),
        ];
        let sampler = reads.readings.read(cx).sampler().clone();
        let want = sampler.want(Demand::everything(), EVERY);
        let mut this = Self {
            page,
            workspace,
            reads,
            theme,
            field,
            frees,
            others,
            want: Some(want),
            entries: None,
            os: Os::HERE,
            number: 0,
            after: sampler.latest().map_or(0, |it| it.number),
            at: 0,
            scroll: ScrollHandle::new(),
            said: None,
            making: None,
            _hearing: hearing,
        };
        // Somebody else may have asked for the same a moment ago.
        if sampler.latest().is_some_and(|it| sampler.age(&it) < EVERY) {
            this.read(cx);
        }
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        if self.want.is_none() || self.making.is_some() {
            return;
        }
        let sampler = self.reads.readings.read(cx).sampler().clone();
        let Some(snapshot) = sampler.latest() else { return };
        if !snapshot.demand.covers(&Demand::everything()) || snapshot.number == self.number {
            return;
        }
        self.number = snapshot.number;
        self.reads.observe(&snapshot, cx);
        let others = self.others.then(|| self.reads.sources.clone());
        let job = Job {
            snapshot: snapshot.clone(),
            context: sampler.context(),
            known: self.reads.known(cx),
            before: None,
            ended: Default::default(),
            endings: Default::default(),
            view: View::default(),
            section: Section::Listening,
            sources: self.reads.sources.clone(),
            others: self.others,
            containers: self.reads.hands.containers(cx),
            chosen: None,
        };
        let (is_first, os) = (self.entries.is_none(), snapshot.os);
        let make = |job: Job| {
            let page = job.make().made.page;
            (Entry::all(&page), page.summary.has_rates)
        };
        let again = job.clone();
        let made = cx.background_executor().spawn(async move { make(job) });
        self.making = Some(cx.spawn(async move |this, cx| {
            let (entries, has_rates) = made.await;
            let shown = this.update(cx, |this, cx| {
                this.os = os;
                this.set(entries, cx);
            });
            // Whose listeners the system doesn't say is asked of another program:
            // once, and what is there already is seen meanwhile.
            let others = others.filter(|it| is_first && it.can_ask_others());
            if let (Ok(()), Some(others)) = (shown, others) {
                let asked = cx.background_executor().spawn(async move {
                    drop(others.ask_others(&expected(&snapshot, None)));
                    make(again).0
                });
                let entries = asked.await;
                let _ = this.update(cx, |this, cx| this.set(entries, cx));
            }
            let _ = this.update(cx, |this, cx| {
                this.making = None;
                if (has_rates || this.frees) && this.number > this.after {
                    this.want = None;
                } else {
                    this.read(cx);
                }
            });
        }));
    }

    /// Others are there; the one that the keys are at stays that.
    fn set(&mut self, entries: Vec<Entry>, cx: &mut Context<Self>) {
        let before = self.marked(cx).map(name);
        self.entries = Some(entries);
        let found = self.found(cx);
        let same = found.iter().position(|it| Some(name(it)) == before);
        self.at = same.unwrap_or(self.at.min(found.len().saturating_sub(1)));
        cx.notify();
    }

    fn found(&self, cx: &gpui::App) -> Vec<&Entry> {
        let typed = self.field.read(cx).text();
        let all = self.entries.iter().flatten();
        let is_one = |it: &&Entry| !self.frees || matches!(it.target, Target::Port(_));
        all.filter(is_one).filter(|it| it.is_meant(typed)).collect()
    }

    fn marked(&self, cx: &gpui::App) -> Option<&Entry> {
        self.found(cx).get(self.at).copied()
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let last = self.found(cx).len().saturating_sub(1);
        self.at = self.at.saturating_add_signed(by).min(last);
        self.scroll.scroll_to_item(self.at);
        self.said = None;
        cx.notify();
    }

    /// Before the field, whose arrows would walk in what is typed.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // An input method has its own list to walk.
        if self.field.read(cx).is_composing() {
            return;
        }
        let held = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "up" => self.step(-1, cx),
            "down" => self.step(1, cx),
            "pageup" => self.step(-8, cx),
            "pagedown" => self.step(8, cx),
            "enter" if held.alt => self.open(cx),
            "enter" if held.shift != self.frees => self.end(window, cx),
            "enter" => self.show(window, cx),
            "escape" if !self.field.read(cx).text().is_empty() => {
                self.field.update(cx, |field, cx| field.set_text("", cx));
                (self.at, self.said) = (0, None);
                cx.notify();
            }
            "escape" => cx.emit(DismissEvent),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    /// To its row on the page.
    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.marked(cx) else { return };
        let tab = entry.tab;
        let link = match &entry.target {
            Target::Port(row) => {
                let protocol = row.protocol.unwrap_or(Protocol::Tcp);
                Link::Port { port: row.port, protocol, tab }
            }
            Target::Process(id) => Link::Process(*id, tab),
        };
        cx.emit(DismissEvent);
        show(link, window, cx);
    }

    /// A port's address in the browser, a process's tab.
    fn open(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.marked(cx) else { return };
        let (tab, url) = match &entry.target {
            Target::Port(row) => (row.tab, row.url.clone()),
            Target::Process(_) => (entry.tab, None),
        };
        let why = match (&entry.target, &tab, &url) {
            (_, tab, Some(url)) => {
                self.reads.hands.clone().open(url, *tab, cx);
                return cx.emit(DismissEvent);
            }
            (Target::Process(_), Some(tab), _) => {
                let (tab, page) = (*tab, self.page.clone());
                cx.emit(DismissEvent);
                return cx.defer(move |cx| {
                    if !to_tab(tab, cx) {
                        let why = "Its tab is closed".to_owned();
                        let tells = |it: &mut ActivityPage, cx: &mut Context<ActivityPage>| {
                            it.tell("Nowhere to go".to_owned(), why, cx);
                        };
                        let _ = page.update(cx, tells);
                    }
                });
            }
            (Target::Port(_), ..) => "It has no one address to open in a browser",
            (Target::Process(_), ..) => crate::keys::NO_TAB,
        };
        self.said = Some(why.to_owned());
        cx.notify();
    }

    /// Frees the port or stops the process, once it was asked about.
    fn end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.marked(cx).cloned() else { return };
        if entry.second(self.os).is_none() {
            self.said = Some("Only a listening port is freed".to_owned());
            return cx.notify();
        }
        cx.emit(DismissEvent);
        let page = self.page.clone();
        // The window is asked, which is putting this away.
        window.defer(cx, move |window, cx| {
            let _ = page.update(cx, |it, cx| match entry.target {
                Target::Port(row) => it.free(*row, window, cx),
                Target::Process(id) => it.end(id, window, cx),
            });
        });
    }

    #[cfg(test)]
    pub fn lines(&self, cx: &gpui::App) -> Vec<String> {
        let sign = |at| if at == self.at { "> " } else { "" };
        let all = self.found(cx).into_iter().enumerate();
        all.map(|(at, it)| format!("{}{}", sign(at), it.title)).collect()
    }

    // Drawing.

    fn row(&self, at: usize, entry: &Entry, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let (theme, is_it) = (self.theme, at == self.at);
        let second = entry.second(self.os).filter(|_| is_it).map(|does| {
            let (ring, hovered) = (theme.border, theme.row_hovered);
            let button = div().id("second").role(Role::Button).aria_label(does.clone());
            let button = button.flex_none().px(px(7.0)).rounded(px(5.0)).border_1();
            let button = button.border_color(ring).hover(move |it| it.bg(hovered));
            button.text_size(px(11.0)).child(does).on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.end(window, cx);
            }))
        });
        let about = div().flex_1().min_w_0().truncate().text_size(px(11.0));
        div()
            .id(("entry", at))
            .role(Role::ListBoxOption)
            .aria_label(format!("{}, {}", entry.title, entry.subtitle))
            .aria_selected(is_it)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .h(ROW)
            .px(px(10.0))
            .rounded(px(6.0))
            .when(is_it, |it| it.bg(theme.row_selected))
            .child(div().flex_none().max_w(px(260.0)).truncate().child(entry.title.clone()))
            .child(about.text_color(theme.text3).child(entry.subtitle.clone()))
            .children(second)
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.at != at {
                    this.at = at;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.at = at;
                if this.frees { this.end(window, cx) } else { this.show(window, cx) }
            }))
    }

    fn keys(&self, cx: &Context<Self>) -> Vec<(&'static str, SharedString)> {
        let marked = self.marked(cx);
        let [enter, alt, shift, escape] = match MAC {
            true => ["↩", "⌥↩", "⇧↩", "esc"],
            false => ["Enter", "Alt+Enter", "Shift+Enter", "Esc"],
        };
        let ends = |it: &Entry| it.second(self.os).unwrap_or_else(|| "Free…".to_owned());
        let of = |it: &Entry| {
            let shown = SharedString::from("Show in Activity");
            let opens = match it.target {
                Target::Port(_) => "Open its address",
                Target::Process(_) => "Go to its tab",
            };
            let (first, second) = match self.frees {
                true => (ends(it).into(), shown),
                false => (shown, ends(it).into()),
            };
            [(enter, first), (alt, opens.into()), (shift, second)]
        };
        marked.map(of).into_iter().flatten().chain([(escape, "Close".into())]).collect()
    }
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let found = self.found(cx);
        let typed = self.field.read(cx).text().trim();
        let nothing = found.is_empty().then(|| {
            let words = match (&self.entries, typed.is_empty(), self.frees) {
                (None, ..) => "Reading…".to_owned(),
                (_, true, true) => "Nothing listens on this computer".to_owned(),
                (_, true, false) => "Nothing was read".to_owned(),
                (_, false, true) => format!("No port matches “{typed}”"),
                (_, false, false) => format!("No port or process matches “{typed}”"),
            };
            div().p(px(12.0)).text_color(theme.text3).child(words)
        });
        let cx: &Context<Self> = cx;
        let rows = found.into_iter().enumerate().map(|(at, it)| self.row(at, it, cx));
        let rows: Vec<_> = rows.collect();
        let list = div()
            .id("entries")
            .role(Role::ListBox)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .children(nothing);
        let said = self.said.clone().map(|it| {
            let said = div().flex_none().px(px(12.0)).py(px(5.0)).text_size(px(11.5));
            said.text_color(theme.orange_text).child(it)
        });
        let says = if self.frees { "Free a Port" } else { "Activity Switcher" };
        let card = over_card(says, (WIDE, HIGH), window, &theme)
            .text_size(px(12.5))
            .child(over_field(&self.field, &theme))
            .child(list)
            .children(said)
            .child(over_keys(self.keys(cx), &theme));
        let ground = over_ground(card).capture_key_down(cx.listener(Self::key)).on_any_mouse_down(
            cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }),
        );
        deferred(ground).with_priority(1)
    }
}

impl ActivityPage {
    pub(crate) fn for_switcher(&self, others: bool, cx: &Context<Self>) -> Of {
        Of {
            page: cx.weak_entity(),
            workspace: self.window.clone(),
            reads: self.reads.clone(),
            theme: self.theme,
            others,
        }
    }

    /// Lays the switcher over the window, whatever is in front there; its key
    /// again puts it away.
    pub(crate) fn switch(&mut self, frees: bool, window: &mut Window, cx: &mut Context<Self>) {
        let wishes = (self.wishes)(cx);
        if !wishes.is_on {
            // It says there how to have it.
            return crate::links::on_page(window, cx, |_, _| {});
        }
        let of = self.for_switcher(wishes.others, cx);
        self.with_window(window, cx, move |it, window, cx| {
            let before = it.laid_over().and_then(|it| it.clone().downcast::<Switcher>().ok());
            if before.is_some_and(|it| it.read(cx).frees == frees) {
                return it.end_over(window, cx);
            }
            let view = cx.new(|cx| Switcher::new(of, frees, window, cx));
            it.lay_over(&view, window, cx);
        });
    }
}
