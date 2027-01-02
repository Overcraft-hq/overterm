//! What a window's tabs looked like, enough to open them again: the file the
//! Swift app calls `session.json`, in its form. What it has and isn't here
//! yet (the browser's pages) is passed over when read, and so is what a later version adds.
//!
//! One thing is ours: a pane may be a `file`. There the editor is a column of
//! its own, and its files are listed apart.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::color::TabColor;
use crate::groups::{Group, Piece};
use crate::ids::{GroupId, PaneId};
use crate::screens::WindowPlace;
use crate::splits::{Axis, SplitTree};
use crate::tabs::{Tab, Tabs};

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    /// One that is no place (Swift writes what it was given, -1 too) is
    /// none: it never cost the rest of the file.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "place")]
    pub selected_index: Option<usize>,
    /// The islands as the strip has them, the stashed ones after; a tab names
    /// its own by the place in this list.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<SavedGroup>,
    /// Where the window is. Ours: the Swift app has the system keep that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowPlace>,
    /// Set while the app runs: the panes' texts are copies made as it went,
    /// none of them older than this. In a session that is read it says that
    /// no quitting ended it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrollback_saved_at: Option<Moment>,
    /// The windows after the first, without others of their own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub other_windows: Vec<Session>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SavedTab {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_directory: Option<PathBuf>,
    /// The file it is, when it is one and not a terminal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub is_pinned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_muted: Option<bool>,
    /// The name of the file its text is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<FilePlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrollback: Option<String>,
    /// How it is split. None for one pane, which the tab itself describes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panes: Option<SavedPanes>,
    /// Of the panes as they are read: the one that had the keyboard, the one
    /// that was alone, and the names a person gave them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focused_pane: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoomed_pane: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane_names: Option<Vec<Option<String>>>,
    /// The agents that ran in them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane_agents: Option<Vec<Option<SavedAgent>>>,
    /// The prompts that wait in them for a time, as whoever keeps them writes them. Ours:
    /// the Swift app has another form, under another name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane_prompts: Option<Vec<Option<Value>>>,
    /// The cluster that a plain `kubectl` went to in the only pane, and in each where there
    /// are several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kube_context: Option<SavedPin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane_kube_contexts: Option<Vec<Option<SavedPin>>>,
    /// The panes that began as another agent's proposal, as they are read: their agents
    /// propose none. Absent where there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane_started_by_agent: Option<Vec<bool>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<usize>,
    /// Before each pane had its own: the agent of the tab, which its first
    /// pane resumes. Written again as it was read; a window never sets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

fn place<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<usize>, D::Error> {
    let number = Option::<i64>::deserialize(from)?;
    Ok(number.and_then(|it| usize::try_from(it).ok()))
}

/// An agent that ran in a pane.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAgent {
    /// Its program's name.
    pub agent: String,
    /// The conversation that it had, where that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// How the person wanted it isolated, `sandbox` say. Without it an agent that was to
    /// be held would come back as one that isn't.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<String>,
    /// Ours: it had none yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_new: bool,
    /// Which one of all that come back it is, for whoever opens them. Not in the file.
    #[serde(skip)]
    pub place: usize,
}

/// Where a plain `kubectl` went in a pane: names, and no credential. Whoever opens it again
/// looks them up anew. The Swift app needs all but the namespace and the way.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SavedPin {
    pub context: String,
    pub cluster: String,
    pub user: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    /// What it was called, and marked as, where a person read it.
    pub display_name: String,
    pub is_production: bool,
    /// The files that it was from.
    pub kubeconfigs: Vec<String>,
    /// Ours: a digest of where it led. Another cluster may have the same names by then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub way: Option<String>,
}

