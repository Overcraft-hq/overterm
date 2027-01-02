//! The ports that a pane's programs listen on, as words in its bar: each to
//! open, to copy, to free. Read for the tab in front of every window that is
//! seen, and for no other.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, ClipboardItem, Context, Entity, EntityId, SharedString, Task, WeakEntity, Window};
use overterm_activity::context::TabId;
use overterm_activity::ports::{Listening, listening};
use overterm_activity::process::Id;
use overterm_activity::sampler::Want;
use overterm_activity::snapshot::{Demand, Level};
use overterm_activity::sockets::Protocol;
use overterm_agents::shown;
use overterm_info::Readings;
use overterm_terminal::TerminalPane;
use overterm_window::{Entry, MenuItem, Shade, Word, WordIs, Workspace};

use crate::hands::Hands;
use crate::links::{Link, on_own_page, show};
use crate::reads::Reads;

/// So many in a bar; of more, one fewer and "+N".
const MOST: usize = 3;
/// What became of a port that was freed is said for so long.
const SAID: Duration = Duration::from_secs(6);

/// How often is read, by the settings as they are.
type Every = dyn Fn(&App) -> Duration;

/// A window that may have such words, and whether anybody sees it.
struct Looked {
    window: WeakEntity<Workspace>,
    is_seen: bool,
}

/// A port that is being freed from here, or was a moment ago.
struct Freed {
    number: u64,
    port: u16,
    protocol: Protocol,
    /// The panes that had it.
    tags: Vec<Arc<str>>,
    words: SharedString,
    shade: Shade,
    _over: Task<()>,
}

/// What they listen on, one for the app.
pub(crate) struct Pills {
    readings: Entity<Readings>,
    looked: HashMap<EntityId, Looked>,
    every: Option<Rc<Every>>,
    /// Whose panes are read, how often.
    want: Option<(Want, BTreeSet<TabId>, Duration)>,
    is_due: bool,
    /// By what a pane's programs carry.
    ports: HashMap<Arc<str>, Vec<Listening>>,
    freed: Vec<Freed>,
    count: u64,
}

