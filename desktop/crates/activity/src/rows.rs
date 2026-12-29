//! The lists: which columns there are, and what a row and each of its cells
//! show.

use std::sync::Arc;

use gpui::{
    AnyElement, Context, FocusHandle, FontWeight, Hsla, Pixels, Point, Window, div, font,
    prelude::*, px,
};
use overterm_activity::chips::{Chip, Tone};
use overterm_activity::column::{Column, MISSING, PortColumn, ports};
use overterm_activity::context::{TabId, Title};
use overterm_activity::list::{Fold, Group, Item, Line, Name};
use overterm_activity::page::{Page, Section};
use overterm_activity::policy::Verb;
use overterm_activity::ports::{PortFold, PortRow};
use overterm_activity::process::{Id, Os, State};
use overterm_activity::ring::Key;
use overterm_activity::role::Role;
use overterm_activity::row::Row;
use overterm_activity::text::size as bytes;
use overterm_activity::watch::{Wait, may_watch_free};
use overterm_chart_view::cells;
use overterm_info::Mask;
use overterm_resource_list::{self as resource_list, Cell, Listing, Lists, Look, Sort};
use overterm_window::{ChromeTheme, Entry, MenuItem, color, status, tip};
use serde::{Deserialize, Serialize};

use crate::hands::Hands;
use crate::making::{At, items};
use crate::page::ActivityPage;
use crate::verbs::{self, Offer, Wish};

/// A column of any of the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Col {
    Process(Column),
    Port(PortColumn),
}

/// From so much of a core on, a process is worth a look.
const BUSY: f64 = 50.0;

/// How wide each is, and the least it may be.
fn width(column: Column) -> (f32, f32) {
    const LEAST: f32 = 40.0;
    match column {
        Column::Name => (300.0, 140.0),
        Column::Pid | Column::Cpu | Column::Parent | Column::Group => (64.0, LEAST),
        Column::History | Column::Memory | Column::DiskRead | Column::DiskWritten => (84.0, LEAST),
        Column::Threads | Column::Priority | Column::Kind => (60.0, LEAST),
        Column::State => (36.0, 30.0),
        Column::Started | Column::Time => (80.0, LEAST),
        Column::Ports | Column::Awake => (110.0, LEAST),
        Column::User | Column::Resident | Column::WakeUps => (90.0, LEAST),
        Column::Place => (200.0, LEAST),
        Column::Energy | Column::Terminal => (70.0, LEAST),
        Column::Nice => (48.0, LEAST),
        Column::Path => (240.0, 80.0),
        Column::Command => (320.0, 80.0),
    }
}

fn width_of_ports(column: PortColumn) -> (f32, f32) {
    match column {
        PortColumn::Port | PortColumn::Since => (70.0, 48.0),
        PortColumn::Protocol => (56.0, 52.0),
        PortColumn::Reach => (130.0, 48.0),
        PortColumn::Families | PortColumn::Clients => (60.0, 40.0),
        PortColumn::Owner => (190.0, 90.0),
        PortColumn::Process => (170.0, 90.0),
        PortColumn::Pid => (64.0, 40.0),
        PortColumn::Place => (180.0, 48.0),
        PortColumn::Note => (300.0, 80.0),
        PortColumn::Backlog => (80.0, 48.0),
    }
}

/// A section's list as it is until the person has it otherwise.
pub(crate) fn columns(section: Section) -> Listing<At, Col> {
    let os = Os::HERE;
    let of_processes = |column: Column| {
        let (wide, least) = width(column);
        let it = resource_list::Column::new(Col::Process(column), column.title(), wide);
        let it = it.least(least);
        let it = if column.is_number() { it.number() } else { it };
        let it = if column == Column::Ports { it.unsorted() } else { it };
        let it = if Column::FIRST.contains(&column) { it } else { it.hidden() };
        column.help(os).map(|help| it.clone().help(help)).unwrap_or(it)
    };
    let of_ports = |column: PortColumn| {
        let (wide, least) = width_of_ports(column);
        let it = resource_list::Column::new(Col::Port(column), column.title(), wide);
        let it = it.least(least);
        match column {
            PortColumn::Pid | PortColumn::Clients => it.number(),
            PortColumn::Families => it.unsorted(),
            _ => it,
        }
    };
    let (columns, by, is_descending) = match section {
        Section::Listening => {
            let all = PortColumn::ALL.into_iter().map(of_ports).collect();
            (all, Col::Port(PortColumn::Port), false)
        }
        Section::Processes | Section::LeftBehind => {
            let all = Column::ALL.into_iter().filter(|it| it.is_on(os));
            (all.map(of_processes).collect(), Col::Process(Column::Cpu), true)
        }
    };
    let mut listing = Listing::new(columns);
    listing.sort = Some(Sort { column: by, is_descending });
    listing.has_folds = section != Section::Listening;
    listing
}

