//! What a close would take with it that neither a shell nor a file says: a program that
//! changes something and dies with its pane, a run of the app's own. Whoever knows of such
//! things [says so once](would_lose); this asks about them whatever the person has set
//! about closing, and about each only once while the app waits to quit.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use futures::channel::oneshot;
use gpui::{
    AnyWindowHandle, App, AsyncApp, AsyncWindowContext, Entity, Global, Task, Window, WindowId,
};
use overterm_agents::quit::Answered;
use overterm_layout::TabId;
use overterm_terminal::TerminalPane;

use crate::closing::{ask, windows};
use crate::confirming::Confirmation;
use crate::quitting::quits_when_done;
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closes {
    Pane,
    Tab,
    /// One of several: the last takes the app with it.
    Window,
    App,
}

/// What goes.
pub struct Going {
    pub closes: Closes,
    /// The window that goes, or that it goes from. None where all of them go.
    pub window: Option<WindowId>,
    /// Each with its tab's title. Those that were closed a moment ago too, where they end
    /// now.
    pub terminals: Vec<(Entity<TerminalPane>, String)>,
}

/// What of a feature's would be lost.
pub struct Losses {
    /// By a name that is another for another thing (`process:501:1735`), with a number that
    /// changes as it does.
    pub there: BTreeMap<String, u64>,
    /// The question about those of these names. None: about these nobody has to be asked.
    pub asks: Asks,
}

pub type Asks = Box<dyn FnOnce(&BTreeSet<String>) -> Option<Losing>>;

pub struct Losing {
    pub title: String,
    pub detail: String,
    /// What each button is called. The last one is what Escape does, and the first one what
    /// Return does.
    pub answers: Vec<(String, Then)>,
    /// Of a yes and a no: Return says no too, as over anything that can't be undone, and only
    /// a press says yes.
    pub is_destructive: bool,
}

pub enum Then {
    Goes,
    Stays,
    /// It goes once this is done. What there is to ask by then is asked first.
    GoesAfter(Ends),
    /// The same, for a yes with something to tick over the window: these are the words of
    /// each, and what is done hears which of them the person ticked.
    GoesWith(Vec<String>, Ticked),
    /// It stays, and something is done so that it can go: once that is over the person is
    /// asked this. None where there is nothing to ask any more.
    Ends(Ends),
}

pub type Ends = Box<dyn FnOnce(&mut App) -> Task<Option<Losing>>>;

pub type Ticked = Box<dyn FnOnce(Vec<usize>, &mut App) -> Task<Option<Losing>>>;

/// Asked at each close, in the interface's thread: what takes its time belongs in the task.
type Looks = Rc<dyn Fn(&Going, &mut App) -> Task<Option<Losses>>>;

type Tells = Rc<dyn Fn(&App) -> Option<String>>;

#[derive(Default)]
struct Known {
    looks: Vec<Looks>,
    tells: Vec<Tells>,
}

type Forgets = Rc<dyn Fn(&mut App)>;

/// Who is told that the app stays after all.
#[derive(Default)]
struct Told(Vec<Forgets>);

impl Global for Told {}

impl Global for Known {}

/// Has `looks` say from now on what of its feature a close would take.
pub fn would_lose(
    looks: impl Fn(&Going, &mut App) -> Task<Option<Losses>> + 'static,
    cx: &mut App,
) {
    cx.default_global::<Known>().looks.push(Rc::new(looks));
}

/// Has `tells` say from now on what else of its feature ends with the app, which nobody has to
/// be asked for: it stands in what is asked anyway, and where nothing is it holds nothing up.
pub fn ends_with_the_app(tells: impl Fn(&App) -> Option<String> + 'static, cx: &mut App) {
    cx.default_global::<Known>().tells.push(Rc::new(tells));
}

/// What there is to say of that, where the app is what goes.
pub(crate) fn beside(closes: Closes, cx: &App) -> Option<String> {
    let known = cx.try_global::<Known>().filter(|_| closes == Closes::App)?;
    let said: Vec<String> = known.tells.iter().filter_map(|it| it(cx)).collect();
    (!said.is_empty()).then(|| said.join("\n\n"))
}

/// Has `forgets` called when the app was to end and doesn't: the person was asked something
/// after an answer, and took it back. What he answered holds no longer.
pub fn on_stay(forgets: impl Fn(&mut App) + 'static, cx: &mut App) {
    cx.default_global::<Told>().0.push(Rc::new(forgets));
}

/// Something stays that was to go. While the app waits to quit his answers hold.
pub(crate) fn stayed(cx: &mut App) {
    if quits_when_done(cx) {
        return;
    }
    let told = cx.try_global::<Told>().map(|it| it.0.clone()).unwrap_or_default();
    told.iter().for_each(|forgets| forgets(cx));
}

impl Workspace {
    /// The terminals of these tabs, with their titles.
    pub(crate) fn terminals_of(&self, ids: &[TabId]) -> Vec<(Entity<TerminalPane>, String)> {
        let title = |id| {
            let mut closing = self.tabs.closing().iter().map(|it| &it.tab);
            self.tabs.get(id).or_else(|| closing.find(|it| it.id == id)).map(|it| it.title())
        };
        let all = self.terminals().filter(|(id, _)| ids.contains(id));
        all.map(|(id, it)| (it.clone(), title(id).unwrap_or_default().to_owned())).collect()
    }

    /// Of all its tabs, and of those that were closed a moment ago.
    pub(crate) fn all_terminals(&self) -> Vec<(Entity<TerminalPane>, String)> {
        let closing = self.tabs.closing().iter().map(|it| it.tab.id);
        self.terminals_of(&self.tabs.iter().map(|it| it.id).chain(closing).collect::<Vec<_>>())
    }
}

