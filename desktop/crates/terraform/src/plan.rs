//! The place at the right: the last plan of a root, or its apply, from the press that began
//! it to the end. What goes on does so in the session; here it is looked at while the place
//! is on screen.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui::{
    AnyView, App, Context, Entity, FocusHandle, SharedString, Task, UniformListScrollHandle,
    WeakEntity, Window, prelude::*,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_terraform::agent::ForAgent;
use overterm_terraform::apply::Question;
use overterm_terraform::carried::Carried;
use overterm_terraform::cause::{Chains, Sources};
use overterm_terraform::diagnostic::Validation;
use overterm_terraform::disk::Checkout;
use overterm_terraform::drift::Drift;
use overterm_terraform::marked::Judged;
use overterm_terraform::rows::{Chip, Id, Query, Shown as Filter};
use overterm_terraform::used_by;
use overterm_terraform_run::session::{
    Contents, InitRun, Place, PlanNow, PlanRun, Session, Shown, TestRun,
};
use overterm_terraform_run::{
    ApplyRun, Ask, Elsewhere, Logged, NotApplied, Now, Old, Patience, Ready, Scope, Stop, Yes,
};
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, PanelCommand, Stands, Workspace};

use crate::around::Around;
use crate::asking::{self, confirmation};
use crate::compared::Compared;
use crate::jobs::IS_INITIALISING;
use crate::jobs::Wanted;
use crate::known::{Shared, Terraform};
use crate::lines::{Line, lines};
use crate::reading::{Overview, Reading, name};
use crate::reviewing::{self, ForReview, Stamp, Told};
use crate::state::{self, StateLine, StateRead};
use crate::unlocking::Unlocking;

pub static PLAN: About = About {
    id: "terraform-plan",
    name: "Terraform Plan",
    icon: Icon::PLAN,
    key: None,
    stands: Stands::Right,
    commands: &[PanelCommand { id: SUMMARY, title: "Copy Terraform Plan Summary", key: None }],
};

const SUMMARY: &str = "terraform.copySummary";

/// How often one that goes on is looked at.
const OFTEN: Duration = Duration::from_millis(250);
/// How often it is asked whether a plan is still of what is there.
const SELDOM: Duration = Duration::from_secs(5);

/// The place as a window has it.
#[derive(Clone)]
pub struct Plans(pub(crate) Entity<PlanView>);

impl Plans {
    pub fn new(
        app: &Entity<Terraform>,
        around: Rc<dyn Around>,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let (window, app) = (cx.weak_entity(), app.clone());
        Self(cx.new(|cx| PlanView::new(app, window, around, cx)))
    }

    /// The plan that is on screen, masked as for an agent, and what it is of: to be drawn.
    pub fn shown(&self, cx: &App) -> Option<(ForAgent<overterm_terraform::plan::Plan>, Place)> {
        let it = self.0.read(cx);
        match &it.shows {
            Shows::Plan(run, Some(page)) if it.is_shown => {
                Some((page.shown.plan.for_agent(), run.place().clone()))
            }
            _ => None,
        }
    }
}

impl Panel for Plans {
    fn about(&self) -> &'static About {
        &PLAN
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            it.color(cx);
            cx.notify();
        });
    }

    fn run(&self, command: &'static str, window: &mut Window, cx: &mut App) {
        if command == SUMMARY {
            self.0.update(cx, |it, cx| it.summary_asked(window, cx));
        }
    }
}

/// What a person has pressed Plan for.
#[derive(Clone)]
pub(crate) struct Want {
    pub overview: Arc<Overview>,
    pub path: String,
    pub scope: Scope,
    /// Files with values that are taken beside its own.
    pub files: Vec<String>,
    /// For the state's lock.
    pub patience: Patience,
    /// By whom it is wanted, where that isn't the root's own card.
    pub review: Option<ForReview>,
}

