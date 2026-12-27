//! What an agent left running when it ended: the tab says so, and the Inbox
//! with it. An agent's end is seen in what runs in its pane, which is read when
//! a command begins and ends there, and otherwise only while somebody looks.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AsyncApp, Entity};
use overterm_activity::context::{Context, TabId};
use overterm_activity::left_behind::{AgentRun, Ledger, note};
use overterm_activity::snapshot::{Demand, Level, Snapshot};
use overterm_agents::attention::{Mark, Source};
use overterm_agents::shown;
use overterm_layout::PaneId;
use overterm_terminal::{PaneEvent, TerminalPane};
use overterm_window::window_of;

use crate::hands::place_of;
use crate::reads::Reads;

/// A command that has run so long may be an agent that is there to stay.
const BEGUN: Duration = Duration::from_secs(3);

/// Something was said of a tab: which one, and whether its mark is another by it.
pub struct LeftRunning {
    pub tab: overterm_layout::TabId,
    pub is_marked: bool,
}

/// What the person wants of it, by the settings of now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Minds {
    /// Agents are looked after at all.
    pub looks: bool,
    pub tells: bool,
}

/// A read of the computer and what was known of the app then.
type Read = (Arc<Snapshot>, Arc<Context>);

impl Reads {
    /// Everything that runs, read now, away from the interface. What is held or
    /// left has taken it.
    pub(crate) async fn whole(&self, cx: &mut AsyncApp) -> Option<Read> {
        self.read_now(Demand::everything(), cx).await
    }

    async fn read_now(&self, demand: Demand, cx: &mut AsyncApp) -> Option<Read> {
        let sampler = cx.update(|cx| self.readings.read(cx).sampler().clone());
        let reads = sampler.clone();
        let read = async move { reads.look_up(&demand, Duration::ZERO, |_| true) };
        let snapshot = cx.background_executor().spawn(read).await?;
        cx.update(|cx| {
            self.observe(&snapshot, cx);
            let mut context = (*sampler.context()).clone();
            self.holding.read(cx).fill(&mut context);
            Some((snapshot, Arc::new(context)))
        })
    }

    /// Looks after the agents of a pane from now on: `tag` is what its programs
    /// carry. Without it nobody would know that one was there.
    pub fn follows(
        &self,
        pane: &Entity<TerminalPane>,
        tag: Arc<str>,
        minds: impl Fn(&App) -> Minds + Clone + 'static,
        cx: &mut App,
    ) {
        use ghostty_vt::{CommandStep, Event};
        let reads = self.clone();
        let hears = move |_: Entity<TerminalPane>, event: &PaneEvent, cx: &mut App| {
            let PaneEvent::Said(Event::Command(mark)) = event else { return };
            let after = match &mark.step {
                CommandStep::Output { command } => {
                    let agent = command.as_deref().and_then(overterm_layout::Agent::of);
                    if command.is_some() && agent.is_none() {
                        return;
                    }
                    BEGUN
                }
                CommandStep::End { .. } if reads.holding.read(cx).may_have_ended(&tag) => {
                    Ledger::SETTLE
                }
                _ => return,
            };
            if !minds(cx).looks {
                return;
            }
            let (reads, tag) = (reads.clone(), tag.clone());
            cx.spawn(async move |cx| {
                cx.background_executor().timer(after).await;
                let tab = cx.update(|cx| {
                    let context = reads.readings.read(cx).sampler().context();
                    context.pane(&tag).map(|it| it.tab)
                });
                if let Some(tab) = tab {
                    // What it says is taken as every reading is.
                    let _ = reads.read_now(of(tab), cx).await;
                }
            })
            .detach();
        };
        cx.subscribe(pane, hears).detach();
    }

    /// Says from now on what an agent left. `told` hears of what is news to the
    /// person.
    pub fn tells_what_agents_left(
        &self,
        minds: impl Fn(&App) -> Minds + 'static,
        told: impl Fn(LeftRunning, &mut App) + 'static,
        cx: &mut App,
    ) {
        let (reads, minds, told) = (self.clone(), Rc::new(minds), Rc::new(told));
        // Where it is said, until all of it has ended.
        let said: Rc<RefCell<Vec<(PaneId, TabId)>>> = Rc::default();
        let stands = said.clone();
        cx.subscribe(&self.holding, move |_, run: &AgentRun, cx| {
            let (reads, run) = (reads.clone(), run.clone());
            let (minds, told, said) = (minds.clone(), told.clone(), said.clone());
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Ledger::SETTLE).await;
                let Some((snapshot, context)) = reads.read_now(of(run.tab), cx).await else {
                    return;
                };
                cx.update(|cx| {
                    let left =
                        reads.holding.update(cx, |it, _| it.settled(&run, &snapshot, &context));
                    if left.is_empty() || !minds(cx).tells {
                        return;
                    }
                    let Some(place) = place_of(&run.tag, &reads.hands, cx) else { return };
                    let words = shown::line(&note(run.agent, &left));
                    let news = place.window.update(cx, |it, window, cx| {
                        let mark = |it: &overterm_window::Workspace| {
                            it.attention(place.tab).map(|it| it.mark()).unwrap_or_default()
                        };
                        let before = mark(it);
                        let (from, done) = (Source::LeftBehind, Mark::Done);
                        let is_news = it.tell(place.pane, from, done, &words, window, cx);
                        is_news
                            .then(|| LeftRunning { tab: place.tab, is_marked: mark(it) != before })
                    });
                    said.borrow_mut().push((place.pane, run.tab));
                    if let Ok(Some(left)) = news {
                        told(left, cx);
                    }
                });
            })
            .detach();
        })
        .detach();
        let holding = self.holding.clone();
        cx.observe(&self.readings, move |readings, cx| {
            if stands.borrow().is_empty() {
                return;
            }
            let Some(snapshot) = readings.read(cx).sampler().latest() else { return };
            let is_over = |it: &mut (PaneId, TabId)| holding.read(cx).left_in(it.1, &snapshot) == 0;
            let over: Vec<_> = stands.borrow_mut().extract_if(.., is_over).collect();
            for (pane, _) in over {
                if let Some(window) = window_of(pane, cx) {
                    let _ = window.update(cx, |it, _, cx| {
                        it.tell_no_more(pane, Source::LeftBehind, cx);
                    });
                }
            }
        })
        .detach();
    }
}

fn of(tab: TabId) -> Demand {
    Demand::of(&[Level::Panes(Some([tab].into()))])
}
