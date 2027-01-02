//! The lists: which columns there are, and what a row and each of its cells
//! show.

use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, App, Context, FocusHandle, FontWeight, Pixels, Point, Window, div, font,
    prelude::*, px,
};
use jiff::Timestamp;
use overterm_disk::checkout::{Checkout, Figures};
use overterm_disk::checkouts::{self, Id};
use overterm_disk::rows::Of;
use overterm_disk::rules::Class;
use overterm_disk::system::Os;
use overterm_disk::{caches, kept, plan, text};
use overterm_resource_list::{self as resource_list, Cell, Listing, Lists, Look, Sort};
use overterm_window::{ChromeTheme, Entry, MenuItem, go_to_tab};
use serde::{Deserialize, Serialize};

use crate::folders::{Act, FolderColumn};
use crate::grown::{self, GrewColumn};
use crate::making::{At, Row};
use crate::page::DiskPage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Checkouts,
    Tools,
    Folders,
    Volume,
    Agents,
    Grew,
}

impl Section {
    pub const ALL: [Self; 6] =
        [Self::Checkouts, Self::Tools, Self::Folders, Self::Volume, Self::Agents, Self::Grew];

    pub fn title(self) -> &'static str {
        match self {
            Self::Checkouts => "Checkouts",
            Self::Tools => "Tools",
            Self::Folders => "Folders",
            Self::Volume => "Volume",
            Self::Agents => "Agents",
            Self::Grew => "What Grew",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CheckoutColumn {
    Name,
    Size,
    Frees,
    Build,
    Dependencies,
    Used,
    Place,
    Files,
    Shared,
    Cache,
    Other,
    Path,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ToolColumn {
    Name,
    Size,
    Clean,
    Note,
}

/// A column of any of the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Col {
    Checkout(CheckoutColumn),
    Tool(ToolColumn),
    Folder(FolderColumn),
    Grew(GrewColumn),
}

/// How the core calls an agent's worktree, before its path.
const WORKTREE: &str = "agent:worktree:";

/// From so much on, a size is worth a look.
const MUCH_OF_A_CHECKOUT: u64 = 10_000_000_000;
pub(crate) const MUCH: u64 = 1_000_000_000;

/// A section's list as it is until the person has it otherwise.
pub(crate) fn columns(section: Section) -> Listing<At, Col> {
    use CheckoutColumn as Of;
    let checkout = |id: Of, title: &'static str, wide: f32| {
        let it = resource_list::Column::new(Col::Checkout(id), title, wide).least(48.0);
        if id.sorts().is_some() { it } else { it.unsorted() }
    };
    let tool = |id, title: &'static str, wide: f32| {
        resource_list::Column::new(Col::Tool(id), title, wide).least(60.0)
    };
    let folder = |id, title: &'static str, wide: f32| {
        resource_list::Column::new(Col::Folder(id), title, wide).least(60.0)
    };
    let (columns, by) = match section {
        Section::Checkouts => {
            let frees = "What removing it gives back once the Trash is emptied: clones and hard \
                         links outside keep part";
            let place = "Its tab, no tab, the agent that made it — ● something runs in it";
            let all = vec![
                checkout(Of::Name, "Name", 240.0).least(120.0),
                checkout(Of::Size, "Size", 90.0).number(),
                checkout(Of::Frees, "Frees", 90.0).number().help(frees),
                checkout(Of::Build, "Build", 80.0).number(),
                checkout(Of::Dependencies, "Deps", 80.0).number(),
                checkout(Of::Used, "Used", 110.0).help("The newest change under it"),
                checkout(Of::Place, "Where", 220.0).help(place),
                checkout(Of::Files, "Files", 80.0).number().hidden(),
                checkout(Of::Shared, "Shared", 80.0).number().hidden(),
                checkout(Of::Cache, "Cache", 80.0).number().hidden(),
                checkout(Of::Other, "Other", 80.0).number().hidden(),
                checkout(Of::Path, "Path", 280.0).hidden(),
            ];
            (all, Col::Checkout(Of::Frees))
        }
        Section::Tools => {
            let all = vec![
                tool(ToolColumn::Name, "Tool", 220.0).least(120.0),
                tool(ToolColumn::Size, "Size", 110.0).number(),
                tool(ToolColumn::Clean, "What Clean Does", 320.0).unsorted(),
                tool(ToolColumn::Note, "Note", 280.0).unsorted(),
            ];
            (all, Col::Tool(ToolColumn::Size))
        }
        Section::Folders => {
            let frees = "What moving it gives back once the Trash is emptied: clones and hard \
                         links outside keep part";
            let share = "How much of this folder it is";
            let class = "By a rule: its marker beside it, and git ignores it";
            let all = vec![
                folder(FolderColumn::Name, "Name", 320.0).least(140.0),
                folder(FolderColumn::Size, "Size", 100.0).number(),
                folder(FolderColumn::Share, "Share", 70.0).number().unsorted().help(share),
                folder(FolderColumn::Frees, "Frees", 90.0).number().help(frees),
                folder(FolderColumn::Class, "Class", 140.0).help(class),
                folder(FolderColumn::Change, "Change", 100.0)
                    .number()
                    .help("Since the scan that it is compared with"),
                folder(FolderColumn::Files, "Files", 80.0).number().unsorted().hidden(),
            ];
            (all, Col::Folder(FolderColumn::Size))
        }
        Section::Volume => (Vec::new(), Col::Tool(ToolColumn::Size)),
        Section::Agents => {
            let keeps = "Who keeps it and for how long: nothing here cleans it";
            let all = vec![
                tool(ToolColumn::Name, "Agent’s", 300.0).least(120.0),
                tool(ToolColumn::Size, "Size", 110.0).number(),
                tool(ToolColumn::Clean, "Kept By", 340.0).unsorted().help(keeps),
                tool(ToolColumn::Note, "Note", 280.0).unsorted(),
            ];
            (all, Col::Tool(ToolColumn::Size))
        }
        Section::Grew => {
            let line = |id, title: &'static str, wide: f32| {
                resource_list::Column::new(Col::Grew(id), title, wide).least(70.0)
            };
            let what = "A checkout’s class, a tool, an agent’s files, or Elsewhere";
            let all = vec![
                line(GrewColumn::Name, "What", 360.0).least(140.0).help(what),
                line(GrewColumn::Then, "Then", 110.0).number().unsorted().help("At the checkpoint"),
                line(GrewColumn::Now, "Now", 110.0).number(),
                line(GrewColumn::Change, "Change", 120.0)
                    .number()
                    .help("Two readings of the same thing, never a cause"),
            ];
            (all, Col::Grew(GrewColumn::Change))
        }
    };
    let mut listing = Listing::new(columns);
    listing.sort = Some(Sort { column: by, is_descending: true });
    listing.has_folds = section == Section::Checkouts;
    listing
}

