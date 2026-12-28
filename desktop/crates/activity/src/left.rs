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
use overterm_agents::attention::Source;
use overterm_agents::shown;
use overterm_layout::PaneId;
use overterm_terminal::{PaneEvent, TerminalPane};
use overterm_window::window_of;

use crate::hands::place_of;
use crate::reads::Reads;
use crate::saying::{Said, say_on};

/// A command that has run so long may be an agent that is there to stay.
const BEGUN: Duration = Duration::from_secs(3);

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
        self.holding.update(cx, |it, _| it.entered(tag.clone()));
        let hears = move |_: Entity<TerminalPane>, event: &PaneEvent, cx: &mut App| {
            let PaneEvent::Said(Event::Command(mark)) = event else { return };
            if let CommandStep::End { exit_code: Some(code), ran: Some(ran), .. } = &mark.step {
                reads.holding.update(cx, |it, _| it.finished(&tag, *code, *ran));
            }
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
        told: impl Fn(Said, &mut App) + 'static,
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
                    let at = (place.tab, place.pane);
                    let news = say_on(place.window, at, Source::LeftBehind, &words, cx);
                    said.borrow_mut().push((place.pane, run.tab));
                    if let Some(left) = news {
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