/// What a row of a list is.
pub(crate) enum Is<'a> {
    Item(&'a Item),
    Port(&'a PortRow),
    /// Ports that aren't listed until it is opened: how many.
    Ports(PortFold, usize, bool),
}

pub(crate) fn at(page: &Page, section: Section, at: usize) -> Option<Is<'_>> {
    if section != Section::Listening {
        return items(page, section).get(at).map(Is::Item);
    }
    if let Some(port) = page.ports.get(at) {
        return Some(Is::Port(port));
    }
    let (fold, count, is_folded) = page.port_folds.get(at - page.ports.len())?;
    Some(Is::Ports(*fold, *count, *is_folded))
}

impl ActivityPage {
    pub(crate) fn is_at(&self, place: usize) -> Option<Is<'_>> {
        at(self.made()?.page.as_ref(), self.section, place)
    }

    fn name_color(&self, line: &Line) -> Hsla {
        let theme = &self.theme;
        let role = line.row.owner.as_ref().map(|it| it.role);
        if line.is_dimmed || role == Some(Role::Shell) {
            theme.text3
        } else if line.row.is_own {
            theme.text
        } else {
            theme.text2
        }
    }

    /// The name, and in small words what is to be known of it.
    fn name_cell(&self, at: usize, line: &Line) -> Cell {
        let Some(made) = self.made() else { return Cell::words("") };
        let theme = &self.theme;
        let (row, now) = (&line.row, made.census.snapshot.now.wall);
        let reason = row.owner.as_ref().and_then(|it| it.reason.clone());
        let says = reason.or_else(|| row.path().map(Arc::from));
        let chips = line.chips(now, &made.census.calendar);
        let chips = chips.into_iter().enumerate().map(|(place, it)| chip(place, it, theme));
        let name = div()
            .id(("name", at))
            .min_w(px(24.0))
            .flex_shrink(1.0)
            .truncate()
            .text_color(self.name_color(line))
            .child(row.name().to_owned())
            .when_some(says, |it, says| it.tooltip(tip(says.to_string(), theme)));
        let cell = div().size_full().flex().items_center().gap(px(4.0)).overflow_hidden();
        Cell::drawn(cell.child(name).children(chips))
    }

    fn process_cell(&self, at: usize, line: &Line, column: Column) -> Cell {
        let (theme, row) = (&self.theme, &line.row);
        match column {
            Column::Name => return self.name_cell(at, line),
            Column::History => return self.history_cell(row),
            _ => {}
        }
        let words = column.cell(row).unwrap_or_default();
        let is_long = matches!(column, Column::Path | Column::Command | Column::Place);
        let warns = match column {
            Column::Cpu => row.cpu().is_some_and(|it| it >= BUSY),
            Column::State => matches!(row.state, State::Stopped | State::Zombie),
            _ => false,
        };
        let is_missing = words == MISSING;
        let help = Some(words.clone()).filter(|it| is_long && !it.is_empty());
        let cell = Cell::words(words);
        let cell = match help {
            Some(help) => cell.help(help),
            None => cell,
        };
        match (warns, is_missing) {
            (true, _) => cell.color(theme.orange_text),
            (_, true) => cell.color(theme.text3),
            _ => cell,
        }
    }

    /// The last quarter of an hour, a bar for each 15 seconds.
    fn history_cell(&self, row: &Row) -> Cell {
        let Some(snapshot) = self.made().map(|it| &it.census.snapshot) else {
            return Cell::words("");
        };
        let (key, now) = (Key::Process(row.id()), snapshot.now.continuous);
        let Some(cells) = snapshot.history.cpu(key, now) else {
            return Cell::words(MISSING)
                .color(self.theme.text3)
                .help("No history: it wasn’t read while the page or its tab showed");
        };
        let read: Vec<f64> = cells.iter().flatten().copied().collect();
        let most = read.iter().copied().fold(0.0, f64::max);
        let help = if read.is_empty() {
            "Not read in the last 15 minutes".to_owned()
        } else {
            let read = read.len();
            format!("CPU over 15 min: at most {most:.1}%, {read} of {} cells read", cells.len())
        };
        let picture = bars_of(cells, Some(100.0), &self.theme);
        Cell::drawn(div().size_full().py(px(5.0)).child(picture)).help(help)
    }

    fn port_cell(&self, row: &PortRow, column: PortColumn) -> Cell {
        let theme = &self.theme;
        let words = column.cell(row);
        let is_missing = words == MISSING;
        let warns = match column {
            PortColumn::Reach => row.is_exposed(),
            PortColumn::Backlog => row.is_full(),
            PortColumn::Note => !row.collisions.is_empty(),
            _ => false,
        };
        let is_long = matches!(column, PortColumn::Note | PortColumn::Place | PortColumn::Owner);
        let cell = Cell::words(words.clone());
        let cell = if is_long && !words.is_empty() { cell.help(words) } else { cell };
        if warns {
            cell.color(theme.orange_text)
        } else if is_missing {
            cell.color(theme.text3)
        } else if matches!(column, PortColumn::Port | PortColumn::Owner) {
            cell.color(theme.text)
        } else {
            cell
        }
    }

    /// A heading, over all the columns: what is under it, added up.
    fn heading(&self, group: &Group) -> AnyElement {
        let theme = &self.theme;
        let number = |words: String, wide: f32| {
            div()
                .flex_none()
                .min_w(px(wide))
                .text_right()
                .font(font(overterm_fonts::TEXT))
                .text_size(px(11.0))
                .text_color(theme.text2)
                .child(words)
        };
        let title = div()
            .flex_shrink(1.0)
            .min_w(px(40.0))
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text)
            .child(group.title.clone());
        let detail = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(11.0))
            .text_color(theme.text3)
            .child(group.detail.clone());
        let listens = Some(ports(&group.ports)).filter(|it| !it.is_empty());
        let row = div().size_full().flex().items_center().gap(px(8.0)).pr(px(12.0));
        row.child(title)
            .child(detail)
            .children(listens.map(|it| number(it, 0.0)))
            .children(group.cpu.map(|it| number(format!("{it:.1}%"), 48.0)))
            .children(group.memory.map(|it| number(bytes(it), 60.0)))
            .into_any_element()
    }

    /// One line in place of what isn't listed.
    fn more(&self, words: String) -> AnyElement {
        let line = div().h_full().flex().items_center().text_color(self.theme.text3);
        line.child(words).into_any_element()
    }

    pub(crate) fn text_of_chosen(&self) -> String {
        let columns = &self.part().listing.columns;
        let shown = || (0..).map_while(|at| columns.get(at)).map(|it| it.id);
        let names = resource_list::chosen_names(self);
        let lines = names.iter().filter_map(|name| {
            let place = self.place(name)?;
            let cells: Vec<String> = match self.is_at(place)? {
                Is::Item(Item::Process(line)) => {
                    let cell =
                        |it| if let Col::Process(it) = it { it.cell(&line.row) } else { None };
                    shown().filter_map(cell).collect()
                }
                Is::Port(row) => {
                    let cell = |it| if let Col::Port(it) = it { Some(it.cell(row)) } else { None };
                    shown().filter_map(cell).collect()
                }
                Is::Item(Item::Group(group)) => vec![group.title.clone()],
                Is::Item(Item::Container(container)) => vec![container.name.clone()],
                Is::Item(Item::More { .. }) | Is::Ports(..) => return None,
            };
            Some(cells.join("\t"))
        });
        lines.collect::<Vec<_>>().join("\n")
    }
}