/// `3 d ago`; `—` where nobody knows.
fn ago(at: Option<Timestamp>, now: Timestamp) -> String {
    at.map_or_else(|| "—".to_owned(), |at| kept::age(at, now))
}

impl DiskPage {
    pub(crate) fn path_text(&self, path: &Path) -> String {
        text::path(path, &self.reads.home)
    }

    /// When the figures of that checkout were read.
    fn read_at(&self, path: &PathBuf) -> Option<Timestamp> {
        self.shown.as_ref()?.counts.get(path).map(|it| it.at())
    }

    fn size_cell(&self, row: &checkouts::Row) -> Cell {
        let theme = &self.theme;
        let Some(figures) = &row.figures else {
            let failed = row
                .checkout
                .as_ref()
                .is_some_and(|it| !row.is_reading && self.reads.census.has_failed(&it.path));
            let words = match (row.is_reading, failed) {
                (true, _) => "reading…",
                (_, true) => "not readable",
                _ => "not read yet",
            };
            return Cell::words(words).color(theme.text3);
        };
        let mut words = text::at_least(figures.size, figures.is_partial);
        let mut help = Vec::new();
        if figures.is_partial {
            let why = match row.checkout {
                Some(_) => "Not all of it could be read: it takes at least this",
                None => "Not all of its checkouts are read: they take at least this",
            };
            help.push(why.to_owned());
        }
        let read = row.checkout.as_ref().and_then(|it| self.read_at(&it.path));
        if let Some(read) = read.or(figures.kept) {
            help.push(format!("Read {}", kept::age(read, Timestamp::now())));
        }
        if figures.kept.is_some() {
            help.push("By an earlier run: shown until it is read again".to_owned());
        }
        if figures.is_stale {
            words.push_str(" ·");
            help.push("Changed since it was read: r reads it again".to_owned());
        }
        let much = row.checkout.is_some() && figures.size >= MUCH_OF_A_CHECKOUT;
        let color = match (much, figures.is_stale || figures.kept.is_some()) {
            (true, _) => theme.orange_text,
            (_, true) => theme.text3,
            _ => theme.text,
        };
        Cell::words(words).color(color).help(help.join("\n"))
    }

