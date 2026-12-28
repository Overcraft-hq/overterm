//! What may be done with a plan beside its apply: waiting for the lock that stopped it,
//! planning a part of it, its rows' menu, its summary, and an agent that is asked why one
//! has failed. No plan begins here in another way than by Plan: it asks what that asks.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, ClickEvent, Context, Pixels, Point, SharedString, Window, prelude::*};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_field::here;
use overterm_terraform::agent::{self, Doing, Titled};
use overterm_terraform::diagnostic::Diagnostic;
use overterm_terraform::lock::Lock;
use overterm_terraform::plan::Action;
use overterm_terraform::rows::{Id, Row, Section, rows};
use overterm_terraform_run::session::{How, InitRun, Place, PlanNow, PlanRun};
use overterm_terraform_run::{Patience, Scope};
use overterm_window::{Entry, MenuItem, push};

use crate::around::Whom;
use crate::known::Shared;
use crate::page::wide;
use crate::plan::{Of, Page, PlanView, Shows, Want};
use crate::reading::{Overview, name};
use crate::unlocking::Unlocking;

/// What an agent is told, before the root is read for it.
struct Failed {
    doing: Doing,
    of: Of,
    why: Option<String>,
    diagnostics: Vec<Diagnostic>,
    lock: Option<Lock>,
    log: Vec<String>,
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
                        let want = Want { overview, path, scope, files, patience };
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
                    log: Vec::new(),
                })
            }
            Shows::Init(run, wanted) => {
                self.failed_init(run, Of::wanted(run.place().clone(), wanted))
            }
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
            log: now.log.iter().cloned().collect(),
        })
    }

    pub fn why_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.failed()?;
        let button = push("Ask Why…", false, &self.theme).debug_selector(|| "why".into());
        let button = button.on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
            this.ask_why(event.position(), window, cx);
        }));
        Some(button.into_any_element())
    }

    /// Looks for whom it can be asked of, and lets the person choose. Nothing goes to any
    /// before that.
    pub fn ask_why(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(failed) = self.failed() else { return };
        let (shared, workspace) = (self.app.read(cx).shared.clone(), self.window.clone());
        let (around, checkout) = (self.around.clone(), failed.of.place.checkout.clone());
        self.says = Some("Looking for an agent…".into());
        let words = cx.background_executor().spawn(async move { failed.words(&shared).await });
        cx.spawn_in(window, async move |this, cx| {
            let whom = workspace.update(cx, |it, cx| around.whom(it, &checkout, cx));
            let whom = match whom {
                Ok(whom) => whom.await,
                Err(_) => return,
            };
            let words = words.await;
            let _ = here::update(&this, cx, |this, window, cx| {
                this.says = None;
                cx.notify();
                match words {
                    Ok(words) => this.choose(whom, words, at, window, cx),
                    Err(why) => this.says = Some(why.into()),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn choose(
        &mut self,
        whom: Vec<Whom>,
        words: String,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut entries: Vec<Entry> = Vec::new();
        for one in whom {
            let words = words.clone();
            let tells = one.tells;
            let item = self.item(cx, one.name, move |this, window, cx| {
                this.says = Some("Handing it over…".into());
                cx.notify();
                let told = tells(words.clone(), window, cx);
                cx.spawn(async move |this, cx| {
                    let why = told.await;
                    let _ = this.update(cx, |this, cx| {
                        let done = "It was asked. The answer comes in its tab.";
                        this.says = Some(why.unwrap_or_else(|| done.into()));
                        cx.notify();
                    });
                })
                .detach();
            });
            entries.push(item.into());
        }
        if !entries.is_empty() {
            entries.push(Entry::Line);
        }
        let copy = self.item(cx, "Copy the Question", move |this, window, cx| {
            this.copy(words.clone(), "The question is copied.", window, cx);
        });
        entries.push(copy.into());
        self.open_menu(entries, at, window, cx);
    }
}

impl Failed {
    /// With what the root says by now, or why it can't be read.
    async fn words(&self, shared: &Shared) -> Result<String, String> {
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
        Ok(agent::failure(&agent::Failure {
            doing: self.doing,
            path: &place.root,
            root: &root,
            judged: &judged,
            workspace,
            version: version.as_deref(),
            why: self.why.as_deref(),
            diagnostics: &self.diagnostics,
            lock: self.lock.as_ref(),
            log: &self.log,
            now: Timestamp::now().to_zoned_datetime(TimeZone::system()),
        }))
    }
}