/// A bar for each stretch of time, as high as its part of `whole`, and the louder
/// the more of it. Without one it is of the highest of them, which says nothing of
/// how much that is: all in one colour then.
pub(crate) fn bars_of(
    values: Vec<Option<f64>>,
    whole: Option<f64>,
    theme: &ChromeTheme,
) -> impl IntoElement + use<> {
    let shade = theme.text3.opacity(0.08);
    div().size_full().bg(shade).child(cells(values.into(), whole, theme).size_full())
}

fn chip(place: usize, chip: Chip, theme: &ChromeTheme) -> impl IntoElement + use<> {
    let shade = match chip.tone {
        Tone::Plain => theme.text3,
        Tone::Told => theme.text2,
        Tone::Warns => theme.orange_text,
    };
    div()
        .id(("chip", place))
        .flex_shrink(2.0)
        .min_w_0()
        .truncate()
        .px(px(5.0))
        .rounded(px(7.0))
        .text_size(px(10.0))
        .text_color(shade)
        .map(|it| match chip.tone {
            Tone::Plain => it.border_1().border_color(theme.border),
            Tone::Told | Tone::Warns => it.bg(shade.opacity(0.14)),
        })
        .child(chip.text)
        .when_some(chip.help, |it, help| it.tooltip(tip(help, theme)))
}