    fn frees_cell(&self, figures: &Figures) -> Cell {
        if let Some(frees) = figures.frees {
            return Cell::words(text::size(frees)).color(self.theme.text);
        }
        let others = figures.whole.as_ref().map_or(0, |it| it.others.len());
        let help = match others {
            0 => "What removing it gives back isn’t known".to_owned(),
            _ => {
                let others = text::count(others as u64, "other checkout", "other checkouts");
                format!(
                    "It holds {others}, each counted on its own row: its group says what all of \
                     it frees"
                )
            }
        };
        Cell::words("—").color(self.theme.text3).help(help)
    }

    /// What a cell says, for the clipboard too.
    fn words_of(&self, row: &checkouts::Row, column: CheckoutColumn) -> String {
        use CheckoutColumn as Of;
        let of = |figures: &Figures| match column {
            Of::Size => text::at_least(figures.size, figures.is_partial),
            Of::Frees => figures.frees.map_or_else(|| "—".to_owned(), text::size),
            Of::Build => class(figures, Class::Build),
            Of::Dependencies => class(figures, Class::Dependencies),
            Of::Cache => class(figures, Class::Cache),
            Of::Other => class(figures, Class::NotRecognised),
            Of::Shared => figures.shared().map_or_else(|| "—".to_owned(), text::size),
            // Neither is kept from one run to the next.
            Of::Files if figures.kept.is_some() => "—".to_owned(),
            Of::Files => text::grouped(figures.files),
            Of::Used => ago(figures.changed, Timestamp::now()),
            Of::Name | Of::Place | Of::Path => String::new(),
        };
        match column {
            Of::Name => row.name.clone(),
            Of::Place => row.checkout.as_ref().map(Checkout::place).unwrap_or_default(),
            Of::Path => {
                let path = row.checkout.as_ref().map(|it| self.path_text(&it.path));
                path.unwrap_or_default()
            }
            _ => row.figures.as_ref().map(of).unwrap_or_default(),
        }
    }

    fn checkout_cell(&self, row: &checkouts::Row, column: CheckoutColumn) -> Cell {
        use CheckoutColumn as Of;
        let theme = &self.theme;
        match (column, &row.figures) {
            (Of::Size, _) => return self.size_cell(row),
            (Of::Frees, Some(figures)) => return self.frees_cell(figures),
            _ => {}
        }
        let words = self.words_of(row, column);
        let help = match column {
            Of::Name => row.checkout.as_ref().map(|it| self.path_text(&it.path)),
            Of::Path | Of::Place => Some(words.clone()).filter(|it| !it.is_empty()),
            _ => None,
        };
        if let (Of::Place, Some(true)) = (column, row.checkout.as_ref().map(|it| it.is_running)) {
            let dot = div().flex_none().text_color(theme.orange_text).child("●");
            let words = div().min_w_0().truncate().text_color(theme.text2).child(words);
            let cell = div().size_full().flex().items_center().gap(px(4.0));
            let help = format!("Something runs in it — {}", help.unwrap_or_default());
            return Cell::drawn(cell.child(dot).child(words)).help(help);
        }
        let cell = Cell::words(words.clone());
        let cell = if let Some(help) = help { cell.help(help) } else { cell };
        match column {
            Of::Name => cell.color(theme.text),
            _ if words == "—" => cell.color(theme.text3),
            _ => cell,
        }
    }

    fn tool_words(&self, row: &caches::Row, column: ToolColumn) -> String {
        match column {
            ToolColumn::Name => row.cache.name.clone(),
            ToolColumn::Size if row.state == caches::State::RanInTab => {
                format!("{} · cleaned in a tab", row.size_text())
            }
            ToolColumn::Size => row.size_text(),
            ToolColumn::Clean => row.cache.clean.said(&self.reads.home, Os::HERE),
            ToolColumn::Note => row.cache.note.clone(),
        }
    }

