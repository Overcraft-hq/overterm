//! What may be done with a plan beside its apply: waiting for the lock that stopped it,
//! planning a part of it, its rows' menu, its summary, and an agent that is asked why one
//! has failed. No plan begins here in another way than by Plan: it asks what that asks.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Entity, Pixels, Point, SharedString, Task, Window, prelude::*,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_agents::brief::{Brief, Part};
use overterm_field::here;
use overterm_terraform::agent::{self, Doing, Fate, Titled};
use overterm_terraform::diagnostic::Diagnostic;
use overterm_terraform::disk::checkout_at;
use overterm_terraform::lock::Lock;
use overterm_terraform::opens::Opens;
use overterm_terraform::plan::Action;
use overterm_terraform::rows::{Id, Row, Section, rows};
use overterm_terraform::stream::Status;
use overterm_terraform_run::session::{How, InitRun, Place, PlanNow, PlanRun, TestRun};
use overterm_terraform_run::{ApplyHow, ApplyRun, Patience, Scope, State};
use overterm_window::{Entry, MenuItem, push};

use crate::known::{Shared, Terraform};
use crate::page::wide;
use crate::plan::{Of, PLAN, Page, PlanView, Shows, Want};
use crate::reading::{Overview, name, slashed};
use crate::unlocking::Unlocking;

/// What an agent is told, before the root is read for it.
struct Failed {
    doing: Doing,
    of: Of,
    why: Option<String>,
    diagnostics: Vec<Diagnostic>,
    lock: Option<Lock>,
    facts: Vec<String>,
    log: Vec<String>,
}

/// So many addresses are named of each kind.
const NAMED: usize = 20;

/// `Failed: a, b and 3 more.`
fn fact(what: &str, all: &[&str]) -> Option<String> {
    let named = all[..all.len().min(NAMED)].join(", ");
    let more = all.len().saturating_sub(NAMED);
    let more = if more > 0 { format!(" and {more} more") } else { String::new() };
    (!all.is_empty()).then(|| format!("{what}: {named}{more}."))
}

impl PlanView {
    // Another plan of the same root.

