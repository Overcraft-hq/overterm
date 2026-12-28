//! The prompts that wait for each pane's agent, and the moment that one goes: when the
//! agent's own hooks say that its turn is over, and nothing is asked in its tab. What holds
//! one is `overterm_agents::queue`'s to say; this knows the panes, and looks again when
//! anything about them is another.
//!
//! A prompt goes by the window's one way for words to an agent (`reply_with_lines`), which
//! reads the screen as it types: nothing goes into a question, or into a shell.

mod sheet;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, Context, Entity, EntityId, Focusable as _, Task, WeakEntity, Window,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_agents::attention::{Mark, Source};
use overterm_agents::hooks::{Agent, Event, Phase};
use overterm_agents::queue::{Held, Kept, Now, Pane, Queue, when};
use overterm_field::here;
use overterm_layout::PaneId;
use overterm_terminal::TerminalPane;
use overterm_window::{Answered, Word, WordIs, Workspace, window_of, windows};

use crate::tasks::say_of;
use sheet::{Sheet, SheetEvent};

/// After one that couldn't be typed the next try waits so long.
const AGAIN: Duration = Duration::from_secs(2);
/// A clock on the wall may be set, and a computer may sleep: it is looked at so often.
const CLOCK: Duration = Duration::from_secs(20);

/// One for the app.
#[derive(Default)]
pub struct Prompts {
    panes: HashMap<EntityId, Waiting>,
    /// The panes are looked at once this update is over.
    is_due: bool,
    /// Until they are to be looked at again, whatever happens meanwhile.
    next: Option<Task<()>>,
}

/// What is known of a pane, and what waits for it.
struct Waiting {
    terminal: WeakEntity<TerminalPane>,
    queue: Queue,
    /// As its hooks have it.
    agent: Option<Agent>,
    /// Since when that agent runs.
    began: Option<Instant>,
    /// As it was looked at last.
    held: Option<Held>,
    /// Why the last one wasn't typed, and until when there is no other try.
    refused: Option<(&'static str, Instant)>,
    /// One is being typed.
    is_going: bool,
    /// Of one that went long after its time.
    late: Option<String>,
}

impl Waiting {
    fn of(terminal: WeakEntity<TerminalPane>) -> Self {
        Self {
            terminal,
            queue: Queue::default(),
            agent: None,
            began: None,
            held: None,
            refused: None,
            is_going: false,
            late: None,
        }
    }