    fn tool_cell(&self, row: &caches::Row, column: ToolColumn) -> Cell {
        let theme = &self.theme;
        let words = self.tool_words(row, column);
        let paths = row.cache.paths.iter().map(|it| self.path_text(it));
        let help = match column {
            ToolColumn::Name => paths.collect::<Vec<_>>().join("\n"),
            _ => words.clone(),
        };
        let much = row.size.is_some_and(|it| it >= MUCH);
        let cell = Cell::words(words);
        let cell = if help.is_empty() { cell } else { cell.help(help) };
        match column {
            ToolColumn::Name => cell.color(theme.text),
            ToolColumn::Size => match &row.state {
                caches::State::Measured if much => cell.color(theme.orange_text),
                caches::State::Measured => cell.color(theme.text),
                _ => cell.color(theme.text3),
            },
            _ => cell,
        }
    }

    /// Over the checkouts of one class: their sizes are not what is told.
    fn heading(&self, words: String) -> AnyElement {
        let it = div().size_full().flex().items_center().truncate();
        it.font_weight(FontWeight::SEMIBOLD)
            .text_color(self.theme.text)
            .child(words)
            .into_any_element()
    }

    pub(crate) fn text_of_chosen(&self) -> String {
        let columns = &self.part().listing.columns;
        let shown = || (0..).map_while(|at| columns.get(at)).map(|it| it.id);
        let line = |row: &Row| -> String {
            let cell = |column| match (row, column) {
                (Row::Checkout(row), Col::Checkout(column)) => Some(self.words_of(row, column)),
                (Row::Tool(row), Col::Tool(column)) => Some(self.tool_words(row, column)),
                (Row::Folder(it), Col::Folder(column)) => Some(self.folder_words(it, column)),
                (Row::Grew(line), Col::Grew(column)) => Some(grown::words(line, column)),
                _ => None,
            };
            match row {
                Row::Checkout(row) if row.summary.is_some() => {
                    row.summary.clone().unwrap_or_default()
                }
                _ => shown().filter_map(cell).collect::<Vec<_>>().join("\t"),
            }
        };
        self.chosen_rows().into_iter().map(line).collect::<Vec<_>>().join("\n")
    }

    /// To a tab that is in the chosen checkout, in whichever window it is.
    pub(crate) fn go_to(&mut self, cx: &mut Context<Self>) {
        let Some(checkout) = self.chosen_checkout() else {
            let why = match self.part().listing.chosen.is_empty() {
                true => crate::keys::NOTHING_CHOSEN,
                false => "g goes to a checkout’s tab: select one in Checkouts (1)",
            };
            return self.refuse(why, cx);
        };
        match self.tab_in(checkout) {
            Some(tab) => cx.defer(move |cx| go_to_tab(tab, cx)),
            None => {
                let why = format!("No tab is in “{}”", checkout.name());
                self.refuse(why, cx);
            }
        }
    }

    /// The folder that the chosen row is about.
    pub(crate) fn chosen_path(&self) -> Option<PathBuf> {
        match self.chosen_rows()[..] {
            [Row::Checkout(row)] => row.checkout.as_ref().map(|it| it.path.clone()),
            [Row::Tool(row)] => row.cache.paths.first().cloned(),
            [Row::Folder(it)] if matches!(it.row.of, Of::Folder | Of::File) => {
                Some(it.row.path.clone())
            }
            _ => None,
        }
    }

    pub(crate) fn reveal(&mut self, cx: &mut Context<Self>) {
        match self.chosen_path() {
            Some(path) => cx.reveal_path(&path),
            None if self.part().listing.chosen.is_empty() => {
                self.refuse(crate::keys::NOTHING_CHOSEN, cx);
            }
            None => self.refuse("Not for this row: it is no folder of its own", cx),
        }
    }
}

fn class(figures: &Figures, class: Class) -> String {
    match figures.of_class(class) {
        // Of an old git, or with none, there are no classes to tell of.
        0 => "—".to_owned(),
        size => text::size(size),
    }
}

impl Lists for DiskPage {
    type Name = At;
    type Column = Col;

    fn listing(&self) -> &Listing<At, Col> {
        &self.part().listing
    }

    fn listing_mut(&mut self) -> &mut Listing<At, Col> {
        &mut self.part_mut().listing
    }

    fn theme(&self) -> &ChromeTheme {
        &self.theme
    }

    fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn count(&self) -> usize {
        self.made().map_or(0, |it| it.rows.len())
    }

    fn name(&self, at: usize) -> Option<At> {
        self.row(at).map(Row::at)
    }

    fn place(&self, name: &At) -> Option<usize> {
        self.made()?.places.get(name).copied()
    }

