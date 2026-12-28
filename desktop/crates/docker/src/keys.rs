//! Every key of the page's own, what each does, and the sheet `?` shows. The
//! structural keys mean what they mean on every page that lists resources:
//! ↩ the detail, Space shows or hides it, Esc closes it.

use gpui::{Context, KeyDownEvent, Window, prelude::*};
use overterm_field::{edit, here};
use overterm_resource_list::{self as resource_list, Bar, BarEvent, Place, Sheet, typed};

use crate::page::{DockerPage, Tab};
use crate::rows::Section;

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Show(Section),
    Filter,
    Command,
    Keys,
    Logs,
    Overview,
    Inspect,
    Files,
    Vulnerabilities,
    CheckUpdates,
    CleanUp,
    New,
}

pub struct Key {
    pub sign: &'static str,
    pub does: Does,
    pub group: &'static str,
    pub title: &'static str,
}

const fn key(group: &'static str, sign: &'static str, does: Does, title: &'static str) -> Key {
    Key { sign, does, group, title }
}

pub const PLACES: [Place<Section>; Section::ALL.len()] = [
    Place { id: Section::Containers, name: "containers", title: "Containers", aliases: &["ps"] },
    Place { id: Section::Images, name: "images", title: "Images", aliases: &[] },
    Place { id: Section::Volumes, name: "volumes", title: "Volumes", aliases: &[] },
    Place { id: Section::Networks, name: "networks", title: "Networks", aliases: &[] },
    Place { id: Section::Builds, name: "builds", title: "Builds", aliases: &["buildx"] },
    Place { id: Section::Models, name: "models", title: "Models", aliases: &["model"] },
    Place { id: Section::Apple, name: "apple", title: "Apple Containers", aliases: &["container"] },
];

const SECTIONS: &str = "Sections";
const NAVIGATION: &str = "Navigation";
const ROW: &str = "The selection";
const PAGE: &str = "The page";

pub const KEYS: [Key; 18] = [
    key(SECTIONS, "1", Does::Show(Section::Containers), "Containers"),
    key(SECTIONS, "2", Does::Show(Section::Images), "Images"),
    key(SECTIONS, "3", Does::Show(Section::Volumes), "Volumes"),
    key(SECTIONS, "4", Does::Show(Section::Networks), "Networks"),
    key(SECTIONS, "5", Does::Show(Section::Builds), "Builds"),
    key(SECTIONS, "6", Does::Show(Section::Models), "Models"),
    key(
        SECTIONS,
        "7",
        Does::Show(Section::Apple),
        "Apple Containers — when Apple's container is installed",
    ),
    key(
        NAVIGATION,
        "/",
        Does::Filter,
        "Filter — status:running|paused project:api port:5432 is:test",
    ),
    key(
        NAVIGATION,
        ":",
        Does::Command,
        "A section by name, then a filter — :images, :containers status:running, :/web the section shown",
    ),
    key(NAVIGATION, "?", Does::Keys, "These keys"),
    key(ROW, "l", Does::Logs, "Logs, in the detail"),
    key(
        ROW,
        "v",
        Does::Vulnerabilities,
        "An image's vulnerabilities — Docker Scout, scanned when you press Scan (a container: its image's)",
    ),
    key(
        PAGE,
        "C",
        Does::CheckUpdates,
        "Check for updates in the registries — the selected images (all if none)",
    ),
    key(PAGE, "c", Does::CleanUp, "Clean Up… — what is unused, listed before it goes"),
    key(PAGE, "n", Does::New, "New Volume… or New Network…, on their sections"),
    key(ROW, "i", Does::Overview, "Overview, in the detail"),
    key(ROW, "f", Does::Files, "Files — its folders; a file saved here, files copied in"),
    key(ROW, "y", Does::Inspect, "Inspect — the container's raw JSON, its secrets hidden"),
];

/// The list's own keys, for the sheet.
const OF_THE_LIST: [(&str, &str); 6] = [
    ("↩", "The detail of the selection"),
    ("Space", "Show or hide the detail"),
    ("Esc", "Close the detail"),
    ("↑ ↓", "Another row; with ⇧, more"),
    ("← →", "Fold or unfold a project"),
    ("m", "What can be done to the selection"),
];

const WORDS: [(&str, &str); 7] = [
    ("status:", "running, exited, up, stopped, healthy…; a|b for either"),
    ("project:", "a compose project's name"),
    ("service:", "a compose service's name"),
    ("name:", "a part of its name"),
    ("image:", "a part of its image's name"),
    ("port:", "a port it has, inside or published"),
    ("is:", "test; unused, used, dangling, anonymous, empty"),
];

const NOTE: &str = "A word alone is looked for in names and images; -word leaves out what has it.";

