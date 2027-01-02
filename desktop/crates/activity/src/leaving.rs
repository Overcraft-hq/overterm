//! What a close leaves running: programs that outlive their terminal. Each is named before
//! the tab, the window or the app goes, and can be stopped with it; what the person leaves
//! is his to keep.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt as _;
use futures::future::{Either, select};
use gpui::{App, Task};
use overterm_activity::context::{Context, TabId, Title};
use overterm_activity::process::Id;
use overterm_activity::question::Questions;
use overterm_activity::several::{Checked, Errand, Pick, Refused};
use overterm_activity::signal::{Aim, Answer};
use overterm_activity::snapshot::{Demand, Level, Snapshot};
use overterm_activity::survivors::{Survivor, Survivors};
use overterm_info::Mask;
use overterm_window::{Closes, Going, Losing, Losses, Then, would_lose};

use crate::Reads;

/// A close waits no longer than this for its reading, and then says nothing of them.
const WAITS: Duration = Duration::from_secs(1);

/// A tab that goes, whole or in part: its title, and the names that its panes' programs carry.
type Tab = (String, Vec<Arc<str>>);

/// The one name by which a close knows it.
fn name(survivor: &Survivor) -> String {
    format!("survivor:{}:{}", survivor.aim.id.pid, survivor.aim.id.start)
}

impl Reads {
    /// Asked from now on, whatever is closed, while `is_on`.
    pub fn asks_what_goes_on(&self, is_on: impl Fn(&App) -> bool + 'static, cx: &mut App) {
        let reads = self.clone();
        let looks = move |going: &Going, cx: &mut App| match is_on(cx) {
            true => reads.goes_on(going, cx),
            false => Task::ready(None),
        };
        would_lose(looks, cx);
    }

    fn goes_on(&self, going: &Going, cx: &mut App) -> Task<Option<Losses>> {
        let sampler = self.readings.read(cx).sampler().clone();
        let context = sampler.context();
        let mut tabs: BTreeMap<TabId, Tab> = BTreeMap::new();
        for (terminal, title) in &going.terminals {
            let Some(tag) = self.hands.tag(terminal, cx) else { continue };
            let Some(tab) = context.pane(&tag).map(|it| it.tab) else { continue };
            // A title may be a command.
            let title = || Title::masked(title, &Mask).as_str().to_owned();
            tabs.entry(tab).or_insert_with(|| (title(), Vec::new())).1.push(tag);
        }
        if tabs.is_empty() {
            return Task::ready(None);
        }
        let (closes, reads) = (going.closes, self.clone());
        let ids = tabs.keys().copied().collect();
        let read = cx.background_executor().spawn(async move {
            let demand = Demand::of(&[Level::Panes(Some(ids))]);
            let snapshot = sampler.look_up(&demand, Duration::ZERO, |_| true)?;
            Some(survivors(tabs.into_values(), &snapshot, &sampler.context()))
        });
        let late = cx.background_executor().timer(WAITS);
        cx.spawn(async move |_| {
            let Either::Left((found, _)) = select(read, late.boxed()).await else { return None };
            let found = found.filter(|it| it.iter().any(|(_, it)| it.goes_on()))?;
            let all = found.iter().flat_map(|(_, it)| it.all().chain(&it.terraform));
            let there = all.map(|it| (name(it), 0)).collect();
            let asks = move |new: &BTreeSet<String>| reads.asks_of(found, new, closes);
            Some(Losses { there, asks: Box::new(asks) })
        })
    }