impl Pills {
    pub fn new(readings: Entity<Readings>, cx: &mut Context<Self>) -> Self {
        cx.observe(&readings, |this, _, cx| this.take(cx)).detach();
        Self {
            readings,
            looked: HashMap::new(),
            every: None,
            want: None,
            is_due: false,
            ports: HashMap::new(),
            freed: Vec::new(),
            count: 0,
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.is_due, true) {
            return;
        }
        // Not yet: the window that changed can't be read before it is done.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.look(cx));
        });
    }

    /// Reads the tabs that are in front by now.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.is_due = false;
        self.looked.retain(|_, it| it.window.upgrade().is_some());
        let seen = self.looked.values().filter(|it| it.is_seen);
        let tabs = seen.filter_map(|it| {
            let window = it.window.upgrade()?;
            let window = window.read(cx);
            let front = window.tabs().selected_id()?;
            // A file's tab runs nothing.
            window.terminals().any(|it| it.0 == front).then_some(TabId(front.number()))
        });
        let tabs: BTreeSet<TabId> = tabs.collect();
        let every = self.every.as_ref().map_or(Duration::from_secs(2), |it| it(cx));
        if tabs.is_empty() {
            self.want = None;
            return;
        }
        if self.want.as_ref().is_some_and(|it| it.1 == tabs && it.2 == every) {
            return;
        }
        let demand = Demand::of(&[Level::Panes(Some(tabs.clone()))]);
        let want = match self.want.take() {
            Some((want, ..)) => {
                want.change(demand, every);
                want
            }
            None => self.readings.read(cx).sampler().want(demand, every),
        };
        self.want = Some((want, tabs, every));
        self.take(cx);
    }

    /// What the last reading says of the tabs in front.
    fn take(&mut self, cx: &mut Context<Self>) {
        let sampler = self.readings.read(cx).sampler();
        let (Some(snapshot), Some((_, tabs, _))) = (sampler.latest(), &self.want) else { return };
        let context = sampler.context();
        let count = self.ports.len();
        self.ports.retain(|tag, _| context.pane(tag).is_some());
        let mut is_other = self.ports.len() != count;
        let covered = |tab: &&TabId| {
            // One made for somebody else says nothing of this tab.
            snapshot.demand.covers(&Demand::of(&[Level::Panes(Some([**tab].into()))]))
        };
        for pane in tabs.iter().filter(covered).flat_map(|it| snapshot.panes_of(*it)) {
            let placed: Vec<_> = pane.placed().collect();
            let mut ports = listening(&placed, false, &snapshot);
            // A server's workers have its socket too: the first is told of.
            ports.dedup_by_key(|it| it.port);
            if self.ports.get(&pane.tag).map_or(!ports.is_empty(), |it| *it != ports) {
                self.ports.insert(pane.tag.clone(), ports);
                is_other = true;
            }
        }
        if is_other {
            cx.notify();
        }
    }

    /// The words for what became of a port that `pane` is to let go. They go by
    /// themselves, `after` that and a moment more.
    pub fn frees(
        &mut self,
        (port, protocol): (u16, Protocol),
        words: String,
        shade: Shade,
        after: Duration,
        cx: &mut Context<Self>,
    ) {
        let is_it = |it: &Freed| (it.port, it.protocol) == (port, protocol);
        let before = self.freed.iter().position(is_it).map(|at| self.freed.remove(at).tags);
        let has = |it: &Listening| (it.port, it.protocol) == (port, protocol);
        let having = self.ports.iter().filter(|it| it.1.iter().any(has)).map(|it| it.0.clone());
        let tags = before.unwrap_or_else(|| having.collect());
        self.count += 1;
        let number = self.count;
        let over = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after + SAID).await;
            let _ = this.update(cx, |this, cx| {
                this.freed.retain(|it| it.number != number);
                cx.notify();
            });
        });
        let words = words.into();
        self.freed.push(Freed { number, port, protocol, tags, words, shade, _over: over });
        cx.notify();
    }

    fn freed(&self, tag: &str) -> impl Iterator<Item = &Freed> {
        self.freed.iter().filter(move |it| it.tags.iter().any(|it| **it == *tag))
    }

    fn ports(&self, tag: &str) -> &[Listening] {
        self.ports.get(tag).map_or(&[], Vec::as_slice)
    }

    #[cfg(test)]
    pub fn listed(&self, tag: &str, port: u16) -> Listening {
        find(self.ports(tag), port).unwrap().clone()
    }

    /// Those in the bar, and those behind its "+N". One that is being freed
    /// stays in sight.
    fn split(&self, tag: &str) -> (Vec<&Listening>, Vec<&Listening>) {
        let ports = self.ports(tag);
        if ports.len() <= MOST {
            return (ports.iter().collect(), Vec::new());
        }
        let is_freed = |it: &&Listening| self.freed(tag).any(|freed| freed.port == it.port);
        let (first, others): (Vec<_>, Vec<_>) = ports.iter().partition(is_freed);
        let first = first.into_iter().chain(others).take(MOST - 1);
        let first: Vec<u16> = first.map(|it| it.port).collect();
        ports.iter().partition(|it| first.contains(&it.port))
    }

    fn words(&self, tag: &str) -> Vec<Word> {
        let (shown, more) = self.split(tag);
        let one = |it: &&Listening| match self.freed(tag).find(|freed| freed.port == it.port) {
            // Its programs have it still, whatever was said a moment ago.
            Some(freed) if freed.shade != Shade::Good => Word {
                word: freed.words.clone(),
                says: says(it).into(),
                is: WordIs::Pill(freed.shade),
            },
            _ => Word {
                word: format!(":{}", it.port).into(),
                says: says(it).into(),
                is: WordIs::Pill(Shade::Good),
            },
        };
        let mut words: Vec<Word> = shown.iter().map(one).collect();
        if !more.is_empty() {
            let all: Vec<String> = more.iter().map(|it| format!(":{}", it.port)).collect();
            words.push(Word {
                word: format!("+{}", more.len()).into(),
                says: format!("{} — more that listen in this pane", all.join(" ")).into(),
                is: WordIs::Pill(Shade::Quiet),
            });
        }
        let ports = self.ports(tag);
        let gone = self.freed(tag).filter(|it| !ports.iter().any(|port| port.port == it.port));
        words.extend(gone.map(|it| Word {
            word: it.words.clone(),
            says: it.words.clone(),
            is: WordIs::Told(it.shade),
        }));
        words
    }
}

/// All of it, for who rests on it.
fn says(it: &Listening) -> String {
    let opens = match (it.url(), cfg!(target_os = "macos")) {
        (None, _) => "",
        (_, true) => " — ⌘-click opens it",
        (_, false) => " — Ctrl-click opens it",
    };
    let name = shown::line(&it.process);
    let (pid, at, reach) = (it.holder.pid, it.endpoint(), it.said_reach());
    format!("{name} (pid {pid}) listens on {at} · {reach}{opens}")
}

impl Reads {
    /// From now on what is in front in this window is read while it is seen, so
    /// often.
    pub fn follows_ports(
        &self,
        window: &mut Window,
        every: impl Fn(&App) -> Duration + 'static,
        cx: &mut Context<Workspace>,
    ) {
        let (this, id) = (cx.entity(), cx.entity_id());
        let looked = Looked { window: this.downgrade(), is_seen: window.visibility().is_visible() };
        self.pills.update(cx, |it, cx| {
            it.every = Some(Rc::new(every));
            it.looked.insert(id, looked);
            cx.observe(&this, |it, _, cx| it.changed(cx)).detach();
            it.changed(cx);
        });
        cx.observe(&self.pills, |_, _, cx| cx.notify()).detach();
        let pills = self.pills.clone();
        cx.observe_window_visibility(window, move |_, visibility, _, cx| {
            pills.update(cx, |it, cx| {
                if let Some(looked) = it.looked.get_mut(&id) {
                    looked.is_seen = visibility.is_visible();
                }
                it.changed(cx);
            });
        })
        .detach();
    }