    fn look(&self, at: usize, _: &Context<Self>) -> Look {
        match self.row(at) {
            Some(Row::Checkout(row)) => {
                let is_group = row.checkout.is_none();
                let is_inside = !is_group && self.grouping_shown() != checkouts::Grouping::Flat;
                let size = row.figures.as_ref().map(Figures::said);
                let spoken = match (&row.summary, size) {
                    (Some(summary), _) => summary.clone(),
                    (None, Some(size)) => format!("{}, {size}", row.name),
                    (None, None) => row.name.clone(),
                };
                Look {
                    depth: usize::from(is_inside),
                    is_open: is_group.then_some(!row.is_folded),
                    spoken: spoken.into(),
                    across: row.summary.clone().map(|it| self.heading(it)),
                    ..Look::default()
                }
            }
            Some(Row::Tool(row)) => {
                let spoken = format!("{}, {}", row.cache.name, row.size_text());
                Look { spoken: spoken.into(), ..Look::default() }
            }
            Some(Row::Folder(it)) => {
                let size = self.folder_words(it, FolderColumn::Size);
                let ticked = if self.ticked.has(&it.row.path) { ", ticked" } else { "" };
                let spoken = format!("{}, {size}{ticked}", it.row.name);
                Look { spoken: spoken.into(), ..Look::default() }
            }
            Some(Row::Grew(line)) => {
                let spoken = line.copied().replace('\t', ", ");
                Look { spoken: spoken.into(), ..Look::default() }
            }
            None => Look::default(),
        }
    }