    /// Plans the root of `run` again, if that is still in the workspace that was planned:
    /// what a person points at is of that one.
    fn again(
        &mut self,
        run: &PlanRun,
        scope: Scope,
        patience: Patience,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (root, files) = (self.root_of(run), run.files().to_vec());
        let path = root.place.root.clone();
        let shared = self.app.read(cx).shared.clone();
        self.show(Shows::Starting(format!("Looking at {}…", name(&path))), cx);
        let read =
            cx.background_executor().spawn(async move { root.again(&shared).map(|(it, _)| it) });
        self.starting = Some(cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = here::update(&this, cx, |this, window, cx| {
                this.starting = None;
                match read {
                    Ok(overview) => {
                        let want = Want { overview, path, scope, files, patience, review: None };
                        this.start(want, false, window, cx);
                    }
                    Err(why) => this.show(Shows::Refused(name(&path), why), cx),
                }
            });
        }));
    }

    pub fn wait_for_it(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((run, _)) = self.locked_out() else { return };
        self.again(&run, run.scope().clone(), Patience::Long, window, cx);
    }

    /// The plan that is shown, where somebody has the lock of its state, and who.
    fn locked_out(&self) -> Option<(PlanRun, Lock)> {
        let Shows::Plan(run, _) = &self.shows else { return None };
        let PlanNow::Failed(failure) = run.now() else { return None };
        Some((run.clone(), failure.told.lock.clone()?))
    }

    /// Beside the root's name, where another plan would wait longer for the lock.
    pub fn wait_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (run, _) = self.locked_out()?;
        let unlock = self.unlocks.get(run.id());
        if matches!(unlock, Some(Unlocking::Goes(_) | Unlocking::Gone(_))) {
            return None;
        }
        let button = push("Wait for It", false, &self.theme)
            .debug_selector(|| "wait".into())
            .on_click(cx.listener(|this, _, window, cx| this.wait_for_it(window, cx)));
        Some(button.into_any_element())
    }

    /// Said of one that goes on.
    pub fn waits_drawn(&self, run: &PlanRun) -> Option<AnyElement> {
        (run.patience() == Patience::Long).then(|| {
            let words = "It waits for the state’s lock, 5 minutes at most.";
            wide(words, self.theme.text3).into_any_element()
        })
    }

    // A row.

    /// As it is among those that are shown.
    fn row(&self, id: Id, page: &Page, cx: &Context<Self>) -> Option<Row> {
        let all = rows(&page.shown.plan, &self.shown(cx), &page.chains);
        all.into_iter().find(|it| it.id() == id)
    }

    pub fn row_menu(
        &mut self,
        id: Id,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Shows::Plan(run, Some(page)) = &self.shows else { return };
        let (run, page) = (run.clone(), page.clone());
        let Some(row) = self.row(id, &page, cx) else { return };
        let plan = &page.shown.plan;
        let mut addresses: Vec<String> = row.changes(plan).map(|it| it.address.clone()).collect();
        addresses.extend(row.action(plan).map(|it| it.address.clone()));
        let copied = addresses.join("\n");
        let label = match addresses.len() {
            0 | 1 => "Copy Address".to_owned(),
            all => format!("Copy {all} Addresses"),
        };
        let copy = self.item(cx, label, move |this, window, cx| {
            this.copy(copied.clone(), "The address is copied.", window, cx);
        });
        let block = row.changes(plan).next().and_then(|it| page.sources.block(it));
        let block = block.map(|it| it.place.clone());
        let (has_block, checkout) = (block.is_some(), run.place().checkout.clone());
        let open = self.item(cx, "Open Block", move |this, window, cx| {
            if let Some(place) = &block {
                this.open_at(checkout.join(&place.file), place.line, window, cx);
            }
        });
        // Nothing that was found elsewhere, or is to go with all the rest.
        let is_its = !matches!(run.scope(), Scope::Destroy | Scope::Drift)
            && !matches!(row.section, Section::Drift | Section::Actions | Section::Reads)
            && (1..=Scope::MOST_ADDRESSES).contains(&addresses.len());
        let is_there = |action: Action| {
            !matches!(action, Action::Create | Action::Delete | Action::Forget | Action::Unknown)
        };
        let mut changes = row.changes(plan);
        let may_replace =
            is_its && changes.all(|it| !it.is_data && it.deposed.is_none() && is_there(it.action));
        let plans = |label: &'static str, scope: Scope| {
            let run = run.clone();
            self.item(cx, label, move |this, window, cx| {
                this.again(&run, scope.clone(), Patience::Short, window, cx);
            })
        };
        let only = plans("Plan Only This", Scope::Only(addresses.clone()));
        let replacing = plans("Plan Replacing This", Scope::Replacing(addresses));
        let entries = vec![
            MenuItem::path(row.address(plan)).into(),
            Entry::Line,
            copy.into(),
            open.enabled(has_block).into(),
            Entry::Line,
            only.enabled(is_its).into(),
            replacing.enabled(may_replace).into(),
        ];
        self.open_menu(entries, at, window, cx);
    }

    fn item(
        &self,
        cx: &Context<Self>,
        label: impl Into<SharedString>,
        does: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> MenuItem {
        let this = cx.weak_entity();
        MenuItem::new(label, move |window, cx| {
            let _ = this.update(cx, |this, cx| does(this, window, cx));
        })
    }

    fn open_menu(
        &self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = self.window.clone();
        // Whoever comes here may be at work in the window's own part.
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
    }

    fn open_at(&self, file: PathBuf, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (workspace, around) = (self.window.clone(), self.around.clone());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| around.open_at(it, &file, line, window, cx));
        });
    }

    pub fn go_to(&self, opens: &Opens, window: &mut Window, cx: &mut Context<Self>) {
        let (workspace, around, opens) = (self.window.clone(), self.around.clone(), opens.clone());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| around.go_to(it, &opens, window, cx));
        });
    }

    fn copy(
        &mut self,
        text: String,
        says: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = self.window.clone();
        window.defer(cx, move |_, cx| {
            let _ = workspace.update(cx, |it, cx| it.copy(text, cx));
        });
        self.says = Some(says.into());
        cx.notify();
    }

    // The summary.

    pub fn copy_summary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Shows::Plan(run, Some(page)) = &self.shows else { return };
        let place = run.place();
        let of = Titled {
            root: &place.root,
            workspace: &place.workspace,
            branch: page.branch.as_deref(),
            is_part: matches!(run.scope(), Scope::Only(_)),
            is_drift_check: *run.scope() == Scope::Drift,
        };
        let text = agent::summary(&page.shown.plan.for_agent(), &page.chains, &of);
        self.copy(text, "The summary is copied, with what is secret masked.", window, cx);
    }

    /// The command, wherever the keyboard is: it says in the place what became of it.
    pub fn summary_asked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.shows {
            Shows::Plan(_, Some(_)) => self.copy_summary(window, cx),
            _ => {
                self.says = Some("No plan is shown here to copy the summary of.".into());
                cx.notify();
            }
        }
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.show_aside(PLAN.id, window, cx));
        });
    }

    // An agent that is asked.

    /// What is shown, where it has failed and an agent may know why.
    fn failed(&self) -> Option<Failed> {
        match &self.shows {
            Shows::Plan(run, _) => {
                let PlanNow::Failed(failure) = run.now() else { return None };
                let diagnostics = failure.told.diagnostics.clone();
                Some(Failed {
                    doing: Doing::Plan,
                    of: self.root_of(run),
                    why: diagnostics.is_empty().then(|| failure.why.clone()),
                    diagnostics,
                    lock: failure.told.lock.clone(),
                    facts: Vec::new(),
                    log: Vec::new(),
                })
            }
            Shows::Init(run, wanted) => {
                self.failed_init(run, Of::wanted(run.place().clone(), wanted))
            }
            Shows::Apply(run) => self.failed_apply(run),
            Shows::Test(run, wanted) => failed_test(run, Of::wanted(run.place().clone(), wanted)),
            Shows::Checked(validation, wanted) if !validation.is_valid => Some(Failed {
                doing: Doing::Validate,
                of: Of::wanted(
                    Place {
                        checkout: wanted.overview.checkout.top().to_owned(),
                        root: wanted.path.clone(),
                        // It has asked for none: the folder says it.
                        workspace: String::new(),
                    },
                    wanted,
                ),
                why: None,
                diagnostics: validation.diagnostics.clone(),
                lock: None,
                facts: Vec::new(),
                log: Vec::new(),
            }),
            _ => None,
        }
    }

    fn failed_init(&self, run: &InitRun, of: Of) -> Option<Failed> {
        let now = run.now();
        let How::Failed(why) = &now.end.as_ref()?.how else { return None };
        let diagnostics = now.diagnostics.clone();
        Some(Failed {
            doing: Doing::Init,
            of,
            why: diagnostics.is_empty().then(|| why.clone()),
            diagnostics,
            lock: None,
            facts: Vec::new(),
            log: now.log.iter().cloned().collect(),
        })
    }

    /// By its own words alone, which went through the plan's mask; of one whose plan is gone
    /// what may have a secret in it was held back.
    fn failed_apply(&self, run: &ApplyRun) -> Option<Failed> {
        let now = run.now();
        let end = now.end.as_ref()?;
        let fate = match &end.how {
            ApplyHow::Failed(_) => Fate::Failed,
            ApplyHow::NeverBegan(_) => Fate::NeverBegan,
            ApplyHow::NotKnown(_) => Fate::NotKnown,
            ApplyHow::Applied | ApplyHow::StillLocked | ApplyHow::Stopped => return None,
        };
        let progress = &now.progress;
        let rows = &progress.rows;
        let mut diagnostics: Vec<_> = rows.iter().filter_map(|it| it.error.clone()).collect();
        diagnostics.extend(progress.diagnostics.iter().cloned());
        let of = |state: State| -> Vec<&str> {
            let its = rows.iter().filter(|it| it.state == state && it.action.is_some());
            its.map(|it| &*it.address).collect()
        };
        let mut facts: Vec<String> = [
            ("Failed", State::Failed),
            ("Done", State::Done),
            ("Begun, and nothing more was heard of", State::Running),
            ("Not begun", State::Waiting),
        ]
        .into_iter()
        .filter_map(|(what, state)| fact(what, &of(state)))
        .collect();
        if end.unsaved.is_some() {
            facts.push("The state after it isn't saved where it belongs.".to_owned());
        }
        if run.is_production() {
            facts.push("It was production when it was applied.".to_owned());
        }
        if progress.held_back > 0 {
            let words = "lines that may have a secret in them aren't here.";
            facts.push(format!("{} {words}", progress.held_back));
        }
        Some(Failed {
            doing: Doing::Apply(fate),
            of: Of::at(run.place().clone()),
            why: diagnostics.is_empty().then(|| end.how.to_string()),
            diagnostics,
            lock: end.lock.clone(),
            facts,
            log: progress.log.iter().cloned().collect(),
        })
    }

    pub fn why_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.failed()?;
        let button = push("Ask Why…", false, &self.theme).debug_selector(|| "why".into());
        let button = button.on_click(cx.listener(|this, _, window, cx| {
            this.ask_why(window, cx);
        }));
        Some(button.into_any_element())
    }

    /// Puts together what an agent is told, for the sheet in which the person says which.
    /// Nothing goes to any before that.
    pub fn ask_why(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(failed) = self.failed() else { return };
        let shared = self.app.read(cx).shared.clone();
        let workspace = self.window.clone();
        self.says = Some("Reading the root…".into());
        let brief = cx.background_executor().spawn(async move { failed.brief(&shared).await });
        cx.spawn_in(window, async move |this, cx| {
            let brief = brief.await;
            let brief = here::update(&this, cx, |this, _, cx| {
                this.says = None;
                cx.notify();
                brief.map_err(|why| this.says = Some(why.into())).ok()
            });
            if let Some(brief) = brief.flatten() {
                here::update(&workspace, cx, |it, window, cx| it.ask_agent(brief, window, cx));
            }
        })
        .detach();
        cx.notify();
    }
}

