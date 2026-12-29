//! A verb from the key to its end. The process is read anew when it is asked
//! about, and once more when that is answered: what is another by then, or
//! falls under another rule, gets nothing, and that is said. What was asked
//! about is what is sent to, by the number and the start that the list showed.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use futures::channel::oneshot;
use ghostty_vt::{Key, Modifiers};
use gpui::{App, AsyncApp, AsyncWindowContext, Context, PromptLevel, WeakEntity, Window};
use jiff::Timestamp;
use overterm_activity::context::Context as Known;
use overterm_activity::owner::Owners;
use overterm_activity::policy::{Action, Policy, Route, Rule, Verb};
use overterm_activity::port_free::{self, Freeing, Reading, Stopped, Stopping, interrupt_refusal};
use overterm_activity::ports::{
    self, AIR_PLAY_SETTINGS, Listening, Plan, PortRow, Step as Frees, holders,
};
use overterm_activity::process::{Id, Os};
use overterm_activity::question::{Closes, Question, Questions, TYPED_ABOVE, quoted, scope};
use overterm_activity::row::Row;
use overterm_activity::several::{Checked, Errand, Pick, Refused, Told};
use overterm_activity::signal::{Aim, Answer, Priority, Signal};
use overterm_activity::signals::Signals;
use overterm_activity::snapshot::{Demand, Snapshot};
use overterm_activity::sockets::Protocol;
use overterm_activity::subject::{Known as Held, Subject};
use overterm_activity::text::{count, displayed, folder_name};
use overterm_window::{Confirmation, Shade};

use crate::hands::{Place, place_of};
use crate::holding::Holding;
use crate::keys::{NO_PROCESS_OF_YOURS, NOTHING_CHOSEN, ONE_ROW};
use crate::page::ActivityPage;
use crate::reads::Reads;
use crate::verbs::{ELSEWHERE, NONE_CERTAIN, Wish, is_there_already, refusal};

/// What came of it is said for so long.
const SAID: Duration = Duration::from_secs(6);
const LOOKS_EVERY: Duration = Duration::from_secs(1);

/// Why nothing was done, or not all.
enum No {
    /// The person said so.
    Asked,
    /// Before anything was asked: a line under the list is enough.
    Why(String),
    /// After a yes: a title and what is below it, over the window.
    Told(String, String),
}

/// What is said once it is done; none where a watch says it.
type Done = Result<Option<String>, No>;

impl No {
    fn told(title: &str, why: impl Into<String>) -> Self {
        Self::Told(title.to_owned(), why.into())
    }
}

/// The computer as it is now, read for one question.
struct Now {
    snapshot: Arc<Snapshot>,
    context: Arc<Known>,
    owners: Owners,
    held: Held,
}

impl Now {
    fn subject(&self, id: Id) -> Option<Subject> {
        Subject::read(id, &self.snapshot, &self.owners, &self.context, &self.held)
    }

    fn policy(&self) -> Policy {
        Policy { os: self.snapshot.os, user: self.snapshot.user }
    }

    fn rule(&self, verb: Verb, subject: &Subject) -> Rule {
        self.policy().rule(verb, &subject.target, subject.parent_target.as_ref())
    }

    fn questions(&self) -> Questions {
        Questions::here(self.snapshot.os)
    }

    fn scope(&self, subject: &Subject) -> String {
        let tab = subject.tab.and_then(|it| self.context.tab(it));
        let Some(tab) = tab else { return "Outside every tab".to_owned() };
        let checkout = tab.checkout.as_deref().map(folder_name);
        scope(tab.title.as_str(), checkout, subject.agent)
    }

    /// What goes with a pane's shell.
    fn closes(&self, subject: &Subject, place: Option<&Place>) -> Closes<'_> {
        let title = subject.tab.and_then(|it| self.context.tab(it));
        match place {
            Some(it) if it.is_split => Closes::Pane,
            _ => Closes::Tab(title.map_or("", |it| it.title.as_str())),
        }
    }

    fn holders(&self, port: u16, protocol: Protocol) -> Vec<Id> {
        holders(protocol, port, &self.snapshot).into_iter().map(|it| it.holder).collect()
    }
}

/// What is looked at after a signal went.
enum Watched {
    Process(Stopped),
    /// The port that `freed` held. `write`: what was interrupted over that one,
    /// which nobody is to force then.
    Port {
        port: u16,
        protocol: Protocol,
        freed: Id,
        write: Option<String>,
    },
}

/// One errand, with all it needs of the page and the app.
struct Run {
    page: WeakEntity<ActivityPage>,
    reads: Reads,
    cx: AsyncWindowContext,
}

impl ActivityPage {
    /// Does what a key or a line of the menu says to what is chosen: one
    /// process, or with one question all of them.
    pub(crate) fn wish(&mut self, wish: Wish, window: &Window, cx: &mut Context<Self>) {
        let mut chosen = self.chosen();
        let mut seen = HashSet::new();
        chosen.retain(|it| seen.insert(*it));
        match (chosen.as_slice(), self.part().listing.chosen.len()) {
            (_, 0) => self.refuse(NOTHING_CHOSEN, cx),
            ([id], 1) => self.act(wish, *id, window, cx),
            ([], _) => self.refuse(NO_PROCESS_OF_YOURS, cx),
            (all, _) if wish == Wish::Keep => self.keep(all, window, cx),
            (all, _) => match together(wish) {
                Some(errand) => self.act_on_all(errand, all, window, cx),
                None => self.refuse(ONE_ROW, cx),
            },
        }
    }

    /// Does what the person wants of one process, having asked where that is to
    /// be asked.
    pub(crate) fn act(&mut self, wish: Wish, id: Id, window: &Window, cx: &mut Context<Self>) {
        match wish {
            Wish::Keep => self.keep(&[id], window, cx),
            Wish::StopCertain => self.stop_certain(id, window, cx),
            _ => self.run(window, cx, async move |run| run.act(wish, id).await),
        }
    }