    fn cell(&self, at: usize, column: &Col, _: &Context<Self>) -> Cell {
        match (self.row(at), column) {
            (Some(Row::Checkout(row)), Col::Checkout(CheckoutColumn::Name))
                if row.checkout.is_none() =>
            {
                let theme = &self.theme;
                let name = div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD);
                let count = div()
                    .flex_none()
                    .font(font(overterm_fonts::TEXT))
                    .text_size(px(11.0))
                    .text_color(theme.text3)
                    .child(row.count.to_string());
                let cell = div().size_full().flex().items_center().gap(px(6.0));
                let name = name.text_color(theme.text).child(row.name.clone());
                Cell::drawn(cell.child(name).child(count))
            }
            (Some(Row::Checkout(row)), Col::Checkout(column)) => self.checkout_cell(row, *column),
            (Some(Row::Tool(row)), Col::Tool(column)) => self.tool_cell(row, *column),
            (Some(Row::Folder(it)), Col::Folder(column)) => self.folder_cell(it, *column),
            (Some(Row::Grew(line)), Col::Grew(column)) => self.grew_cell(line, *column),
            _ => Cell::words(""),
        }
    }

    fn sorted(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.make(cx);
    }

    fn chose(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.said = None;
        cx.notify();
    }

    fn opened(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        match self.name(at) {
            Some(At::Checkout(Id::Group(group))) => {
                let is_folded = self.folded.contains(&group);
                self.fold(group, !is_folded, cx);
            }
            Some(At::Checkout(Id::Checkout { path, .. })) => {
                self.open_checkout(path, cx);
            }
            Some(At::Folder(Of::Folder, path)) => {
                if !self.enter(&path, cx) {
                    self.refuse("There is nothing in it that was read", cx);
                }
            }
            Some(At::Folder(..)) => self.refuse("Not for this row: it isn’t a folder", cx),
            Some(At::Grew(subject)) => self.show_subject(&subject, cx),
            Some(At::Tool(id)) if self.section == Section::Agents => {
                match id.strip_prefix(WORKTREE) {
                    Some(path) => self.show_checkout(path.into(), cx),
                    None => self.refuse("Not for this row: its agent keeps it", cx),
                }
            }
            _ => self.refuse("Not for this row: a tool’s cache has nothing to open", cx),
        }
    }

    fn peeked(&mut self, _: usize, _: &mut Window, _: &mut Context<Self>) {}

    fn folded(&mut self, at: usize, is_open: bool, cx: &mut Context<Self>) {
        if let Some(At::Checkout(Id::Group(group))) = self.name(at) {
            self.fold(group, !is_open, cx);
        }
    }

    fn menu(&self, chosen: &[At], cx: &Context<Self>) -> Vec<Entry> {
        let page = cx.entity().downgrade();
        let item = |title: &str, does: fn(&mut Self, &mut Context<Self>)| {
            let page = page.clone();
            MenuItem::new(title.to_owned(), move |_: &mut Window, cx: &mut App| {
                let _ = page.update(cx, does);
            })
        };
        let copy = |title: &'static str, text: Option<String>| {
            let (window, has) = (self.window.clone(), text.is_some());
            let does = move |_: &mut Window, cx: &mut App| {
                let text = text.clone().unwrap_or_default();
                let _ = window.update(cx, |it, cx| it.copy(text, cx));
            };
            MenuItem::new(title, does).enabled(has)
        };
        let act = |title: String, does: Act| {
            let page = page.clone();
            MenuItem::new(title, move |window: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |it, cx| does(it, window, cx));
            })
        };
        let mut entries: Vec<Entry> = Vec::new();
        if let [At::Checkout(Id::Group(group))] = chosen {
            let is_folded = self.folded.contains(group);
            let title = if is_folded { "Unfold" } else { "Fold" };
            let (page, group) = (page.clone(), group.clone());
            let fold = MenuItem::new(title, move |_: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |it, cx| it.fold(group.clone(), !is_folded, cx));
            });
            entries.push(fold.key(Some("↩".into())).into());
            return entries;
        }
        if let (Section::Checkouts, Some(checkout)) = (self.section, self.chosen_checkout()) {
            let none = self.tab_in(checkout).is_none();
            let why = none.then(|| format!("No tab is in “{}”", checkout.name()).into());
            let open = checkout.path.clone();
            let opens = page.clone();
            let open = MenuItem::new("Open in Folders", move |_: &mut Window, cx: &mut App| {
                let _ = opens.update(cx, |it, cx| it.open_checkout(open.clone(), cx));
            });
            entries.push(open.key(Some("↩".into())).into());
            let go = item("Go to Tab", Self::go_to).refused(why);
            entries.push(go.key(Some("g".into())).into());
        }
        if let [At::Grew(subject)] = chosen {
            let show: Act = |it, _, cx| {
                if let Some(subject) = it.chosen_subject() {
                    it.show_subject(&subject, cx);
                }
            };
            let show = act(Self::subject_title(subject).to_owned(), show);
            entries.push(show.key(Some("↩".into())).into());
            let line = Some(self.text_of_chosen());
            entries.push(copy("Copy Row", line).into());
            return entries;
        }
        if let ([At::Tool(id)], Section::Agents) = (chosen, self.section)
            && let Some(path) = id.strip_prefix(WORKTREE)
        {
            let (page, path) = (page.clone(), PathBuf::from(path));
            let show = MenuItem::new("Show in Checkouts", move |_: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |it, cx| it.show_checkout(path.clone(), cx));
            });
            entries.push(show.key(Some("↩".into())).into());
        }
        if self.section == Section::Folders {
            self.folder_verbs(chosen.len(), &act, &mut entries);
        }
        if let (Section::Tools, false) = (self.section, chosen.is_empty()) {
            let (title, why) = self.about_cleaning();
            let clean = act(title, Self::clean).refused(why.map(Into::into));
            entries.push(clean.key(Some("c".into())).into());
            let tools = self.chosen_tools();
            if let Some(commands) = plan::commands(&tools.iter().collect::<Vec<_>>()) {
                let is_one = !commands.contains('\n');
                let title = if is_one { "Copy Command" } else { "Copy Commands" };
                entries.push(copy(title, Some(commands)).into());
            }
        }
        if chosen.len() == 1 {
            let path = self.chosen_path();
            let reveal = item(Os::HERE.reveal(), Self::reveal).enabled(path.is_some());
            entries.push(reveal.key(Some("o".into())).into());
            entries.push(Entry::Line);
            entries.push(copy("Copy Path", path.map(|it| it.display().to_string())).into());
        }
        let text = Some(self.text_of_chosen()).filter(|it| !it.is_empty());
        entries.push(copy(if chosen.len() > 1 { "Copy Rows" } else { "Copy Row" }, text).into());
        let reads = item("Measure Again", Self::measure_again);
        entries.push(reads.key(Some("r".into())).into());
        if let (Section::Checkouts, Some(checkout)) = (self.section, self.chosen_checkout()) {
            let why = Self::stays(checkout).map(Into::into);
            let remove = act("Remove Worktree…".to_owned(), Self::remove);
            entries.push(Entry::Line);
            entries.push(remove.key(Some("⌫".into())).refused(why).into());
        }
        entries
    }

    fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.with_window(window, cx, move |it, window, cx| it.open_menu(entries, at, window, cx));
    }
}