    /// Why nothing goes now, as the sheet and the pane's bar say it.
    fn why(&self) -> Option<String> {
        let refused = self.refused.map(|it| it.0.to_owned());
        let held = self.held.filter(|it| *it != Held::Empty);
        refused.or_else(|| Some(held?.words(Timestamp::now(), &TimeZone::system())))
    }
}

/// What the windows say of a pane.
struct Stands {
    pane: PaneId,
    has_agent: bool,
    began: Option<Instant>,
    mark: Mark,
    asks_terraform: bool,
}

fn stands(terminal: &Entity<TerminalPane>, cx: &App) -> Option<Stands> {
    windows(cx).into_iter().find_map(|window| {
        let window = window.read(cx).ok()?;
        let pane = window.pane_of(terminal)?;
        let tab = window.tabs().of_pane(pane)?.id;
        let attention = window.attention(tab);
        let mark = attention.map(|it| (it.mark(), it.from()));
        let mark = match mark {
            // The agent's own word that it waits for the next prompt: its hooks say whether
            // that is all.
            Some((Mark::Waiting, None | Some(Source::Hook | Source::Screen))) => Mark::None,
            Some((mark, _)) => mark,
            None => Mark::None,
        };
        let mut all = window.runs_since();
        Some(Stands {
            pane,
            has_agent: window.has_agent(pane),
            began: all.find(|it| it.0 == terminal).and_then(|it| it.1),
            mark,
            asks_terraform: attention.is_some_and(|it| it.standing(Source::Terraform).is_some()),
        })
    })
}

impl Prompts {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self::default())
    }

    fn of(&mut self, terminal: &Entity<TerminalPane>, cx: &mut Context<Self>) -> &mut Waiting {
        let id = terminal.entity_id();
        self.panes.entry(id).or_insert_with(|| {
            let gone = cx.observe_release(terminal, move |this, _, _| {
                this.panes.remove(&id);
            });
            gone.detach();
            Waiting::of(terminal.downgrade())
        })
    }

    /// The hooks of the agent in a pane said something.
    pub fn hears(&mut self, terminal: &Entity<TerminalPane>, event: Event, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let stands = stands(terminal, cx);
        let it = self.of(terminal, cx);
        let agent = Agent::after(it.agent.take(), event, now);
        let asks = agent.asks("Claude");
        it.agent = Some(agent);
        if it.began.is_none() {
            it.began = stands.as_ref().and_then(|it| it.began);
        }
        if let Some(Stands { pane, .. }) = stands {
            tells(pane, asks, cx);
        }
        self.soon(cx);
    }

    /// Something of a window is another.
    pub fn soon(&mut self, cx: &mut Context<Self>) {
        if self.panes.is_empty() || std::mem::replace(&mut self.is_due, true) {
            return;
        }
        // A window that is at work now can't be read before it is done.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.look(cx));
        });
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.is_due = false;
        let now = Now { clock: Timestamp::now(), at: cx.background_executor().now() };
        let mut next: Option<Duration> = None;
        let mut is_other = false;
        let ids: Vec<EntityId> = self.panes.keys().copied().collect();
        for id in ids {
            let Some(it) = self.panes.get_mut(&id) else { continue };
            let Some(terminal) = it.terminal.upgrade() else { continue };
            let Some(stands) = stands(&terminal, cx) else { continue };
            let is_another = it.began.is_some() && it.began != stands.began;
            if it.agent.is_some() && (!stands.has_agent || is_another) {
                // Its run is over. What is left wasn't meant for whatever runs there next.
                (it.agent, it.began, it.refused) = (None, None, None);
                it.queue.is_paused |= !it.queue.prompts().is_empty();
                tells(stands.pane, None, cx);
            } else if it.agent.is_some() {
                it.began = stands.began;
            }
            let before = (it.held, it.refused.is_some());
            it.refused = it.refused.filter(|it| it.1 > now.at);
            let pane = Pane {
                agent: it.agent.as_ref(),
                mark: stands.mark,
                asks_terraform: stands.asks_terraform,
                // Nothing pins a pane to a cluster here yet, nor locks one.
                is_production: false,
                is_locked: false,
            };
            it.held = it.queue.held(&pane, now);
            let wait = match (it.held, it.refused) {
                (None, Some((_, until))) => Some(until.saturating_duration_since(now.at)),
                (None, None) if !it.is_going => {
                    self.sends(id, stands.pane, now, cx);
                    is_other = true;
                    continue;
                }
                (Some(Held::Settles), _) => Some(Duration::from_millis(500)),
                (Some(Held::Until(at)), _) => {
                    let left = at.duration_since(now.clock).unsigned_abs();
                    Some(left.clamp(Duration::from_millis(100), CLOCK))
                }
                _ => None,
            };
            is_other |= before != (it.held, it.refused.is_some());
            next = next.into_iter().chain(wait).min();
        }
        self.next = next.map(|wait| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| this.soon(cx));
            })
        });
        if is_other {
            changed(cx);
        }
    }

    /// Types the first that may go.
    fn sends(&mut self, id: EntityId, pane: PaneId, now: Now, cx: &mut Context<Self>) {
        let Some(it) = self.panes.get_mut(&id) else { return };
        let zone = TimeZone::system();
        let due = it.queue.prompts().iter().find_map(|it| it.due.map(|it| it.at));
        let Some((text, late)) = it.queue.take(now, &zone) else { return };
        let due = late.and(due).and_then(|it| Timestamp::from_second(it).ok());
        it.late = due.map(|due| {
            let (due, now) = (when(due, now.clock, &zone), when(now.clock, now.clock, &zone));
            format!(
                "“{}” went at {now}, and its time was {due}: the agent was busy then, or the \
                     computer slept.",
                start(&text)
            )
        });
        it.is_going = true;
        let typed = window_of(pane, cx).and_then(|window| {
            window.update(cx, |it, _, cx| it.reply_with_lines(pane, &text, cx)).ok()
        });
        cx.spawn(async move |this, cx| {
            let answered = match typed {
                Some(typed) => typed.await,
                None => Answered::Gone,
            };
            let _ = this.update(cx, |this, cx| this.sent(id, pane, answered, cx));
        })
        .detach();
    }

    fn sent(&mut self, id: EntityId, pane: PaneId, answered: Answered, cx: &mut Context<Self>) {
        let until = cx.background_executor().now() + AGAIN;
        let Some(it) = self.panes.get_mut(&id) else { return };
        it.is_going = false;
        let why = match answered {
            Answered::Done => None,
            // It stands in the agent's field, so it isn't one of these any more; and another
            // would be typed behind it.
            Answered::Unsent => {
                it.queue.is_paused = true;
                let words = Answered::Unsent.says().unwrap_or_default();
                cx.defer(move |cx| {
                    let Some(window) = window_of(pane, cx) else { return };
                    let _ = window.update(cx, |it, window, cx| {
                        say_of("Queued prompts", it, words.to_owned(), window, cx);
                    });
                });
                None
            }
            Answered::Changed | Answered::Unseen => Some("waits: the agent asks you something"),
            Answered::Busy => Some("waits for the answer before it"),
            Answered::Suspended => Some("held: its tab is suspended"),
            Answered::Gone => Some("held: no agent runs there"),
            Answered::ByLines => Some("held: the agent takes only one line at a time"),
        };
        if let Some(why) = why {
            it.queue.put_back();
            (it.refused, it.late) = (Some((why, until)), None);
        }
        changed(cx);
        self.soon(cx);
    }

    /// A word for the pane's bar.
    pub fn says_of(&self, terminal: &Entity<TerminalPane>) -> Option<Word> {
        let it = self.panes.get(&terminal.entity_id())?;
        let many = it.queue.prompts().len();
        if many == 0 {
            return None;
        }
        let word = match it.held {
            Some(Held::Until(at)) => {
                let at = when(at, Timestamp::now(), &TimeZone::system());
                format!("{many} queued, next {at}")
            }
            Some(Held::Paused) => format!("{many} queued, paused"),
            _ => format!("{many} queued"),
        };
        let why = it.why().unwrap_or_else(|| "sending…".into());
        let says = format!("Prompts for this pane’s agent: {why}. Press to see them.");
        Some(Word { word: word.into(), says: says.into(), is: WordIs::Opens })
    }

    /// Its hooks say that it is at work: what is typed now would be in the way of that.
    pub fn works(&self, terminal: &Entity<TerminalPane>) -> bool {
        let it = self.panes.get(&terminal.entity_id());
        it.and_then(|it| it.agent.as_ref()).is_some_and(|it| it.phase == Phase::Working)
    }

    /// `text` goes to that pane's agent after those that wait there. `false`: no more are
    /// held.
    pub fn adds(
        &mut self,
        terminal: &Entity<TerminalPane>,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        self.of(terminal, cx);
        self.change(terminal.entity_id(), |it| it.add_lines(text), cx).unwrap_or_default()
    }

    fn queue(&self, id: EntityId) -> Option<&Waiting> {
        self.panes.get(&id)
    }

    /// Changes what waits for a pane.
    pub fn change<R>(
        &mut self,
        id: EntityId,
        change: impl FnOnce(&mut Queue) -> R,
        cx: &mut Context<Self>,
    ) -> Option<R> {
        let done = change(&mut self.panes.get_mut(&id)?.queue);
        changed(cx);
        self.soon(cx);
        cx.notify();
        Some(done)
    }

    /// What of it is there the next time.
    pub fn kept(&self, terminal: &Entity<TerminalPane>) -> Option<serde_json::Value> {
        let kept = self.panes.get(&terminal.entity_id())?.queue.kept()?;
        serde_json::to_value(kept).ok()
    }

    /// Those of the last time, in the pane that was theirs.
    pub fn restores(
        &mut self,
        terminal: &Entity<TerminalPane>,
        kept: serde_json::Value,
        is_its_agents: bool,
        cx: &mut Context<Self>,
    ) {
        if let Ok(kept) = serde_json::from_value::<Kept>(kept) {
            self.of(terminal, cx).queue = Queue::restored(kept, is_its_agents);
            self.soon(cx);
        }
    }
}

