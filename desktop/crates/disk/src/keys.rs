//! The page's own keys: each once, with what it does and how the sheet says it.
//! What every list has (arrows, Return, the menu's) is the list's.

use gpui::{Context, KeyDownEvent, Window, prelude::*};
use overterm_disk::filter::WORDS;
use overterm_field::{edit, here};
use overterm_resource_list::{self as resource_list, Bar, BarEvent, Place, Sheet, Sort, typed};

use crate::folders::FolderColumn;
use crate::grown::GrewColumn;
use crate::page::DiskPage;
use crate::rows::{CheckoutColumn, Col, Section, ToolColumn};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Does {
    Show(Section),
    Filter,
    Command,
    Keys,
    Narrower,
    Wider,
    Reveal,
    GoTo,
    Measure,
    Tick,
    Clean,
    Group,
    Sort(By),
    Map,
    Earlier,
    Later,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum By {
    Size,
    Frees,
    Name,
    Used,
}

struct Key {
    /// What the keyboard in use writes. A capital is another key.
    sign: &'static str,
    does: Does,
    group: &'static str,
    title: &'static str,
}

const fn key(group: &'static str, sign: &'static str, does: Does, title: &'static str) -> Key {
    Key { sign, does, group, title }
}

const PLACES: [Place<Section>; Section::ALL.len()] = [
    Place { id: Section::Checkouts, name: "checkouts", title: "Checkouts", aliases: &[] },
    Place { id: Section::Tools, name: "tools", title: "Tools", aliases: &["caches"] },
    Place {
        id: Section::Folders,
        name: "folders",
        title: "Folders",
        aliases: &["big", "bigfiles"],
    },
    Place { id: Section::Volume, name: "volume", title: "Volume", aliases: &[] },
    Place { id: Section::Agents, name: "agents", title: "Agents", aliases: &[] },
    Place { id: Section::Grew, name: "grew", title: "What Grew", aliases: &[] },
];

const SECTIONS: &str = "Sections";
const NAVIGATION: &str = "Navigation";
const ROW: &str = "The selection";
const LIST: &str = "The list";

const KEYS: [Key; 24] = [
    key(
        SECTIONS,
        "1",
        Does::Show(Section::Checkouts),
        "Checkouts: every checkout Overterm knows, by what removing it would free",
    ),
    key(SECTIONS, "2", Does::Show(Section::Tools), "Tools: the caches and what cleans them"),
    key(
        SECTIONS,
        "3",
        Does::Show(Section::Folders),
        "Folders: a checkout or a folder from the inside, the largest first",
    ),
    key(
        SECTIONS,
        "4",
        Does::Show(Section::Volume),
        "Volume: the disk’s figures and where each comes from",
    ),
    key(
        SECTIONS,
        "5",
        Does::Show(Section::Agents),
        "Agents: their transcripts and sessions, and the worktrees they made — read only",
    ),
    key(
        SECTIONS,
        "6",
        Does::Show(Section::Grew),
        "What Grew: checkouts, tools and agents’ files against an earlier checkpoint",
    ),
    key(NAVIGATION, "/", Does::Filter, "Filter — name:api is:idle is:running class:build >1gb"),
    key(
        NAVIGATION,
        ":",
        Does::Command,
        "A section by name, then a filter — :checkouts is:idle, :tools, :/api the section shown",
    ),
    key(NAVIGATION, "?", Does::Keys, "These keys"),
    key(NAVIGATION, "[", Does::Narrower, "Narrower: the selected tab’s checkout, the tab"),
    key(NAVIGATION, "]", Does::Wider, "Wider, back to the whole computer"),
    key(ROW, "o", Does::Reveal, "Show its folder in the system’s file manager"),
    key(ROW, "g", Does::GoTo, "Go to its tab"),
    key(ROW, "r", Does::Measure, "Measure again"),
    key(ROW, "x", Does::Tick, "Tick a build output or dependencies folder, to go with others"),
    key(ROW, "c", Does::Clean, "Clean a tool’s cache: its command typed, or its folders moved"),
    key(LIST, "G", Does::Group, "Group Checkouts by repository, by class, by tab group, or flat"),
    key(LIST, "m", Does::Map, "The treemap of a checkout’s folder, over Folders’ list"),
    key(LIST, "<", Does::Earlier, "What Grew: compare with an earlier checkpoint"),
    key(LIST, ">", Does::Later, "What Grew: compare with a later checkpoint"),
    key(LIST, "S", Does::Sort(By::Size), "Sort by size"),
    key(LIST, "F", Does::Sort(By::Frees), "Sort by what it frees"),
    key(LIST, "N", Does::Sort(By::Name), "Sort by name"),
    key(LIST, "U", Does::Sort(By::Used), "Sort by when it was last changed"),
];

const OF_THE_LIST: [(&str, &str); 3] = [
    ("← →", "Fold or unfold a group; in the treemap, the tile beside"),
    ("⇧↑ ⇧↓", "Choose more of them"),
    ("⇧F10", "What can be done with it, deleting build output for good too"),
];

const OF_THE_ROW: [(&str, &str); 3] = [
    ("↩", "A group folded or unfolded; a checkout or a folder opened"),
    ("esc", "Up a folder"),
    ("⌫", "Move what is ticked or chosen to the trash, asked first"),
];

const NOTE: &str = "Frees is what removing it gives back once the Trash is emptied — clones and \
                    hard links outside keep part.";

pub(crate) const NOTHING_CHOSEN: &str = "Select a row first";

impl DiskPage {
    pub(crate) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focus.is_focused(window) {
            return;
        }
        let is_escape = event.keystroke.key == "escape" && !event.keystroke.modifiers.modified();
        if self.shows_keys && (is_escape || typed(event) == Some("?")) {
            self.shows_keys = false;
            cx.stop_propagation();
            return cx.notify();
        }
        if is_escape && self.up(cx) {
            self.said = None;
            return cx.stop_propagation();
        }
        let key = &event.keystroke;
        if matches!(&*key.key, "backspace" | "delete") && !key.modifiers.modified() {
            self.said = None;
            self.remove(window, cx);
            return cx.stop_propagation();
        }
        if matches!(&*key.key, "left" | "right") && !key.modifiers.modified() && self.map_is_shown()
        {
            self.step_tile(key.key == "right", cx);
            return cx.stop_propagation();
        }
        let own = typed(event).and_then(|sign| KEYS.iter().find(|it| it.sign == sign));
        if let Some(own) = own {
            self.said = None;
            self.does(own.does, window, cx);
            cx.stop_propagation();
            cx.notify();
        } else if resource_list::key(self, event, window, cx) {
            cx.notify();
        }
    }

    fn open_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (hint, theme) = ("checkouts is:idle · tools · /node_modules", self.theme);
        let bar = cx.new(|cx| Bar::new(&PLACES, hint, &theme, cx));
        window.focus(&gpui::Focusable::focus_handle(&bar, cx), cx);
        let hearing = here::subscribe(&bar, window, cx, |this, bar, event, window, cx| {
            match event {
                BarEvent::Field(event) => {
                    let field = bar.read(cx).field().clone();
                    let _ = this.window.update(cx, |it, cx| it.field_said(&field, event, cx));
                    return;
                }
                BarEvent::Asked(command) => {
                    if let Some(section) = command.section {
                        this.go(section, cx);
                    }
                    if let Some(filter) = &command.filter {
                        this.set_filter(filter, cx);
                    }
                }
                BarEvent::Closed => {}
            }
            this.bar = None;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        self.bar = Some((bar, hearing));
    }

    pub(crate) fn does(&mut self, does: Does, window: &mut Window, cx: &mut Context<Self>) {
        let is_checkouts = self.section == Section::Checkouts;
        match does {
            Does::Show(section) => self.go(section, cx),
            Does::Filter if self.section == Section::Volume => {
                self.refuse(crate::volume::NO_ROWS, cx);
            }
            Does::Filter => {
                window.focus(&gpui::Focusable::focus_handle(&self.filter, cx), cx);
                self.filter.update(cx, |field, cx| field.select_all(cx));
            }
            Does::Command => self.open_bar(window, cx),
            Does::Keys => self.shows_keys = true,
            Does::Narrower | Does::Wider if !is_checkouts => {
                self.refuse("[ and ] scope Checkouts (1)", cx);
            }
            Does::Narrower => self.step_scope(false, cx),
            Does::Wider => self.step_scope(true, cx),
            Does::Reveal => self.reveal(cx),
            Does::GoTo => self.go_to(cx),
            Does::Measure => self.measure_again(cx),
            Does::Tick => self.tick(cx),
            Does::Clean => self.clean(window, cx),
            Does::Group if !is_checkouts => self.refuse("G groups Checkouts (1)", cx),
            Does::Group if self.grouping_shown() != self.grouping => {
                self.refuse("One checkout alone has no groups: ] goes wider", cx);
            }
            Does::Group => self.set_grouping(self.grouping.next(), cx),
            Does::Sort(by) => self.sort_by(by, cx),
            Does::Map => self.toggle_map(cx),
            Does::Earlier => self.step_checkpoint(false, cx),
            Does::Later => self.step_checkpoint(true, cx),
        }
    }

    fn sort_by(&mut self, by: By, cx: &mut Context<Self>) {
        let column = match (self.section, by) {
            (Section::Checkouts, By::Size) => Col::Checkout(CheckoutColumn::Size),
            (Section::Checkouts, By::Frees) => Col::Checkout(CheckoutColumn::Frees),
            (Section::Checkouts, By::Name) => Col::Checkout(CheckoutColumn::Name),
            (Section::Checkouts, By::Used) => Col::Checkout(CheckoutColumn::Used),
            (Section::Tools | Section::Agents, By::Size) => Col::Tool(ToolColumn::Size),
            (Section::Tools | Section::Agents, By::Name) => Col::Tool(ToolColumn::Name),
            (Section::Folders, By::Size) => Col::Folder(FolderColumn::Size),
            (Section::Folders, By::Frees) => Col::Folder(FolderColumn::Frees),
            (Section::Folders, By::Name) => Col::Folder(FolderColumn::Name),
            (Section::Folders, By::Used) => {
                return self.refuse("U sorts Checkouts (1): here S, F and N sort", cx);
            }
            (Section::Grew, By::Size) => Col::Grew(GrewColumn::Now),
            (Section::Grew, By::Name) => Col::Grew(GrewColumn::Name),
            (Section::Volume, _) => return self.refuse(crate::volume::NO_ROWS, cx),
            (Section::Tools | Section::Agents | Section::Grew, By::Frees | By::Used) => {
                let sign = if by == By::Frees { "F" } else { "U" };
                return self.refuse(format!("{sign} sorts Checkouts (1): here S and N sort"), cx);
            }
        };
        let is_descending = by != By::Name;
        self.part_mut().listing.sort = Some(Sort { column, is_descending });
        self.make(cx);
    }

    pub(crate) fn copy(&mut self, _: &edit::Copy, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.text_of_chosen();
        if !text.is_empty() {
            let _ = self.window.update(cx, |it, cx| it.copy(text, cx));
        }
    }

    /// Every key, over the page until one is pressed.
    pub(crate) fn sheet(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let of = |group: &'static str| {
            let more = match group {
                LIST => &OF_THE_LIST[..],
                ROW => &OF_THE_ROW,
                _ => &[],
            };
            let keys = KEYS.iter().filter(|it| it.group == group).map(|it| (it.sign, it.title));
            (group, keys.chain(more.iter().copied()).collect())
        };
        let page = cx.entity().downgrade();
        let sheet = Sheet {
            title: "Keys on the Disk page",
            keys: [SECTIONS, NAVIGATION, ROW, LIST].map(of).into(),
            words: WORDS.iter().map(|it| (it.name.to_owned(), it.takes.to_owned())).collect(),
            note: NOTE,
        };
        sheet.draw(&self.theme, move |window, cx| {
            let _ = page.update(cx, |it, cx| {
                it.shows_keys = false;
                window.focus(&it.focus, cx);
                cx.notify();
            });
        })
    }
}
