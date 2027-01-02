//! A lock that somebody left behind, taken away: only the one that stopped a plan which was
//! begun here, and only by a person who types the root's name. What may hold it, and that it
//! is still there, is looked at before the question and again after it.

use gpui::{AnyElement, Context, Window, prelude::*};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use overterm_field::here;
use overterm_terraform::disk::Root;
use overterm_terraform::lock::Lock;
use overterm_terraform::said::escaped;
use overterm_terraform_run::session::{PlanNow, PlanRun};
use overterm_terraform_run::{Held, NotUnlocked};
use overterm_window::push;

use crate::asking::Yes;
use crate::known::Shared;
use crate::page::wide;
use crate::plan::{Of, PlanView, Shows, sentence};
use crate::reading::{Overview, name};

fn now() -> ZonedDateTime {
    Timestamp::now().to_zoned_datetime(TimeZone::system())
}

/// How far it is with the lock of a plan.
pub(crate) enum Unlocking {
    /// It is looked at, asked about or taken away.
    Goes(&'static str),
    Gone(String),
    /// It stays, or nobody knows, and why.
    Not(String),
}

impl PlanView {
    /// The lock that stopped the plan that is shown. One of an agent's plan, or of another
    /// window's, isn't this window's to take away.
    pub fn stopped_by(&self) -> Option<(PlanRun, Lock)> {
        let Shows::Plan(run, _) = &self.shows else { return None };
        let PlanNow::Failed(failure) = run.now() else { return None };
        let lock = failure.told.lock.clone()?;
        self.is_begun_here(run).then(|| (run.clone(), lock))
    }

    pub fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((run, lock)) = self.stopped_by() else { return };
        if matches!(self.unlocks.get(run.id()), Some(Unlocking::Goes(_) | Unlocking::Gone(_))) {
            return;
        }
        let id = run.id().to_owned();
        self.unlocks.insert(id.clone(), Unlocking::Goes("Looking who has it…"));
        let (root, shared) = (self.root_of(&run), self.app.read(cx).shared.clone());
        let held = cx.background_executor().spawn(async move { root.held(&shared, &lock).await });
        cx.spawn_in(window, async move |this, cx| {
            let held = held.await;
            let _ = here::update(&this, cx, |this, window, cx| match held {
                Ok(held) => this.ask_to_unlock(run, held, window, cx),
                Err(why) => this.unlocked(id, Unlocking::Not(why), cx),
            });
        })
        .detach();
        cx.notify();
    }

    fn unlocked(&mut self, id: String, how: Unlocking, cx: &mut Context<Self>) {
        self.unlocks.insert(id, how);
        cx.notify();
    }

    fn ask_to_unlock(
        &mut self,
        run: PlanRun,
        held: Held,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let question = held.question(&now());
        let typed = Yes::to(&question).typed;
        let answered =
            move |this: &mut Self, yes: bool, _: &mut Window, cx: &mut Context<Self>| match yes {
                true => this.take_away(&run, held, typed, cx),
                false => _ = this.unlocks.remove(run.id()),
            };
        self.question(&question, None, answered, window, cx);
    }

    /// Whatever is shown by now: it goes to its end once it was agreed to.
    fn take_away(&mut self, run: &PlanRun, held: Held, typed: String, cx: &mut Context<Self>) {
        let (id, root) = (run.id().to_owned(), self.root_of(run));
        self.unlocks.insert(id.clone(), Unlocking::Goes("Taking it away…"));
        let shared = self.app.read(cx).shared.clone();
        let said = {
            let (lock, place) = (held.lock(), run.place());
            let who = escaped(lock.who.as_deref().unwrap_or("somebody"));
            let (state, id) = (name(place.name()), escaped(&lock.id));
            format!(
                "The state of {state} is unlocked: the lock {id}, {who}’s, is gone. Plan again."
            )
        };
        let gone = cx
            .background_executor()
            .spawn(async move { root.take_away(&shared, held, &typed).await });
        cx.spawn(async move |this, cx| {
            let how = match gone.await {
                Ok(()) => Unlocking::Gone(said),
                Err(why) => Unlocking::Not(why),
            };
            let _ = this.update(cx, |this, cx| this.unlocked(id, how, cx));
        })
        .detach();
    }

    /// Beside the root's name, where there is a lock to take away.
    pub fn unlock_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (run, _) = self.stopped_by()?;
        let words = match self.unlocks.get(run.id()) {
            Some(Unlocking::Gone(_)) => return None,
            Some(Unlocking::Goes(words)) => words,
            Some(Unlocking::Not(_)) | None => "Force Unlock…",
        };
        let goes = matches!(self.unlocks.get(run.id()), Some(Unlocking::Goes(_)));
        let button = push(words, false, &self.theme)
            .debug_selector(|| "unlock".into())
            .when(goes, |it| it.opacity(0.5))
            .on_click(cx.listener(|this, _, window, cx| this.unlock(window, cx)));
        Some(button.into_any_element())
    }

    /// Who has it, and what has become of it.
    pub fn lock_drawn(&self) -> Vec<AnyElement> {
        let theme = &self.theme;
        let Some((run, lock)) = self.stopped_by() else { return Vec::new() };
        let who = format!("{}. The lock’s ID is {}.", lock.said(&now()), escaped(&lock.id));
        let how = match self.unlocks.get(run.id()) {
            Some(Unlocking::Gone(words)) => Some((words, theme.green_text)),
            Some(Unlocking::Not(why)) => Some((why, theme.orange_text)),
            Some(Unlocking::Goes(_)) | None => None,
        };
        let how = how.map(|(words, tone)| wide(words.clone(), tone).into_any_element());
        [wide(who, theme.text2).into_any_element()].into_iter().chain(how).collect()
    }
}

impl Of {
    /// Its checkout, and its root as the folder says it now, if that is still the state that
    /// was planned.
    pub fn again(&self, shared: &Shared) -> Result<(std::sync::Arc<Overview>, Root), String> {
        let gone = || format!("{} can’t be read.", name(&self.place.root));
        let overview = self.overview(shared).ok_or_else(gone)?;
        let root = overview.checkout.root(&self.place.root).ok_or_else(gone)?;
        match root.workspace.name() == Some(&self.place.workspace) {
            true => Ok((overview, root)),
            false => Err(sentence(&NotUnlocked::Moved.to_string())),
        }
    }

    async fn held(&self, shared: &Shared, lock: &Lock) -> Result<Held, String> {
        let (overview, root) = self.again(shared)?;
        let folder = overview.folder(&self.place.root);
        let program = shared.program(&folder, root.wanted.pin.is_some()).await?;
        let judged = || self.judged(shared, &overview);
        let held = program.held(&overview.checkout, &root, lock, &judged, &*shared.looks).await;
        held.map_err(|why| sentence(&why.to_string()))
    }

    async fn take_away(&self, shared: &Shared, held: Held, typed: &str) -> Result<(), String> {
        let (overview, root) = self.again(shared)?;
        let judged = || self.judged(shared, &overview);
        let gone = held.unlock(&root, typed, &judged, &*shared.looks).await;
        gone.map_err(|why| sentence(&why.to_string()))
    }
}
