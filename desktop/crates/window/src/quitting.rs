//! Quitting: once for all that runs, in every window. Where an agent is in the middle of a
//! turn it can wait until all of them have finished: the strips say so meanwhile, and one
//! presses there to go at once or to stay. The rules are `overterm_agents::quit`'s.

use std::collections::BTreeMap;

use gpui::{
    App, AsyncApp, Context, Global, Pixels, Point, SharedString, Task, Window, WindowHandle,
};
use overterm_agents::attention::{Attention, Mark, Source};
use overterm_agents::quit::{Agent, Agents, Answered, Doing, EVERY, Purpose, Signs, State, Wait};
use overterm_layout::TabId;

use crate::attending::{Read, asks};
use crate::closing::{ask, busy, ends, may_go, named, warning, windows};
use crate::losses::{self, Closes, may_lose};
use crate::menu::Entry;
use crate::pane::Pane;
use crate::wanted::{go_to_tab, known};
use crate::workspace::Workspace;

/// The one quit that waits. While there is none, nobody is looked at for it.
struct Waiting {
    wait: Wait,
    state: State<TabId>,
    agents: Agents<TabId>,
    _looks: Task<()>,
}

/// None: nothing waits.
#[derive(Default)]
struct Waits(Option<Waiting>);

impl Global for Waits {}

fn waiting(cx: &App) -> Option<&Waiting> {
    cx.try_global::<Waits>()?.0.as_ref()
}

/// Whether the app ends once its agents have finished.
pub fn quits_when_done(cx: &App) -> bool {
    waiting(cx).is_some()
}

/// What the person wants, once he was asked all there is to ask.
enum Quits {
    Now,
    /// What was unsaved then, or would have been lost, he was asked about.
    WhenDone(Answered),
}

/// Ends the app, having asked: once for all that runs, in the window in
/// front, then for each file with something unsaved, where it is.
pub fn quit(cx: &mut App) {
    let is_waiting = quits_when_done(cx);
    asks_first(cx, async move |windows, front, cx| {
        if is_waiting { now(windows, front, cx).await } else { asked(windows, front, cx).await }
    });
}

/// Ends it when the agents have finished. If that is waited for already, no more; if none
/// works, it is an ordinary quit, asked about as ever.
pub fn quit_when_done(cx: &mut App) {
    if quits_when_done(cx) {
        return stay(cx);
    }
    asks_first(cx, async |windows, front, cx| {
        if read_agents(cx).await.work.is_empty() {
            return asked(windows, front, cx).await;
        }
        let mut open = lost(front, None, None, cx).await?;
        files(windows, None, cx).await?;
        open.extend(unsaved(windows, cx));
        Some(Quits::WhenDone(Answered { open }))
    });
}

/// Nobody waits any more, and the app stays.
pub fn stay(cx: &mut App) {
    cx.default_global::<Waits>().0 = None;
    losses::stayed(cx);
    redraw(cx);
}

/// While one of these questions stands there is no other.
fn asks_first(
    cx: &mut App,
    asks: impl AsyncFnOnce(
        &[WindowHandle<Workspace>],
        WindowHandle<Workspace>,
        &mut AsyncApp,
    ) -> Option<Quits>
    + 'static,
) {
    // Not yet: a key's own window can't be read before that is done, and it may be the one
    // that asks already.
    cx.defer(move |cx| {
        let windows = windows(cx);
        let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
        let Some(front) = front.or(windows.first().copied()) else { return ends_app(cx) };
        if is_asking(&windows, cx) {
            return;
        }
        let asked = cx.spawn(async move |cx| {
            set_asking(&windows, true, cx);
            let quits = asks(&windows, front, cx).await;
            set_asking(&windows, false, cx);
            match quits {
                Some(Quits::Now) => cx.update(ends_app),
                Some(Quits::WhenDone(answered)) => {
                    let agents = read_agents(cx).await;
                    cx.update(|cx| begin(answered, agents, cx));
                }
                None => cx.update(losses::stayed),
            }
        });
        asked.detach();
    });
}

fn is_asking(windows: &[WindowHandle<Workspace>], cx: &App) -> bool {
    windows.iter().any(|it| it.read(cx).is_ok_and(|it| it.asking))
}

fn set_asking(windows: &[WindowHandle<Workspace>], asking: bool, cx: &mut AsyncApp) {
    for window in windows {
        let _ = window.update(cx, |this, _, _| this.asking = asking);
    }
}

