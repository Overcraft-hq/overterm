//! A pod's Files tab: the folders of a container, a folder at a time, a file or a folder
//! copied out of it, and a file copied in ([`overterm_kube::within`]).
//!
//! - **It is read as the tab is opened, once**, and again on a press. On production a person
//!   is asked first, once a pod for as long as the app runs, as for a shell: a `kubectl exec`
//!   does it.
//! - **A copy goes on in its tab** and is given up with the object that shows; what was
//!   written by then is taken away.
//! - **Into a container** is a change: reviewed anew, asked each time with what it replaces,
//!   and off where the context is read-only.

use std::io::Read as _;
use std::path::PathBuf;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, Context as Cx, PathPromptOptions, SharedString, Task, UniformListScrollHandle,
    Window, div, prelude::*, px, uniform_list,
};
use overterm_kube::change::{READ_ONLY, spoken};
use overterm_kube::inside::{Entry, Inside};
use overterm_kube::within::{
    self, Copied, Home, Is, Listing, MOST_IN, Packed, Puts, To, fits_here, shown,
};
use overterm_kube_detail::tab::Tab;
use overterm_platform::Folder;
use overterm_window::{Confirmation, Icon, icon, push, tip};

use super::view::{alone, wrong};
use crate::changing::{BUSY, OFF, in_context};
use crate::page::{Over, Page, Prompt};

const WAITS: &str = "On production a listing is asked about first: it runs a command in the \
                     container. Nothing is read until then.";
const HIDDEN: &str = "Its name has characters that can't be seen or read, so it isn't asked for.";
const NOT_A_PATH: &str = "That is no path.";
const MOVED: &str = "Nothing was copied: the page went elsewhere while it was checked.";

pub struct Files {
    entry: Option<Entry>,
    /// Which of its containers.
    at: usize,
    /// Empty: where the container begins.
    pub folder: String,
    pub stands: Stands,
    pub listing: Listing,
    /// What became of the last copy.
    pub says: Option<Result<String, String>>,
    reads: Option<Task<()>>,
    copies: Option<Task<()>>,
    scroll: UniformListScrollHandle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Nothing was asked for yet.
    New,
    /// For the person's yes.
    Waits,
    Reads,
    There,
    Not(String),
}