/// What an agent is told of a validate of `folder` that found these, for the sheet in which
/// the person says which agent: the editor's bar asks as the place for plans does. Or why it
/// can't be put together.
pub fn why_invalid(
    terraform: &Entity<Terraform>,
    folder: PathBuf,
    diagnostics: Vec<Diagnostic>,
    cx: &App,
) -> Task<Result<Brief, String>> {
    let shared = terraform.read(cx).shared.clone();
    cx.background_executor().spawn(async move {
        let gone = || "The folder can’t be read.".to_owned();
        let (checkout, folder) = checkout_at(&folder, &shared.home).ok_or_else(gone)?;
        let root = folder.strip_prefix(checkout.top()).map_err(|_| gone())?;
        let place = Place {
            checkout: checkout.top().to_owned(),
            root: slashed(root),
            // It has asked for none: the folder says it.
            workspace: String::new(),
        };
        let failed = Failed {
            doing: Doing::Validate,
            of: Of::at(place),
            why: None,
            diagnostics,
            lock: None,
            facts: Vec::new(),
            log: Vec::new(),
        };
        failed.brief(&shared).await
    })
}

fn named(all: &[String]) -> Vec<&str> {
    all.iter().map(String::as_str).collect()
}

fn failed_test(run: &TestRun, of: Of) -> Option<Failed> {
    let now = run.now();
    let How::Failed(why) = &now.end.as_ref()?.how else { return None };
    let report = &now.report;
    let failed =
        report.runs.iter().filter(|it| matches!(it.status, Some(Status::Fail | Status::Error)));
    let failed: Vec<_> = failed.map(|it| format!("{} in {}", it.name, it.file)).collect();
    let diagnostics: Vec<_> = report.diagnostics.iter().map(|it| it.diagnostic.clone()).collect();
    let facts = [
        fact("Runs that failed", &named(&failed)),
        fact("Made by the tests and still there", &named(&report.left)),
    ];
    Some(Failed {
        doing: Doing::Test,
        of,
        why: diagnostics.is_empty().then(|| why.clone()),
        diagnostics,
        lock: None,
        facts: facts.into_iter().flatten().collect(),
        log: Vec::new(),
    })
}