    /// Whatever ends it with the least harm, also of one that the page hasn't.
    pub(crate) fn end(&mut self, id: Id, window: &Window, cx: &mut Context<Self>) {
        self.act(Wish::End, id, window, cx);
    }

    /// The same for every one of them, with one question.
    fn act_on_all(&mut self, errand: Errand, all: &[Id], window: &Window, cx: &mut Context<Self>) {
        let rows: Vec<_> = all.iter().filter_map(|it| self.row(*it)).collect();
        let aims = rows.iter().map(|it| aim(it)).collect();
        let names = rows.iter().map(|it| (it.id(), it.name().to_owned())).collect();
        let told = Told { names, ..Told::default() };
        self.run(window, cx, async move |run| run.act_on_all(errand, aims, told).await);
    }

    /// These, which an earlier run left.
    pub(crate) fn stop_these(
        &mut self,
        all: Vec<(Aim, String)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let names = all.iter().map(|(aim, name)| (aim.id, name.clone())).collect();
        let aims = all.into_iter().map(|it| it.0).collect();
        let told = Told { names, ..Told::default() };
        let errand = Errand::Stop(Pick::Bulk);
        self.run(window, cx, async move |run| run.act_on_all(errand, aims, told).await);
    }

    /// All that was certainly left behind where that one is listed.
    fn stop_certain(&mut self, id: Id, window: &Window, cx: &mut Context<Self>) {
        let Some((census, row)) = self.census().cloned().zip(self.row(id).cloned()) else {
            return self.refuse("It has ended", cx);
        };
        let all = census.certain_beside(&row);
        if all.is_empty() {
            return self.refuse(NONE_CERTAIN, cx);
        }
        let (aims, told) = (all.iter().map(|it| aim(it)).collect(), census.left_in(&row));
        let told = Told::left_in(&told, &all);
        let errand = Errand::Stop(Pick::Certain);
        self.run(window, cx, async move |run| run.act_on_all(errand, aims, told).await);
    }

    /// Those of them that were left behind aren't any more, as long as they run.
    fn keep(&mut self, ids: &[Id], window: &Window, cx: &mut Context<Self>) {
        let left = ids.iter().filter_map(|it| self.row(*it)).filter(|it| it.is_left_behind());
        let left: Vec<_> = left.map(|it| (it.id(), it.name().to_owned())).collect();
        let said = match left.as_slice() {
            [] => return self.refuse("Keep is for Left Behind’s rows: none is selected", cx),
            [(id, name)] => format!("Kept {}: it is yours to keep running", quoted(name, *id)),
            all => format!("Kept {} processes: they are yours to keep running", all.len()),
        };
        self.run(window, cx, async move |run| {
            let ids: Vec<Id> = left.iter().map(|it| it.0).collect();
            run.holding(|it| it.keep(&ids));
            // Whoever reads knows of it by now.
            let _ = run.page.update(&mut run.cx, |it, cx| it.ask(cx));
            Ok(Some(said))
        });
    }

    /// Whoever holds the port lets it go, by that one's own verb.
    pub(crate) fn free(&mut self, row: PortRow, window: &Window, cx: &mut Context<Self>) {
        self.run(window, cx, async move |run| run.free(row).await);
    }

    /// The same from the bar of a pane, for what that pane runs alone.
    pub(crate) fn free_in_pane(
        &mut self,
        tag: Arc<str>,
        port: Listening,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.run(window, cx, async move |run| run.free_in_pane(&tag, &port).await);
    }

    /// Everything that was stopped from here goes on.
    pub(crate) fn resume_all(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.run(window, cx, async move |run| run.resume_all().await);
    }

    fn run(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        does: impl AsyncFnOnce(&mut Run) -> Done + 'static,
    ) {
        if std::mem::replace(&mut self.is_acting, true) {
            const ONE: &str = "One is being asked about already";
            return match self.is_shown {
                true => self.refuse(ONE, cx),
                false => self.tell("It wasn’t done".to_owned(), ONE.to_owned(), cx),
            };
        }
        let reads = self.reads.clone();
        // To its end even where the page goes away meanwhile: what was stopped has
        // to be known.
        let work = cx.spawn_in(window, async move |page, cx| {
            let mut run = Run { page: page.clone(), reads, cx: cx.clone() };
            let mut done = does(&mut run).await;
            let _ = page.update(cx, |it, cx| {
                it.is_acting = false;
                // Asked for over another tab: the page isn't there to say it on.
                if let (Err(No::Why(why)), false) = (&done, it.is_shown) {
                    done = Err(No::Told("It wasn’t done".to_owned(), why.clone()));
                }
                match &done {
                    Ok(Some(said)) => it.say(said.clone(), cx),
                    Err(No::Why(why)) => it.refuse(why.clone(), cx),
                    Ok(None) | Err(No::Asked | No::Told(..)) => {}
                }
            });
            if let Err(No::Told(title, why)) = done {
                let answer = cx.update(|window, cx| {
                    window.prompt(PromptLevel::Info, &title, Some(&why), &["OK"], cx)
                });
                // Until it is read.
                if let Ok(answer) = answer {
                    let _ = answer.await;
                }
            }
        });
        work.detach();
    }

