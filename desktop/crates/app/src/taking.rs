//! What a person has in the shipped app is here from the first start. It is
//! taken before anything of this app's own is read, said once in the window's
//! corner, and there to be asked for in the app's menu. What is taken, and that
//! nothing is ever written there, is `overterm-import`'s.
//!
//! - **What the first start takes holds as it is**, also where it loosens a
//!   guard: the corner's Show names those. Later ones are changes from outside,
//!   which `settings` holds and asks about.
//! - The shipped app's tabs come only when they are asked for.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use gpui::{App, AsyncApp, Context, PromptLevel, Window, WindowHandle, actions};
use overterm_import::{Import, Standing, Taken, What, Wishes};
use overterm_platform::Platform;
use overterm_window::{Corner, Workspace, windows};

use crate::editing::Editing;
use crate::host::{again, open_window};

actions!(overterm, [FromOverterm]);

/// As in the menu.
pub const NAME: &str = "From Overterm…";
const TITLE: &str = "From Overterm";
const TABS: &str = "Open Overterm's Tabs Here";
/// Nothing in this app has a use for them yet.
const WAITING: [What; 3] = [What::Snippets, What::Layouts, What::Connections];
const WAIT: &str = "Snippets, layouts and connections are only kept here for now: nothing in this \
                    app shows them yet. Passwords stay where they are, in Overterm's keychain.";
/// The corner is looked at so often while something else is said there.
const MOMENT: Duration = Duration::from_secs(1);

#[derive(Clone)]
pub struct Taking {
    /// None: there is nowhere that the shipped app could have anything.
    import: Option<Arc<Mutex<Import>>>,
    taken: Arc<Taken>,
    /// With the histories, which are taken beside the interface.
    all: Arc<OnceLock<Taken>>,
}

/// The histories that the person keeps here.
fn wishes(editing: &Editing, cx: &App) -> Wishes {
    let settings = editing.settings.read(cx);
    let browser = settings.browser();
    Wishes { pages: browser.history.then_some(browser.history_days), clips: settings.clipboard() }
}

/// How it all is when somebody asks.
struct Found {
    standing: Standing,
    has_tabs: bool,
}

impl Taking {
    /// Blocks for a few small files: before the settings are read, which are
    /// among them.
    pub fn at_start(platform: &Platform) -> Self {
        match Import::new(platform) {
            Ok(mut import) => {
                let taken = Arc::new(import.at_start());
                Self { import: Some(Arc::new(Mutex::new(import))), taken, all: Arc::default() }
            }
            Err(error) => {
                eprintln!("overterm: nothing can be taken from Overterm: {error}");
                Self { import: None, taken: Arc::default(), all: Arc::default() }
            }
        }
    }

    /// Whether this start took something, or the shipped app was used here at all:
    /// then the person isn't new. Blocks for a small file.
    pub fn has_found(&self) -> bool {
        let took = !self.taken.files.is_empty() || !self.taken.problems.is_empty();
        took || self.import.as_ref().is_some_and(|it| {
            let import = it.lock().unwrap_or_else(PoisonError::into_inner);
            !matches!(import.tabs(), Ok(None))
        })
    }