/// Where a person was in a file. Lines, and characters of a line, both from 1: the
/// text may be another when it is opened again.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct FilePlace {
    /// The end of the selection that stays, and the caret.
    pub from: [usize; 2],
    pub to: [usize; 2],
    /// The first line on the screen.
    pub top: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SavedPanes {
    #[serde(rename_all = "camelCase")]
    Pane {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        directory: Option<PathBuf>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<PathBuf>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<FilePlace>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scrollback: Option<String>,
    },
    Split {
        axis: String,
        ratio: f32,
        first: Box<SavedPanes>,
        second: Box<SavedPanes>,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedGroup {
    pub name: String,
    pub color: String,
    #[serde(default)]
    pub is_collapsed: bool,
    #[serde(default)]
    pub is_stashed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound_folder: Option<PathBuf>,
    #[serde(default = "yes")]
    pub restores_on_launch: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takes_new_tabs: Option<bool>,
}

fn yes() -> bool {
    true
}

/// A time as Swift writes one: seconds from the first of 2001.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct Moment(f64);

const SWIFTS_BEGINNING: Duration = Duration::from_secs(978_307_200);

impl From<SystemTime> for Moment {
    fn from(time: SystemTime) -> Self {
        let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
        Self(since.as_secs_f64() - SWIFTS_BEGINNING.as_secs_f64())
    }
}

impl From<Moment> for SystemTime {
    fn from(Moment(since): Moment) -> Self {
        let since = Duration::try_from_secs_f64(since + SWIFTS_BEGINNING.as_secs_f64());
        since.ok().and_then(|it| UNIX_EPOCH.checked_add(it)).unwrap_or(UNIX_EPOCH)
    }
}

/// What only the window knows of a pane.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedPane {
    pub directory: Option<PathBuf>,
    pub file: Option<PathBuf>,
    /// Where one was in the file.
    pub place: Option<FilePlace>,
    pub scrollback: Option<String>,
    pub name: Option<String>,
    pub agent: Option<SavedAgent>,
    pub prompts: Option<Value>,
    pub pin: Option<SavedPin>,
    /// An agent proposed what it was opened for.
    pub is_started_by_agent: bool,
}

/// JSON has text, and a path that is none can't be written there.
fn sayable(path: Option<PathBuf>) -> Option<PathBuf> {
    path.filter(|it| Path::to_str(it).is_some())
}

impl SavedPanes {
    fn of(tree: &SplitTree<PaneId>, pane: &impl Fn(PaneId) -> SavedPane) -> Self {
        match tree {
            SplitTree::Leaf(id) => {
                let SavedPane { directory, file, place, scrollback, .. } = pane(*id);
                let (directory, file) = (sayable(directory), sayable(file));
                Self::Pane { directory, file, place, scrollback }
            }
            SplitTree::Split { axis, ratio, first, second } => Self::Split {
                axis: match axis {
                    Axis::Horizontal => "horizontal".into(),
                    Axis::Vertical => "vertical".into(),
                },
                ratio: *ratio,
                first: Box::new(Self::of(first, pane)),
                second: Box::new(Self::of(second, pane)),
            },
        }
    }

    /// The panes as they are read, each to `made`.
    fn open(&self, made: &mut impl FnMut(SavedPane) -> PaneId) -> SplitTree<PaneId> {
        match self {
            Self::Pane { directory, file, place, scrollback } => {
                let (directory, file) = (directory.clone(), file.clone());
                let (place, scrollback) = (*place, scrollback.clone());
                let pane = SavedPane { directory, file, place, scrollback, ..SavedPane::default() };
                SplitTree::Leaf(made(pane))
            }
            Self::Split { axis, ratio, first, second } => {
                let axis = if axis == "vertical" { Axis::Vertical } else { Axis::Horizontal };
                let first = first.open(made);
                SplitTree::split(axis, *ratio, first, second.open(made))
            }
        }
    }

    /// The folder of each, as they are read.
    fn folders<'a>(&'a self, into: &mut Vec<Option<&'a Path>>) {
        match self {
            Self::Pane { directory, .. } => into.push(directory.as_deref()),
            Self::Split { first, second, .. } => {
                first.folders(into);
                second.folders(into);
            }
        }
    }

    fn scrollbacks<'a>(&'a self, into: &mut Vec<&'a str>) {
        match self {
            Self::Pane { scrollback, .. } => into.extend(scrollback.as_deref()),
            Self::Split { first, second, .. } => {
                first.scrollbacks(into);
                second.scrollbacks(into);
            }
        }
    }
}