impl Failed {
    /// With what the root says by now, or why it can't be read.
    async fn brief(&self, shared: &Shared) -> Result<Brief, String> {
        let place = &self.of.place;
        let gone = || format!("{} can’t be read.", name(&place.root));
        let overview: Arc<Overview> = self.of.overview(shared).ok_or_else(gone)?;
        let root = overview.checkout.root(&place.root).ok_or_else(gone)?;
        let is_pinned = root.wanted.pin.is_some();
        let program = shared.program(&overview.folder(&place.root), is_pinned).await.ok();
        let version = match &program {
            Some(program) => shared.version(program, is_pinned).await.map(|it| it.to_string()),
            None => None,
        };
        let judged = self.of.judged(shared, &overview);
        let workspace = match &*place.workspace {
            "" => root.workspace.name().unwrap_or_default(),
            named => named,
        };
        let told = agent::failure(&agent::Failure {
            doing: self.doing,
            path: &place.root,
            root: &root,
            judged: &judged,
            workspace,
            version: version.as_deref(),
            why: self.why.as_deref(),
            diagnostics: &self.diagnostics,
            lock: self.lock.as_ref(),
            facts: &self.facts,
            log: &self.log,
            now: Timestamp::now().to_zoned_datetime(TimeZone::system()),
        });
        let doing = match self.doing {
            Doing::Plan => "plan",
            Doing::Init => "init",
            Doing::Validate => "validate",
            Doing::Test => "test",
            Doing::Apply(_) => "apply",
        };
        let how = match self.doing {
            Doing::Apply(Fate::NotKnown) => "whose end isn’t known",
            Doing::Apply(Fate::NeverBegan) => "which never began",
            _ => "which failed",
        };
        Ok(Brief {
            subject: format!("terraform {doing} in {}, {how}", name(&place.root)),
            text: told.text,
            parts: told.log.map(|it| Part::new("Its last lines", it)).into_iter().collect(),
            question: told.question,
            is_made: true,
            folder: Some(place.checkout.clone()),
            ..Brief::default()
        })
    }
}
