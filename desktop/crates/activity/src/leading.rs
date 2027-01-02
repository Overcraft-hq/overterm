//! From a process to what is elsewhere: its program and its folder in the file manager, a
//! terminal in that folder, its tab's Tab Info, and the system's own tools for it in a new
//! tab. Nothing here changes a process.

use std::path::PathBuf;

use gpui::{App, Context, Window};
use overterm_activity::context::TabId;
use overterm_activity::export::{self, Text};
use overterm_activity::list::Item;
use overterm_activity::ports::PortOwner;
use overterm_layout::Opening;
use overterm_resource_list::Lists as _;
use overterm_window::{Entry, MenuItem};

use crate::keys::{self, NO_PROCESS, NO_TAB, NOTHING_CHOSEN, SEVERAL_CHOSEN};
use crate::page::ActivityPage;
use crate::rows::{Col, Is};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lead {
    Program,
    Folder,
    Terminal,
    Info,
    Sample,
    OpenFiles,
}

/// Where one leads for the process that is chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum To {
    Shows(PathBuf),
    Terminal(PathBuf),
    Info(TabId),
    /// A line that only reads, run in a new tab.
    Runs(String),
}

const REVEAL: [&str; 2] = if cfg!(target_os = "macos") {
    ["Reveal in Finder", "Reveal Its Folder in Finder"]
} else if cfg!(windows) {
    ["Show in Explorer", "Show Its Folder in Explorer"]
} else {
    ["Show in File Manager", "Show Its Folder in File Manager"]
};

impl Lead {
    const ALL: [Self; 6] =
        [Self::Program, Self::Folder, Self::Terminal, Self::Info, Self::Sample, Self::OpenFiles];

    /// Whether this system has the tool that it is done with.
    pub fn is_here(self) -> bool {
        match self {
            Self::Sample => cfg!(target_os = "macos"),
            Self::OpenFiles => cfg!(unix),
            Self::Program | Self::Folder | Self::Terminal | Self::Info => true,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Program => REVEAL[0],
            Self::Folder => REVEAL[1],
            Self::Terminal => "Terminal in Its Folder",
            Self::Info => "Tab Info",
            Self::Sample => "Sample for 5 Seconds in a Tab",
            Self::OpenFiles => "Open Files in a Tab",
        }
    }

    fn key(self) -> Option<&'static str> {
        match self {
            Self::Program => Some("r"),
            Self::Folder => Some(if cfg!(target_os = "macos") { "⌥r" } else { "Alt+R" }),
            Self::Terminal => Some("e"),
            Self::Info => Some("i"),
            Self::Sample => Some("s"),
            Self::OpenFiles => None,
        }
    }
}

impl ActivityPage {
    /// `Err`: why it leads nowhere.
    pub(crate) fn leads_to(&self, lead: Lead) -> Result<To, String> {
        if !lead.is_here() {
            return Err("This system has no such tool".to_owned());
        }
        let Some(closer) = &self.closer else {
            return Err(match self.chosen().len() {
                0 => NOTHING_CHOSEN,
                1 => NO_PROCESS,
                _ => SEVERAL_CHOSEN,
            }
            .to_owned());
        };
        let process = closer.process.as_ref().ok_or(NO_PROCESS)?;
        let row = &process.row;
        if row.is_ended {
            return Err("It has ended.".to_owned());
        }
        let pid = row.id().pid;
        let own = |line: String| match row.is_own {
            true => Ok(To::Runs(line)),
            false => Err("Another user’s: it can’t be read".to_owned()),
        };
        match lead {
            Lead::Program => match row.path() {
                Some(path) => Ok(To::Shows(path.into())),
                None if row.is_own => Err("Its program isn’t read yet".to_owned()),
                None => Err("Another user’s: its program isn’t read".to_owned()),
            },
            Lead::Folder => Ok(To::Shows(process.folder()?.into())),
            Lead::Terminal => Ok(To::Terminal(process.folder()?.into())),
            Lead::Info => Ok(To::Info(row.shown_tab().ok_or(NO_TAB)?)),
            // Its report goes to the tab: without a file it leaves one behind.
            Lead::Sample => own(format!("sample {pid} 5 -file /dev/stdout")),
            Lead::OpenFiles => own(format!("lsof -nP -p {pid}")),
        }
    }