impl SavedTab {
    /// A tab, but for its island, which is by its place in a list.
    pub fn of(tab: &Tab, pane: &impl Fn(PaneId) -> SavedPane) -> Self {
        let leaves = tab.panes.leaves();
        let place = |of: PaneId| leaves.iter().position(|it| *it == of);
        let names: Vec<_> = leaves.iter().map(|it| pane(*it).name).collect();
        let agents: Vec<_> = leaves.iter().map(|it| pane(*it).agent).collect();
        let prompts: Vec<_> = leaves.iter().map(|it| pane(*it).prompts).collect();
        let pins: Vec<_> = leaves.iter().map(|it| pane(*it).pin).collect();
        let proposed: Vec<_> = leaves.iter().map(|it| pane(*it).is_started_by_agent).collect();
        let split = tab.is_split();
        let only = if split { SavedPane::default() } else { pane(tab.focused) };
        Self {
            working_directory: sayable(tab.directory.clone()),
            file: sayable(only.file),
            place: only.place,
            custom_title: tab.custom_title.clone(),
            color: tab.color.map(|it| it.name().to_lowercase()),
            is_pinned: tab.is_pinned(),
            is_muted: tab.muted.then_some(true),
            scrollback: only.scrollback,
            panes: split.then(|| SavedPanes::of(&tab.panes, pane)),
            focused_pane: place(tab.focused).filter(|_| split),
            zoomed_pane: tab.zoomed.and_then(place),
            pane_names: names.iter().any(Option::is_some).then_some(names),
            pane_agents: agents.iter().any(Option::is_some).then_some(agents),
            pane_prompts: prompts.iter().any(Option::is_some).then_some(prompts),
            kube_context: only.pin,
            pane_kube_contexts: (split && pins.iter().any(Option::is_some)).then_some(pins),
            pane_started_by_agent: proposed.contains(&true).then_some(proposed),
            group: None,
            agent: None,
        }
    }

    /// The tab again, with other panes: `made` is asked for each, as they are
    /// read.
    pub fn open(&self, mut made: impl FnMut(SavedPane) -> PaneId) -> Tab {
        let mut names = self.pane_names.iter().flatten().cloned();
        let mut agents = self.pane_agents().into_iter();
        let mut prompts = self.pane_prompts.iter().flatten().cloned();
        let mut pins = self.pane_kube_contexts.iter().flatten().cloned();
        let mut proposed = self.pane_started_by_agent.iter().flatten().copied();
        let mut made = |pane: SavedPane| {
            let is_started_by_agent = proposed.next().unwrap_or_default();
            let (name, agent) = (names.next().flatten(), agents.next().flatten());
            let prompts = prompts.next().flatten();
            // A file from before panes had their own: the tab's, for every pane.
            let pin = match self.pane_kube_contexts {
                Some(_) => pins.next().flatten(),
                None => self.kube_context.clone(),
            };
            made(SavedPane { name, agent, prompts, pin, is_started_by_agent, ..pane })
        };
        let panes = match &self.panes {
            Some(panes) => panes.open(&mut made),
            None => SplitTree::Leaf(made(SavedPane {
                directory: self.working_directory.clone(),
                file: self.file.clone(),
                place: self.place,
                scrollback: self.scrollback.clone(),
                ..SavedPane::default()
            })),
        };
        let leaves = panes.leaves();
        let at = |place: Option<usize>| place.and_then(|it| leaves.get(it)).copied();
        // What is alone has the keyboard.
        let zoomed = at(self.zoomed_pane).filter(|_| leaves.len() > 1);
        let focused = zoomed.or(at(self.focused_pane)).unwrap_or(leaves[0]);
        Tab {
            pinned: self.is_pinned,
            custom_title: self.custom_title.clone(),
            color: self.color.as_deref().and_then(TabColor::named),
            muted: self.is_muted == Some(true),
            panes,
            zoomed,
            ..Tab::new(focused, self.working_directory.clone())
        }
    }

    /// What each pane resumes. A file from before panes had their own: the
    /// tab's agent, in its first pane alone, its folder's last conversation.
    fn pane_agents(&self) -> Vec<Option<SavedAgent>> {
        match (&self.pane_agents, &self.agent) {
            (Some(agents), _) => agents.clone(),
            (None, Some(agent)) => {
                vec![Some(SavedAgent { agent: agent.clone(), ..SavedAgent::default() })]
            }
            (None, None) => Vec::new(),
        }
    }

    /// Its agents, each with the folder of its pane.
    fn agents_mut(&mut self) -> impl Iterator<Item = (Option<PathBuf>, &mut SavedAgent)> {
        let mut folders = Vec::new();
        match &self.panes {
            Some(panes) => panes.folders(&mut folders),
            None => folders.push(self.working_directory.as_deref()),
        }
        let folders: Vec<_> = folders.into_iter().map(|it| it.map(Path::to_owned)).collect();
        if self.pane_agents.is_none() && self.agent.is_some() {
            self.pane_agents = Some(self.pane_agents());
        }
        let agents = folders.into_iter().zip(self.pane_agents.iter_mut().flatten());
        agents.filter_map(|(folder, agent)| Some((folder, agent.as_mut()?)))
    }

    /// The names of the texts that are its panes'.
    pub fn scrollbacks(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.scrollback.as_deref().into_iter().collect();
        if let Some(panes) = &self.panes {
            panes.scrollbacks(&mut names);
        }
        names
    }
}