impl Lists for ActivityPage {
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
        let Some(made) = self.made() else { return 0 };
        match self.section {
            Section::Listening => made.page.ports.len() + made.page.port_folds.len(),
            section => items(&made.page, section).len(),
        }
    }

    fn name(&self, at: usize) -> Option<At> {
        Some(match self.is_at(at)? {
            Is::Item(item) => At::Item(item.name()),
            Is::Port(row) => At::Port(row.id.as_str().into()),
            Is::Ports(fold, ..) => At::of_ports(fold),
        })
    }

    fn place(&self, name: &At) -> Option<usize> {
        self.made()?.places.get(name).copied()
    }

    fn look(&self, at: usize, _: &Context<Self>) -> Look {
        let Some(is) = self.is_at(at) else { return Look::default() };
        match is {
            Is::Item(item) => {
                let (depth, is_open) = (item.depth(), item.is_folded().map(|it| !it));
                let look = Look { depth, is_open, ..Look::default() };
                match item {
                    Item::Group(group) => Look {
                        spoken: group.spoken().into(),
                        across: Some(self.heading(group)),
                        ..look
                    },
                    Item::Process(line) => Look {
                        is_dim: line.row.is_ended,
                        tint: line.row.new_since.map(|_| color(status::DONE).opacity(0.14)),
                        spoken: line.row.spoken().into(),
                        ..look
                    },
                    Item::Container(it) => Look { spoken: it.name.clone().into(), ..look },
                    Item::More { count, .. } => {
                        let words = format!("{count} more");
                        Look {
                            spoken: words.clone().into(),
                            across: Some(self.more(words)),
                            ..look
                        }
                    }
                }
            }
            Is::Port(row) => Look { spoken: row.spoken().into(), ..Look::default() },
            Is::Ports(fold, count, is_folded) => {
                let words = fold.title(count);
                Look {
                    is_open: Some(!is_folded),
                    spoken: words.clone().into(),
                    across: Some(self.more(words)),
                    ..Look::default()
                }
            }
        }
    }

    fn cell(&self, at: usize, column: &Col, _: &Context<Self>) -> Cell {
        match (self.is_at(at), column) {
            (Some(Is::Item(Item::Process(line))), Col::Process(column)) => {
                self.process_cell(at, line, *column)
            }
            (Some(Is::Item(Item::Container(it))), Col::Process(column)) => {
                Cell::words(it.cell(*column))
            }
            (Some(Is::Port(row)), Col::Port(column)) => self.port_cell(row, *column),
            _ => Cell::words(""),
        }
    }

    fn sorted(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.ask(cx);
    }

    fn chose(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.chose_another(cx);
    }

    fn opened(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        match self.name(at) {
            // Nothing more is to be said of a heading than what is in it.
            Some(At::Item(Name::Fold(fold))) if !matches!(fold, Fold::Process(_)) => {
                let is_open = self.look(at, cx).is_open;
                self.folded(at, is_open == Some(false), cx);
            }
            _ => self.show_detail(true, cx),
        }
    }

    fn peeked(&mut self, _: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.show_detail(!self.shows_detail, cx);
    }

    fn folded(&mut self, at: usize, is_open: bool, cx: &mut Context<Self>) {
        let Some(At::Item(Name::Fold(fold))) = self.name(at) else { return };
        // The rest of a group stays with it: nothing says less again but the
        // group folded and opened.
        if let (Fold::More(_), false) = (&fold, is_open) {
            return;
        }
        self.fold(fold, !is_open, cx);
    }

    fn menu(&self, chosen: &[At], cx: &Context<Self>) -> Vec<Entry> {
        let page = cx.entity().downgrade();
        let single = <[At; 1]>::try_from(chosen.to_vec()).ok().and_then(|[it]| self.place(&it));
        let is = single.and_then(|it| self.is_at(it));
        let row = match &is {
            Some(Is::Item(Item::Process(line))) => Some(&line.row),
            _ => None,
        };
        let copy = |label: &'static str, text: Option<String>| {
            let (window, has) = (self.window.clone(), text.is_some());
            let does = move |_: &mut Window, cx: &mut gpui::App| {
                let text = text.clone().unwrap_or_default();
                let _ = window.update(cx, |it, cx| it.copy(text, cx));
            };
            MenuItem::new(label, does).enabled(has)
        };
        let goes =
            if self.section == Section::Listening { "Go to Its Process" } else { "Go to Its Tab" };
        let can_go = match self.section {
            Section::Listening => !self.chosen().is_empty(),
            _ => row.is_some_and(|it| it.shown_tab().is_some()),
        };
        let go = MenuItem::new(goes, move |_, cx| {
            let _ = page.update(cx, |it, cx| it.go_to(cx));
        });
        let text = Some(self.text_of_chosen()).filter(|it| !it.is_empty());
        let mut entries: Vec<Entry> =
            vec![go.enabled(can_go && single.is_some()).key(Some("g".into())).into(), Entry::Line];
        let verbs = self.verbs(chosen, cx);
        if !verbs.is_empty() {
            entries.extend(verbs);
            entries.push(Entry::Line);
        }
        let leads = if single.is_some() { self.lines_of_leads(cx) } else { Vec::new() };
        if !leads.is_empty() {
            entries.extend(leads);
            entries.push(Entry::Line);
        }
        if let Some(owner) = self.line_of_owner() {
            entries.extend([owner, Entry::Line]);
        }
        let watches = self.watches_of(is.as_ref(), cx);
        if !watches.is_empty() {
            entries.extend(watches);
            entries.push(Entry::Line);
        }
        if let Some(row) = row {
            entries.push(copy("Copy PID", Some(row.id().pid.to_string())).into());
            entries.push(copy("Copy Path", row.path().map(str::to_owned)).into());
            entries.push(copy("Copy Command, Masked", row.command().map(str::to_owned)).into());
        }
        if let Some(Is::Port(row)) = self.is_single_port(chosen) {
            entries.extend(self.lines_of_address(row, cx));
            if let Some(secure) = row.url.as_deref().and_then(|it| it.strip_prefix("http://")) {
                let secure = format!("https://{secure}");
                let (hands, tab) = (self.reads.hands.clone(), row.tab);
                let opens =
                    MenuItem::new("Open as https", move |_, cx| hands.open(&secure, tab, cx));
                entries.extend([opens.into(), Entry::Line]);
            }
            entries.push(copy("Copy URL", row.url.clone()).into());
            if row.protocol.is_some() {
                entries.push(copy("Copy Port", Some(row.port.to_string())).into());
            }
        }
        entries.push(copy(if chosen.len() > 1 { "Copy Rows" } else { "Copy Row" }, text).into());
        let page = cx.entity().downgrade();
        let asks = MenuItem::new(self.asks_title(), move |window, cx| {
            let _ = page.update(cx, |it, cx| it.ask_an_agent(window, cx));
        });
        entries.extend([Entry::Line, asks.key(Some("a".into())).into()]);
        let page = cx.entity().downgrade();
        let exports = MenuItem::new("Export List as CSV…", move |_, cx| {
            let _ = page.update(cx, |it, cx| it.export_list(cx));
        });
        entries.push(exports.into());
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

