//! The browser's history (Swift's `BrowserHistoryService` and
//! `BrowserHistoryView`): one file for the app, on a thread of its own —
//! never the interface's —, a visit recorded as a page settles, and the
//! History view in the page's place (⌘Y): the pages visited by day, newest
//! first, searchable, each opened or forgotten, Clear History by range.

use std::path::PathBuf;
use std::sync::mpsc;

use futures::channel::oneshot;
use gpui::{
    AnyElement, App, AppContext as _, Context, Global, IntoElement, SharedString, Window, div,
    prelude::*, px,
};
use overterm_browser::history::{self, DEFAULT_PROFILE, Entry, Range};
use overterm_browser::history_store::HistoryStore;
use overterm_browser::url::Url;
use overterm_field::{Field, FieldEvent};
use overterm_window::{Icon, button, plain};

use crate::column::Column;

/// So many pages the History view lists at most.
const LISTED: usize = 500;

type Job = Box<dyn FnOnce(&HistoryStore) + Send>;

/// The app's history: its store on a thread of its own. Clones are the same.
#[derive(Clone)]
pub struct History {
    jobs: mpsc::Sender<Job>,
}

struct Shared(History);

impl Global for Shared {}

impl History {
    /// The store at `file`, opened on its thread, visits older than `days`
    /// let go there first.
    pub fn open(file: PathBuf, days: i64) -> Self {
        let (jobs, queue) = mpsc::channel::<Job>();
        let started = std::thread::Builder::new().name("browser history".into()).spawn(move || {
            let store = HistoryStore::open(file);
            let now = crate::column::now();
            store.prune(history::retention_cutoff(days, now), now);
            while let Ok(job) = queue.recv() {
                job(&store);
            }
        });
        if started.is_err() {
            debug_assert!(false, "no thread for the history");
        }
        Self { jobs }
    }

    /// The app's, opened at its first use.
    pub(crate) fn shared(file: PathBuf, days: i64, cx: &mut App) -> Self {
        if let Some(it) = cx.try_global::<Shared>() {
            return it.0.clone();
        }
        let it = Self::open(file, days);
        cx.set_global(Shared(it.clone()));
        it
    }

    pub fn write(&self, change: impl FnOnce(&HistoryStore) + Send + 'static) {
        let _ = self.jobs.send(Box::new(change));
    }

    /// Answered after every write asked for before it.
    pub fn read<T: Send + 'static>(
        &self,
        query: impl FnOnce(&HistoryStore) -> T + Send + 'static,
    ) -> oneshot::Receiver<T> {
        let (tell, answer) = oneshot::channel();
        let _ = self.jobs.send(Box::new(move |store| {
            let _ = tell.send(query(store));
        }));
        answer
    }
}

/// The History view while it shows.
pub(crate) struct HistoryView {
    search: gpui::Entity<Field>,
    entries: Vec<Entry>,
    /// Clear History's range, picked and waiting on its question.
    clearing: Option<Range>,
    picking: bool,
    _heard: gpui::Subscription,
}

/// When a time's day began, as the History view groups: `20261229`.
fn day_of(at: f64) -> i64 {
    let Ok(time) = jiff::Timestamp::from_microsecond((at * 1_000_000.0) as i64) else { return 0 };
    let date = time.to_zoned_datetime(jiff::tz::TimeZone::system()).date();
    i64::from(date.year()) * 10_000 + i64::from(date.month()) * 100 + i64::from(date.day())
}

fn zoned(at: f64) -> jiff::ZonedDateTime {
    let time = jiff::Timestamp::from_microsecond((at * 1_000_000.0) as i64).unwrap_or_default();
    time.to_zoned_datetime(jiff::tz::TimeZone::system())
}

/// A day's header: Today, Yesterday, or the date.
fn day_title(entry: &Entry, now: f64) -> String {
    let day = day_of(entry.last_visit);
    if day == day_of(now) {
        return "Today".into();
    }
    if day == day_of(now - 86_400.0) {
        return "Yesterday".into();
    }
    zoned(entry.last_visit).strftime("%A, %B %-d, %Y").to_string()
}