impl Session {
    /// A window as it is.
    pub fn of(tabs: &Tabs, pane: impl Fn(PaneId) -> SavedPane) -> Self {
        let shown = tabs.strip().into_iter().filter_map(|it| match it {
            Piece::Group(id, _) => tabs.group(id),
            Piece::Loose(_) => None,
        });
        let groups: Vec<&Group> = shown.chain(tabs.stashed()).collect();
        let place = |id: Option<GroupId>| groups.iter().position(|it| Some(it.id) == id);
        let saved = |tab: &Tab| SavedTab { group: place(tab.group()), ..SavedTab::of(tab, &pane) };
        Self {
            tabs: tabs.iter().map(saved).collect(),
            selected_index: tabs.selected_id().and_then(|it| tabs.index(it)),
            groups: groups.into_iter().map(SavedGroup::of).collect(),
            window: None,
            scrollback_saved_at: None,
            other_windows: Vec::new(),
        }
    }

    /// Its tabs in a window that has none yet. The islands that don't come
    /// back bring none of theirs.
    pub fn open(
        &self,
        tabs: &mut Tabs,
        mut made: impl FnMut(SavedPane) -> PaneId,
        now: SystemTime,
    ) {
        let groups: Vec<Group> = self.groups.iter().map(|it| it.open(now)).collect();
        let ids: Vec<(GroupId, bool)> = groups.iter().map(|it| (it.id, it.restores)).collect();
        let mut selected = None;
        tabs.restore(groups, |tabs| {
            for (index, saved) in self.tabs.iter().enumerate() {
                let group = saved.group.and_then(|it| ids.get(it));
                if group.is_some_and(|(_, restores)| !restores) {
                    continue;
                }
                let tab = saved.open(&mut made);
                // The one before it, when it is in an island that stays away.
                if selected.is_none() || self.selected_index.is_some_and(|it| index <= it) {
                    selected = Some(tab.id);
                }
                let last = tabs.iter().last().map(|it| it.id);
                tabs.insert(tab, last, group.map(|it| it.0));
            }
            if let Some(selected) = selected {
                tabs.select(selected);
            }
        });
    }

    /// The windows, the first first, each without the others.
    pub fn windows(mut self) -> Vec<Self> {
        let others = std::mem::take(&mut self.other_windows);
        let alone = |it| Self { other_windows: Vec::new(), ..it };
        std::iter::once(self).chain(others.into_iter().map(alone)).collect()
    }

    /// The other way: one file for all of them.
    pub fn combining(windows: impl IntoIterator<Item = Self>) -> Self {
        let mut windows = windows.into_iter();
        let first = windows.next().unwrap_or_default();
        Self { other_windows: windows.collect(), ..first }
    }

    /// Whether a window would have a tab of it.
    pub fn opens_any(&self) -> bool {
        self.tabs.iter().any(|it| comes_back(&self.groups, it))
    }

    /// The agents of the tabs that a window would have of it, each with the folder of
    /// its pane.
    pub fn agents_mut(&mut self) -> impl Iterator<Item = (Option<PathBuf>, &mut SavedAgent)> {
        let groups = &self.groups;
        let tabs = self.tabs.iter_mut().filter(|it| comes_back(groups, it));
        tabs.flat_map(SavedTab::agents_mut)
    }

    /// The names of the texts that any window's panes have. A window's own
    /// windows aren't any: they are never opened.
    pub fn scrollbacks(&self) -> Vec<&str> {
        let windows = std::iter::once(self).chain(&self.other_windows);
        windows.flat_map(|it| it.tabs.iter().flat_map(SavedTab::scrollbacks)).collect()
    }
}

fn comes_back(groups: &[SavedGroup], tab: &SavedTab) -> bool {
    let group = tab.group.and_then(|it| groups.get(it));
    group.is_none_or(|it| it.restores_on_launch)
}

impl SavedGroup {
    fn of(group: &Group) -> Self {
        Self {
            name: group.name.clone(),
            color: group.color.name().to_lowercase(),
            is_collapsed: group.is_collapsed(),
            is_stashed: group.is_stashed(),
            bound_folder: sayable(group.folder.clone()),
            restores_on_launch: group.restores,
            takes_new_tabs: group.takes_new_tabs,
        }
    }

    fn open(&self, now: SystemTime) -> Group {
        let color = TabColor::named(&self.color).unwrap_or(TabColor::Blue);
        Group {
            folder: self.bound_folder.clone(),
            restores: self.restores_on_launch,
            takes_new_tabs: self.takes_new_tabs,
            ..Group::new(&self.name, color)
                .restored(self.is_collapsed, self.is_stashed.then_some(now))
        }
    }
}