    /// What became of it, for a moment.
    pub(crate) fn say(&mut self, words: String, cx: &mut Context<Self>) {
        self.done = Some(words);
        self.watching = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAID).await;
            let _ = this.update(cx, |this, cx| {
                this.done = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Looks after what was sent a signal, and says what it sees. `sent`: when,
    /// on the clock of the processes' starts.
    fn watch(&mut self, watched: Watched, sent: u64, cx: &mut Context<Self>) {
        let sampler = self.reads.readings.read(cx).sampler().clone();
        self.done = Some(watched.begins());
        // The panes that have it say so too.
        let pills = self.reads.pills.clone();
        let port = watched.port();
        if let Some(port) = port {
            let looks = LOOKS_EVERY * Stopped::LOOKS;
            let words = watched.begins();
            pills.update(cx, |it, cx| it.frees(port, words, Shade::Waits, looks, cx));
        }
        self.watching = Some(cx.spawn(async move |this, cx| {
            let watched = Arc::new(watched);
            for look in 1..=Stopped::LOOKS {
                cx.background_executor().timer(LOOKS_EVERY).await;
                let (sampler, watched) = (sampler.clone(), watched.clone());
                let seen = cx.background_executor().spawn(async move {
                    let snapshot = sampler.census(LOOKS_EVERY * 9 / 10)?;
                    watched.now(&snapshot, sent, look == Stopped::LOOKS)
                });
                if let Some((said, went_well)) = seen.await {
                    if let Some(port) = port {
                        let shade = if went_well { Shade::Good } else { Shade::Waits };
                        let words = said.clone();
                        pills.update(cx, |it, cx| {
                            it.frees(port, words, shade, Duration::ZERO, cx);
                        });
                    }
                    let _ = this.update(cx, |this, cx| {
                        if !this.is_shown && !went_well {
                            this.tell("It was asked to stop".to_owned(), said.clone(), cx);
                        }
                        this.say(said, cx);
                    });
                    return;
                }
            }
            // The system says nothing: neither does the page.
            let _ = this.update(cx, |this, cx| {
                this.done = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Watched {
    fn of(subject: &Subject) -> Self {
        Self::Process(Stopped {
            id: subject.aim.id,
            name: subject.name.clone(),
            path: subject.aim.path.as_deref().map(Arc::from),
            parent: subject.parent.map_or(0, |it| it.pid),
            ports: subject.listening.clone(),
        })
    }

    fn port(&self) -> Option<(u16, Protocol)> {
        match self {
            Self::Process(_) => None,
            Self::Port { port, protocol, .. } => Some((*port, *protocol)),
        }
    }

    fn begins(&self) -> String {
        match self {
            Self::Process(it) => it.label(Stopping::Waiting),
            Self::Port { port, .. } => Freeing::Waiting.label(*port),
        }
    }

    /// None while there is nothing to say yet; else that, and whether it is what the
    /// person wanted.
    fn now(&self, snapshot: &Snapshot, sent: u64, is_last: bool) -> Option<(String, bool)> {
        match self {
            Self::Process(it) => {
                let state = it.now(snapshot, sent, is_last);
                (state != Stopping::Waiting).then(|| (it.label(state), state == Stopping::Stopped))
            }
            Self::Port { port, protocol, freed, write } => {
                let holders: Vec<Id> =
                    holders(*protocol, *port, snapshot).into_iter().map(|it| it.holder).collect();
                let state = Freeing::of(&holders, Some(*freed), sent, is_last);
                let said = state.label(*port);
                let is_same = state == Freeing::StillHeld(Some(freed.pid));
                let said = match (state, write) {
                    (Freeing::Waiting, _) => return None,
                    (_, Some(write)) if is_same => {
                        format!("{said} — “{}” is still stopping", displayed(write))
                    }
                    _ if is_same => format!("{said} — Force Quit… (K)"),
                    _ => said,
                };
                Some((said, state == Freeing::Free))
            }
        }
    }
}

/// A question of the core's, as the window asks it. `ends`: something is gone
/// after it, so Return isn't a yes.
fn confirmation(question: Question, ends: bool) -> Confirmation {
    Confirmation {
        title: question.title.into(),
        scope: question.scope.map(Into::into),
        is_grave: question.is_critical,
        lines: question.detail.lines().map(|it| it.to_owned().into()).collect(),
        typed: question.typed_count.map(|it| it.to_string().into()),
        button: question.button.into(),
        is_destructive: ends,
        ..Confirmation::default()
    }
}

fn typed(reaches: usize) -> Option<usize> {
    (reaches > TYPED_ABOVE).then_some(reaches)
}

fn ended(id: Id) -> No {
    No::Why(format!("It has ended: pid {} isn’t the process listed any more", id.pid))
}

const NOT_SENT: &str = "Not sent";

impl Run {
    /// Reads the computer, away from the interface.
    async fn now(&mut self) -> Result<Now, No> {
        let reads = self.reads.clone();
        let (sampler, held) =
            self.app(|cx| (reads.readings.read(cx).sampler().clone(), reads.known(cx)));
        let read = self.cx.background_executor().spawn(async move {
            let snapshot = sampler.look_up(&Demand::everything(), Duration::ZERO, |_| true)?;
            let context = sampler.context();
            let owners = Owners::of(&snapshot, &context);
            Some(Now { snapshot, context, owners, held })
        });
        let why = "The processes couldn’t be read now: nothing was done";
        let now = read.await.ok_or_else(|| No::Why(why.to_owned()))?;
        let reads = self.reads.clone();
        self.app(|cx| reads.observe(&now.snapshot, cx));
        Ok(now)
    }

    /// The process as it is now, if it is what was asked about still.
    async fn again(
        &mut self,
        verb: Verb,
        rule: &Rule,
        asked: &Subject,
    ) -> Result<(Now, Subject), No> {
        let name = displayed(&asked.name);
        let now = self.now().await?;
        let Some(subject) = now.subject(asked.aim.id) else {
            let why = format!("“{name}” ended while you were asked: nothing was sent.");
            return Err(No::told(NOT_SENT, why));
        };
        if now.rule(verb, &subject) != *rule {
            let why = format!(
                "What “{name}” is changed while you were asked: nothing was sent — ask again to be \
                 asked about what it is now."
            );
            return Err(No::told(NOT_SENT, why));
        }
        Ok((now, subject))
    }

    async fn ask(&mut self, question: Question, ends: bool) -> Result<(), No> {
        let (says, answer) = oneshot::channel();
        let asked = self.page.update_in(&mut self.cx, |page, window, cx| {
            let answered = move |yes, _: &mut Window, _: &mut App| {
                let _ = says.send(yes);
            };
            page.window.update(cx, |it, cx| {
                it.confirm(confirmation(question, ends), answered, window, cx);
            })
        });
        match (asked, answer.await) {
            (Ok(Ok(())), Ok(true)) => Ok(()),
            _ => Err(No::Asked),
        }
    }

    /// The pane that a process is in.
    fn place(&mut self, subject: &Subject) -> Option<Place> {
        let tag = subject.pane.clone()?;
        let hands = self.reads.hands.clone();
        self.app(|cx| place_of(&tag, &hands, cx))
    }

    /// With no window at work: each of them can be read, and it goes on where
    /// the page's own is closed.
    fn app<R>(&mut self, does: impl FnOnce(&mut App) -> R) -> R {
        let app: &mut AsyncApp = &mut self.cx;
        app.update(does)
    }

    /// Done by the core's one way, away from the interface.
    async fn send<R: Send + 'static>(
        &mut self,
        send: impl FnOnce(&Signals) -> R + Send + 'static,
    ) -> R {
        let hands = self.reads.hands.clone();
        let signals = self.app(|cx| hands.signals(cx));
        self.cx.background_executor().spawn(async move { send(&signals) }).await
    }

    fn holding<R>(&mut self, change: impl FnOnce(&mut Holding) -> R) -> R {
        let holding = self.reads.holding.clone();
        self.app(|cx| holding.update(cx, |it, cx| it.changes(cx, change)))
    }

    /// Has the lists show what was just done.
    async fn show(&mut self) {
        let _ = self.now().await;
    }

    // One process.

    async fn act(&mut self, wish: Wish, id: Id) -> Done {
        let (mut wish, mut id, mut is_forced) = (wish, id, false);
        loop {
            let now = self.now().await?;
            let subject = now.subject(id).ok_or_else(|| ended(id))?;
            let verb = match wish {
                Wish::End => Verb::to_stop(&subject.target),
                Wish::Verb(verb) => verb,
                Wish::Lower(_) => Verb::LowerPriority,
                // The page's own to do.
                Wish::Keep | Wish::StopCertain => return Err(No::Asked),
            };
            let rule = now.rule(verb, &subject);
            if let Some(why) = refusal(&rule) {
                let name = quoted(&subject.name, id);
                return Err(No::Why(format!("Overterm doesn’t do that to {name}: {why}")));
            }
            if verb == Verb::StopParent {
                // Asked about as what it is itself.
                id = subject.parent.ok_or_else(|| ended(id))?;
                wish = Wish::Verb(Verb::Stop);
                continue;
            }
            let is_kill = matches!(verb, Verb::ForceQuit | Verb::Send(Signal::Kill));
            // Windows has nothing milder that could be tried first.
            let has_milder = now.snapshot.os != Os::Windows;
            if is_kill && has_milder && !is_forced && !self.holding(|it| it.was_asked(id)) {
                match self.stop_first(&now, &subject).await? {
                    true => wish = Wish::End,
                    false => is_forced = true,
                }
                continue;
            }
            return self.one(wish, verb, rule, now, subject).await;
        }
    }

    /// Before the first Force Quit: whether to ask it to stop first.
    async fn stop_first(&mut self, now: &Now, subject: &Subject) -> Result<bool, No> {
        let (title, detail) = now.questions().stop_first(subject);
        let answers = ["Stop", "Force Quit", "Cancel"];
        let answer = self.cx.update(|window, cx| {
            window.prompt(PromptLevel::Critical, title, Some(&detail), &answers, cx)
        });
        match answer.map_err(|_| No::Asked)?.await {
            Ok(0) => Ok(true),
            Ok(1) => Ok(false),
            _ => Err(No::Asked),
        }
    }

    async fn one(&mut self, wish: Wish, verb: Verb, rule: Rule, now: Now, asked: Subject) -> Done {
        match rule {
            Rule::Allowed { action: Action::Suspend, asks, .. } => {
                self.suspend(verb, rule, asks, now, asked).await
            }
            Rule::Allowed { action: Action::Resume, asks, .. } => {
                self.resume(verb, rule, asks, now, asked).await
            }
            Rule::Allowed { action: Action::Background, .. } => {
                self.set_priority(Priority::Background, &now, &asked).await
            }
            Rule::Allowed { action: Action::NormalPriority, .. } => {
                self.set_priority(Priority::Normal, &now, &asked).await
            }
            Rule::Allowed { action: Action::LowerPriority, .. } => {
                let Wish::Lower(step) = wish else { return Err(No::Asked) };
                if let Some(why) = is_there_already(step, asked.nice) {
                    return Err(No::Why(why));
                }
                let nice = step.from(asked.nice);
                let scope = Some(now.scope(&asked));
                self.ask(now.questions().lower_priority(&asked, nice, scope), false).await?;
                let (now, _) = self.again(verb, &rule, &asked).await?;
                self.set_priority(Priority::Nice(nice), &now, &asked).await
            }
            Rule::Route {
                route: route @ (Route::SuspendTab | Route::ResumeTab | Route::SuspendPane),
                asks,
            } => self.by_its_tab(verb, rule, route, asks, now, asked).await,
            _ => {
                let place = self.place(&asked);
                let closes = now.closes(&asked, place.as_ref());
                let reaches = match rule {
                    Rule::Allowed { action: Action::SignalTree(_), .. } => {
                        asked.stopped_with_it().count() + 1
                    }
                    Rule::Allowed { action: Action::SignalGroup(_), .. } => {
                        asked.group_members.len() + 1
                    }
                    _ => 1,
                };
                let scope = Some(now.scope(&asked));
                let question = now.questions().of(verb, &rule, &asked, scope, closes);
                let question = question.ok_or_else(|| No::Why(ELSEWHERE.to_owned()))?;
                let question = Question { typed_count: typed(reaches), ..question };
                self.ask(question, true).await?;
                let (now, subject) = self.again(verb, &rule, &asked).await?;
                self.perform(&rule, &now, &asked, &subject, None).await
            }
        }
    }

    /// What `rule` says, to what was asked about. `subject`: the same as it is
    /// `now`. `port`: what is watched instead of the process.
    async fn perform(
        &mut self,
        rule: &Rule,
        now: &Now,
        asked: &Subject,
        subject: &Subject,
        port: Option<Watched>,
    ) -> Done {
        let (aim, id) = (asked.aim.clone(), asked.aim.id);
        // Before anything is sent: who starts later came after it.
        let sent = now.snapshot.now.clock;
        let at = Timestamp::now();
        let questions = now.questions();
        let refused = |answer: &Answer| match questions.answer(answer, id.pid) {
            Some(why) => Err(No::told(NOT_SENT, why)),
            None => Ok(()),
        };
        let mut asks_to_stop = true;
        match rule {
            Rule::Allowed { action: Action::InterruptPane, .. } => {
                self.type_interrupt(now, asked, subject)?;
                self.holding(|it| it.sent([id], "Ctrl-C", at));
            }
            Rule::Allowed { action: Action::Signal(signal), .. } => {
                let signal = *signal;
                refused(&self.send(move |it| it.send(signal, &aim)).await)?;
                self.holding(|it| it.sent([id], &format!("SIG{}", signal.name()), at));
                asks_to_stop = matches!(signal, Signal::Terminate | Signal::Interrupt);
                let may_live_on = matches!(
                    signal,
                    Signal::User1 | Signal::User2 | Signal::Stop | Signal::Continue
                );
                if may_live_on {
                    let name = quoted(&asked.name, id);
                    self.show().await;
                    return Ok(Some(format!("Sent SIG{} to {name}", signal.name())));
                }
            }
            Rule::Allowed { action: action @ (Action::QuitApp | Action::ForceQuitApp), .. } => {
                let force = *action == Action::ForceQuitApp;
                refused(&self.send(move |it| it.quit(&aim, force)).await)?;
                self.holding(|it| it.sent([id], if force { "Force Quit" } else { "Quit" }, at));
                asks_to_stop = !force;
            }
            Rule::Allowed { action: Action::SignalTree(signal), .. } => {
                let (signal, aims) = (*signal, Subject::tree_to_send(asked, subject));
                let answers = self.send(move |it| it.send_to_each(signal, &aims)).await;
                self.note_sent(&answers, signal, at);
                let left = unsent(&answers, &questions);
                if !left.is_empty() {
                    let went = answers.len() - left.len();
                    let title = format!("Sent to {went} of {}", answers.len());
                    if went == 0 {
                        return Err(No::Told(title, left.join("\n")));
                    }
                    self.tell(&title, &left.join("\n"));
                }
            }
            Rule::Allowed { action: Action::SignalGroup(signal), .. } => {
                let signal = *signal;
                let shown: HashSet<Id> = asked.group_members.iter().map(|it| it.aim.id).collect();
                let shown_in_group = shown.clone();
                // Its providers are part of the change, whoever joined.
                let is_write = asked.target.is_terraform() && signal == Signal::Interrupt;
                let answer = self.send(move |it| match is_write {
                    true => it.interrupt_group(&aim),
                    false => it.send_to_group(signal, &aim, &shown),
                });
                refused(&answer.await)?;
                let all = shown_in_group.into_iter().chain([id]);
                self.holding(|it| it.sent(all, &format!("SIG{}", signal.name()), at));
            }
            Rule::Route { route: Route::ClosePane, .. } => {
                let gone = || No::told("Not closed", "Its pane is gone.");
                let place = self.place(subject).ok_or_else(gone)?;
                let ends = place.window.update(&mut self.cx, |it, window, cx| {
                    it.pane_ended(place.pane, window, cx);
                });
                ends.map_err(|_| gone())?;
                return Ok(None);
            }
            _ => return Err(No::Why(ELSEWHERE.to_owned())),
        }
        if asks_to_stop {
            self.holding(|it| it.asked(id));
        }
        let watched = port.unwrap_or_else(|| Watched::of(asked));
        let _ = self.page.update(&mut self.cx, |it, cx| it.watch(watched, sent, cx));
        Ok(None)
    }

    /// Those that it reached end by it, should they end.
    fn note_sent(&mut self, answers: &[(Aim, Answer)], signal: Signal, at: Timestamp) {
        let went = answers.iter().filter(|it| it.1.was_sent()).map(|it| it.0.id);
        let went: Vec<Id> = went.collect();
        self.holding(|it| it.sent(went, &format!("SIG{}", signal.name()), at));
    }

    /// Ctrl-C as a key of the pane, as long as that is the one's still.
    fn type_interrupt(&mut self, now: &Now, asked: &Subject, subject: &Subject) -> Result<(), No> {
        const NOT: &str = "Not interrupted";
        let table = &now.snapshot.table;
        let process = table.get(asked.aim.id);
        let foreground = process.and_then(|it| it.terminal_group);
        let leader = foreground.and_then(|it| table.with_pid(it));
        let leader = leader.map(|it| now.snapshot.name(it.id));
        if let Some(why) = interrupt_refusal(asked, process, foreground, leader) {
            return Err(No::told(NOT, why));
        }
        let gone = || No::told(NOT, "Its pane is gone: nothing was typed.");
        let place = self.place(subject).ok_or_else(gone)?;
        self.app(|cx| {
            place.terminal.update(cx, |it, cx| it.press(Key::C, Modifiers::CONTROL, cx));
        });
        Ok(())
    }

    /// Something went, but not all: said beside what goes on.
    fn tell(&mut self, title: &str, why: &str) {
        let told = self.cx.update(|window, cx| {
            let answer = window.prompt(PromptLevel::Info, title, Some(why), &["OK"], cx);
            cx.background_executor().spawn(answer).detach();
        });
        drop(told);
    }

    // Those that are held.

    async fn suspend(
        &mut self,
        verb: Verb,
        rule: Rule,
        asks: bool,
        now: Now,
        asked: Subject,
    ) -> Done {
        const NOT: &str = "Not suspended";
        let (members, names) = (asked.to_suspend(), asked.names());
        let mut sends = members.clone();
        let mut clock = now.snapshot.now.clock;
        if asks || members.len() > 1 {
            let question = now.questions().suspend(&asked, &members, Some(now.scope(&asked)));
            let question = Question { typed_count: typed(members.len()), ..question };
            self.ask(question, false).await?;
            let (now, subject) = self.again(verb, &rule, &asked).await?;
            // Those that were shown, and are to be stopped still.
            let still: HashSet<Id> = subject.to_suspend().into_iter().map(|it| it.id).collect();
            sends.retain(|it| still.contains(&it.id));
            clock = now.snapshot.now.clock;
        }
        let answers = self.send(move |it| it.suspend(&sends)).await;
        let stopped: Vec<(Aim, String)> = answers
            .iter()
            .filter(|it| it.1.was_sent())
            .map(|(aim, _)| (aim.clone(), names.get(&aim.id).cloned().unwrap_or_default()))
            .collect();
        let count = stopped.len();
        self.holding(|it| it.held.suspended(stopped, clock));
        if count == 0 {
            let first = answers.first().map(|it| &it.1);
            let why = first.and_then(|it| now.questions().answer(it, asked.aim.id.pid));
            return Err(No::told(NOT, why.unwrap_or_else(|| "Nothing was stopped.".to_owned())));
        }
        self.show().await;
        let name = quoted(&asked.name, asked.aim.id);
        Ok(Some(with_tree("Suspended", &name, count)))
    }

    async fn resume(
        &mut self,
        verb: Verb,
        rule: Rule,
        asks: bool,
        now: Now,
        asked: Subject,
    ) -> Done {
        let id = asked.aim.id;
        let listed = self.holding(|it| it.held.to_resume(id));
        if listed.is_empty() {
            let why = overterm_activity::policy::words::NOT_STOPPED_HERE;
            return Err(No::Why(why.to_owned()));
        }
        let name = quoted(&asked.name, id);
        if asks || listed.len() > 1 {
            let title = match listed.len() {
                1 => format!("Resume {name}?"),
                all => format!("Resume {name} and its tree — {all} processes?"),
            };
            let question = now.questions().resume(title, &listed, Some(now.scope(&asked)));
            self.ask(question, false).await?;
            self.again(verb, &rule, &asked).await?;
        }
        let gone = self.go_on(&listed, &now).await?;
        Ok(Some(with_tree("Resumed", &name, gone)))
    }

    async fn resume_all(&mut self) -> Done {
        let listed = self.holding(|it| it.members());
        let now = self.now().await?;
        match listed.len() {
            0 => return Err(No::Why("Nothing is suspended from here".to_owned())),
            1 => {}
            all => {
                let title = format!("Resume the {all} processes you suspended from Activity?");
                self.ask(now.questions().resume(title, &listed, None), false).await?;
            }
        }
        let gone = self.go_on(&listed, &now).await?;
        Ok(Some(format!("Resumed {}", count(gone, "process", "processes"))))
    }

    /// Lets those go on that are held still, and says of how many that was so.
    async fn go_on(&mut self, listed: &[(Aim, String)], now: &Now) -> Result<usize, No> {
        let aims: Vec<Aim> = listed.iter().map(|it| it.0.clone()).collect();
        let still = self.holding(|it| it.held.still_held(&aims));
        if still.is_empty() {
            let why = "None of them is Activity’s to continue any more: each was continued or \
                       ended while you were asked.";
            return Err(No::told("Not resumed", why));
        }
        let let_go = aims.len() - still.len();
        let answers = self.send(move |it| it.send_to_each(Signal::Continue, &still)).await;
        let clock = now.snapshot.now.clock;
        self.holding(|it| it.held.answered(&answers, clock));
        let went = answers.iter().filter(|it| it.1.was_sent()).count();
        let mut lines = unsent(&answers, &now.questions());
        if let_go > 0 {
            let let_go = count(let_go, "process was", "processes were");
            lines.push(format!("{let_go} continued or ended while you were asked: left alone."));
        }
        if !lines.is_empty() {
            let title = format!("Resumed {went} of {}", aims.len());
            if went == 0 {
                return Err(No::Told(title, lines.join("\n")));
            }
            self.tell(&title, &lines.join("\n"));
        }
        self.show().await;
        Ok(went)
    }

    /// The shell of a pane, or its job, which are stopped with the pane.
    async fn by_its_tab(
        &mut self,
        verb: Verb,
        rule: Rule,
        route: Route,
        asks: bool,
        now: Now,
        asked: Subject,
    ) -> Done {
        let gone = || No::told("Not changed", "Its tab is gone.");
        let title = asked.tab.and_then(|it| now.context.tab(it));
        let title = displayed(title.map_or("", |it| it.title.as_str()));
        if asks {
            let (questions, scope) = (now.questions(), Some(now.scope(&asked)));
            let question = match route {
                Route::SuspendPane => Some(questions.suspend_pane(&asked, &title, scope)),
                _ => questions.of(verb, &rule, &asked, scope, Closes::Tab(&title)),
            };
            self.ask(question.ok_or(No::Asked)?, false).await?;
            self.again(verb, &rule, &asked).await?;
        }
        let place = self.place(&asked).ok_or_else(gone)?;
        let done = place.window.update(&mut self.cx, |it, window, cx| match route {
            Route::SuspendTab => it.suspend(place.tab, window, cx),
            Route::ResumeTab => it.resume(place.tab, window, cx),
            _ => it.suspend_pane(place.pane, window, cx),
        });
        done.map_err(|_| gone())?;
        // Where it couldn't be, the tab's window says so.
        Ok(match route {
            Route::ResumeTab => Some(format!("Resumed the tab “{title}”")),
            _ => None,
        })
    }

    async fn set_priority(&mut self, priority: Priority, now: &Now, asked: &Subject) -> Done {
        let (aim, id) = (asked.aim.clone(), asked.aim.id);
        let answer = self.send(move |it| it.set_priority(priority, &aim)).await;
        if let Some(why) = now.questions().answer(&answer, id.pid) {
            return Err(No::told("Not changed", why));
        }
        let name = quoted(&asked.name, id);
        let clock = now.snapshot.now.clock;
        let said = match priority {
            Priority::Background => {
                self.holding(|it| it.held.put_in_background(id, clock));
                format!("{name} runs in the background")
            }
            Priority::Normal => {
                self.holding(|it| it.held.runs_normally(id));
                format!("{name} runs normally again")
            }
            Priority::Nice(_) if now.snapshot.os == Os::Windows => {
                format!("{name} runs below what is normal")
            }
            Priority::Nice(nice) => format!("{name} runs at nice {nice}"),
        };
        self.show().await;
        Ok(Some(said))
    }

    // Several.

    async fn check(&mut self, errand: Errand, aims: Vec<Aim>) -> Result<(Now, Checked), No> {
        let now = self.now().await?;
        let of = |now: &Now| {
            let Now { snapshot, context, owners, held } = now;
            Checked::of(errand, &aims, snapshot, owners, context, held)
        };
        let checked = of(&now);
        Ok((now, checked))
    }

    async fn act_on_all(&mut self, errand: Errand, aims: Vec<Aim>, mut told: Told) -> Done {
        let (now, asked) = self.check(errand, aims).await?;
        for one in &asked.refused {
            told.names.entry(one.aim.id).or_insert_with(|| one.name.clone());
        }
        let os = now.snapshot.os;
        let Some(question) = asked.question(errand, os, &told) else {
            let lines: Vec<_> = asked.refused.iter().take(20).map(Refused::line).collect();
            return Err(No::Told(
                "None of them can be done that together".into(),
                lines.join("\n"),
            ));
        };
        self.ask(question, errand != Errand::Suspend).await?;
        let (now, checked) = self.check(errand, asked.send.clone()).await?;
        let Checked { send, refused } = asked.at_button(checked);
        let total = send.len() + refused.len();
        let (signal, at) = (errand.signal(os), Timestamp::now());
        let answers = self.send(move |it| match errand {
            // Each alone: a tree is suspended by its own verb.
            Errand::Suspend => {
                send.iter().flat_map(|aim| it.suspend(std::slice::from_ref(aim))).collect()
            }
            _ => it.send_to_each(signal, &send),
        });
        let answers: Vec<(Aim, Answer)> = answers.await;
        if errand != Errand::Suspend {
            self.note_sent(&answers, signal, at);
        }
        let sent: Vec<&Aim> = answers.iter().filter(|it| it.1.was_sent()).map(|it| &it.0).collect();
        let clock = now.snapshot.now.clock;
        self.holding(|it| {
            for aim in &sent {
                match errand {
                    Errand::Stop(_) => it.asked(aim.id),
                    Errand::ForceQuit => {}
                    Errand::Suspend => {
                        let name = told.names.get(&aim.id).cloned().unwrap_or_default();
                        it.held.suspended(vec![((*aim).clone(), name)], clock);
                    }
                }
            }
        });
        let done = match errand {
            Errand::Stop(_) => "Asked to stop:",
            Errand::ForceQuit => "Force quit",
            Errand::Suspend => "Suspended",
        };
        let sent = sent.len();
        let said = match sent == total {
            true => format!("{done} {}", count(total, "process", "processes")),
            false => format!("{done} {sent} of {total}"),
        };
        let left = if told.place.is_some() { " left behind" } else { "" };
        let said = said + left;
        self.show().await;
        let mut lines: Vec<_> =
            refused.iter().take(20).map(|it| format!("Not sent — {}", it.line())).collect();
        lines.extend(unsent(&answers, &now.questions()));
        if lines.is_empty() {
            return Ok(Some(said));
        }
        Err(No::Told(said, lines.join("\n")))
    }

    // A port.

    async fn free(&mut self, row: PortRow) -> Done {
        const NOT: &str = "Not freed";
        let why = |it: String| No::Why(it);
        let none = || why("Only a listening port is freed".to_owned());
        let now = self.now().await?;
        let (port, protocol) = (row.port, row.protocol.ok_or_else(none)?);
        let mut step = row.step(now.snapshot.os).ok_or_else(none)?;
        let held = now.holders(port, protocol);
        if let Frees::Refused(it) = &step {
            return Err(why(format!("Overterm doesn’t free :{port} from here: {it}")));
        }
        if let Some(said) = ports::changed(&row, &step, &held, &now.snapshot) {
            return Err(why(said));
        }
        if let (Frees::StopService(job), Some(holder)) = (&step, row.holder) {
            // A program says itself which job it is of.
            let (sources, label) = (self.reads.sources.clone(), job.label.clone());
            let pid =
                self.cx.background_executor().spawn(async move { sources.job_process(&label) });
            if !ports::runs(holder, pid.await, &now.snapshot.table) {
                step = Frees::Stop(holder);
            }
        }
        match step {
            Frees::Stop(_) => {}
            Frees::StopForward { pid, .. } => {
                let question = step.question(&row, &now.snapshot).ok_or(No::Asked)?;
                self.ask(question, true).await?;
                let hands = self.reads.hands.clone();
                if self.app(|cx| hands.stop_forward(pid, cx)) {
                    self.show().await;
                    return Ok(Some(format!("Stopped the forward on :{port}")));
                }
                return Err(No::told(NOT, "The forward ended or was started again meanwhile."));
            }
            Frees::StopContainer { ref name, .. } => {
                let hands = self.reads.hands.clone();
                let mark = self.app(|cx| hands.may_stop_container(name, cx)).map_err(why)?;
                let mut question = step.question(&row, &now.snapshot).ok_or(No::Asked)?;
                question.scope = match (mark, question.scope) {
                    (Some(mark), Some(scope)) => Some(format!("{mark} · {scope}")),
                    (mark, scope) => mark.or(scope),
                };
                self.ask(question, true).await?;
                let stops = self.app(|cx| hands.stop_container(name, cx)).await;
                stops.map_err(|it| No::told(NOT, it))?;
                self.show().await;
                return Ok(Some(format!("Stopped {name}, which had :{port}")));
            }
            Frees::Disconnect { pid, ref name } => {
                let question = step.question(&row, &now.snapshot).ok_or(No::Asked)?;
                self.ask(question, true).await?;
                let hands = self.reads.hands.clone();
                self.app(|cx| hands.disconnect(pid, cx)).map_err(|it| No::told(NOT, it))?;
                self.show().await;
                return Ok(Some(format!("Disconnected {name}, which had :{port}")));
            }
            _ => return self.by_a_command(&step, &row, &now).await,
        }
        let plan = |now: &Now, held: &[Id]| {
            let Now { snapshot, context, owners, held: known } = now;
            Plan::new(&row, held, snapshot, owners, context, known)
        };
        let gone = || why(format!(":{port}’s holder ended: nothing was asked, nothing done."));
        let asked = plan(&now, &held).ok_or_else(gone)?;
        if let Some(it) = refusal(&asked.rule) {
            let (title, detail) = port_free::refusal(&it, port);
            return Err(why(format!("{title}: {detail}")));
        }
        let place = self.place(&asked.subject);
        let closes = now.closes(&asked.subject, place.as_ref());
        let scope = Some(now.scope(&asked.subject));
        let question = asked.question(&now.questions(), scope, closes);
        self.ask(question.ok_or_else(|| why(ELSEWHERE.to_owned()))?, true).await?;
        let now = self.now().await?;
        let held = now.holders(port, protocol);
        let again = plan(&now, &held);
        if let Some(it) = asked.changed(again.as_ref(), &held) {
            return Err(No::told(NOT, it));
        }
        let again = again.ok_or(No::Asked)?;
        let is_above = asked.holder != asked.subject.aim.id;
        let write = is_above.then(|| asked.subject.name.clone());
        let watched = Watched::Port { port, protocol, freed: asked.holder, write };
        self.perform(&again.rule, &now, &asked.subject, &again.subject, Some(watched)).await
    }

    /// By the rule for a pane's bar: what isn't that pane's any more, or was
    /// made to outlive it, isn't freed from there.
    async fn free_in_pane(&mut self, tag: &str, listed: &Listening) -> Done {
        const NOT: &str = "Not freed";
        let (port, id) = (listed.port, listed.holder);
        let read = |now: &Now| {
            // Who has the keyboard there is in the reading.
            port_free::read(id, tag, &now.snapshot, &now.context, &now.held, None)
        };
        let now = self.now().await?;
        let name = displayed(&listed.process);
        let asked = match read(&now) {
            Reading::Holder(it) => it,
            Reading::Ended { now } => {
                let whose = now.map(|it| format!("Its pid is “{}”’s now: ", displayed(&it)));
                let why = format!("{}nothing was asked, nothing sent.", whose.unwrap_or_default());
                return Err(No::told(&format!("“{name}” on :{port} has ended"), sentence(&why)));
            }
            Reading::Elsewhere => {
                let why = format!(
                    "What holds :{port} isn’t this pane’s now: nothing was asked, nothing sent."
                );
                return Err(No::told(&format!("“{name}” no longer runs in this pane"), why));
            }
        };
        let refused = |why: &str| {
            let (title, detail) = port_free::refusal(why, port);
            No::Told(title, detail)
        };
        let rule = asked.rule(now.policy());
        if let Some(why) = refusal(&rule) {
            return Err(refused(&why));
        }
        let place = self.place(&asked.subject);
        let closes = now.closes(&asked.subject, place.as_ref());
        let scope = Some(now.scope(&asked.subject));
        let question = asked.question(&rule, port, &now.questions(), scope, closes);
        self.ask(question.ok_or_else(|| refused(ELSEWHERE))?, true).await?;
        let now = self.now().await?;
        let again = read(&now);
        if let Some(why) = asked.changed(&rule, &again, port, now.policy()) {
            return Err(No::told(NOT, why));
        }
        let Reading::Holder(again) = again else { return Err(No::Asked) };
        let write = asked.holds.is_some().then(|| asked.subject.name.clone());
        let watched = Watched::Port { port, protocol: listed.protocol, freed: id, write };
        self.perform(&rule, &now, &asked.subject, &again.subject, Some(watched)).await
    }

    /// What frees it is typed where the person sees it, or lies in the system's
    /// settings.
    async fn by_a_command(&mut self, step: &Frees, row: &PortRow, now: &Now) -> Done {
        if self.reads.is_isolated && (step.is_run() || *step == Frees::AirPlay) {
            return Err(No::Why("A test’s Overterm changes nothing of the system’s".to_owned()));
        }
        let question = step.question(row, &now.snapshot).ok_or(No::Asked)?;
        self.ask(question, step.is_run()).await?;
        if *step == Frees::AirPlay {
            let _ = self.cx.update(|_, cx| cx.open_url(AIR_PLAY_SETTINGS));
            return Ok(None);
        }
        let line = step.command(row, &now.snapshot).ok_or(No::Asked)?;
        let (hands, is_run) = (self.reads.hands.clone(), step.is_run());
        let _ = self.page.update_in(&mut self.cx, |page, window, cx| {
            page.with_window(window, cx, move |it, window, cx| {
                hands.type_in_new_tab(line, is_run, it, window, cx);
            });
        });
        Ok(None)
    }
}

/// It begins as one does.
fn sentence(words: &str) -> String {
    let mut rest = words.chars();
    rest.next().map_or_else(String::new, |first| first.to_uppercase().chain(rest).collect())
}

/// Whom it didn't reach, a line each.
fn unsent(answers: &[(Aim, Answer)], questions: &Questions) -> Vec<String> {
    let line = |(aim, answer): &(Aim, Answer)| {
        let pid = aim.id.pid;
        questions.answer(answer, pid).map(|why| format!("pid {pid}: {why}"))
    };
    answers.iter().filter_map(line).collect()
}

fn with_tree(done: &str, name: &str, count: usize) -> String {
    match count {
        0 | 1 => format!("{done} {name}"),
        _ => format!("{done} {name} and {} of its tree", count - 1),
    }
}

fn aim(row: &Row) -> Aim {
    Aim::new(row.id(), row.path().map(str::to_owned))
}

/// What the page can do to several with one question.
fn together(wish: Wish) -> Option<Errand> {
    match wish {
        Wish::End => Some(Errand::Stop(Pick::Picked)),
        Wish::Verb(Verb::ForceQuit) => Some(Errand::ForceQuit),
        Wish::Verb(Verb::Suspend | Verb::Resume) => Some(Errand::Suspend),
        _ => None,
    }
}
