//! What is put into the vault's notes from elsewhere in the window: a line typed over
//! it, what a terminal printed; and the note of a tab's branch. It is always the
//! person's own vault, whatever the panel shows.

use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, AsyncApp, Context, Entity, Focusable as _, Task, Window, prelude::*};
use jiff::{Timestamp, ZonedDateTime};
use overterm_field::here;
use overterm_masking::tokens::mask_tokens;
use overterm_notes::undo::{Done, Kept, Written};
use overterm_notes::vault::{Problem, Vault, title};
use overterm_notes::{append, work};
use overterm_platform::process::Cancel;
use overterm_window::{Corner, Selected, Workspace};

use crate::book::Book;
use crate::checkout::Checkout;
use crate::hub::Notes;
use crate::panel::{ChangesOpen, Shown};
use crate::quick::{Choice, Quick, QuickEvent, To};

const NO_CHECKOUT: &str =
    "This tab isn’t in a git checkout: a branch’s note is for the branch a checkout is on.";

/// The vault that something is put into.
pub(crate) struct Place {
    pub vault: Arc<Vault>,
    book: Entity<Book>,
    changes: ChangesOpen,
    /// Where the branches' notes are read for the windows.
    branches: Option<Entity<Book>>,
    /// None where the person wants no text from before kept.
    kept: Option<Kept>,
}

impl Place {
    /// In the text of a note that is open, for the person to save or undo; else in the
    /// file. The note isn't opened for it.
    pub async fn put(
        &self,
        path: String,
        change: impl Fn(&str) -> String + Send + 'static,
        cx: &mut AsyncApp,
    ) -> Result<(), String> {
        let file = self.vault.root().join(&path);
        if cx.update(|cx| (self.changes)(&file, &change, cx)) {
            return Ok(());
        }
        let (vault, kept) = (self.vault.clone(), self.kept.clone());
        let written = cx.background_executor().spawn(async move {
            let Ok((before, after)) =
                vault.edit(&path, |text| Ok::<_, Infallible>(change(text)))?;
            if let Some(kept) = kept {
                let now = Timestamp::now();
                let label = format!("Added to “{}”", title(&path));
                let written = vec![Written::new(&path, &before, &after)];
                // Without it the note stands: it only can't be put back.
                let _ = kept.keep(&Done::new(&label, &vault, now, written), now);
            }
            Ok::<_, Problem>(())
        });
        let written = written.await.map_err(|why| why.to_string());
        self.read_again(cx);
        written
    }

    /// Something of it was written: what was done here is seen at once.
    pub fn read_again(&self, cx: &mut AsyncApp) {
        for book in std::iter::once(&self.book).chain(&self.branches) {
            book.update(cx, |it, cx| it.read_again(cx));
        }
    }
}

pub(crate) fn no_branch(top: &Path) -> String {
    let name = top.file_name().unwrap_or_default().to_string_lossy();
    format!(
        "“{name}” isn’t on a branch — its HEAD is detached — so there is no branch to keep a note for."
    )
}

/// The branch's note, made the first time it is asked for. `shown`: its checkout as
/// people write it. `template`: the vault's note that the settings name.
pub(crate) fn branch_note(
    vault: &Vault,
    on: &Checkout,
    shown: &str,
    template: &str,
    now: &ZonedDateTime,
) -> Result<String, String> {
    let named = on.branch.as_ref().zip(on.note());
    let (branch, path) = named.ok_or_else(|| no_branch(&on.top))?;
    let text = || {
        let template = match vault.template(template).map(|it| vault.read(&it)) {
            Some(Err(why)) if !why.is_not_found() => return Err(why),
            read => read.and_then(Result::ok),
        };
        let about = work::Branch { repository: &on.repository, branch, checkout: shown };
        Ok(about.text(template.as_deref(), now, vault.settings()))
    };
    vault.ensure(&path, text).map(|it| it.path).map_err(|why| why.to_string())
}