impl Default for Files {
    fn default() -> Self {
        Self {
            entry: None,
            at: 0,
            folder: String::new(),
            stands: Stands::New,
            listing: Listing::default(),
            says: None,
            reads: None,
            copies: None,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

impl Files {
    fn home(&self) -> Option<&Home> {
        self.entry.as_ref()?.homes.get(self.at)
    }
}

fn size(bytes: u64) -> String {
    let of = |unit: u32| bytes as f64 / f64::from(1 << unit);
    match bytes {
        0..1_024 => format!("{bytes} B"),
        1_024..0x10_0000 => format!("{:.1} KB", of(10)),
        0x10_0000..0x4000_0000 => format!("{:.1} MB", of(20)),
        _ => format!("{:.1} GB", of(30)),
    }
}

/// What came out, and what didn't.
fn told(copied: &Copied, name: &str, to: &std::path::Path) -> String {
    let files = if copied.files == 1 { "1 file".into() } else { format!("{} files", copied.files) };
    let mut said = format!("Copied {name}: {files}, {}, to {}.", size(copied.bytes), to.display());
    if copied.left_out > 0 {
        said += &format!(" {}", left(copied.left_out, &copied.named));
    }
    said
}

fn left(count: usize, named: &[String]) -> String {
    let more = if count > named.len() { "…" } else { "" };
    let named = named.join(", ");
    format!("{count} left out — links, devices, names that can't be had there: {named}{more}")
}

impl Page {
    pub fn files(&mut self) -> Option<&mut Files> {
        self.opened_detail_mut()?.files.as_mut()
    }

    /// The tab shows, or doesn't any more: then what is being read is given up.
    pub fn look_at_files(&mut self, cx: &mut Cx<Self>) {
        let is_here = self.is_shown && self.tab == Tab::Files;
        let Some(opened) = self.opened_detail_mut() else { return };
        if !is_here {
            if let Some(files) = opened.files.as_mut().filter(|it| it.stands == Stands::Reads) {
                (files.reads, files.stands) = (None, Stands::New);
            }
            return;
        }
        if opened.files.get_or_insert_default().stands == Stands::New {
            self.list_files(false, cx);
        }
    }

    fn files_stand(&mut self, stands: Stands, cx: &mut Cx<Self>) {
        if let Some(files) = self.files() {
            files.stands = stands;
        }
        cx.notify();
    }

    /// Reads the folder that shows. `is_pressed`: a person wants it, and may be asked.
    pub fn list_files(&mut self, is_pressed: bool, cx: &mut Cx<Self>) {
        let Some(place) = self.opened_detail().map(|it| it.place.clone()) else { return };
        if let Some(why) = self.why_not_inside(Inside::Files, std::slice::from_ref(&place), cx) {
            return self.files_stand(Stands::Not(why), cx);
        }
        let ways = self.clusters.read(cx).ways().cloned();
        let (Some(looks), Some(ways)) = (&self.looks, ways) else {
            return self.files_stand(Stands::Not(OFF.into()), cx);
        };
        let context = looks.context.clone();
        let terminals = &self.clusters.read(cx).terminals;
        let is_free =
            !context.is_as_production() || terminals.has_been_in(&context, &place, Inside::Files);
        if !is_free && !is_pressed {
            return self.files_stand(Stands::Waits, cx);
        }
        let Some(files) = self.files() else { return };
        if let Some(entry) = files.entry.clone().filter(|_| is_free) {
            return self.lists(entry, cx);
        }
        files.stands = Stands::Reads;
        let enters = ways.enters(&context, Inside::Files, &place);
        let enters = cx.background_executor().spawn(enters);
        let reads = cx.spawn(async move |this, cx| {
            let entry = enters.await;
            let _ = this.update(cx, |this, cx| match entry {
                Err(why) => this.files_stand(Stands::Not(why), cx),
                Ok(entry) if is_free => this.lists(entry, cx),
                Ok(entry) => this.asks_to_list(entry, cx),
            });
        });
        if let Some(files) = self.files() {
            files.reads = Some(reads);
        }
        cx.notify();
    }

    fn asks_to_list(&mut self, entry: Entry, cx: &mut Cx<Self>) {
        self.files_stand(Stands::Waits, cx);
        let own = self.own;
        let page = cx.weak_entity();
        // Once what goes on now is over, for that may have the window.
        cx.defer(move |cx| {
            let _ = own.update(cx, |_, window, cx| {
                let _ = page.update(cx, |it, cx| it.asks_in(entry, window, cx));
            });
        });
    }

    fn asks_in(&mut self, entry: Entry, window: &mut Window, cx: &mut Cx<Self>) {
        let stands = self.window.read_with(cx, |it, cx| it.confirmation(cx).is_some());
        if !self.is_of(&entry) || stands.unwrap_or(true) {
            return;
        }
        let place = &entry.place;
        let namespace = place.namespace.as_deref().unwrap_or_default();
        let lines = [
            format!(
                "Listing {} runs a command in its container, with your own credentials: kubectl \
                 exec, and the container's sh. So does each copy out of it. It reads, and changes \
                 nothing there.",
                spoken(place)
            ),
            "This is asked once a pod for as long as Overterm runs.".into(),
        ];
        let asks = Confirmation {
            title: "Look into the files of a production pod?".into(),
            lines: lines.into_iter().chain(entry.note.clone()).map(Into::into).collect(),
            button: "List Files".into(),
            ..in_context(&entry.context, &format!("namespace {namespace}"))
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |it, cx| {
                if yes && it.is_of(&entry) {
                    it.clusters.update(cx, |it, _| it.terminals.was_in(&entry));
                    it.lists(entry, cx);
                }
            });
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    /// Whether the tab still shows what `entry` was asked for.
    fn is_of(&self, entry: &Entry) -> bool {
        let is_same = |it: &overterm_kube::Context| {
            it.name == entry.context.name && it.is_same_way(&entry.context)
        };
        self.is_shown
            && self.tab == Tab::Files
            && self.over.is_none()
            && self.looks.as_ref().is_some_and(|it| is_same(&it.context))
            && self.opened_detail().is_some_and(|it| it.place == entry.place)
    }

    fn lists(&mut self, entry: Entry, cx: &mut Cx<Self>) {
        let Some(ways) = self.clusters.read(cx).ways().cloned() else { return };
        let Some(files) = self.files() else { return };
        files.at = files.at.min(entry.homes.len().saturating_sub(1));
        files.entry = Some(entry.clone());
        let Some(home) = files.home().cloned() else {
            return self.files_stand(Stands::Not("The pod says no container.".into()), cx);
        };
        if files.folder.is_empty() {
            files.folder = home.folder.clone();
        }
        let folder = files.folder.clone();
        let lists = cx.background_executor().spawn(ways.lists(&entry, &home, &folder));
        files.stands = Stands::Reads;
        files.reads = Some(cx.spawn(async move |this, cx| {
            let listing = lists.await;
            let _ = this.update(cx, |this, cx| {
                let Some(files) = this.files().filter(|it| it.folder == folder) else { return };
                files.reads = None;
                (files.listing, files.stands) = match listing {
                    Ok(listing) => (listing, Stands::There),
                    Err(why) => (Listing::default(), Stands::Not(why)),
                };
                files.scroll = UniformListScrollHandle::new();
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn open_folder(&mut self, folder: String, cx: &mut Cx<Self>) {
        if let Some(files) = self.files() {
            files.folder = folder;
        }
        self.list_files(true, cx);
    }

    fn pick_home(&mut self, at: usize, cx: &mut Cx<Self>) {
        if let Some(files) = self.files() {
            files.at = at;
            files.folder.clear();
        }
        self.list_files(true, cx);
    }

    fn asks_folder(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(folder) = self.files().map(|it| it.folder.clone()) else { return };
        let (field, _hears) = self.asks("Path", window, cx);
        field.update(cx, |it, cx| {
            it.set_text(&folder, cx);
            it.select_all(cx);
        });
        self.over = Some(Over::Asks { asks: Prompt::Folder, field, why: None, _hears });
        cx.notify();
    }

    /// Why what was typed is no folder; `None`: it is gone to.
    pub fn typed_folder(
        &mut self,
        typed: &str,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) -> Option<&'static str> {
        let folder = self.files().map(|it| it.folder.clone()).unwrap_or_default();
        let Some(path) = within::path(typed, &folder) else { return Some(NOT_A_PATH) };
        self.close_over(window, cx);
        self.open_folder(path, cx);
        None
    }

    // Out of it.

    /// The person says where, and once more if something is there.
    fn copy_out(&mut self, entry: &within::Entry, window: &mut Window, cx: &mut Cx<Self>) {
        let is_folder = entry.is == Is::Folder;
        let Some(files) = self.files() else { return };
        if files.copies.is_some() {
            return self.say(BUSY, cx);
        }
        let from = within::join(&files.folder, &entry.name);
        let (Some(of), Some(home)) = (files.entry.clone(), files.home().cloned()) else { return };
        let name = if fits_here(&entry.name) { &*entry.name } else { "copy" };
        let downloads = self.clusters.read(cx).platform().folders().clone();
        let downloads = downloads.path(Folder::Downloads).to_owned();
        let asked = cx.prompt_for_new_path(&downloads, Some(name));
        let task = cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = asked.await else {
                let _ = this.update(cx, |it, _| it.files().map(|it| it.copies = None));
                return;
            };
            let there = {
                let path = path.clone();
                cx.background_executor().spawn(async move { std::fs::symlink_metadata(path).ok() })
            };
            let there = there.await;
            let is_taken = there.as_ref().is_some_and(|it| is_folder || it.is_dir());
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(files) = this.files() {
                    files.copies = None;
                }
                let what = Out { of, home, from, is_folder, path };
                if is_taken {
                    let why =
                        format!("There is a {} already: choose another name.", what.path.display());
                    return this.copied(Err(why), cx);
                }
                match there {
                    Some(_) => this.asks_to_replace(what, window, cx),
                    None => this.copies_out(what, false, cx),
                }
            });
        });
        if let Some(files) = self.files() {
            files.copies = Some(task);
        }
    }

    fn asks_to_replace(&mut self, what: Out, window: &mut Window, cx: &mut Cx<Self>) {
        let goes = format!(
            "{} from {} takes its place on this computer.",
            shown(within::name(&what.from)),
            spoken(&what.of.place)
        );
        let asks = Confirmation {
            title: format!("Replace {}?", what.path.display()).into(),
            lines: vec![goes.into()],
            button: "Replace".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            if yes {
                let _ = page.update(cx, |it, cx| it.copies_out(what, true, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    fn copies_out(&mut self, what: Out, replaces: bool, cx: &mut Cx<Self>) {
        let Some(ways) = self.clusters.read(cx).ways().cloned() else { return };
        if self.opened_detail().is_none_or(|it| it.place != what.of.place) {
            return;
        }
        let Out { of, home, from, is_folder, path } = what;
        let to = To { path: path.clone(), replaces };
        let copies = ways.copies_out(&of, &home, &from, is_folder, to);
        let copies = cx.background_executor().spawn(copies);
        let Some(files) = self.files() else { return };
        let name = shown(within::name(&from));
        files.says = Some(Ok(format!("Copying {name}…")));
        files.copies = Some(cx.spawn(async move |this, cx| {
            let copied = copies.await;
            let said = copied.map(|it| told(&it, &name, &path));
            let _ = this.update(cx, |it, cx| it.copied(said, cx));
        }));
        cx.notify();
    }

    fn copied(&mut self, said: Result<String, String>, cx: &mut Cx<Self>) {
        if let Some(files) = self.files() {
            (files.copies, files.says) = (None, Some(said));
        }
        cx.notify();
    }

    // Into it.

    /// One file or folder, which the person picks; then all is looked at anew, and they are
    /// asked. Not every system's panel can pick either, so each has its button.
    fn copy_in(&mut self, is_folder: bool, window: &mut Window, cx: &mut Cx<Self>) {
        let is_busy = self.changing.is_some();
        let writable = self.looks.as_ref().is_some_and(|it| it.context.is_writable());
        let Some(files) = self.files() else { return };
        if is_busy || files.copies.is_some() {
            return self.say(BUSY, cx);
        }
        if !writable {
            return self.say(READ_ONLY, cx);
        }
        let folder = files.folder.clone();
        let (Some(entry), Some(home)) = (files.entry.clone(), files.home().cloned()) else {
            return;
        };
        let options = PathPromptOptions {
            files: !is_folder,
            directories: is_folder,
            multiple: false,
            prompt: Some("Copy In".into()),
        };
        let asked = cx.prompt_for_paths(options);
        let Some(ways) = self.clusters.read(cx).ways().cloned() else { return };
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let picked = match asked.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let checks = async {
                let Some(path) = picked else { return Ok(None) };
                let reads = async move { if is_folder { pack(&path) } else { read(&path) } };
                let goes = cx.background_executor().spawn(reads).await?;
                let name = &goes.name;
                // Its rights, and which pod it is, as they are now.
                let enters = ways.enters(&entry.context, Inside::Files, &entry.place);
                let now = cx.background_executor().spawn(enters).await?;
                let home = now.homes.iter().find(|it| it.container == home.container).cloned();
                let home = home.ok_or("The pod has no such container any more.")?;
                let lists = ways.lists(&now, &home, &folder);
                let there = cx.background_executor().spawn(lists).await?;
                let there = there.entries.into_iter().find(|it| it.name == *name);
                if is_folder && there.is_some() {
                    return Err(format!("{name} is there already, so nothing was copied."));
                }
                if there.as_ref().is_some_and(|it| it.is == Is::Folder) {
                    return Err(format!("{name} is a folder there, so nothing was copied."));
                }
                let what = match there {
                    _ if is_folder => Puts::Folder,
                    Some(_) => Puts::Replaces,
                    None => Puts::New,
                };
                Ok(Some(In { entry: now, home, folder, goes, what }))
            };
            let checked: Result<Option<In>, String> = checks.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.changing = None;
                match checked {
                    Ok(Some(what)) => this.asks_to_copy_in(what, window, cx),
                    Ok(None) => {}
                    Err(why) => this.copied(Err(why), cx),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn asks_to_copy_in(&mut self, what: In, window: &mut Window, cx: &mut Cx<Self>) {
        let stands = self.window.read_with(cx, |it, cx| it.confirmation(cx).is_some());
        if !self.is_of(&what.entry) || stands.unwrap_or(true) {
            return self.say(MOVED, cx);
        }
        let asks = what.question();
        let page = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |it, cx| match yes {
                true => it.copies_in(what, cx),
                false => it.say("Nothing was copied.", cx),
            });
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    fn copies_in(&mut self, what: In, cx: &mut Cx<Self>) {
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        let Some(ways) = self.clusters.read(cx).ways().cloned() else { return };
        let In { entry, home, folder, goes: Goes { name, data, .. }, what } = what;
        let said = format!("{name} into {} at {folder}", spoken(&entry.place));
        let copies = ways.copies_in(&entry, &home, &folder, &name, data, what);
        let copies = cx.background_executor().spawn(copies);
        self.say(format!("Copying {said}…"), cx);
        self.changing = Some(cx.spawn(async move |this, cx| {
            let copied = copies.await;
            let _ = this.update(cx, |this, cx| {
                (this.changing, this.says) = (None, None);
                let is_done = copied.is_ok();
                let is_here = this.is_of(&entry);
                match copied {
                    Ok(()) if is_here => this.copied(Ok(format!("Copied {said}.")), cx),
                    Err(why) if is_here => this.copied(Err(why), cx),
                    Ok(()) => this.say(format!("Copied {said}."), cx),
                    Err(why) => this.say(why, cx),
                }
                if is_done && is_here {
                    this.list_files(true, cx);
                }
            });
        }));
    }

    // How it looks.

    pub fn files_drawn(&mut self, cx: &mut Cx<Self>) -> AnyElement {
        let theme = self.theme;
        let is_writable = self.looks.as_ref().is_some_and(|it| it.context.is_writable());
        let Some(files) = self.files() else { return div().into_any_element() };
        let (folder, stands) = (files.folder.clone(), files.stands.clone());
        let (says, at) = (files.says.clone(), files.at);
        let (scroll, is_cut) = (files.scroll.clone(), files.listing.is_cut);
        let count = files.listing.entries.len();
        let homes: Vec<_> = files.entry.iter().flat_map(|it| &it.homes).cloned().collect();
        let row = || div().flex_none().flex().flex_wrap().items_center().gap(px(6.0));
        let row = || row().px(px(12.0)).pt(px(6.0)).text_size(px(11.5));

        let homes = (homes.len() > 1).then(|| {
            let homes = homes.into_iter().enumerate().map(|(it, home)| {
                let selector = format!("files of {}", home.container);
                push(home.container, it == at, &theme)
                    .debug_selector(move || selector)
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_home(it, cx)))
            });
            row().children(homes)
        });
        let button = |label: &'static str, help: &'static str| {
            push(label, false, &theme)
                .debug_selector(move || format!("files {label}"))
                .tooltip(tip(help, &theme))
        };
        let above = (folder.len() > 1).then(|| {
            let above = within::above(&folder);
            button("Up", "The folder that holds this one")
                .on_click(cx.listener(move |this, _, _, cx| this.open_folder(above.clone(), cx)))
        });
        let goes = button("Go to…", "Another folder, by its path")
            .on_click(cx.listener(|this, _, window, cx| this.asks_folder(window, cx)));
        let again = button("List Again", "Reads this folder once more")
            .on_click(cx.listener(|this, _, _, cx| this.list_files(true, cx)));
        let copies = [
            ("Copy In…", "A file of this computer into this folder; asked first"),
            ("Copy Folder In…", "A folder of this computer into this one; asked first"),
        ];
        let copies = copies.into_iter().enumerate().map(|(at, (words, about))| match is_writable {
            true => button(words, about)
                .on_click(cx.listener(move |this, _, window, cx| this.copy_in(at == 1, window, cx)))
                .into_any_element(),
            false => crate::view::greyed(words, words, READ_ONLY, &theme)
                .debug_selector(move || format!("files {words}"))
                .into_any_element(),
        });
        let copies: Vec<_> = copies.collect();
        let buttons = (stands == Stands::There)
            .then(|| row().children(above).child(goes).child(again).children(copies));
        let is_somewhere = !folder.is_empty();
        let path = row().text_color(theme.text2).child(SharedString::from(shown(&folder)));
        let says = says.map(|it| match it {
            Ok(said) => row().child(said),
            Err(why) => row().child(wrong(why)),
        });

        let body = match stands {
            Stands::New | Stands::Reads => alone("Reading the folder…", &theme).into_any_element(),
            Stands::Waits => {
                let lists = button("List Files…", "Asks first")
                    .on_click(cx.listener(|this, _, _, cx| this.list_files(true, cx)));
                alone(WAITS, &theme).child(lists).into_any_element()
            }
            Stands::Not(why) => {
                let again = button("Try Again", "Reads this folder once more")
                    .on_click(cx.listener(|this, _, _, cx| this.list_files(true, cx)));
                let goes = is_somewhere.then(|| {
                    button("Another Folder…", "By its path")
                        .on_click(cx.listener(|this, _, window, cx| this.asks_folder(window, cx)))
                });
                alone(why, &theme).child(again).children(goes).into_any_element()
            }
            Stands::There if count == 0 => alone("It is empty.", &theme).into_any_element(),
            Stands::There => {
                let draw = cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                    range.filter_map(|at| this.file_drawn(at, cx)).collect::<Vec<_>>()
                });
                uniform_list("files", count, draw)
                    .track_scroll(&scroll)
                    .size_full()
                    .into_any_element()
            }
        };
        let cut = is_cut.then(|| {
            let words = format!("Only {count} of them are shown. Go to one by its path.");
            row().pb(px(6.0)).text_color(theme.text3).child(words)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(homes)
            .when(is_somewhere, |it| it.child(path))
            .children(buttons)
            .children(says)
            .child(div().flex_1().min_h_0().pt(px(6.0)).child(body))
            .children(cut)
            .into_any_element()
    }

    fn file_drawn(&mut self, at: usize, cx: &mut Cx<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let files = self.files()?;
        let entry = files.listing.entries.get(at)?.clone();
        let opens = matches!(entry.is, Is::Folder | Is::Link) && entry.can_be_told;
        let path = within::join(&files.folder, &entry.name);
        let sign = if entry.is == Is::Folder { Icon::FOLDER } else { Icon::FILE };
        let words = match entry.is {
            Is::Link => format!("{} →", entry.shown),
            _ => entry.shown.clone(),
        };
        let (hovered, selector) = (theme.row_hovered, format!("file {}", entry.shown));
        let name = div()
            .id(("a file", at))
            .debug_selector(move || selector)
            .flex_1()
            .min_w_0()
            .truncate()
            .child(words);
        let name = match () {
            () if opens => name
                .role(Role::Button)
                .aria_label(entry.shown.clone())
                .cursor_pointer()
                .hover(move |it| it.bg(hovered))
                .on_click(cx.listener(move |this, _, _, cx| this.open_folder(path.clone(), cx))),
            () if !entry.can_be_told => {
                name.text_color(theme.text3).tooltip(tip(HIDDEN, &theme)).aria_description(HIDDEN)
            }
            () => name,
        };
        let can_come = entry.can_be_told && matches!(entry.is, Is::Folder | Is::File);
        let selector = format!("copy out {}", entry.shown);
        let of = entry.clone();
        let copy = can_come.then(|| {
            push("Copy Out…", false, &theme)
                .id(("copy out", at))
                .debug_selector(move || selector)
                .on_click(cx.listener(move |this, _, window, cx| this.copy_out(&of, window, cx)))
        });
        let size = entry.size.map(|it| div().flex_none().text_color(theme.text3).child(size(it)));
        let row = div().h(px(28.0)).w_full().flex().items_center().gap(px(8.0)).px(px(12.0));
        let row = row.text_size(px(11.5)).child(icon(sign, px(12.0), theme.text3)).child(name);
        Some(row.children(size).children(copy).into_any_element())
    }
}

/// What is copied out, and where to.
struct Out {
    of: Entry,
    home: Home,
    from: String,
    is_folder: bool,
    path: PathBuf,
}

/// What is copied in.
struct In {
    entry: Entry,
    home: Home,
    folder: String,
    goes: Goes,
    what: Puts,
}

/// A file as it is, or a folder as a tar.
struct Goes {
    name: String,
    data: Vec<u8>,
    /// What it comes to, and what stays here.
    comes_to: String,
    leaves: Option<String>,
}

impl In {
    fn question(&self) -> Confirmation {
        let Self { entry, home, folder, goes: Goes { name, comes_to, leaves, .. }, what } = self;
        let is_there = *what == Puts::Replaces;
        let (context, place) = (&entry.context, &entry.place);
        let namespace = place.namespace.as_deref().unwrap_or_default();
        let to = within::join(folder, name);
        let goes = format!(
            "{} of this computer go to {} in container {}, by a kubectl exec with your own \
             credentials.",
            comes_to,
            shown(&to),
            home.container
        );
        let stays = "It changes the container's files and not the pod: a restart loses them.";
        let replaced =
            is_there.then(|| "What is there is replaced, its rights with it.".to_owned());
        let lines = [Some(goes), leaves.clone(), replaced, Some(stays.into()), entry.note.clone()];
        Confirmation {
            title: format!("Copy {name} into {}?", spoken(place)).into(),
            lines: lines.into_iter().flatten().map(Into::into).collect(),
            typed: context.is_as_production().then(|| place.name.clone().into()),
            button: "Copy In".into(),
            is_destructive: is_there,
            ..in_context(context, &format!("namespace {namespace}"))
        }
    }
}

/// A file of this computer, whole.
fn read(path: &std::path::Path) -> Result<Goes, String> {
    let name = path.file_name().and_then(|it| it.to_str()).filter(|it| fits_here(it));
    let name = name.ok_or("A file with that name can't be copied into a container from here.")?;
    let couldnt = |why: std::io::Error| format!("{name} couldn't be read: {why}.");
    // What isn't a file may have no end, or wait for somebody.
    if !std::fs::metadata(path).map_err(couldnt)?.is_file() {
        return Err(format!("{name} is no file."));
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(couldnt)?;
    file.take(MOST_IN + 1).read_to_end(&mut bytes).map_err(couldnt)?;
    if bytes.len() as u64 > MOST_IN {
        return Err(format!(
            "{name} is more than {} MB: kubectl cp in a terminal has no such bound.",
            MOST_IN >> 20
        ));
    }
    let comes_to = size(bytes.len() as u64);
    Ok(Goes { name: name.to_owned(), data: bytes, comes_to, leaves: None })
}

/// A folder of this computer, with all that is in it.
fn pack(path: &std::path::Path) -> Result<Goes, String> {
    let name = path.file_name().and_then(|it| it.to_str()).filter(|it| fits_here(it));
    let name = name.ok_or("A folder with that name can't be copied into a container from here.")?;
    let Packed { tar, files, bytes, left_out, named } = Packed::of(path)?;
    let count = if files == 1 { "1 file".to_owned() } else { format!("{files} files") };
    let leaves = (left_out > 0).then(|| left(left_out, &named));
    let comes_to = format!("{count}, {},", size(bytes));
    Ok(Goes { name: name.to_owned(), data: tar, comes_to, leaves })
}