/// The tab says what its agent's hooks ask, or no more.
fn tells(pane: PaneId, asks: Option<String>, cx: &mut Context<Prompts>) {
    cx.defer(move |cx| {
        let Some(window) = window_of(pane, cx) else { return };
        let _ = window.update(cx, |it, window, cx| match &asks {
            Some(words) => {
                it.tell(pane, Source::Hook, Mark::Waiting, words, window, cx);
            }
            None => it.tell_no_more(pane, Source::Hook, cx),
        });
    });
}

/// The bars say another number, and the session has others to keep.
fn changed(cx: &mut Context<Prompts>) {
    cx.notify();
    cx.defer(|cx| {
        for window in windows(cx) {
            let _ = window.update(cx, |_, _, cx| cx.notify());
        }
    });
}

/// The first words of a prompt.
fn start(text: &str) -> String {
    const MOST: usize = 40;
    let line = text.lines().next().unwrap_or_default();
    match line.char_indices().nth(MOST) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line.to_owned(),
    }
}

/// The sheet with what waits for a pane, and room for another.
pub fn show(
    prompts: &Entity<Prompts>,
    pane: PaneId,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let terminal = workspace.terminals().map(|it| it.1);
    let terminal = terminal.into_iter().find(|it| workspace.pane_of(it) == Some(pane)).cloned();
    let Some(terminal) = terminal.filter(|_| !workspace.has_sheet()) else { return };
    let tab = workspace.tabs().of_pane(pane).map(|it| it.title().to_owned()).unwrap_or_default();
    prompts.update(cx, |it, cx| {
        it.of(&terminal, cx);
        it.soon(cx);
    });
    let theme = *workspace.theme();
    let sheet = cx.new(|cx| Sheet::new(prompts, terminal.entity_id(), tab, theme, cx));
    let hears = here::subscribe(&sheet, window, cx, |it, _, event, window, cx| match event {
        SheetEvent::Closed => it.hide_sheet(window, cx),
        SheetEvent::Said(field, said) => it.field_said(field, said, cx),
    });
    // It ends with the sheet.
    hears.detach();
    let first = sheet.read(cx).focus_handle(cx);
    workspace.show_sheet(sheet, first, window, cx);
}

/// Of a press on the word in a pane's bar.
pub fn show_of(prompts: &Entity<Prompts>, terminal: &Entity<TerminalPane>, cx: &mut App) {
    let pane = windows(cx).into_iter().find_map(|it| it.read(cx).ok()?.pane_of(terminal));
    let Some(pane) = pane else { return };
    let Some(window) = window_of(pane, cx) else { return };
    let _ = window.update(cx, |it, window, cx| show(prompts, pane, it, window, cx));
}