async fn asked(
    windows: &[WindowHandle<Workspace>],
    front: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
) -> Option<Quits> {
    let (mut all, mut ending, mut full) = (Vec::new(), Vec::new(), 0);
    for window in windows {
        // A window that is gone has nothing left to ask.
        let _ = window.update(cx, |this, _, cx| {
            let ids: Vec<TabId> = this.tabs.iter().map(|it| it.id).collect();
            full += usize::from(!ids.is_empty());
            all.extend(this.asked(&ids, cx));
            ending.extend(this.ending(cx));
        });
    }
    let count = all.len();
    let shells = all.iter().filter(|it| it.has_terminal).count();
    // Nobody sends prompts that wait yet, so none is left behind.
    let turns = read_agents(cx).await.question(0);
    let mut inside = front.update(cx, |_, window, cx| window.to_async(cx)).ok()?;
    let ends = ends(&mut ending, &inside).await;
    let mut waits = false;
    let mut beside = cx.update(|cx| losses::beside(Closes::App, cx));
    if shells > 0 || ends.is_some() {
        let runs = busy(&mut all, &inside).await;
        let names = named(&all, &runs);
        let asks_always = front.read_with(cx, |it, cx| it.host.wishes(cx).asks_always).ok()?;
        if asks_always || !names.is_empty() || ends.is_some() || turns.is_some() {
            let question = match (count, full) {
                (1, _) => "Quit Overterm?".to_owned(),
                (_, 1) => format!("Quit Overterm and close {count} tabs?"),
                _ => format!("Quit Overterm and close {count} tabs in {full} windows?"),
            };
            let still = (shells > 0).then(|| warning(shells, &names, None, ""));
            waits = turns.is_some();
            let detail = turns.into_iter().chain(still).chain(ends).chain(beside.take());
            let detail = detail.collect::<Vec<_>>();
            // To wait is the first where there is something to wait for.
            let answers: &[&str] = match waits {
                true => &["Quit When Agents Finish", "Quit Now", "Cancel"],
                false => &["Quit", "Cancel"],
            };
            let answers: Vec<String> = answers.iter().map(|it| (*it).to_owned()).collect();
            let answer = ask(&question, &detail.join("\n\n"), &answers, &mut inside).await?;
            waits &= answer == 0;
        }
    }
    let mut open = lost(front, None, beside, cx).await?;
    files(windows, None, cx).await?;
    open.extend(unsaved(windows, cx));
    Some(if waits { Quits::WhenDone(Answered { open }) } else { Quits::Now })
}

/// The person quits while it waits.
async fn now(
    windows: &[WindowHandle<Workspace>],
    front: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
) -> Option<Quits> {
    let agents = read_agents(cx).await;
    let said = agents.cut_off().unwrap_or_else(|| "No agent is working any more.".to_owned());
    let mut inside = front.update(cx, |_, window, cx| window.to_async(cx)).ok()?;
    let answers = ["Quit Now".into(), "Cancel".into()];
    let said = [said].into_iter().chain(cx.update(|cx| losses::beside(Closes::App, cx)));
    let said = said.collect::<Vec<_>>().join("\n\n");
    ask("Quit now?", &said, &answers, &mut inside).await?;
    let answered = cx.update(|cx| waiting(cx).map(|it| it.wait.answered.clone()));
    lost(front, answered.as_ref(), None, cx).await?;
    files(windows, answered.as_ref(), cx).await?;
    Some(Quits::Now)
}

/// What would be lost with the app is asked about, but for what the person was asked about
/// before. All that there is of it; `None`: the app is to stay.
async fn lost(
    front: WindowHandle<Workspace>,
    answered: Option<&Answered>,
    beside: Option<String>,
    cx: &mut AsyncApp,
) -> Option<BTreeMap<String, u64>> {
    let inside = front.update(cx, |_, window, cx| window.to_async(cx));
    let going = cx.update(|cx| losses::all(cx));
    may_lose(going, answered, beside, quit, &mut inside.ok()?).await
}