    fn asks_of(
        self,
        mut found: Vec<(String, Survivors)>,
        new: &BTreeSet<String>,
        closes: Closes,
    ) -> Option<Losing> {
        for (_, survivors) in &mut found {
            let Survivors { keep_running, shell_decides, terraform, .. } = survivors;
            for list in [keep_running, shell_decides, terraform] {
                list.retain(|it| new.contains(&name(it)));
            }
        }
        found.retain(|(_, it)| !it.is_empty());
        let count: usize =
            found.iter().map(|(_, it)| it.keep_running.len() + it.terraform.len()).sum();
        if count == 0 {
            return None;
        }
        let (gone, button) = match closes {
            Closes::Pane => ("the pane", "Close Pane"),
            Closes::Tab => ("the tab", "Close Tab"),
            Closes::Window => ("the window", "Close Window"),
            Closes::App => ("Overterm", "Quit"),
        };
        let title = match count {
            1 => format!("A program goes on without {gone}"),
            _ => format!("{count} programs go on without {gone}"),
        };
        let mut detail = Survivors::said(&found);
        if closes != Closes::App {
            detail += "\nActivity ▸ Left Behind lists them once it is closed.";
        }
        let is_one = found.len() == 1;
        let label = |tab: &str, it: &Survivor| match is_one {
            true => format!("Also stop {}", it.label()),
            false => format!("Also stop {} — in “{tab}”", it.label()),
        };
        let all = || found.iter().flat_map(|(tab, it)| it.all().map(move |it| (tab.as_str(), it)));
        let ticks = all().map(|(tab, it)| label(tab, it)).collect();
        let aims: Vec<Aim> = all().map(|(_, it)| it.aim.clone()).collect();
        let goes = move |ticked: Vec<usize>, cx: &mut App| {
            let (mut stops, mut kept): (Vec<Aim>, Vec<Id>) = Default::default();
            for (at, aim) in aims.into_iter().enumerate() {
                if ticked.contains(&at) { stops.push(aim) } else { kept.push(aim.id) }
            }
            self.holding.update(cx, |it, cx| it.changes(cx, |it| it.keep(&kept)));
            self.stop_with(stops, button, cx)
        };
        let answers = vec![
            (button.to_owned(), Then::GoesWith(ticks, Box::new(goes))),
            ("Cancel".to_owned(), Then::Stays),
        ];
        Some(Losing { title, detail, answers, is_destructive: false })
    }

    /// Stops them, each read again: one that ended, or that became another's, gets nothing.
    /// What is asked then where not all of them were.
    fn stop_with(
        &self,
        stops: Vec<Aim>,
        button: &'static str,
        cx: &mut App,
    ) -> Task<Option<Losing>> {
        const ERRAND: Errand = Errand::Stop(Pick::Picked);
        if stops.is_empty() {
            return Task::ready(None);
        }
        let sampler = self.readings.read(cx).sampler().clone();
        let (known, signals) = (self.known(cx), self.hands.signals(cx));
        let count = stops.len();
        let done = cx.background_executor().spawn(async move {
            let snapshot = sampler.look_up(&Demand::everything(), Duration::ZERO, |_| true)?;
            let context = sampler.context();
            let owners = overterm_activity::owner::Owners::of(&snapshot, &context);
            let checked = Checked::of(ERRAND, &stops, &snapshot, &owners, &context, &known);
            let answers = signals.send_to_each(ERRAND.signal(snapshot.os), &checked.send);
            Some((checked.refused, answers, snapshot.os))
        });
        cx.spawn(async move |_| {
            let not: Vec<String> = match done.await {
                Some((refused, answers, os)) => {
                    not_stopped(&refused, &answers, &Questions::here(os))
                }
                None => vec!["The processes couldn’t be read again: nothing was sent.".to_owned()],
            };
            let not_all = |it: &Vec<String>| !it.is_empty();
            Some(not).filter(not_all).map(|not| Losing {
                title: match count {
                    1 => "It wasn’t stopped".to_owned(),
                    _ => format!("Not all {count} were stopped"),
                },
                detail: not.join("\n"),
                answers: vec![(button.to_owned(), Then::Goes), ("Cancel".to_owned(), Then::Stays)],
                is_destructive: false,
            })
        })
    }
}

/// One that ended by itself meanwhile is what was wanted.
fn not_stopped(
    refused: &[Refused],
    answers: &[(Aim, Answer)],
    questions: &Questions,
) -> Vec<String> {
    let refused = refused.iter().filter(|it| it.why != overterm_activity::several::ENDED);
    let unsent = answers.iter().filter(|it| !matches!(it.1, Answer::Ended { .. }));
    let unsent = unsent.filter_map(|(aim, answer)| {
        let pid = aim.id.pid;
        Some(format!("pid {pid}: {}", questions.answer(answer, pid)?))
    });
    refused.map(Refused::line).chain(unsent).collect()
}

fn survivors(
    tabs: impl Iterator<Item = Tab>,
    snapshot: &Snapshot,
    context: &Context,
) -> Vec<(String, Survivors)> {
    Survivors::of_tabs(tabs.map(|(title, tags)| {
        let tags: Vec<&str> = tags.iter().map(|it| &**it).collect();
        (title, Survivors::of(&tags, snapshot, context))
    }))
}
