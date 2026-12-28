//! A folder that the person chose, their home too: it is scanned because they ask,
//! once, and not again by itself however often the page is opened.

use std::path::{Path, PathBuf};

use gpui::{Context, PathPromptOptions, prelude::*};
use overterm_disk::census::How;
use overterm_disk::history::THRESHOLD;
use overterm_disk::system::{Computer, Files as _, Os};
use overterm_disk::text;
use overterm_resource_list::words;

use crate::folders::Open;
use crate::page::DiskPage;
use crate::rows::Section;

/// What the button says before it is pressed: which folders the system would ask
/// about, and that none of them is read.
pub(crate) fn home_help() -> &'static str {
    match Os::HERE {
        Os::Mac => {
            "Ranks your home folder by size. Desktop, Documents, Downloads, iCloud Drive and the \
             apps’ own data are passed over and named — macOS asks before Overterm reads one of \
             them, so choose one with Choose Folder… to scan it."
        }
        _ => "Ranks your home folder by size.",
    }
}

impl DiskPage {
    /// How a folder is read: a checkout with the classes of what is in it.
    pub(crate) fn how(&self, root: &Path) -> How {
        let is_chosen = self.open.as_ref().is_some_and(|it| it.is_chosen && it.root == root);
        if is_chosen { How::folder() } else { How::checkout(root) }
    }

    /// The known checkout that a folder is in, or is.
    pub(crate) fn checkout_of(&self, folder: &Path) -> Option<PathBuf> {
        let around = self.known.iter().map(|it| &it.path).filter(|it| folder.starts_with(it));
        around.max_by_key(|it| it.components().count()).cloned()
    }

    pub(crate) fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Scan".into()),
        };
        let asked = cx.prompt_for_paths(options);
        let choosing = cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(chosen))) = asked.await else { return };
            let Some(folder) = chosen.into_iter().next() else { return };
            let _ = this.update(cx, |it, cx| it.scan_folder(folder, cx));
        });
        choosing.detach();
    }

    pub(crate) fn scan_home(&mut self, cx: &mut Context<Self>) {
        self.scan_folder(self.reads.home.clone(), cx);
    }

    /// Under the name that a reading has it by: without a link on the way.
    pub(crate) fn scan_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let real = cx.background_executor().spawn(async move {
            let real = Computer.real(&folder);
            real.unwrap_or(folder)
        });
        let finding = cx.spawn(async move |this, cx| {
            let real = real.await;
            let _ = this.update(cx, |it, cx| {
                it.shows_changes = false;
                // What is what in a checkout is told from its top on.
                it.open = Some(match it.checkout_of(&real) {
                    Some(root) => Open { shown: real, ..Open::new(root) },
                    None => Open::chosen(real),
                });
                it.go(Section::Folders, cx);
                it.scan_again(cx);
            });
        });
        finding.detach();
    }

    /// Folders' folder, read now.
    pub(crate) fn scan_again(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return self.refuse("No folder is open: choose one", cx);
        };
        open.is_asked = true;
        let root = open.root.clone();
        self.look(cx);
        self.read_again(&root);
        self.make(cx);
        cx.notify();
    }

    /// What was read of it before stays.
    pub(crate) fn stop_scan(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            open.is_asked = false;
        }
        self.look(cx);
        cx.notify();
    }

    pub(crate) fn toggle_changes(&mut self, cx: &mut Context<Self>) {
        self.shows_changes = !self.shows_changes;
        self.part_mut().listing.chosen.clear();
        self.make(cx);
        cx.notify();
    }

    /// Which folder it is about is the person's to say.
    pub(crate) fn scan_buttons(&self, cx: &Context<Self>) -> Vec<impl IntoElement + use<>> {
        let button =
            |title: &'static str, help: &'static str, does: fn(&mut Self, &mut Context<Self>)| {
                words(title, title, help, &self.theme).on_click(cx.listener(
                    move |this, _, window, cx| {
                        window.focus(&this.focus, cx);
                        this.said = None;
                        does(this, cx);
                    },
                ))
            };
        let mut all = vec![
            button("Choose Folder…", "Another folder, ranked by size", Self::choose_folder),
            button("Scan Home…", home_help(), Self::scan_home),
        ];
        if let Some(open) = &self.open {
            let is_going = self.reads.census.progress(&open.root).is_some();
            all.push(match is_going && open.is_asked {
                true => button("Stop", "What was read before stays", Self::stop_scan),
                false => button("Scan Again", "Reads this folder again  r", Self::scan_again),
            });
        }
        all
    }

    /// Why Folders has no rows.
    pub(crate) fn no_folders(&self) -> String {
        let Some(open) = &self.open else {
            return "No checkout is open here: ↩ on one in Checkouts (1) opens it, or choose a \
                    folder to rank what takes space in it."
                .to_owned();
        };
        if self.reads.census.has_failed(&open.root) {
            return format!("“{}” couldn’t be read.", text::name(&open.root));
        }
        let Some(opened) = self.opened_folder() else {
            return match open.is_asked {
                true => "Reading…".to_owned(),
                false => {
                    let folder = self.path_text(&open.root);
                    format!("r scans {folder}, to rank what takes space in it.")
                }
            };
        };
        if !self.shows_changes {
            return "This folder is empty.".to_owned();
        }
        match &opened.compared.before {
            None => "No earlier scan of this folder to compare with: the next one will say what \
                     grew."
                .to_owned(),
            Some(before) => {
                let when = overterm_disk::kept::age(before.at, jiff::Timestamp::now());
                let much = text::size(THRESHOLD);
                format!("Nothing grew or shrank by {much} or more since the scan {when}.")
            }
        }
    }
}