impl Notes {
    /// The person's vault, to put something into; none until one is chosen.
    pub(crate) fn place(
        &self,
        changes: ChangesOpen,
        cx: &App,
    ) -> Option<impl FnOnce() -> Place + use<>> {
        let (book, branches) = (self.vault()?, self.branches());
        let kept = self.wishes.keeps.then(|| self.kept());
        let read = book.read(cx);
        let (known, root) = (read.vault.clone(), read.root().to_owned());
        Some(move || {
            let vault = known.unwrap_or_else(|| Arc::new(Vault::new(root)));
            Place { vault, book, branches, changes, kept }
        })
    }
}

impl Shown {
    /// Said where it is seen: in the panel, else in the window's corner.
    pub(crate) fn tell(&mut self, why: String, window: &Window, cx: &mut Context<Self>) {
        if self.is_shown() {
            return self.fail(why, cx);
        }
        self.ask(window, cx, move |it, window, cx| {
            let corner = Corner { title: "Notes".into(), words: why.into(), open: None };
            it.show_corner(corner, |_, _, _| (), window, cx);
        });
    }

    /// The person's vault; without one the panel says so, and offers one.
    pub(crate) fn place(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl FnOnce() -> Place + use<>> {
        if self.hub.read(cx).vault().is_none() {
            if !self.is_shown() {
                self.ask(window, cx, |it, window, cx| it.show_panel("notes", window, cx));
            }
            return None;
        }
        self.hub.read(cx).place(self.files.changes.clone(), cx)
    }

    /// The checkout of the tab in front, which git is asked for, and how people write
    /// where it is.
    fn checkout(&self, cx: &mut Context<Self>) -> Task<Option<(Checkout, String)>> {
        let folder =
            self.window.upgrade().and_then(|it| it.read(cx).directory().map(Path::to_owned));
        let Some((git, folder)) = self.hub.read(cx).git.clone().zip(folder) else {
            return Task::ready(None);
        };
        let found = cx
            .background_executor()
            .spawn(async move { Checkout::of(&git, &folder, &Cancel::new()) });
        cx.spawn(async move |this, cx| {
            let on = found.await?;
            let shown = this.read_with(cx, |it, cx| it.written(&on.top, cx)).ok()?;
            Some((on, shown))
        })
    }

    fn written(&self, folder: &Path, cx: &App) -> String {
        match self.window.upgrade() {
            Some(it) => it.read(cx).tilde(folder),
            None => folder.to_string_lossy().into_owned(),
        }
    }

    // A quick line.

    pub fn ask_quick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.place(window, cx).is_none() {
            return;
        }
        let (choice, theme) = (self.quick_choice, self.theme);
        let quick = cx.new(|cx| Quick::new(choice, &theme, window, cx));
        let hears = here::subscribe(&quick, window, cx, |this, _, event, window, cx| match event {
            QuickEvent::Entered(text, choice) => this.quick_entered(text, *choice, window, cx),
            QuickEvent::Cancelled => this.leave_quick(window, cx),
            QuickEvent::Said(field, event) => this.field_said(field, event, cx),
        });
        let on = self.checkout(cx);
        let known = quick.downgrade();
        cx.spawn(async move |_, cx| {
            let has_one = on.await.is_some();
            let _ = known.update(cx, |it, cx| it.know(has_one, cx));
        })
        .detach();
        let (view, first) = (quick.clone(), quick.focus_handle(cx));
        self.quick = Some((quick, hears));
        self.ask(window, cx, move |it, window, cx| it.show_sheet(view, first, window, cx));
    }

    fn leave_quick(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.quick = None;
        self.ask(window, cx, Workspace::hide_sheet);
    }

