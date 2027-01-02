//! A log's older lines from Loki, and a line's trace in Tempo: by the saved connections that
//! the context's settings name. The query is shown before it runs, and nothing is asked of
//! either by itself.

use std::rc::Rc;

use gpui::{AnyElement, App, Context, Task, Window, div, prelude::*, px};
use overterm_database::connection::{Connection, Kind};
use overterm_database::observability::LokiLine;
use overterm_kube_detail::detail::{Detail, Logs};
use overterm_kube_detail::log::Since;
use overterm_kube_detail::loki::{self, Plan};
use overterm_window::{Confirmation, Entry, push, tip};

use crate::clusters::wall;
use crate::page::Page;
use crate::panel::Typed;

const NO_POD: &str = "Nothing to ask Loki about: no pod is read yet.";
const NO_LINES: &str = "Loki had no lines for it in those hours.";

/// What a log asks of the Database page's saved connections.
#[derive(Clone)]
pub struct Databases {
    /// Those there are, without what they keep secret.
    pub saved: Lists,
    /// Runs the query on the one of that id, which is connected first.
    pub reads: Reads,
}

pub type Lists = Rc<dyn Fn(&App) -> Vec<Connection>>;
pub type Reads = Rc<dyn Fn(String, Plan, &mut App) -> Task<Result<Vec<LokiLine>, String>>>;

/// Which of an object's logs it was: another's lines are never put before it.
type Whose = (Option<String>, bool, Since);

/// What came of it, for as long as the object is open.
#[derive(Default)]
pub struct Loki {
    whose: Option<Whose>,
    reads: Option<Task<()>>,
    /// Said beside the log, and whether something is wrong.
    said: Option<(String, bool)>,
    count: usize,
}

fn whose(detail: &mut Detail) -> Option<Whose> {
    match detail.logs() {
        Logs::None => None,
        Logs::One(log) => Some((log.container.clone(), log.is_previous, log.since)),
        Logs::Many(merged) => Some((None, false, merged.since)),
    }
}

impl Page {
    /// The saved connections, where the Database page is there.
    fn saved_databases(&self, cx: &App) -> Vec<Connection> {
        let clusters = self.clusters.read(cx);
        let databases = clusters.databases.as_ref().filter(|_| clusters.options().has_databases);
        databases.map(|it| (it.saved)(cx)).unwrap_or_default()
    }

    /// What the context's entry names, now.
    fn names_of_databases(&self, cx: &App) -> (Option<String>, Option<String>) {
        let clusters = self.clusters.read(cx);
        let name = self.looks.as_ref().map(|it| &it.context.name);
        let entry = name.and_then(|it| clusters.options().contexts.get(it));
        entry.map(|it| (it.loki.clone(), it.tempo.clone())).unwrap_or_default()
    }

    /// The Loki that the context names, where there is one. None, and nothing is offered.
    fn loki(&self, cx: &App) -> Option<Connection> {
        let name = self.names_of_databases(cx).0?;
        loki::named(Some(&name), Kind::Loki, &self.saved_databases(cx)).cloned()
    }

    /// Whether older lines may be asked for, and whether that is being done.
    fn asks_loki(&self, cx: &App) -> Option<bool> {
        self.loki(cx)?;
        let opened = self.opened_detail()?;
        // What begins at a time is about that time.
        let is_from = |it: &mut Detail| matches!(it.logs(), Logs::One(log) if log.from.is_some());
        (!opened.kept.read(is_from)).then(|| opened.loki.reads.is_some())
    }

    pub fn loki_said(&self) -> Option<(String, bool)> {
        let opened = self.opened_detail()?;
        let is_its = opened.loki.whose.is_some() && opened.kept.read(whose) == opened.loki.whose;
        opened.loki.said.clone().filter(|_| is_its)
    }

    /// What is pressed for it, and what came of it.
    pub(super) fn loki_drawn(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let Some(is_reading) = self.asks_loki(cx) else { return Vec::new() };
        let words = if is_reading { "Reading Loki…" } else { "Older in Loki…" };
        let help =
            "Lines from before the oldest shown, from Loki: the query is shown before it runs";
        let presses = push(words, false, theme).h(px(22.0)).tooltip(tip(help, theme));
        let presses = presses
            .debug_selector(|| "older in loki".into())
            .on_click(cx.listener(|this, _, window, cx| this.older_in_loki(window, cx)));
        let said = self.loki_said().map(|(words, is_wrong)| {
            let ink = if is_wrong { theme.orange_text } else { theme.text3 };
            div().min_w_0().truncate().text_color(ink).child(words).into_any_element()
        });
        std::iter::once(presses.into_any_element()).chain(said).collect()
    }