pub(crate) enum Shows {
    /// The last one there is, once it was looked for.
    Nothing,
    /// It isn't on its way yet, in words: terraform is looked for, the workspaces are asked
    /// for.
    Starting(String),
    /// Of this root, and why.
    Refused(String, String),
    Plan(PlanRun, Option<Arc<Page>>),
    /// Two of them side by side.
    Compared(Compared),
    Apply(ApplyRun),
    /// The list of all, over what was shown.
    Runs(Box<Shows>),
    /// Each with what it was asked for by, to do it again.
    Init(InitRun, Wanted),
    Checked(Validation, Wanted),
    Test(TestRun, Wanted),
    State(StateRead, Wanted),
}

/// A plan that is done, with what was read for it beside.
pub(crate) struct Page {
    pub shown: Arc<Shown>,
    pub chains: Chains,
    pub used: Used,
    pub sources: Sources,
    pub branch: Option<String>,
    /// The checkout and its repository's other worktrees, by their names.
    pub trees: Vec<(String, PathBuf)>,
}

/// Who uses what it takes away, beside its own code.
#[derive(Default)]
pub(crate) struct Used {
    /// What a person has read of the state a while ago, and when. It isn't read for this.
    pub state: Option<(Arc<Contents>, SystemTime)>,
    /// The checkout's roots that read this one's state.
    pub roots: Vec<String>,
}

/// So old may that be. Whatever is made since isn't in it.
const STATE_IS_NEW: Duration = Duration::from_secs(15 * 60);

/// What a plan was begun with, for its apply to look at the root in the same way.
struct Begun {
    id: String,
    overview: Arc<Overview>,
}

pub(crate) struct PlanView {
    pub app: Entity<Terraform>,
    pub window: WeakEntity<Workspace>,
    pub around: Rc<dyn Around>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    is_shown: bool,
    pub shows: Shows,
    begun: Vec<Begun>,
    /// What has become of the locks that stopped them, by the plans' names.
    pub unlocks: HashMap<String, Unlocking>,
    /// Applies that go on or whose end nobody has seen, the last first.
    pub applies: Vec<ApplyRun>,
    /// The plan isn't of what is there any more.
    pub old: Option<Old>,
    pub filter: Entity<Field>,
    pub chips: BTreeSet<Chip>,
    pub open: BTreeSet<Id>,
    pub lines: Vec<Line>,
    /// The same of a state: which objects are open, by their addresses.
    pub find: Entity<Field>,
    pub open_objects: BTreeSet<String>,
    pub state_lines: Vec<StateLine>,
    /// As the session had them a moment ago.
    pub runs: Vec<Logged>,
    /// What inits and tests were asked for with, by when these were begun.
    pub asked: Vec<(SystemTime, Wanted)>,
    /// What a press had for an answer, until the next one.
    pub says: Option<SharedString>,
    /// The person is asked about what is shown.
    pub is_asking: bool,
    /// Its question is looked for, or terraform is being let go.
    pub is_applying: bool,
    /// An init goes on, and the root is another after it.
    pub is_setting_up: bool,
    pub starting: Option<Task<()>>,
    looking: Option<Task<()>>,
    aging: Option<Task<()>>,
    applying: Option<Task<()>>,
    _listening: [gpui::Subscription; 2],
}