    fn quick_entered(
        &mut self,
        text: &str,
        choice: Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.quick_choice = choice;
        let Some(item) = append::item(text, choice.is_task) else {
            return self.leave_quick(window, cx);
        };
        let Some(place) = self.place(window, cx) else { return self.leave_quick(window, cx) };
        let (place, on) = (place(), self.checkout(cx));
        let template = self.hub.read(cx).wishes.branch_template.clone();
        cx.spawn_in(window, async move |this, cx| {
            let on = on.await;
            let vault = place.vault.clone();
            let found = cx.background_executor().spawn(async move {
                let (now, settings) = (ZonedDateTime::now(), vault.settings());
                match choice.to {
                    To::Today => {
                        let made = vault.daily_note(&now).map_err(|why| why.to_string())?;
                        let shown = on.as_ref().map(|it| &*it.1);
                        let branch = on.as_ref().and_then(|it| it.0.branch.as_deref());
                        Ok((made.path, append::heading(&now, settings, shown, branch)))
                    }
                    To::Branch => {
                        let (on, shown) = on.ok_or(NO_CHECKOUT)?;
                        let path = branch_note(&vault, &on, &shown, &template, &now)?;
                        Ok((path, append::heading(&now, settings, None, None)))
                    }
                }
            });
            let put = match found.await {
                Err(why) => Err(why),
                Ok((path, heading)) => {
                    place.put(path, move |text| append::under(text, &heading, &item), cx).await
                }
            };
            here::update(&this, cx, |this, window, cx| match (put, &this.quick) {
                (Ok(()), Some(_)) => this.leave_quick(window, cx),
                (Err(why), Some((quick, _))) => quick.update(cx, |it, cx| it.refuse(why, cx)),
                // Put away meanwhile.
                (Err(why), None) => this.tell(why, window, cx),
                (Ok(()), None) => {}
            });
        })
        .detach();
    }

    // A branch's note.

    /// The note of the branch that the tab in front is on, made the first time.
    pub fn open_branch_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.place(window, cx) else { return };
        let (place, on) = (place(), self.checkout(cx));
        let template = self.hub.read(cx).wishes.branch_template.clone();
        cx.spawn_in(window, async move |this, cx| {
            let on = on.await;
            let vault = place.vault.clone();
            let made = cx.background_executor().spawn(async move {
                let (on, shown) = on.ok_or(NO_CHECKOUT)?;
                let path = branch_note(&vault, &on, &shown, &template, &ZonedDateTime::now())?;
                Ok::<PathBuf, String>(vault.root().join(path))
            });
            let made = made.await;
            place.read_again(cx);
            here::update(&this, cx, |this, window, cx| match made {
                Ok(file) => this.open_file(file, window, cx),
                Err(why) => this.tell(why, window, cx),
            });
        })
        .detach();
    }

    // What a terminal printed.

    /// What the last command of the terminal in front printed goes to today's note.
    pub fn keep_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.window.upgrade() else { return };
        let workspace = workspace.read(cx);
        let folder = workspace.directory().map(Path::to_owned);
        let Some(terminal) = workspace.front_terminal() else {
            return self.tell("There is no terminal in front.".into(), window, cx);
        };
        if workspace.front_has_secrets() {
            let why = "Not put in the note: this pane printed Terraform’s secrets.";
            return self.tell(why.into(), window, cx);
        }
        let Some((ran, text)) = terminal.read(cx).last_output() else {
            let why = "No command that ended is known here: the shell tells of none, or its output is gone.";
            return self.tell(why.into(), window, cx);
        };
        if text.trim().is_empty() {
            let command = overterm_masking::excerpt(&ran.line, 60);
            let why = format!("“{command}” printed nothing to put in the note.");
            return self.tell(why, window, cx);
        }
        self.keep(Selected { text, command: Some(ran.line), folder }, window, cx);
    }

    /// At the end of today's note, under its command. The terminal keeps the keyboard.
    pub fn keep(&mut self, what: Selected, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.place(window, cx) else { return };
        let place = place();
        let folder = what.folder.map(|it| self.written(&it, cx));
        cx.spawn_in(window, async move |this, cx| {
            let vault = place.vault.clone();
            let made = cx.background_executor().spawn(async move {
                let now = ZonedDateTime::now();
                let day = vault.daily_note(&now).map_err(|why| why.to_string())?;
                // A vault may be synced, and is read by others: no token goes into it.
                let text = mask_tokens(&what.text).0;
                let command = what.command.map(|it| mask_tokens(&it).0);
                let (command, folder) = (command.as_deref(), folder.as_deref());
                let entry = append::terminal(&text, command, folder, &now, vault.settings());
                Ok::<_, String>((day.path, entry))
            });
            let put = match made.await {
                Err(why) => Err(why),
                Ok((path, entry)) => {
                    place.put(path, move |note| append::after(note, &entry), cx).await
                }
            };
            if let Err(why) = put {
                here::update(&this, cx, |this, window, cx| this.tell(why, window, cx));
            }
        })
        .detach();
    }
}