impl ActivityPage {
    fn is_single_port(&self, chosen: &[At]) -> Option<Is<'_>> {
        let [one] = chosen else { return None };
        self.is_at(self.place(one)?).filter(|it| matches!(it, Is::Port(_)))
    }
}

impl ActivityPage {
    /// Where a port's address can be opened.
    fn lines_of_address(&self, row: &PortRow, cx: &Context<Self>) -> Vec<Entry> {
        let why =
            row.url.is_none().then_some("Nothing a browser opens: UDP, or a link-local address");
        let of = |title: String,
                  key: Option<&str>,
                  does: fn(&dyn Hands, &str, Option<TabId>, &mut gpui::App)| {
            let (hands, url, tab) = (self.reads.hands.clone(), row.url.clone(), row.tab);
            let opens = move |_: &mut Window, cx: &mut gpui::App| {
                if let Some(url) = &url {
                    does(&*hands, url, tab, cx);
                }
            };
            MenuItem::new(title, opens).refused(why.map(Into::into)).key(key.map(Into::into)).into()
        };
        let mut lines: Vec<Entry> = vec![
            of("Open in Browser".into(), Some("o"), |hands, url, tab, cx| hands.open(url, tab, cx)),
            of("Open in Default Browser".into(), Some("⌥o"), |_, url, _, cx| cx.open_url(url)),
        ];
        if self.reads.hands.has_requests(cx) {
            let title = crate::pills::request_title(row.port);
            lines.push(of(title, None, |hands, url, tab, cx| hands.request(url, tab, cx)));
        }
        lines
    }