    /// What a pane's bar says of its ports.
    pub fn port_words(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Vec<Word> {
        let tag = self.hands.tag(terminal, cx);
        tag.map(|it| self.pills.read(cx).words(&it)).unwrap_or_default()
    }

    /// The menu of one of them. `has_page`: there is an Activity page to lead to.
    pub fn port_lines(
        &self,
        terminal: &Entity<TerminalPane>,
        word: &Word,
        has_page: bool,
        cx: &App,
    ) -> Vec<Entry> {
        let Some(tag) = self.hands.tag(terminal, cx) else { return Vec::new() };
        let pills = self.pills.read(cx);
        let tab = self.readings.read(cx).sampler().context().pane(&tag).map(|it| it.tab);
        let lines = |it: &Listening| lines(it, tag.clone(), tab, has_page, &self.hands, cx);
        if let Some(it) = named(word).and_then(|port| find(pills.ports(&tag), port)) {
            return lines(it);
        }
        if !word.word.starts_with('+') {
            return Vec::new();
        }
        let of = |it: &&Listening| {
            let title = format!(":{} {}", it.port, shown::line(&it.process));
            MenuItem::open(title, lines(it)).into()
        };
        pills.split(&tag).1.iter().map(of).collect()
    }

    /// Opens the address of one of them in the browser.
    pub fn open_port(&self, terminal: &Entity<TerminalPane>, word: &Word, cx: &mut App) {
        let Some(tag) = self.hands.tag(terminal, cx) else { return };
        let ports = self.pills.read(cx).ports(&tag);
        let url = named(word).and_then(|port| find(ports, port)?.url());
        let tab = self.readings.read(cx).sampler().context().pane(&tag).map(|it| it.tab);
        if let Some(url) = url {
            self.hands.open(&url, tab, cx);
        }
    }
}

pub(crate) fn request_title(port: u16) -> String {
    format!("New API Request to :{port}")
}

/// The port that a word is about: it begins with it, whatever became of it.
fn named(word: &Word) -> Option<u16> {
    word.word.split(' ').next()?.strip_prefix(':')?.parse().ok()
}

fn find(ports: &[Listening], port: u16) -> Option<&Listening> {
    ports.iter().find(|it| it.port == port)
}

fn lines(
    it: &Listening,
    tag: Arc<str>,
    tab: Option<TabId>,
    has_page: bool,
    hands: &Rc<dyn Hands>,
    cx: &App,
) -> Vec<Entry> {
    let (url, at) = (it.url(), it.endpoint());
    let mut lines: Vec<Entry> = Vec::new();
    if let Some(address) = url.clone() {
        let opens = hands.clone();
        let open = move |_: &mut Window, cx: &mut App| opens.open(&address, tab, cx);
        lines.push(MenuItem::new(format!("Open {at}"), open).into());
    }
    let title = if url.is_some() { "Copy URL" } else { "Copy Address" };
    let copied = url.unwrap_or(at);
    let copies = move |_: &mut Window, cx: &mut App| {
        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
    };
    lines.push(MenuItem::new(title, copies).into());
    if let Some(url) = it.url().filter(|_| hands.has_requests(cx)) {
        let hands = hands.clone();
        let request = move |_: &mut Window, cx: &mut App| hands.request(&url, tab, cx);
        lines.push(MenuItem::new(request_title(it.port), request).into());
    }
    let port = it.clone();
    let frees = move |window: &mut Window, cx: &mut App| {
        let (tag, port) = (tag.clone(), port.clone());
        on_own_page(window, cx, move |page, window, cx| page.free_in_pane(tag, port, window, cx));
    };
    lines.push(MenuItem::new(format!("Free :{}…", it.port), frees).into());
    if has_page {
        let link = Link::Port { port: it.port, protocol: it.protocol, tab };
        let shows = move |window: &mut Window, cx: &mut App| show(link, window, cx);
        lines.push(MenuItem::new("Show in Activity", shows).into());
    }
    lines
}

/// Stops a process as the page's own Stop does: it is asked over this window first, and is
/// that very process or none.
pub fn stop(id: Id, window: &mut Window, cx: &mut App) {
    on_own_page(window, cx, move |page, window, cx| page.end(id, window, cx));
}

/// Frees a port that a tab of this window has: asked about over that tab. One
/// that no pane of it has any more is looked for on the page.
pub fn free(port: u16, protocol: Protocol, tab: TabId, window: &mut Window, cx: &mut App) {
    on_own_page(window, cx, move |page, window, cx| {
        let snapshot = page.reads.readings.read(cx).sampler().latest();
        let found = snapshot.and_then(|snapshot| {
            snapshot.panes_of(tab).find_map(|pane| {
                let placed: Vec<_> = pane.placed().collect();
                let ports = listening(&placed, true, &snapshot);
                let is_it = |it: &Listening| (it.port, it.protocol) == (port, protocol);
                Some((pane.tag.clone(), ports.into_iter().find(is_it)?))
            })
        });
        match found {
            Some((tag, port)) => page.free_in_pane(tag, port, window, cx),
            None => show(Link::Free { port, protocol, tab: Some(tab) }, window, cx),
        }
    });
}