    /// The query is shown; it runs by the yes.
    pub fn older_in_loki(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(connection) = self.loki(cx) else { return };
        let Some(opened) = self.opened_detail().filter(|it| it.loki.reads.is_none()) else {
            return;
        };
        let now = wall().saturating_mul(1_000_000);
        let namespace = opened.place.namespace.clone().unwrap_or_default();
        let plan = opened.kept.read(|it| {
            let (pods, container, feed) = match it.logs() {
                Logs::None => return None,
                Logs::One(log) => {
                    (vec![log.pod_name().to_owned()], log.container.clone(), &log.feed)
                }
                Logs::Many(merged) => (merged.names(), None, &merged.feed),
            };
            let oldest = loki::oldest(feed.feed.lines());
            loki::plan(&connection.name, &namespace, &pods, container.as_deref(), oldest, now)
        });
        let Some(plan) = plan else { return self.say(NO_POD, cx) };
        let asks = Confirmation {
            title: "Read Older Lines from Loki?".into(),
            lines: plan.said(now).map(Into::into).into(),
            button: "Run".into(),
            ..Confirmation::default()
        };
        let (page, place, whose) =
            (cx.weak_entity(), opened.place.clone(), opened.kept.read(whose));
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            if yes {
                let _ = page.update(cx, |page, cx| {
                    // It may have gone elsewhere while that was read.
                    if page.opened_detail().is_some_and(|it| it.place == place) {
                        page.reads_loki(connection.id, plan, whose, cx);
                    }
                });
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    fn reads_loki(&mut self, id: String, plan: Plan, of: Option<Whose>, cx: &mut Context<Self>) {
        let Some(databases) = self.clusters.read(cx).databases.clone() else { return };
        let (end, reads) = (plan.end, (databases.reads)(id, plan, cx));
        let heard = cx.spawn(async move |this, cx| {
            let read = reads.await;
            let _ = this.update(cx, |this, cx| this.heard_loki(read, end, cx));
        });
        // With the object it goes, and its answer with it.
        let Some(opened) = self.opened_detail_mut() else { return };
        if opened.loki.whose != of {
            opened.loki.count = 0;
        }
        (opened.loki.whose, opened.loki.reads, opened.loki.said) = (of, Some(heard), None);
        cx.notify();
    }

    fn heard_loki(
        &mut self,
        read: Result<Vec<LokiLine>, String>,
        end: i64,
        cx: &mut Context<Self>,
    ) {
        let Some(opened) = self.opened_detail_mut() else { return };
        opened.loki.reads = None;
        cx.notify();
        if opened.kept.read(whose) != opened.loki.whose {
            return;
        }
        let mut found = match read {
            Ok(found) => found,
            Err(why) => return opened.loki.said = Some((format!("Loki: {why}"), true)),
        };
        let count = opened.kept.with(|it, now| match it.logs() {
            Logs::None => 0,
            Logs::One(log) => log.feed.prepend(loki::lines(found, end, false), now),
            Logs::Many(merged) => {
                let filter = merged.filter();
                let is_taken = |it: &LokiLine| {
                    it.labels.get("container").is_none_or(|it| filter.takes_container(it))
                };
                found.retain(is_taken);
                let mut lines = loki::lines(found, end, true);
                lines.retain(|it| filter.takes_line(it));
                merged.feed.prepend(lines, now)
            }
        });
        opened.loki.count += count;
        opened.loki.said = Some(match count {
            0 => (NO_LINES.into(), false),
            _ => (format!("{} from Loki", opened.loki.count), false),
        });
    }

    /// The traces that the lines tell of, each to be opened.
    pub(super) fn trace_entries(&self, lines: &[String], cx: &Context<Self>) -> Vec<Entry> {
        if !self.clusters.read(cx).options().has_databases {
            return Vec::new();
        }
        let all = loki::traces(lines.iter().map(String::as_str)).into_iter();
        all.map(|id| {
            let label = format!("Open Trace {}… in Tempo", &id[..8]);
            Self::entry(label, false, cx, move |this, cx| this.open_trace(&id, cx))
        })
        .collect()
    }

    pub fn open_trace(&mut self, id: &str, cx: &mut Context<Self>) {
        let name = self.names_of_databases(cx).1;
        let saved = self.saved_databases(cx);
        match loki::tempo(name.as_deref(), &saved) {
            Some(tempo) => {
                let typed = Typed::Trace { connection: tempo.id.clone(), trace: id.to_owned() };
                self.opens(typed, cx);
            }
            None => {
                let of = self.looks.as_ref().map(|it| it.context.name.clone()).unwrap_or_default();
                let why = format!(
                    "Trace {id}: name a Tempo connection for {of} in Context Settings, or add one \
                     on the Database page."
                );
                self.say(why, cx);
            }
        }
    }
}