/// All there is in the app.
pub(crate) fn all(cx: &App) -> Going {
    let windows = windows(cx).into_iter().filter_map(|it| it.read(cx).ok());
    let terminals = windows.flat_map(|it| it.all_terminals()).collect();
    Going { closes: Closes::App, window: None, terminals }
}

/// Asks about what would be lost, but for what the person has `answered` before. What was
/// there, or None where nothing is to go. `again`: the close itself, for when the person
/// lets something end first. `beside` is said in the first question there is.
pub(crate) async fn may_lose(
    going: Going,
    answered: Option<&Answered>,
    mut beside: Option<String>,
    again: impl Fn(&mut App) + 'static,
    cx: &mut AsyncWindowContext,
) -> Option<BTreeMap<String, u64>> {
    let looks = cx.update(|_, cx| {
        let known = cx.try_global::<Known>().map(|it| it.looks.clone()).unwrap_or_default();
        known.iter().map(|looks| looks(&going, cx)).collect::<Vec<_>>()
    });
    // The terminals aren't held while the person thinks.
    drop(going);
    let mut there = BTreeMap::new();
    let mut again = Some(again);
    for look in looks.ok()? {
        let Some(losses) = look.await else { continue };
        let new = match answered {
            Some(answered) => {
                let new = answered.new_in(&losses.there);
                new.into_iter().map(str::to_owned).collect()
            }
            None => losses.there.keys().cloned().collect::<BTreeSet<_>>(),
        };
        there.extend(losses.there);
        if new.is_empty() {
            continue;
        }
        let Some(mut losing) = (losses.asks)(&new) else { continue };
        let detail = [std::mem::take(&mut losing.detail)].into_iter().chain(beside.take());
        losing.detail = detail.filter(|it| !it.is_empty()).collect::<Vec<_>>().join("\n\n");
        match put(losing, cx).await {
            Some(Then::Goes) => {}
            Some(Then::GoesAfter(does)) => {
                let done = cx.update(|_, cx| does(cx)).ok()?;
                if let Some(losing) = done.await
                    && !matches!(put(losing, cx).await, Some(Then::Goes))
                {
                    return None;
                }
            }
            Some(Then::Ends(ends)) => {
                let front = cx.window_handle();
                if let Some(again) = again.take() {
                    let _ = cx.update(|_, cx| when_ended(ends, again, front, cx));
                }
                return None;
            }
            // Made into the one above with its answer.
            Some(Then::GoesWith(..) | Then::Stays) | None => return None,
        }
    }
    Some(there)
}

async fn put(losing: Losing, cx: &mut AsyncWindowContext) -> Option<Then> {
    let has_ticks = matches!(losing.answers.first(), Some((_, Then::GoesWith(..))));
    if (losing.is_destructive || has_ticks) && losing.answers.len() == 2 {
        return put_over(losing, cx).await;
    }
    let (words, mut then): (Vec<_>, Vec<_>) = losing.answers.into_iter().unzip();
    let answer = ask(&losing.title, &losing.detail, &words, cx).await?;
    (answer < then.len()).then(|| then.swap_remove(answer))
}

/// Over the window. The system's own box always gives its first button to Return, and has
/// nothing to tick.
async fn put_over(losing: Losing, cx: &mut AsyncWindowContext) -> Option<Then> {
    let mut answers = losing.answers.into_iter();
    let ((yes, goes), (no, stays)) = (answers.next()?, answers.next()?);
    let (ticks, with) = match goes {
        Then::GoesWith(ticks, with) => (ticks, Ok(with)),
        goes => (Vec::new(), Err(goes)),
    };
    let asks = Confirmation {
        title: losing.title.into(),
        ticks: ticks.into_iter().map(Into::into).collect(),
        lines: losing.detail.lines().map(|it| it.to_owned().into()).collect(),
        button: yes.into(),
        refusal: Some(no.into()),
        is_destructive: losing.is_destructive,
        ..Confirmation::default()
    };
    let (says, answer) = oneshot::channel();
    let answered = move |ticked, _: &mut Window, _: &mut App| {
        let _ = says.send(ticked);
    };
    let front = cx.window_handle().downcast::<Workspace>()?;
    front.update(cx, |it, window, cx| it.confirm_ticked(asks, answered, window, cx)).ok()?;
    let Some(ticked) = answer.await.ok()? else { return Some(stays) };
    Some(match with {
        Ok(with) => Then::GoesAfter(Box::new(move |cx| with(ticked, cx))),
        Err(goes) => goes,
    })
}

/// In the window that was asked, or in another where that is gone.
fn when_ended(
    ends: Ends,
    again: impl Fn(&mut App) + 'static,
    front: AnyWindowHandle,
    cx: &mut App,
) {
    let ended = ends(cx);
    let asks = cx.spawn(async move |cx| {
        let Some(losing) = ended.await else { return };
        let Some(mut inside) = inside(front, cx) else { return };
        if matches!(put(losing, &mut inside).await, Some(Then::Goes)) {
            cx.update(again);
        }
    });
    asks.detach();
}

fn inside(front: AnyWindowHandle, cx: &mut AsyncApp) -> Option<AsyncWindowContext> {
    let into = |it: AnyWindowHandle, cx: &mut AsyncApp| {
        it.update(cx, |_, window, cx| window.to_async(cx)).ok()
    };
    if let Some(inside) = into(front, cx) {
        return Some(inside);
    }
    let first = cx.update(|cx| windows(cx).first().copied())?;
    into(first.into(), cx)
}