/// Each file with something unsaved asks for itself, but those that the person was asked
/// about before and that are as they were. `None`: one is to stay open.
async fn files(
    windows: &[WindowHandle<Workspace>],
    answered: Option<&Answered>,
    cx: &mut AsyncApp,
) -> Option<()> {
    for window in windows {
        let asked = window.update(cx, |this, window, cx| {
            let ids: Vec<TabId> = this.tabs.iter().map(|it| it.id).collect();
            let mut asked = this.asked(&ids, cx);
            if let Some(answered) = answered {
                for tab in &mut asked {
                    tab.items.retain(|it| {
                        let Some(version) = it.unsaved(cx) else { return false };
                        let now = BTreeMap::from([(name(&it.file(cx)), version)]);
                        !answered.new_in(&now).is_empty()
                    });
                }
            }
            (asked, window.to_async(cx))
        });
        let Ok((asked, mut inside)) = asked else { continue };
        if may_go(&asked, &mut inside).await.len() < asked.len() {
            return None;
        }
    }
    Some(())
}

fn name(file: &std::path::Path) -> String {
    format!("file:{}", file.display())
}

fn unsaved(windows: &[WindowHandle<Workspace>], cx: &mut AsyncApp) -> BTreeMap<String, u64> {
    let mut all = BTreeMap::new();
    for window in windows {
        let _ = window.read_with(cx, |it, cx| {
            let unsaved =
                |it: &std::rc::Rc<dyn crate::Item>| Some((name(&it.file(cx)), it.unsaved(cx)?));
            all.extend(it.items().filter_map(|(_, it)| unsaved(it)));
        });
    }
    all
}

// The wait.

fn begin(answered: Answered, agents: Agents<TabId>, cx: &mut App) {
    let now = cx.background_executor().now();
    let mut wait = Wait::new(Purpose::Quit, answered, now);
    let state = wait.look(&agents, now);
    let looks = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(EVERY).await;
            let agents = read_agents(cx).await;
            if !cx.update(|cx| look(agents, cx)) {
                return;
            }
        }
    });
    cx.default_global::<Waits>().0 = Some(Waiting { wait, state, agents, _looks: looks });
    redraw(cx);
}

/// Whether it goes on.
fn look(agents: Agents<TabId>, cx: &mut App) -> bool {
    // What is asked stands first, whatever the agents do meanwhile.
    if is_asking(&windows(cx), cx) {
        return true;
    }
    let now = cx.background_executor().now();
    let Some(waiting) = &mut cx.default_global::<Waits>().0 else { return false };
    let state = waiting.wait.look(&agents, now);
    let is_same = state == waiting.state && agents == waiting.agents;
    let counts = matches!(state, State::Settles(_));
    (waiting.state, waiting.agents) = (state, agents);
    let goes = waiting.state == State::Go;
    if !is_same || counts {
        redraw(cx);
    }
    if goes {
        ends_now(cx);
    }
    !goes
}

/// All were quiet for long enough. A file that was changed since the person was asked is
/// asked about, and what else would be lost that wasn't there then: if the app is to stay
/// for it, nobody waits any more.
fn ends_now(cx: &mut App) {
    let answered = waiting(cx).map(|it| it.wait.answered.clone());
    let all = windows(cx);
    let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
    let front = front.or(all.first().copied());
    // Not from here: this is the wait's own task.
    let ends = cx.spawn(async move |cx| {
        set_asking(&all, true, cx);
        let may = async {
            if let Some(front) = front {
                let beside = cx.update(|cx| losses::beside(Closes::App, cx));
                lost(front, answered.as_ref(), beside, cx).await?;
            }
            files(&all, answered.as_ref(), cx).await
        };
        let may = may.await;
        set_asking(&all, false, cx);
        cx.update(|cx| if may.is_some() { ends_app(cx) } else { stay(cx) });
    });
    ends.detach();
}

fn ends_app(cx: &mut App) {
    // GPUI's test platform does nothing at a quit, and tells nobody.
    #[cfg(test)]
    if let Some(ended) = cx.try_global::<Ended>() {
        ended.0();
    }
    cx.quit();
}

#[cfg(test)]
struct Ended(Box<dyn Fn()>);

#[cfg(test)]
impl Global for Ended {}

#[cfg(test)]
pub(crate) fn on_quit(does: impl Fn() + 'static, cx: &mut App) {
    cx.set_global(Ended(Box::new(does)));
}

fn redraw(cx: &mut App) {
    // Not from inside a window's own work, which can't be reached then.
    cx.defer(|cx| {
        for window in windows(cx) {
            let _ = window.update(cx, |_, _, cx| cx.notify());
        }
    });
}

// The agents.