    pub(crate) fn leads(&mut self, lead: Lead, window: &mut Window, cx: &mut Context<Self>) {
        let hands = self.reads.hands.clone();
        match self.leads_to(lead) {
            Err(why) => self.refuse(why, cx),
            Ok(To::Shows(path)) => cx.reveal_path(&path),
            Ok(To::Terminal(folder)) => self.with_window(window, cx, |it, window, cx| {
                let after = it.tabs().selected_id();
                it.open_terminal(Some(folder), Opening::Here, after, window, cx);
            }),
            // Once this window isn't at work.
            Ok(To::Info(tab)) => cx.defer(move |cx| {
                if let Some(tab) = keys::tab_of(tab, cx) {
                    overterm_window::show_info(tab, cx);
                }
            }),
            Ok(To::Runs(line)) => self.with_window(window, cx, move |it, window, cx| {
                hands.type_in_new_tab(line, true, it, window, cx);
            }),
        }
    }

    /// Those for the menu of the one row that is chosen.
    pub(crate) fn lines_of_leads(&self, cx: &Context<Self>) -> Vec<Entry> {
        if self.closer.as_ref().is_none_or(|it| it.process.is_none()) {
            return Vec::new();
        }
        let line = |lead: Lead| {
            let page = cx.entity().downgrade();
            let does = move |window: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |it, cx| it.leads(lead, window, cx));
            };
            let item = MenuItem::new(lead.title(), does);
            let item = item.refused(self.leads_to(lead).err().map(Into::into));
            item.key(lead.key().map(str::to_owned)).into()
        };
        Lead::ALL.into_iter().filter(|it| it.is_here()).map(line).collect()
    }

    /// Whose the one chosen row's port is, or the container that it is.
    fn owner_chosen(&self) -> Option<PortOwner> {
        let one = self.part().listing.chosen.single()?;
        if let Some(port) = self.port(one) {
            return Some(port.owner.clone());
        }
        match self.is_at(self.place(one)?)? {
            Is::Item(Item::Container(it)) => {
                Some(PortOwner::Container { name: it.name.clone(), project: it.project.clone() })
            }
            _ => None,
        }
    }

    /// The page that the owner is on, where it has one, as the menu calls it.
    pub(crate) fn way_to_owner(&self) -> Option<(&'static str, PortOwner)> {
        let owner = self.owner_chosen()?;
        let title = match owner {
            PortOwner::Container { .. } => "Show on the Docker Page",
            PortOwner::Forward(_) => "Show in Kubernetes ▸ Forwards",
            PortOwner::Tunnel(_) => "Show in Database",
            _ => return None,
        };
        Some((title, owner))
    }

    pub(crate) fn line_of_owner(&self) -> Option<Entry> {
        let (title, owner) = self.way_to_owner()?;
        let hands = self.reads.hands.clone();
        let does = move |window: &mut Window, cx: &mut App| hands.show_owner(&owner, window, cx);
        Some(MenuItem::new(title, does).into())
    }

    /// The list as it is drawn: what is folded away isn't in it.
    pub(crate) fn text_of_list(&self) -> Text {
        let columns = &self.part().listing.columns;
        let shown = || (0..).map_while(|at| columns.get(at)).map(|it| it.id);
        let all = (0..).map_while(|at| self.is_at(at));
        if self.section == overterm_activity::page::Section::Listening {
            let of = |it| if let Col::Port(it) = it { Some(it) } else { None };
            let rows = all.filter_map(|it| if let Is::Port(it) = it { Some(it) } else { None });
            Text::of_ports(rows, &shown().filter_map(of).collect::<Vec<_>>())
        } else {
            let of = |it| if let Col::Process(it) = it { Some(it) } else { None };
            let rows = all.filter_map(|it| if let Is::Item(it) = it { Some(it) } else { None });
            Text::of_processes(rows, &shown().filter_map(of).collect::<Vec<_>>())
        }
    }

    pub(crate) fn export_list(&mut self, cx: &mut Context<Self>) {
        let text = self.text_of_list();
        if text.rows.is_empty() {
            return self.refuse("Nothing is listed", cx);
        }
        let home = std::env::home_dir().filter(|_| !self.reads.is_isolated);
        let folder = home.map_or_else(std::env::temp_dir, |it| it.join("Downloads"));
        let asked = cx.prompt_for_new_path(&folder, Some(&export::file_name(self.section)));
        cx.spawn(async move |page, cx| {
            let Ok(Ok(Some(to))) = asked.await else { return };
            let writes = cx.background_executor().spawn(async move {
                std::fs::write(&to, text.commas()).map(|()| to).map_err(|why| why.to_string())
            });
            let said = match writes.await {
                Ok(to) => format!("Saved to {}.", to.display()),
                Err(why) => format!("The list wasn’t saved: {why}"),
            };
            let _ = page.update(cx, |it, cx| it.refuse(said, cx));
        })
        .detach();
    }
}