impl PlanView {
    fn new(
        app: Entity<Terraform>,
        window: WeakEntity<Workspace>,
        around: Rc<dyn Around>,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter =
            cx.new(|cx| Field::new("Filter: aws_s3, action:replace, line:prod.tfvars", cx));
        let find = cx.new(|cx| Field::new("Filter: aws_s3, module.net", cx));
        let listens = |this: &mut Self,
                       filter: Entity<Field>,
                       event: &FieldEvent,
                       cx: &mut Context<Self>| match event {
            FieldEvent::Changed => this.set_lines(cx),
            FieldEvent::Escaped => filter.update(cx, |it, cx| it.set_text("", cx)),
            // As everywhere in the window: the clipboard is the workspace's.
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                let (window, event) = (this.window.clone(), event.clone());
                cx.defer(move |cx| {
                    let _ = window.update(cx, |it, cx| it.field_said(&filter, &event, cx));
                });
            }
            FieldEvent::Entered(_) => {}
        };
        let listening = [cx.subscribe(&filter, listens), cx.subscribe(&find, listens)];
        Self {
            app,
            window,
            around,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            is_shown: false,
            shows: Shows::Nothing,
            begun: Vec::new(),
            unlocks: HashMap::new(),
            applies: Vec::new(),
            old: None,
            filter,
            chips: BTreeSet::new(),
            open: BTreeSet::new(),
            lines: Vec::new(),
            find,
            open_objects: BTreeSet::new(),
            state_lines: Vec::new(),
            runs: Vec::new(),
            asked: Vec::new(),
            says: None,
            is_asking: false,
            is_applying: false,
            is_setting_up: false,
            starting: None,
            looking: None,
            aging: None,
            applying: None,
            _listening: listening,
        }
    }

    fn color(&self, cx: &mut Context<Self>) {
        let theme = self.theme;
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        for field in [&self.filter, &self.find] {
            field.update(cx, |it, _| it.colors = colors);
        }
    }

    pub fn session(&self, cx: &App) -> Session {
        self.app.read(cx).session().clone()
    }

    fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        if shown {
            let session = self.session(cx);
            if matches!(self.shows, Shows::Nothing) {
                let going = session.applies().pop().map(Shows::Apply);
                let last = || session.all_plans().into_iter().next();
                let last = going.or_else(|| last().map(|run| Shows::Plan(run, None)));
                self.shows = last.unwrap_or(Shows::Nothing);
            }
            self.look(cx);
        } else {
            (self.looking, self.aging) = (None, None);
        }
    }

    /// Looks at what is shown for as long as it changes, and at the applies.
    fn look(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown {
            return;
        }
        let session = self.session(cx);
        self.looking = Some(cx.spawn(async move |this, cx| {
            loop {
                let looked = this.update(cx, |this, cx| {
                    let mut applies = session.applies();
                    applies.reverse();
                    this.applies = applies;
                    cx.notify();
                    this.settle(cx)
                });
                let Ok(is_going) = looked else { return };
                let pause = if is_going { OFTEN } else { SELDOM };
                cx.background_executor().timer(pause).await;
            }
        }));
    }

    /// Whether what is shown goes on. A plan that has ended is read, once.
    fn settle(&mut self, cx: &mut Context<Self>) -> bool {
        match &self.shows {
            Shows::Starting(_) => true,
            Shows::Apply(run) => !run.is_over(),
            Shows::Test(run, _) => !run.is_over(),
            Shows::Init(run, _) => {
                let is_over = run.is_over();
                if is_over && std::mem::take(&mut self.is_setting_up) {
                    // The panel hears of no provider that is there by now.
                    self.app.update(cx, |_, cx| cx.notify());
                }
                !is_over
            }
            Shows::Plan(run, None) => {
                let run = run.clone();
                if let PlanNow::Planned(shown) = run.now() {
                    self.read_page(run.clone(), shown, cx);
                }
                !run.is_over()
            }
            Shows::Plan(run, Some(_)) => {
                self.ask_whether_old(run.clone(), cx);
                false
            }
            Shows::State(read, _) => {
                read.look_again(&self.app.read(cx).shared.session);
                false
            }
            Shows::Runs(_) => {
                self.runs = self.session(cx).logged();
                self.runs.iter().any(|it| it.end.is_none())
            }
            Shows::Nothing | Shows::Refused(..) | Shows::Checked(..) | Shows::Compared(_) => false,
        }
    }

    pub fn is_begun_here(&self, run: &PlanRun) -> bool {
        self.begun.iter().any(|it| it.id == run.id())
    }

    fn read_page(&mut self, run: PlanRun, shown: Arc<Shown>, cx: &mut Context<Self>) {
        if self.starting.is_some() {
            return;
        }
        let (shared, files) = (self.app.read(cx).shared.clone(), run.files().to_vec());
        let root = self.root_of(&run);
        let read = cx.background_executor().spawn(async move {
            let read = Reading::of(&shared, &shown.plan, &root.place, &files);
            let Reading { chains, sources, branch } = read;
            let overview = root.overview(&shared);
            let used = root.used(&shared, overview.as_deref());
            let trees = overview.map(|it| it.trees()).unwrap_or_default();
            Page { shown, chains, used, sources, branch, trees }
        });
        self.starting = Some(cx.spawn(async move |this, cx| {
            let page = read.await;
            let _ = this.update(cx, |this, cx| {
                this.starting = None;
                let Shows::Plan(now, held) = &mut this.shows else { return };
                if now.id() == run.id() {
                    *held = Some(Arc::new(page));
                    this.set_lines(cx);
                    this.ask_whether_old(run, cx);
                }
            });
        }));
    }

    fn ask_whether_old(&mut self, run: PlanRun, cx: &mut Context<Self>) {
        if self.aging.is_some() {
            return;
        }
        let session = self.session(cx);
        let is_aged = run.began().elapsed().ok().filter(|it| *it > Now::MOST_AGE).map(Old::Age);
        let asked = run.clone();
        let old = cx.background_executor().spawn(async move { session.old(&asked).or(is_aged) });
        self.aging = Some(cx.spawn(async move |this, cx| {
            let old = old.await;
            let _ = this.update(cx, |this, cx| {
                this.aging = None;
                if matches!(&this.shows, Shows::Plan(now, _) if now.id() == run.id()) {
                    this.old = old;
                    cx.notify();
                }
            });
        }));
    }

    pub fn show(&mut self, shows: Shows, cx: &mut Context<Self>) {
        self.shows = shows;
        (self.old, self.says, self.starting, self.aging) = (None, None, None, None);
        self.open.clear();
        self.lines.clear();
        self.chips.clear();
        self.open_objects.clear();
        self.state_lines.clear();
        for field in [&self.filter, &self.find] {
            field.update(cx, |it, cx| it.set_text("", cx));
        }
        self.look(cx);
        cx.notify();
    }

    /// The place is again whose it was before.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(PLAN.id, window, cx));
        });
    }

    // The rows.

    pub fn set_lines(&mut self, cx: &mut Context<Self>) {
        if let Shows::State(read, _) = &self.shows {
            self.state_lines =
                state::lines(&read.contents, self.find.read(cx).text(), &self.open_objects);
            return cx.notify();
        }
        let Shows::Plan(_, Some(page)) = &self.shows else { return };
        self.lines = lines(&page.shown.plan, &self.shown(cx), &page.chains, &page.used, &self.open);
        cx.notify();
    }

    /// Which rows the person wants to see.
    pub fn shown(&self, cx: &App) -> Filter {
        let query = Query::read(self.filter.read(cx).text());
        Filter { query, chips: self.chips.clone() }
    }

    pub fn press_chip(&mut self, chip: Chip, cx: &mut Context<Self>) {
        if !self.chips.remove(&chip) {
            self.chips.insert(chip);
        }
        self.set_lines(cx);
    }

    pub fn press_row(&mut self, id: Id, cx: &mut Context<Self>) {
        if !self.open.remove(&id) {
            self.open.insert(id);
        }
        self.set_lines(cx);
    }

    // Planning.

    /// Plans what is wanted, or shows the plan of it that is on its way. Of a root that is
    /// production the first is asked about: it runs the code with the person's credentials.
    /// So are providers that the repository brings, on any root.
    pub fn start(
        &mut self,
        want: Want,
        is_agreed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let words = format!("Looking for terraform, for {}…", name(&want.path));
        self.show(Shows::Starting(words), cx);
        let shared = self.app.read(cx).shared.clone();
        let started = {
            let want = want.clone();
            cx.background_executor().spawn(async move { begin(&shared, &want, is_agreed).await })
        };
        self.starting = Some(cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let _ = here::update(&this, cx, |this, window, cx| {
                this.starting = None;
                match started {
                    Err(why) => this.show(Shows::Refused(name(&want.path), why), cx),
                    Ok(Started::Asks(asks)) => {
                        let (question, carried, told) = *asks;
                        this.shows = Shows::Nothing;
                        let mut want = want;
                        let was_told = want.review.as_ref().is_some_and(|it| it.told.is_some());
                        let note = was_told.then_some("It is another by now than you were asked.");
                        let shared = this.app.read(cx).shared.clone();
                        let answered =
                            move |this: &mut Self,
                                  yes: bool,
                                  window: &mut Window,
                                  cx: &mut Context<Self>| {
                                if yes {
                                    if let Some(carried) = &carried {
                                        shared.session.agreed().add(carried);
                                    }
                                    if let Some(review) = &mut want.review {
                                        review.told = told;
                                    }
                                    this.start(want, true, window, cx);
                                }
                            };
                        this.question(&question, note, answered, window, cx);
                    }
                    Ok(Started::Is(run)) => {
                        let begun = Begun { id: run.id().to_owned(), overview: want.overview };
                        this.begun.retain(|it| it.id != begun.id);
                        this.begun.push(begun);
                        this.show(Shows::Plan(run, None), cx);
                    }
                }
            });
        }));
    }

    /// Whatever is shown and isn't an apply.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        let (stopper, first) = match &self.shows {
            Shows::Plan(run, _) => (run.stopper(), "gives the lock back first"),
            Shows::Init(run, _) => (run.stopper(), "ends in its own time"),
            Shows::Test(run, _) => (Some(run.stopper()), "takes away first what it has made"),
            _ => return,
        };
        if let Some(stopper) = stopper {
            stopper.stop();
            self.says = Some(format!("terraform was asked to stop, and {first}.").into());
            cx.notify();
        }
    }

    // Applying.

    /// Why the plan that is shown isn't applied, before anything is asked.
    pub fn held_back(&self) -> Option<SharedString> {
        let Shows::Plan(run, Some(page)) = &self.shows else {
            return Some("There is no plan".into());
        };
        if let Some(old) = self.old {
            return Some(format!("{old}: plan again").into());
        }
        let plan = &page.shown.plan;
        if plan.has_errored {
            return Some("The plan ended with an error".into());
        }
        if *run.scope() == Scope::Drift {
            let Some(drift) = Drift::of(plan) else {
                return Some("It would change more than the state".into());
            };
            let has_any = drift.can_be_accepted();
            return (!has_any).then(|| "There is nothing to accept".into());
        }
        let has_state_alone = plan.counts().drift > 0;
        (!page.shown.has_changes && !has_state_alone).then(|| "Nothing changes".into())
    }

    pub fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Shows::Plan(run, Some(_)) = &self.shows else { return };
        if self.is_applying || self.held_back().is_some() {
            return;
        }
        let run = run.clone();
        let (root, asked) = (self.root_of(&run), run.clone());
        self.is_applying = true;
        self.says = None;
        let shared = self.app.read(cx).shared.clone();
        let ready = cx.background_executor().spawn(async move { root.ready(&shared, &run).await });
        self.applying = Some(cx.spawn_in(window, async move |this, cx| {
            let ready = ready.await;
            let _ = here::update(&this, cx, |this, window, cx| match ready {
                Ok(ready) => this.ask(ready, asked, None, window, cx),
                Err(why) => this.refused(why, window, cx),
            });
        }));
        cx.notify();
    }

    pub fn root_of(&self, run: &PlanRun) -> Of {
        let begun = self.begun.iter().find(|it| it.id == run.id());
        Of {
            place: run.place().clone(),
            overview: begun.map(|it| it.overview.clone()),
            files: run.files().to_vec(),
        }
    }

    fn ask(
        &mut self,
        ready: Ready,
        run: PlanRun,
        again: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let question = ready.question().clone();
        let answered =
            move |this: &mut Self, yes: bool, window: &mut Window, cx: &mut Context<Self>| {
                match yes {
                    true => this.go(ready, run, window, cx),
                    false => this.is_applying = false,
                }
                cx.notify();
            };
        self.question(&question, again, answered, window, cx);
    }

    /// The person has said yes to this one of `run`, whatever is shown by now. All that it
    /// goes by is read again before anything is let go.
    fn go(&mut self, ready: Ready, run: PlanRun, window: &mut Window, cx: &mut Context<Self>) {
        let (root, yes) = (self.root_of(&run), asking::Yes::to(ready.question()));
        let shared = self.app.read(cx).shared.clone();
        let applied =
            cx.background_executor().spawn(async move { root.apply(&shared, &ready, &yes).await });
        // Whoever looks elsewhere meanwhile: it is let go or it isn't, and is found by all.
        self.applying = Some(cx.spawn_in(window, async move |this, cx| {
            let applied = applied.await;
            let _ = here::update(&this, cx, |this, window, cx| match applied {
                Ok(applying) => {
                    this.is_applying = false;
                    this.show(Shows::Apply(applying), cx);
                }
                Err(NotApplied::AskAgain(again)) => {
                    let words = "Something has changed since you were asked. This is it now:";
                    this.ask(*again, run, Some(words), window, cx);
                }
                Err(why) => this.refused(why, window, cx),
            });
        }));
    }

    fn refused(&mut self, why: NotApplied, window: &mut Window, cx: &mut Context<Self>) {
        self.is_applying = false;
        let words = sentence(&why.to_string());
        self.says = Some(words.into());
        // On another computer: only the person can say that it is gone.
        if let NotApplied::Elsewhere(elsewhere) = why
            && let Some(asked) = elsewhere.if_it_is_gone()
        {
            self.ask_whether_gone(*elsewhere, asked, window, cx);
        }
        cx.notify();
    }

    fn ask_whether_gone(
        &mut self,
        elsewhere: Elsewhere,
        asked: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let question = plain("Is that computer gone?", asked, "It Is Gone");
        let answered = move |this: &mut Self, yes: bool, _: &mut Window, cx: &mut Context<Self>| {
            if !yes {
                return;
            }
            let shared = this.app.read(cx).shared.clone();
            let done = shared.session.its_computer_is_gone(&shared.runs, &elsewhere);
            this.says = Some(match done {
                Ok(()) => "Its end isn’t known: it stands above, for you to look at.".into(),
                Err(error) => format!("That couldn’t be written down: {error}").into(),
            });
            this.look(cx);
            cx.notify();
        };
        self.question(&question, None, answered, window, cx);
    }

    /// Over the window, which tells no from yes.
    pub(crate) fn question(
        &mut self,
        question: &Question,
        note: Option<&'static str>,
        answered: impl FnOnce(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (this, workspace) = (cx.weak_entity(), self.window.clone());
        let asks = confirmation(question, note);
        let said = move |yes: bool, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.is_asking = false;
                answered(this, yes, window, cx);
                cx.notify();
            });
        };
        self.is_asking = true;
        // Whoever comes here may be at work in the window's own part.
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.confirm(asks, said, window, cx));
        });
        cx.notify();
    }

    // An apply that goes on.

    pub fn stop_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Shows::Apply(run) = &self.shows else { return };
        let run = run.clone();
        if run.was_stopped() {
            let words = ApplyRun::IF_CUT_OFF.to_owned();
            let question = plain("Cut terraform off?", words, "Cut Off");
            let answered =
                move |this: &mut Self, yes: bool, _: &mut Window, cx: &mut Context<Self>| {
                    if yes {
                        this.interrupt(cx, move || run.cut_off().unwrap_or(Stop::Over));
                    }
                };
            return self.question(&question, None, answered, window, cx);
        }
        self.interrupt(cx, move || run.stop());
    }

    /// It may take some seconds.
    fn interrupt(&mut self, cx: &mut Context<Self>, stop: impl FnOnce() -> Stop + Send + 'static) {
        let stopped = cx.background_executor().spawn(async move { stop() });
        cx.spawn(async move |this, cx| {
            let stopped = stopped.await;
            let _ = this.update(cx, |this, cx| {
                this.says = Some(match stopped {
                    Stop::Asked | Stop::WasAsked => {
                        "terraform was asked to stop. It finishes what it is making, saves the \
                         state and gives its lock back."
                            .into()
                    }
                    Stop::Over => "It had ended already.".into(),
                    Stop::NotHeard(_) => "terraform couldn’t be reached: it goes on.".into(),
                    Stop::NotNoted(error) => format!(
                        "Nothing was stopped: it couldn’t be written down that it was asked to \
                         ({error})."
                    )
                    .into(),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Its end was read. One whose state isn't saved goes once the person says that it is.
    pub fn done(&mut self, cx: &mut Context<Self>) {
        let Shows::Apply(run) = &self.shows else { return };
        let is_unsaved = run.read(|now| now.end.as_ref().is_some_and(|it| it.unsaved.is_some()));
        if is_unsaved {
            if let Err(lies) = run.state_was_saved() {
                let lies = lies.display();
                self.says =
                    Some(format!("{lies} still lies there: push it, then delete it.").into());
                return cx.notify();
            }
        } else {
            run.seen();
        }
        self.show(Shows::Nothing, cx);
    }
}

/// Another sentence's beginning.
pub(crate) fn sentence(words: &str) -> String {
    let mut chars = words.chars();
    let first = chars.next().map(|it| it.to_uppercase().collect::<String>());
    let end = if words.ends_with(['.', '?', '!']) { "" } else { "." };
    format!("{}{}{end}", first.unwrap_or_default(), chars.as_str())
}

/// One that no name has to be typed for, and Return isn't a yes to.
fn plain(title: &str, words: String, button: &'static str) -> Question {
    Question {
        title: title.to_owned(),
        scope: String::new(),
        lines: vec![words],
        typed: None,
        moves: None,
        button,
        is_production: false,
        is_destructive: true,
    }
}

/// Which root, in a question.
pub(crate) fn scope(judged: &Judged, place: &Place) -> String {
    let badge = judged.badge().map(|it| format!("{it} · ")).unwrap_or_default();
    format!("{badge}{} · {}", name(&place.root), place.workspace)
}

enum Started {
    Is(PlanRun),
    /// First the person is asked, about these too.
    Asks(Box<(Question, Option<Carried>, Option<Told>)>),
}

async fn begin(shared: &Shared, want: &Want, is_agreed: bool) -> Result<Started, String> {
    let gone = || format!("{} can’t be read.", name(&want.path));
    let root = want.overview.checkout.root(&want.path).ok_or_else(gone)?;
    let place = want.overview.place(&want.path, &root);
    let plans = shared.session.plans(&place);
    if let Some(going) = plans.iter().find(|run| !run.is_over()) {
        return Ok(Started::Is(going.clone()));
    }
    if shared.session.last_init(&place).is_some_and(|it| !it.is_over()) {
        return Err(IS_INITIALISING.to_owned());
    }
    let folder = want.overview.folder(&want.path);
    let judged = want.overview.judge(shared, &want.path, None, &want.files);
    let mark = judged.mark();
    let is_first = mark.is_production && plans.is_empty() && !is_agreed;
    // On every root, and each time that there are others.
    let carried = shared.carried(&folder, true);
    let told = want.review.as_ref().map(|review| {
        reviewing::told(shared, want, review, &judged, &place).map(|told| (review, told))
    });
    let told = told.transpose()?;
    let is_agreed_to = told.as_ref().is_none_or(|(it, told)| it.told.as_ref() == Some(told));
    if is_first || carried.is_some() || !is_agreed_to {
        let mut lines = vec![
            "You plan it, not an agent. A plan changes nothing. It runs the root’s code and its \
             providers with your credentials, and takes the state’s lock."
                .to_owned(),
        ];
        let carries = |it| format!("{it} Your yes is for the tools of your agents too.");
        lines.extend(carried.as_ref().map(carries));
        lines.extend(judged.words());
        match &told {
            Some((review, told)) => {
                lines.insert(0, told.whose(review));
                lines.extend(told.risks());
            }
            None => {
                let risks = want.overview.checkout.risks(&folder).ok_or_else(gone)?;
                lines.extend(risks.iter().map(|it| format!("  {it}")));
            }
        }
        if !want.files.is_empty() {
            lines.push(format!("With the values of {}.", name(&want.files.join(", "))));
        }
        let question = Question {
            title: format!("Plan {}?", name(&want.path)),
            scope: scope(&judged, &place),
            lines,
            typed: None,
            moves: None,
            button: "Plan",
            is_production: mark.is_production,
            is_destructive: false,
        };
        return Ok(Started::Asks(Box::new((question, carried, told.map(|(_, told)| told)))));
    }
    let program = shared.program(&folder, root.wanted.pin.is_some()).await?;
    let ask = Ask {
        scope: want.scope.clone(),
        files: want.files.clone(),
        patience: want.patience,
        at_once: None,
    };
    let top = want.overview.checkout.top();
    let before = Stamp::now(shared, top);
    let run =
        shared.session.plan(&program, &root, place, mark, &ask, shared.last_look(&folder)).await;
    let run = run.map_err(|why| sentence(&why.to_string()))?;
    // Of a checkout that was switched meanwhile nobody can say.
    if let Some(before) = before.filter(|it| Stamp::now(shared, top).as_ref() == Some(it)) {
        shared.stamps().insert(run.id().to_owned(), before);
    }
    Ok(Started::Is(run))
}

/// The root of a plan, for its apply, and for the lock that stopped it.
pub(crate) struct Of {
    pub place: Place,
    /// As it was planned from. Its files are read anew.
    overview: Option<Arc<Overview>>,
    files: Vec<String>,
}

impl Of {
    /// Of one whose files nobody has kept.
    pub fn at(place: Place) -> Self {
        Self { place, overview: None, files: Vec::new() }
    }

    /// Of what else was asked for here.
    pub fn wanted(place: Place, by: &Wanted) -> Self {
        Self { place, overview: Some(by.overview.clone()), files: by.files.clone() }
    }

    pub fn overview(&self, shared: &Shared) -> Option<Arc<Overview>> {
        // Of a plan that an agent began, or another window.
        let read = || Overview::read(shared, &self.place.checkout).map(Arc::new);
        self.overview.clone().or_else(read)
    }

    fn used(&self, shared: &Shared, overview: Option<&Overview>) -> Used {
        let state = shared.session.state(&self.place, STATE_IS_NEW);
        let state = state.and_then(|(read, age)| Some((read, SystemTime::now().checked_sub(age)?)));
        let path = &*self.place.root;
        let roots = overview.and_then(|it| {
            let root = it.checkout.root(path)?;
            let others = it.list.roots().map(|row| &*row.path);
            Some(used_by::in_roots(&it.checkout, (path, &root), others))
        });
        Used { state, roots: roots.unwrap_or_default() }
    }

    /// Asked last, with the marks as they are by then.
    pub fn judged(&self, shared: &Shared, overview: &Overview) -> Judged {
        overview.judge(shared, &self.place.root, None, &self.files)
    }

    async fn ready(&self, shared: &Shared, run: &PlanRun) -> Result<Ready, NotApplied> {
        let overview = self.overview(shared).ok_or(NotApplied::NoPlan)?;
        let path = &self.place.root;
        let root = overview.checkout.root(path).ok_or(NotApplied::NoPlan)?;
        let folder = overview.folder(path);
        let program = shared.program(&folder, root.wanted.pin.is_some()).await;
        let program =
            program.map_err(|_| NotApplied::Moved(overterm_terraform_run::Moved::Program))?;
        let elsewhere = overview.state_elsewhere(path);
        let judged = || self.judged(shared, &overview);
        let carried = || shared.brought(&overview.folder(&self.place.root), true);
        let now = now(&overview.checkout, &judged, &carried, elsewhere.as_deref());
        shared.session.ready(&program, run, &now).await
    }

    async fn apply(
        &self,
        shared: &Shared,
        ready: &Ready,
        yes: &asking::Yes,
    ) -> Result<ApplyRun, NotApplied> {
        let overview = self.overview(shared).ok_or(NotApplied::NoPlan)?;
        let elsewhere = overview.state_elsewhere(&self.place.root);
        let judged = || self.judged(shared, &overview);
        let carried = || shared.brought(&overview.folder(&self.place.root), true);
        let now = now(&overview.checkout, &judged, &carried, elsewhere.as_deref());
        ready.apply(&now, Yes { typed: &yes.typed, to_the_move: yes.to_the_move }).await
    }
}

fn now<'n>(
    checkout: &'n Checkout,
    judged: &'n (dyn Fn() -> Judged + Sync),
    carried: &'n (dyn Fn() -> Option<Carried> + Sync),
    state_elsewhere: Option<&'n str>,
) -> Now<'n> {
    Now { checkout, judged, carried, state_elsewhere, most_age: Now::MOST_AGE }
}
