//! What is done with a root that is on a list of every checkout's, and not on the card that
//! is open: as the card does it, with the files that the person has chosen for it there.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, Context, Window};
use overterm_field::here;
use overterm_terraform_run::{Logged, Patience, Scope, is_backends};
use overterm_window::{go_to_tab, windows};

use crate::every::OneRoot;
use crate::jobs::{Job, Wanted};
use crate::panel::{ROOTS, RootsPanel, Seen};
use crate::plan::{PLAN, Shows, Want};
use crate::reading::{Overview, name};
use crate::reviewing::ForReview;

#[derive(Clone, Debug)]
pub(crate) enum Does {
    /// To the tab of its checkout, with its card open.
    Show,
    /// A plain shell in its folder.
    Terminal,
    Plan(Scope),
    Run(Job),
    /// What was run, as the list of runs opens it.
    Open(Box<Logged>),
}

/// A root that isn't on the open card.
pub(crate) struct At {
    /// Its checkout's folder, as the panel knows it.
    pub top: PathBuf,
    pub overview: Arc<Overview>,
    pub path: String,
    pub review: Option<ForReview>,
}

impl RootsPanel {
    pub fn does(
        &mut self,
        does: Does,
        root: &OneRoot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match does {
            Does::Show => show(root.clone(), cx),
            Does::Terminal => {
                let (type_in, folder) = (self.type_in.clone(), root.overview.folder(&root.path));
                self.ask(window, cx, move |it, window, cx| {
                    type_in(it, folder, String::new(), window, cx);
                });
            }
            Does::Open(line) => {
                self.plans.update(cx, |it, cx| it.open_run(&line, cx));
                self.show_plans(window, cx);
            }
            Does::Plan(_) | Does::Run(_) => {
                let (top, overview) = (root.top.clone(), root.overview.clone());
                let at = At { top, overview, path: root.path.clone(), review: None };
                self.begin(does, at, window, cx);
            }
        }
    }

    pub fn show_plans(&self, window: &Window, cx: &mut Context<Self>) {
        self.ask(window, cx, |it, window, cx| it.show_aside_from(ROOTS.id, PLAN.id, window, cx));
    }

    /// Once it is known that Overterm can.
    pub fn begin(&mut self, does: Does, at: At, window: &mut Window, cx: &mut Context<Self>) {
        let At { top, overview, path, review } = at;
        let name = name(&path);
        let files = self.chosen_in(&top, &path, |it| !is_backends(it));
        let settings = self.chosen_in(&top, &path, is_backends);
        let words = format!("Looking for terraform, for {name}…");
        self.plans.update(cx, |it, cx| it.show(Shows::Starting(words), cx));
        self.show_plans(window, cx);
        let shared = self.app.read(cx).shared.clone();
        let opened = {
            let (overview, path, files) = (overview.clone(), path.clone(), files.clone());
            let opens = async move { overview.open(&shared, &path, &files).await };
            cx.background_executor().spawn(opens)
        };
        self.beginning = Some(cx.spawn_in(window, async move |this, cx| {
            let cannot = match opened.await {
                Some(it) => it.cannot.clone(),
                None => Some("It can’t be read.".to_owned()),
            };
            let _ = here::update(&this, cx, |this, window, cx| {
                this.beginning = None;
                this.plans.update(cx, |it, cx| match (cannot, does) {
                    (Some(why), _) => it.show(Shows::Refused(name, why), cx),
                    (None, Does::Plan(scope)) => {
                        let patience = Patience::Short;
                        it.start(
                            Want { overview, path, scope, files, patience, review },
                            false,
                            window,
                            cx,
                        );
                    }
                    (None, Does::Run(job)) => {
                        let wanted = Wanted { overview, path, files, settings, job };
                        it.run(wanted, None, window, cx);
                    }
                    (None, _) => {}
                });
            });
        }));
    }

    /// Opens a root's card, now or once its checkout is read.
    pub fn reveal(&mut self, top: PathBuf, path: String, cx: &mut Context<Self>) {
        self.wants = Some((top, path));
        if self.has_wanted() {
            self.read_card(cx);
        }
        cx.notify();
    }

    /// Whether the one that is wanted is there: then it is the open one.
    pub fn has_wanted(&mut self) -> bool {
        let Seen::Is(overview) = &self.seen else { return false };
        let is_it = |it: &mut (PathBuf, String)| {
            self.top.as_ref() == Some(&it.0) && overview.list.roots().any(|row| row.path == it.1)
        };
        let Some((_, path)) = self.wants.take_if(is_it) else { return false };
        self.open = Some(path);
        true
    }
}

/// In whichever window has a tab there, once none is at work any more.
fn show(root: OneRoot, cx: &mut App) {
    cx.defer(move |cx| {
        let is_there = |it: Option<&PathBuf>| it.is_some_and(|it| root.folders.contains(it));
        let found = windows(cx).into_iter().find_map(|window| {
            let it = window.read(cx).ok()?;
            let front = it.tabs().selected().into_iter().chain(it.tabs().iter());
            let tab = front.into_iter().find(|tab| is_there(tab.directory.as_ref()))?;
            Some((window, tab.id))
        });
        // It went elsewhere since: what is listed is read again when that is looked at.
        let Some((window, tab)) = found else { return };
        go_to_tab(tab, cx);
        let _ = window.update(cx, |it, window, cx| {
            if it.shown_panel().is_none_or(|it| it.about().id != ROOTS.id) {
                it.show_panel(ROOTS.id, window, cx);
            }
            let panel = it.view_of(ROOTS.id).and_then(|it| it.downcast::<RootsPanel>().ok());
            if let Some(panel) = panel {
                panel.update(cx, |it, cx| it.reveal(root.top.clone(), root.path.clone(), cx));
            }
        });
    });
}