    /// Does something with the shipped app's files, beside the interface.
    async fn with<T: Send + 'static>(
        &self,
        cx: &AsyncApp,
        what: impl FnOnce(&mut Import) -> T + Send + 'static,
    ) -> Option<T> {
        let import = self.import.clone()?;
        let work = async move { what(&mut import.lock().unwrap_or_else(PoisonError::into_inner)) };
        Some(cx.background_executor().spawn(work).await)
    }

    /// Takes the histories, then says what this start took, once, when nothing else is
    /// said there. Nothing waits for it: who reads a history here already finds more in
    /// it a moment later.
    pub fn tell(&self, editing: &Editing, window: &Window, cx: &mut Context<Workspace>) {
        let (taking, editing) = (self.clone(), editing.clone());
        let wishes = wishes(&editing, cx);
        cx.spawn_in(window, async move |workspace, cx| {
            let late = taking.with(cx, move |import| import.histories(&wishes)).await;
            let late = late.unwrap_or_default();
            if late.files.iter().any(|it| it.0 == What::Clips) {
                cx.update(|_, cx| shows_clips(cx)).ok();
            }
            let mut all = (*taking.taken).clone();
            all.files.extend(late.files);
            all.problems.extend(late.problems);
            let says = all.says().or_else(|| all.problems.first().cloned());
            let _ = taking.all.set(all);
            let Some(says) = says else { return };
            loop {
                let is_free = workspace.update(cx, |it, _| it.corner_words().is_none());
                match is_free {
                    Ok(true) => break,
                    Ok(false) => cx.background_executor().timer(MOMENT).await,
                    // Its window is gone.
                    Err(_) => return,
                }
            }
            let _ = workspace.update_in(cx, |workspace, window, cx| {
                let corner =
                    Corner { title: TITLE.into(), words: says.into(), open: Some("Show".into()) };
                let shows = move |_: &mut Workspace, _: &mut Window, cx: &mut Context<_>| {
                    cx.defer(move |cx| taking.show(&editing, cx));
                };
                workspace.show_corner(corner, shows, window, cx);
            });
        })
        .detach();
    }

    /// What is the shipped app's here, in the window in front, and what can be
    /// done about it.
    pub fn show(&self, editing: &Editing, cx: &mut App) {
        // With all of them minimized, the one that was opened last.
        let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
        let Some(front) = front.or_else(|| windows(cx).pop()) else { return };
        let (taking, editing) = (self.clone(), editing.clone());
        let wishes = wishes(&editing, cx);
        cx.spawn(async move |cx| {
            let found = taking.with(cx, move |import| Found {
                standing: import.standing(&wishes),
                has_tabs: matches!(import.tabs(), Ok(Some(it)) if !it.windows.is_empty()),
            });
            let found = found.await;
            let found = found.unwrap_or(Found { standing: Standing::default(), has_tabs: false });
            let own = found.standing.own.clone();
            let mut answers = vec!["OK".to_owned()];
            answers.extend(found.has_tabs.then(|| TABS.to_owned()));
            answers.extend(own.iter().map(|it| it.asks_again()));
            let detail = taking.detail(&found.standing);
            let answer = front.update(cx, |_, window, cx| {
                window.activate_window();
                let answers: Vec<&str> = answers.iter().map(String::as_str).collect();
                window.prompt(PromptLevel::Info, TITLE, Some(&detail), &answers, cx)
            });
            let Ok(answer) = answer else { return };
            // Closed with no answer is OK, too.
            let before = 1 + usize::from(found.has_tabs);
            match answer.await.unwrap_or_default() {
                0 => {}
                1 if found.has_tabs => taking.open_tabs(&editing, front, cx).await,
                other => {
                    if let Some(what) = other.checked_sub(before).and_then(|at| own.get(at)) {
                        taking.take_again(*what, &editing, front, cx).await;
                    }
                }
            }
        })
        .detach();
    }

    fn detail(&self, standing: &Standing) -> String {
        let mut lines = standing.lines();
        let waits = |it: &What| WAITING.contains(it);
        lines.extend(standing.follow.iter().chain(&standing.own).any(waits).then(|| WAIT.into()));
        lines.extend(self.all.get().unwrap_or(&self.taken).lines());
        lines.join("\n\n")
    }

    /// A window for each that the shipped app has.
    async fn open_tabs(
        &self,
        editing: &Editing,
        front: WindowHandle<Workspace>,
        cx: &mut AsyncApp,
    ) {
        // As they are now: the question may have stood for long.
        let tabs = match self.with(cx, |import| import.tabs()).await {
            Some(Ok(Some(tabs))) => tabs,
            Some(Err(why)) => return say(front, why, cx),
            _ => return say(front, "Overterm has no tab to open here.".to_owned(), cx),
        };
        let says = tabs.says();
        let mut first = None;
        for session in tabs.windows {
            let (session, place) = again(session);
            let opened = cx.update(|cx| open_window(editing.clone(), session, &place, cx)).await;
            first = first.or(opened);
        }
        match first {
            Some(first) => {
                let _ = first.update(cx, |_, window, _| window.activate_window());
                say(first, says, cx);
            }
            None => say(front, "Overterm's tabs couldn't be opened here.".to_owned(), cx),
        }
    }

    async fn take_again(
        &self,
        what: What,
        editing: &Editing,
        front: WindowHandle<Workspace>,
        cx: &mut AsyncApp,
    ) {
        let wishes = cx.update(|cx| wishes(editing, cx));
        let taken = self.with(cx, move |import| match what {
            What::Pages | What::Clips => import.take_history(what, &wishes).map(|_| None),
            _ => import.take_again(what),
        });
        let taken = taken.await;
        let says = match taken {
            Some(Ok(aside)) => what.is_taken_again(aside.as_deref()),
            Some(Err(why)) => why,
            None => return,
        };
        // The folder is watched, but not every disk tells.
        if matches!(what, What::Settings | What::Keys) {
            cx.update(|cx| editing.settings.update(cx, |settings, cx| settings.reload(cx)));
        }
        if what == What::Clips {
            cx.update(shows_clips);
        }
        say(front, says, cx);
    }
}

/// The clipboard's list and count are read again.
fn shows_clips(cx: &mut App) {
    if let Some(history) = overterm_clipboard_view::history(cx) {
        history.update(cx, |it, cx| {
            it.reload(cx);
            it.refresh_count(cx);
        });
    }
}

fn say(window: WindowHandle<Workspace>, words: String, cx: &mut AsyncApp) {
    let _ = window.update(cx, |workspace, window, cx| {
        let corner = Corner { title: TITLE.into(), words: words.into(), open: None };
        workspace.show_corner(corner, |_, _, _| {}, window, cx);
    });
}

#[cfg(test)]
mod tests;
