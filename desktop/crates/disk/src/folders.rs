//! Folders: a checkout from the inside, one folder at a time, and what of it is
//! ticked to go together.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyElement, ClickEvent, Context, FontWeight, Window, div, prelude::*, px};
use jiff::Timestamp;
use overterm_disk::census::Reading;
use overterm_disk::history::THRESHOLD;
use overterm_disk::review;
use overterm_disk::rows::{self, Of};
use overterm_disk::rules::Class;
use overterm_disk::shared::Shared;
use overterm_disk::system::Os;
use overterm_disk::{kept, text};
use overterm_resource_list::Cell;
use overterm_window::{Entry, Icon, MenuItem, icon};
use serde::{Deserialize, Serialize};

use crate::compared::Compared;
use crate::making::{At, Row};
use crate::page::DiskPage;
use crate::rows::{MUCH, Section};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum FolderColumn {
    Name,
    Size,
    Share,
    Frees,
    Class,
    Files,
    Change,
}

/// A row of a folder, and what the core's rules say of moving it.
#[derive(Clone, Debug)]
pub(crate) struct Folder {
    pub row: rows::Row,
    /// Why it isn't offered. Without one, it is asked again what runs in it, and
    /// what it is by then.
    pub refusal: Option<String>,
    /// The same of deleting it for good, which only build output is.
    pub no_delete: Option<String>,
}

/// The folder that is shown, and what it was read from.
#[derive(Clone)]
pub(crate) struct Opened {
    pub reading: Arc<Reading>,
    pub is_stale: bool,
    pub shown: PathBuf,
    pub compared: Arc<Compared>,
}

/// What is read, and the folder of it that is looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Open {
    pub root: PathBuf,
    pub shown: PathBuf,
    /// No checkout: one that the person chose. It may take minutes to read.
    pub is_chosen: bool,
    /// It is read while it shows.
    pub is_asked: bool,
}

impl Open {
    pub fn new(root: PathBuf) -> Self {
        Self { shown: root.clone(), root, is_chosen: false, is_asked: true }
    }

    pub fn chosen(root: PathBuf) -> Self {
        Self { is_chosen: true, ..Self::new(root) }
    }
}

/// What goes together, once it was asked about.
#[derive(Default)]
pub(crate) struct Ticked {
    pub rows: Vec<review::Row>,
    /// What each is from, by its folder: a file with a name in two of them goes
    /// with both.
    pub readings: HashMap<PathBuf, Arc<Reading>>,
}

impl Ticked {
    pub fn has(&self, path: &Path) -> bool {
        self.rows.iter().any(|it| it.item.path == path)
    }

    pub fn frees(&self) -> Option<u64> {
        let shared = self.readings.iter().map(|(root, it)| (root.clone(), &it.scan.shared));
        review::frees(&self.rows, &shared.collect::<HashMap<PathBuf, &Shared>>())
    }