    /// What of that row can be waited for.
    fn watches_of(&self, is: Option<&Is<'_>>, cx: &Context<Self>) -> Vec<Entry> {
        let of = |title: String, wait: Wait, tab: Option<TabId>| {
            let page = cx.entity().downgrade();
            let waits = move |_: &mut Window, cx: &mut gpui::App| {
                let _ = page.update(cx, |it, cx| it.wait_for(wait.clone(), tab, cx));
            };
            Entry::from(MenuItem::new(title, waits))
        };
        match is {
            Some(Is::Item(Item::Process(line))) if !line.row.is_ended => {
                let (id, name) = (line.row.id(), Title::masked(line.row.name(), &Mask));
                vec![of("Tell Me When It Ends".to_owned(), Wait::Ends { id, name }, line.row.tab)]
            }
            Some(Is::Port(row)) if may_watch_free(row) => {
                let Some(protocol) = row.protocol else { return Vec::new() };
                let title = format!("Tell Me When :{} Is Free", row.port);
                vec![of(title, Wait::Frees { port: row.port, protocol }, row.tab)]
            }
            _ => Vec::new(),
        }
    }

    /// What can be done to the chosen rows; for one alone, everything there is.
    fn verbs(&self, chosen: &[At], cx: &Context<Self>) -> Vec<Entry> {
        let mut entries = Vec::new();
        let page = cx.entity().downgrade();
        if let [one] = chosen
            && let Some(port) = self.port(one)
        {
            let (page, title, port) = (page.clone(), free_title(port), port.clone());
            let free = MenuItem::new(title, move |window: &mut Window, cx: &mut gpui::App| {
                let _ = page.update(cx, |it, cx| it.free(port.clone(), window, cx));
            });
            entries.push(free.key(Some("f".into())).into());
        }
        let processes = self.chosen();
        match (chosen, processes.as_slice()) {
            ([_], [id]) => entries.extend(self.entries(*id, &self.offers(*id), cx)),
            ([_], _) | (_, []) => {}
            _ => {
                let row = |it: &Id| self.row(*it).is_some_and(|it| it.is_left_behind());
                let left = processes.iter().filter(|it| row(it)).count();
                let keep = match left {
                    0 => None,
                    1 => Some("Keep 1 Process".to_owned()),
                    all => Some(format!("Keep {all} Processes")),
                };
                let several = [
                    (Some("Stop…".to_owned()), Some("k"), Wish::End),
                    (Some("Force Quit…".into()), Some("K"), Wish::Verb(Verb::ForceQuit)),
                    (Some("Suspend…".into()), Some("p"), Wish::Verb(Verb::Suspend)),
                    (keep, None, Wish::Keep),
                ];
                entries.extend(several.into_iter().filter_map(|(title, key, wish)| {
                    let page = page.clone();
                    let does = move |window: &mut Window, cx: &mut gpui::App| {
                        let _ = page.update(cx, |it, cx| it.wish(wish, window, cx));
                    };
                    Some(MenuItem::new(title?, does).key(key.map(Into::into)).into())
                }));
            }
        }
        entries
    }

    /// Those as lines of a menu.
    pub(crate) fn entries(&self, id: Id, offers: &[Offer], cx: &Context<Self>) -> Vec<Entry> {
        let of = |offer: &Offer| {
            let item = match &offer.does {
                verbs::Does::More(all) => {
                    MenuItem::open(offer.title.clone(), self.entries(id, all, cx))
                }
                verbs::Does::Wish(wish) => {
                    let (page, wish) = (cx.entity().downgrade(), *wish);
                    MenuItem::new(offer.title.clone(), move |window, cx| {
                        let _ = page.update(cx, |it, cx| it.act(wish, id, window, cx));
                    })
                }
            };
            let item = item.refused(offer.why.clone().map(Into::into));
            item.key(offer.key.map(str::to_owned)).into()
        };
        offers.iter().map(of).collect()
    }
}

/// What frees that port, as its button and its line in the menu say it.
pub(crate) fn free_title(port: &PortRow) -> String {
    match port.step(Os::HERE) {
        Some(step) => step.title(port.port),
        None => format!("Free :{}…", port.port),
    }
}