impl DockerPage {
    pub(crate) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focus.is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        let is_escape = keystroke.key == "escape" && !keystroke.modifiers.modified();
        if self.shows_keys && (is_escape || typed(event) == Some("?")) {
            self.shows_keys = false;
            cx.stop_propagation();
            return cx.notify();
        }
        if is_escape {
            if self.close_detail(cx) {
                self.said = None;
                return cx.stop_propagation();
            }
            let checked = self.hub.update(cx, |it, _| it.checked.take()).is_some();
            if self.said.take().is_some() || self.problem.take().is_some() || checked {
                cx.notify();
                return cx.stop_propagation();
            }
        }
        let said = self.said.take();
        if self.verb_key(event, window, cx) {
            cx.stop_propagation();
            return cx.notify();
        }
        self.said = said;
        let own = typed(event).and_then(|sign| KEYS.iter().find(|it| it.sign == sign));
        if let Some(own) = own {
            self.said = None;
            self.does(own.does, window, cx);
            cx.stop_propagation();
            cx.notify();
        } else if resource_list::key(self, event, window, cx) {
            self.said = None;
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(crate) fn does(&mut self, does: Does, window: &mut Window, cx: &mut Context<Self>) {
        match does {
            Does::Show(section) => self.go(section, window, cx),
            Does::Filter => self.focus_filter(window, cx),
            Does::Command => self.open_bar(window, cx),
            Does::Keys => self.shows_keys = true,
            Does::Vulnerabilities => self.show_vulnerabilities(window, cx),
            Does::CheckUpdates => self.check_updates_key(cx),
            Does::CleanUp => self.clean_up(false, window, cx),
            Does::New => self.ask_new(window, cx),
            Does::Logs | Does::Overview | Does::Inspect | Does::Files => {
                let tab = match does {
                    Does::Logs => Tab::Logs,
                    Does::Inspect => Tab::Inspect,
                    Does::Files => Tab::Files,
                    _ => Tab::Overview,
                };
                self.show_tab(tab, cx);
            }
        }
    }

    /// `v`: an image's Vulnerabilities; a container's image's, on Images.
    fn show_vulnerabilities(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lead = self.part().listing.chosen.lead().cloned();
        let Some(name) = lead.or_else(|| self.opened.clone()) else {
            return self.refuse("Nothing is selected", cx);
        };
        let image = match &name {
            crate::rows::Name::Image(_) => name,
            crate::rows::Name::Container(id) => {
                let snapshot = &self.hub.read(cx).snapshot;
                let container = snapshot.containers.iter().find(|it| it.id == *id);
                let image_id = container.and_then(|it| it.image_id.clone());
                let Some(image_id) = image_id else {
                    return self.refuse("Its image isn't known", cx);
                };
                self.go(Section::Images, window, cx);
                crate::rows::Name::Image(image_id)
            }
            _ => return self.refuse("v is an image's or a container's: select one", cx),
        };
        self.open_detail(image, cx);
        self.set_tab(Tab::Vulnerabilities, cx);
    }

    /// The detail of the selection, on that tab. A container's alone have logs
    /// and events.
    fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let lead = self.part().listing.chosen.lead().cloned();
        let Some(name) = lead.or_else(|| self.opened.clone()) else {
            return self.refuse("Nothing is selected", cx);
        };
        let is_container = matches!(name, crate::rows::Name::Container(_));
        if tab != Tab::Overview && !is_container {
            let words = match tab {
                Tab::Logs => "l",
                Tab::Inspect => "y",
                Tab::Files => "f",
                _ => "v",
            };
            return self.refuse(format!("{words} is a container's: select one"), cx);
        }
        self.open_detail(name, cx);
        self.set_tab(tab, cx);
    }

    fn open_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (hint, theme) = ("containers status:running · images · /web", self.theme);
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
                        this.go(section, window, cx);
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

    pub(crate) fn copy(&mut self, _: &edit::Copy, window: &mut Window, cx: &mut Context<Self>) {
        self.copy_chosen(window, cx);
    }

    /// Every key, over the page until one is pressed.
    pub(crate) fn sheet(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let of = |group: &'static str| {
            let keys = KEYS.iter().filter(|it| it.group == group).map(|it| (it.sign, it.title));
            let more = if group == NAVIGATION { &OF_THE_LIST[..] } else { &[] };
            let verbs = if group == ROW { crate::verbs::KEYS_OF_THE_ROW } else { &[] };
            (group, keys.chain(more.iter().copied()).chain(verbs.iter().copied()).collect())
        };
        let page = cx.entity().downgrade();
        let sheet = Sheet {
            title: "Keys on the Docker page",
            keys: [SECTIONS, NAVIGATION, ROW, PAGE].map(of).into(),
            words: WORDS
                .iter()
                .map(|(name, says)| ((*name).to_owned(), (*says).to_owned()))
                .collect(),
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