    /// Each as it was read last; what isn't there any more goes from it. Whether
    /// one did.
    pub fn follow(&mut self, latest: impl Fn(&Path) -> Option<Arc<Reading>>) -> bool {
        for (root, reading) in &mut self.readings {
            let Some(now) = latest(root).filter(|it| !Arc::ptr_eq(it, reading)) else { continue };
            let of = |it: &mut review::Row| {
                if it.scan != *root {
                    return true;
                }
                let row = now.folder(&it.item.path);
                row.map(|now| *it = now).is_some()
            };
            self.rows.retain_mut(of);
            *reading = now;
        }
        let count = self.readings.len();
        let rows = &self.rows;
        self.readings.retain(|root, _| rows.iter().any(|it| it.scan == *root));
        self.readings.len() < count
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// A line of the menu does this.
pub(crate) type Act = fn(&mut DiskPage, &Window, &mut Context<DiskPage>);

pub(crate) const NO_TICK: &str = "x ticks a checkout’s build output or dependencies in Folders (3)";

impl DiskPage {
    /// Its folders, in Folders.
    pub(crate) fn open_checkout(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.open.as_ref().is_none_or(|it| it.root != root) {
            self.open = Some(Open::new(root));
        }
        self.go(Section::Folders, cx);
        self.look(cx);
        cx.notify();
    }

    /// Into a folder of what was read. Whether there is one.
    pub(crate) fn enter(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        let Some(opened) = self.opened_folder() else { return false };
        if opened.reading.scan.folder(path).is_none_or(|it| it.is_other_volume) {
            return false;
        }
        let root = opened.reading.scan.path.clone();
        let open = self.open.take().filter(|it| it.root == root);
        let open = open.unwrap_or_else(|| Open::new(root));
        self.open = Some(Open { shown: path.to_owned(), ..open });
        self.shows_changes = false;
        self.make(cx);
        cx.notify();
        true
    }

    /// Up a folder, never above what was read, with the one it came from chosen.
    pub(crate) fn up(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(open) = self.open.clone().filter(|_| self.section == Section::Folders) else {
            return false;
        };
        if self.shows_changes {
            self.toggle_changes(cx);
            return true;
        }
        let above = open.shown.parent().filter(|_| open.shown != open.root).map(Path::to_owned);
        let Some(above) = above else { return false };
        self.choose_next = Some(At::Folder(Of::Folder, open.shown));
        self.enter(&above, cx)
    }

    pub(crate) fn opened_folder(&self) -> Option<&Opened> {
        self.made()?.opened.as_ref()
    }

    /// The chosen rows of Folders.
    pub(crate) fn chosen_folders(&self) -> Vec<&Folder> {
        let mut chosen = Vec::new();
        for row in self.chosen_rows() {
            if let Row::Folder(folder) = row {
                chosen.push(&**folder);
            }
        }
        chosen
    }

    /// Ticks what is chosen, or takes the ticks off. What would not go alone
    /// isn't ticked either.
    pub(crate) fn tick(&mut self, cx: &mut Context<Self>) {
        if self.section != Section::Folders {
            return self.refuse(NO_TICK, cx);
        }
        let Some(reading) = self.opened_folder().map(|it| it.reading.clone()) else { return };
        if reading.how.checkout.is_none() {
            return self.refuse(NO_TICK, cx);
        }
        let chosen: Vec<Folder> = self.chosen_folders().into_iter().cloned().collect();
        if chosen.is_empty() {
            return self.refuse(crate::keys::NOTHING_CHOSEN, cx);
        }
        let mut why = None;
        for Folder { row, refusal, .. } in chosen {
            if self.ticked.has(&row.path) {
                self.ticked.rows.retain(|it| it.item.path != row.path);
                continue;
            }
            if refusal.is_some() {
                why = refusal;
                continue;
            }
            let holds = |it: &&review::Row| row.path.starts_with(&it.item.path);
            if let Some(holder) = self.ticked.rows.iter().find(holds) {
                let holder = holder.item.name();
                why = Some(format!("“{}” is inside “{holder}”, ticked already", row.name));
                continue;
            }
            let Some(review) = row.review(&reading) else { continue };
            // It takes the place of those that it holds.
            self.ticked.rows.retain(|it| !it.item.path.starts_with(&row.path));
            self.ticked.rows.push(review);
            self.ticked.readings.insert(reading.scan.path.clone(), reading.clone());
        }
        match why {
            Some(why) => self.refuse(why, cx),
            None => cx.notify(),
        }
    }

    /// What can be done to the chosen folders, for their menu.
    pub(crate) fn folder_verbs(
        &self,
        count: usize,
        act: &dyn Fn(String, Act) -> MenuItem,
        entries: &mut Vec<Entry>,
    ) {
        let chosen = self.chosen_folders();
        let why = chosen.iter().find_map(|it| it.refusal.clone());
        let is_one = count == 1;
        let title = format!("Move to {}…", Os::HERE.trash());
        let alone = (!is_one).then(|| "Tick each of them, then review them together".to_owned());
        let moves =
            act(title, Self::move_chosen).refused(alone.or_else(|| why.clone()).map(Into::into));
        entries.push(moves.key(Some("⌫".into())).into());
        let tick: Act = |it, _, cx| it.tick(cx);
        let is_ticked = chosen.iter().all(|it| self.ticked.has(&it.row.path));
        let tick = match is_ticked {
            true => act("Untick".to_owned(), tick),
            false => act("Tick for Review".to_owned(), tick)
                .refused(why.filter(|_| is_one).map(Into::into)),
        };
        entries.push(tick.key(Some("x".into())).into());
        let why = chosen.iter().find_map(|it| it.no_delete.clone());
        let alone = (!is_one).then(|| "One folder at a time is deleted permanently".to_owned());
        let deletes = act("Delete Permanently…".to_owned(), Self::delete_chosen);
        entries.push(deletes.refused(alone.or(why).map(Into::into)).into());
        if !self.ticked.rows.is_empty() {
            let title = format!("Review {} Ticked…", self.ticked.rows.len());
            entries.push(act(title, Self::review_ticked).into());
            entries.push(act("Untick All".to_owned(), |it, _, cx| it.untick_all(cx)).into());
        }
        entries.push(Entry::Line);
    }

    pub(crate) fn untick_all(&mut self, cx: &mut Context<Self>) {
        self.ticked.clear();
        cx.notify();
    }

    /// `3 ticked · 2.1 GB · frees about 1.9 GB — ⌫ reviews them, x unticks`.
    pub(crate) fn about_ticked(&self) -> Option<String> {
        let rows = &self.ticked.rows;
        if rows.is_empty() {
            return None;
        }
        let size: Option<u64> = rows.iter().map(|it| it.item.size).sum();
        let size = size.map_or_else(|| "size not all read".to_owned(), text::size);
        let frees = self.ticked.frees();
        let frees = frees.map(|it| format!(" · frees about {}", text::size(it)));
        let frees = frees.unwrap_or_default();
        Some(format!("{} ticked · {size}{frees} — ⌫ reviews them, x unticks", rows.len()))
    }

    pub(crate) fn folder_words(&self, folder: &Folder, column: FolderColumn) -> String {
        let row = &folder.row;
        let unknown = || "—".to_owned();
        match column {
            FolderColumn::Name => row.name.clone(),
            FolderColumn::Size if row.of == Of::PassedOver || row.is_other_volume => unknown(),
            FolderColumn::Size if row.is_unreadable && row.size == 0 => "not readable".to_owned(),
            FolderColumn::Size => text::at_least(row.size, row.is_at_least),
            FolderColumn::Share if row.of == Of::PassedOver || row.is_other_volume => unknown(),
            FolderColumn::Share if row.share > 0.0 && row.share < 0.01 => "<1%".to_owned(),
            FolderColumn::Share => format!("{:.0}%", row.share * 100.0),
            FolderColumn::Frees => row.frees.map_or_else(unknown, text::size),
            FolderColumn::Class => row.class.map_or_else(unknown, |it| it.title().to_owned()),
            FolderColumn::Files => row.files.map_or_else(unknown, text::grouped),
            FolderColumn::Change => {
                let much = row.change.filter(|it| it.unsigned_abs() >= THRESHOLD);
                much.map_or_else(unknown, text::change)
            }
        }
    }

    pub(crate) fn folder_cell(&self, folder: &Folder, column: FolderColumn) -> Cell {
        let (theme, row) = (&self.theme, &folder.row);
        let words = self.folder_words(folder, column);
        let is_one = matches!(row.of, Of::Folder | Of::File);
        match column {
            FolderColumn::Name if is_one => {
                let sign = match (self.ticked.has(&row.path), row.of) {
                    (true, _) => Icon::CHECK,
                    (_, Of::Folder) => Icon::FOLDER,
                    _ => Icon::FILE,
                };
                let color = match sign == Icon::CHECK {
                    true => theme.accent,
                    false => theme.text3,
                };
                let help = match row.is_other_volume {
                    true => "Another volume is mounted here: it isn’t read".to_owned(),
                    false => self.path_text(&row.path),
                };
                let name = div().min_w_0().truncate().text_color(theme.text).child(words);
                let cell = div().size_full().flex().items_center().gap(px(6.0));
                Cell::drawn(cell.child(icon(sign, px(12.0), color)).child(name)).help(help)
            }
            FolderColumn::Name => Cell::words(words.clone()).color(theme.text3).help(words),
            FolderColumn::Size => {
                let mut help = Vec::new();
                if row.is_at_least {
                    help.push("Not all of it could be read: it takes at least this".to_owned());
                }
                if row.unreadable_below > 0 {
                    let count = text::count(row.unreadable_below, "folder", "folders");
                    help.push(format!("{count} under it couldn’t be read"));
                }
                let color = if row.size >= MUCH { theme.orange_text } else { theme.text };
                let cell = Cell::words(words.clone());
                let cell = cell.color(if words == "—" { theme.text3 } else { color });
                if help.is_empty() { cell } else { cell.help(help.join("\n")) }
            }
            FolderColumn::Class => {
                let cell = match row.class {
                    Some(Class::Build | Class::Dependencies) if row.is_ruled => {
                        Cell::words(words).color(theme.text)
                    }
                    _ => Cell::words(words).color(theme.text3),
                };
                match (row.comes_back, &folder.refusal) {
                    (Some(how), _) => cell.help(format!("It comes back by {how}")),
                    (None, Some(why)) if is_one => cell.help(why.clone()),
                    _ => cell,
                }
            }
            FolderColumn::Change => {
                let before = self.opened_folder().and_then(|it| it.compared.before.as_ref());
                let when = before.map(|it| kept::age(it.at, Timestamp::now()));
                let cell = Cell::words(words.clone());
                match (when, row.change) {
                    (None, _) => cell.color(theme.text3).help("No earlier scan to compare with"),
                    (Some(when), None) => cell
                        .color(theme.text3)
                        .help(format!("Not in the scan {when}, or too small there")),
                    (Some(when), Some(_)) if words == "—" => cell
                        .color(theme.text3)
                        .help(format!("Less than {} since {when}", text::size(THRESHOLD))),
                    (Some(when), Some(change)) => {
                        let color = if change > 0 { theme.orange_text } else { theme.text2 };
                        cell.color(color).help(format!("Since the scan {when}"))
                    }
                }
            }
            _ if words == "—" => Cell::words(words).color(theme.text3),
            _ => Cell::words(words),
        }
    }

    /// What of it was read, and when.
    pub(crate) fn about_folder(&self) -> Option<String> {
        let it = self.opened_folder()?;
        let read = kept::age(it.reading.scan.at, Timestamp::now());
        let old = if it.is_stale { " · changed since: r reads it again" } else { "" };
        Some(format!("{} Read {read}{old}", it.reading.said()))
    }

    /// Where one is, with the way back up, and which folder it is about.
    pub(crate) fn folder_bar(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let theme = &self.theme;
        if self.section != Section::Folders {
            return None;
        }
        let bar = div().flex_none().h(px(32.0)).w_full().px(px(14.0)).flex().items_center();
        let bar = bar.gap(px(12.0)).text_size(px(11.0)).border_b_1().border_color(theme.border);
        let Some(open) = &self.open else {
            let row = div().flex_1();
            return Some(bar.child(row).children(self.scan_buttons(cx)).into_any_element());
        };
        let opened = self.opened_folder().filter(|it| it.reading.scan.path == open.root);
        let crumbs = match opened {
            Some(it) => rows::crumbs(&it.reading, &it.shown, &self.reads.home),
            None => vec![(self.path_text(&open.root), open.root.clone())],
        };
        let last = crumbs.len() - 1;
        let mut row = div().flex().flex_1().min_w_0().items_center().gap(px(4.0));
        for (at, (name, path)) in crumbs.into_iter().enumerate() {
            if at > 0 {
                row = row.child(icon(Icon::MORE, px(9.0), theme.text3));
            }
            let words = overterm_resource_list::words(("crumb", at), name, "Look at it", theme);
            let words = words.min_w_0().flex_shrink(1.0).truncate();
            let words = words
                .when(at == last, |it| it.text_color(theme.text).font_weight(FontWeight::SEMIBOLD));
            row =
                row.child(words.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.enter(&path, cx);
                })));
        }
        Some(bar.child(row).children(self.scan_buttons(cx)).into_any_element())
    }
}