/// What every window's agents do. The screen of one that wants the person is read, off the
/// interface's thread: whether it asks something or is only done is said nowhere else.
pub(crate) async fn read_agents(cx: &AsyncApp) -> Agents<TabId> {
    let mut all: Vec<Seen> = Vec::new();
    cx.update(|cx| {
        for window in windows(cx) {
            if let Ok(it) = window.read(cx) {
                all.extend(it.tabs.iter().filter_map(|tab| it.seen(tab, cx)));
            }
        }
    });
    let read = async move {
        let read = |mut it: Seen| {
            it.signs.asks |= it.reads.drain(..).any(|read| read().says().is_some());
            Some((it.agent, Doing::of(&it.attention, it.signs)?))
        };
        all.into_iter().filter_map(read).collect()
    };
    cx.background_executor().spawn(read).await
}

struct Seen {
    agent: Agent<TabId>,
    attention: Attention,
    signs: Signs,
    reads: Vec<Read>,
}

impl Workspace {
    /// A tab with an agent in it, or with a question of one's.
    fn seen(&self, tab: &overterm_layout::Tab, cx: &App) -> Option<Seen> {
        const ASK: [Source; 2] = [Source::Tool, Source::Terraform];
        let panes: Vec<&Pane> =
            tab.panes.leaves().iter().filter_map(|it| self.panes.get(it)).collect();
        let attention = self.attention(tab.id).cloned().unwrap_or_default();
        let agent = panes.iter().find_map(|it| it.agent()).map(known);
        let looked = |it: &&Pane| it.looked.as_ref().is_some_and(|it| it.asks.says().is_some());
        let asks_now = panes.iter().any(|it| it.over.is_some() || looked(it))
            || ASK.iter().any(|from| attention.standing(*from).is_some());
        if agent.is_none() && !asks_now {
            return None;
        }
        // One that is stopped says nothing, however long it is waited for.
        let is_stopped = self.is_suspended(tab);
        let is_claude = agent == Some(overterm_agents::card::Agent::Claude);
        let signs = Signs {
            asks: asks_now && !is_stopped,
            hooks_say_it_works: false,
            tells_progress: !is_stopped && (is_claude || panes.iter().any(|it| it.gives_signs)),
            has_hooks: false,
            is_running: agent.is_some(),
        };
        let wants = attention.mark() == Mark::Waiting && !signs.asks && !is_stopped;
        let with_agents = panes.iter().filter(|it| wants && it.agent().is_some());
        let shows = with_agents.filter_map(|it| Some(it.terminal()?.read(cx).shows()));
        let reads = shows.map(|it| Box::new(asks(it)) as Read).collect();
        let name = agent.map_or("An agent", |it| it.product()).to_owned();
        let agent = Agent { tab: tab.id, name, title: tab.title().to_owned() };
        let attention = if is_stopped { Attention::default() } else { attention };
        Some(Seen { agent, attention, signs, reads })
    }

    /// In the strip while the app waits, and whether an agent keeps it by a question.
    pub(crate) fn waits_to_quit(cx: &App) -> Option<(SharedString, bool)> {
        let Waiting { wait, state, .. } = waiting(cx)?;
        let words = wait.words(state, cx.background_executor().now());
        Some((words.into(), matches!(state, State::Held(_))))
    }

    /// Who is waited for, each to go to, and what there is to do about it.
    pub(crate) fn quitting_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Waiting { agents, .. }) = waiting(cx) else { return };
        let all = [
            (&agents.work, "working"),
            (&agents.ask, "needs you"),
            (&agents.say_nothing, "not waited for"),
        ];
        let all = all.into_iter().flat_map(|(all, does)| all.iter().map(move |it| (it, does)));
        let all: Vec<_> =
            all.map(|(it, does)| (it.tab, format!("{}: {does}", it.said()))).collect();
        let mut entries: Vec<Entry> = Vec::new();
        for (tab, said) in all {
            // It may be another window's.
            let goes = Self::line(said, cx, move |_, _, cx| cx.defer(move |cx| go_to_tab(tab, cx)));
            entries.push(goes.into());
        }
        if !entries.is_empty() {
            entries.push(Entry::Line);
        }
        entries.push(Self::line("Don’t Quit", cx, |_, _, cx| cx.defer(stay)).into());
        entries.push(Self::line("Quit Now…", cx, |_, _, cx| cx.defer(quit)).into());
        self.open_menu(entries, at, window, cx);
    }
}