/// When today began, for Clear History's Today.
fn today_began(now: f64) -> f64 {
    let start = zoned(now).start_of_day().map(|it| it.timestamp());
    start.map_or(now, |it| it.as_millisecond() as f64 / 1000.0)
}

impl Column {
    /// Whether the History view shows in the page's place.
    pub(crate) fn shows_history(&self) -> bool {
        self.history_view.is_some()
    }

    /// The History view, shown or put away.
    pub(crate) fn toggle_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_view.take().is_some() {
            cx.notify();
            return;
        }
        let search = cx.new(|cx| Field::new("Search History", cx));
        let heard =
            cx.subscribe_in(&search, window, |this: &mut Self, _, event, window, cx| match event {
                FieldEvent::Changed => this.read_history(cx),
                FieldEvent::Escaped => this.toggle_history(window, cx),
                _ => {}
            });
        let focus = gpui::Focusable::focus_handle(search.read(cx), cx);
        self.history_view = Some(HistoryView {
            search,
            entries: Vec::new(),
            clearing: None,
            picking: false,
            _heard: heard,
        });
        self.hide_all();
        window.focus(&focus, cx);
        self.read_history(cx);
        cx.notify();
    }

    /// What the History view lists, read again off this thread.
    pub(crate) fn read_history(&mut self, cx: &mut Context<Self>) {
        let (Some(history), Some(view)) = (self.history.clone(), &self.history_view) else {
            return;
        };
        let search = view.search.read(cx).text().to_owned();
        let wanted = search.clone();
        let answer = history.read(move |store| store.recent(None, &wanted, LISTED));
        cx.spawn(async move |this, cx| {
            let Ok(found) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(view) = &mut this.history_view else { return };
                // Only what was asked for last.
                if view.search.read(cx).text() == search {
                    view.entries = found;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A visit, as the page in `id` settles where it is: never a page an
    /// agent drives, and only when history is on.
    pub(crate) fn record_visit(&mut self, id: u64, address: &str, title: &str, cx: &App) {
        let Some(history) = self.history.clone() else { return };
        let key = format!("{address}\u{0}{title}");
        if self.visited.get(&id) == Some(&key) {
            return;
        }
        self.visited.insert(id, key);
        let enabled = (self.wishes)(cx).history;
        let driven = self.driven(id);
        let url = Url::parse(address);
        if !history::records(url.as_ref(), false, driven, enabled) {
            return;
        }
        let Some(address) = history::visitable(url.as_ref()) else { return };
        let title = title.to_owned();
        let at = crate::column::now();
        let profile = self
            .pages()
            .and_then(|it| it.list().iter().find(|page| page.id == id))
            .map_or_else(|| DEFAULT_PROFILE.to_owned(), |it| it.profile.clone());
        history.write(move |store| store.record(&address, &title, &profile, false, at));
    }

    fn forget(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(history) = self.history.clone() else { return };
        if let Some(view) = &mut self.history_view {
            view.entries.retain(|it| it.id != id);
        }
        history.write(move |store| store.delete(id));
        cx.notify();
    }

    fn clear_history(&mut self, range: Range, cx: &mut Context<Self>) {
        let Some(history) = self.history.clone() else { return };
        let now = crate::column::now();
        let start = range.start(now, today_began(now));
        history.write(move |store| store.clear(start, None, now));
        if let Some(view) = &mut self.history_view {
            view.clearing = None;
            view.picking = false;
        }
        self.read_history(cx);
    }

    fn open_from_history(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.history_view = None;
        self.open_here(url, window, cx);
    }

    /// What the History view lists now.
    pub(crate) fn history_entries(&self) -> &[Entry] {
        self.history_view.as_ref().map_or(&[], |it| it.entries.as_slice())
    }

    /// Clear History, as its question's button does.
    pub(crate) fn clear_history_now(&mut self, range: Range, cx: &mut Context<Self>) {
        self.clear_history(range, cx);
    }

    pub(crate) fn open_from_history_now(
        &mut self,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_from_history(url, window, cx);
    }

    /// The pages the History view lists now.
    #[cfg(test)]
    pub(crate) fn history_listed(&self) -> Vec<String> {
        self.history_view.iter().flat_map(|it| it.entries.iter().map(|it| it.url.clone())).collect()
    }

    /// The History view, in the page's place.
    pub(crate) fn history_page(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let view = self.history_view.as_ref()?;
        let theme = &self.theme;
        let now = crate::column::now();
        let pill = |id: &'static str, label: SharedString| {
            div()
                .id(id)
                .flex_none()
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(theme.border)
                .hover(|it| it.bg(theme.row_hovered))
                .text_size(px(11.0))
                .child(label)
        };
        let mut header =
            div().flex().flex_none().items_center().gap(px(6.0)).px(px(10.0)).py(px(8.0)).child(
                div()
                    .id("history search")
                    .flex_1()
                    .min_w_0()
                    .h(px(26.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .rounded(px(6.0))
                    .bg(theme.term)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(12.0))
                    .child(view.search.clone()),
            );
        if view.picking {
            for (at, range) in Range::ALL.into_iter().enumerate() {
                let id = ["clear hour", "clear today", "clear all"][at];
                header = header.child(pill(id, range.title().into()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Some(view) = &mut this.history_view {
                            view.clearing = Some(range);
                        }
                        cx.notify();
                    },
                )));
            }
        } else {
            header = header.child(pill("history clear", "Clear…".into()).on_click(cx.listener(
                |this, _, _, cx| {
                    if let Some(view) = &mut this.history_view {
                        view.picking = true;
                    }
                    cx.notify();
                },
            )));
        }
        let question = view.clearing.map(|range| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .mx(px(10.0))
                .mb(px(6.0))
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(theme.tab)
                .text_size(px(12.0))
                .child(div().flex_1().child(format!(
                    "Clear {}? The pages visited go from history and the address field’s suggestions. Cookies stay.",
                    range.title()
                )))
                .child(pill("clear cancel", "Cancel".into()).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(view) = &mut this.history_view {
                        view.clearing = None;
                        view.picking = false;
                    }
                    cx.notify();
                })))
                .child(
                    pill("clear history", "Clear History".into())
                        .text_color(theme.orange_text)
                        .on_click(cx.listener(move |this, _, _, cx| this.clear_history(range, cx))),
                )
        });
        let mut list = div()
            .id("history list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(px(8.0));
        if view.entries.is_empty() {
            let searching = !view.search.read(cx).text().is_empty();
            list = list.child(
                div().px(px(14.0)).pt(px(8.0)).text_size(px(11.0)).text_color(theme.text3).child(
                    if searching {
                        "No page in history matches."
                    } else {
                        "Pages you visit are listed here."
                    },
                ),
            );
        }
        for (day, entries) in history::days(&view.entries, day_of) {
            let Some(first) = entries.first() else { continue };
            list = list.child(
                div()
                    .id(("history day", day as u64))
                    .px(px(14.0))
                    .pt(px(10.0))
                    .pb(px(2.0))
                    .text_size(px(10.0))
                    .text_color(theme.text3)
                    .child(day_title(first, now).to_uppercase()),
            );
            for entry in entries {
                let id = entry.id;
                let url = entry.url.clone();
                let bare = entry.bare();
                let title =
                    if entry.title.trim().is_empty() { bare.clone() } else { entry.title.clone() };
                let forget = button(
                    ("history forget", id as u64),
                    Icon::CLOSE,
                    px(16.0),
                    "Remove from History",
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.forget(id, cx);
                }));
                list = list.child(
                    div()
                        .id(("history row", id as u64))
                        .debug_selector(move || format!("browser history {id}"))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .mx(px(6.0))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .hover(|it| it.bg(theme.row_hovered))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(theme.text3)
                                        .font(plain())
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(bare),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(10.0))
                                .text_color(theme.text3)
                                .child(zoned(entry.last_visit).strftime("%H:%M").to_string()),
                        )
                        .child(forget)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_from_history(&url, window, cx)
                        })),
                );
            }
        }
        let page = div()
            .id("history")
            .debug_selector(|| "browser history".to_owned())
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .children(question)
            .child(list);
        Some(page.into_any_element())
    }
}
