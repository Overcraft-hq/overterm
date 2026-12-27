//! What the window does with its islands: a chip's press, its menu, the keys,
//! and what stands under a chip until it is answered.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gpui::{Context, Div, Entity, FocusHandle, Pixels, Point, Task, Window, prelude::*};
use overterm_field::{Field, FieldColors};
use overterm_layout::{Group, GroupId, Piece, Placement, Tab, TabColor, TabId};
use overterm_platform::checkout_of;

use crate::island;
use crate::keys::{
    self, Broadcast, FocusGroup, GoToGroup, GroupTabs, Nevermind, StashGroup, SwitchGroup,
};
use crate::menu::{Entry, MenuItem};
use crate::strip::Part;
use crate::theme::color;
use crate::workspace::{Named, Workspace};

/// What stands under an island's chip.
pub(crate) enum Under {
    Settings {
        group: GroupId,
        /// The checkout its first tab is in.
        folder: Option<PathBuf>,
        /// What the window called a new island, until its folder is known.
        named: Option<String>,
        /// Of what there is to decide: Tab goes there from the name.
        focus: FocusHandle,
        _finding: Option<Task<()>>,
    },
    /// The island was the whole strip as this tab was opened, so nothing says
    /// whether it is one of its own. It is open already, outside.
    Belongs { group: GroupId, tab: TabId },
}

impl Under {
    pub fn group(&self) -> GroupId {
        match self {
            Self::Settings { group, .. } | Self::Belongs { group, .. } => *group,
        }
    }
}

impl Workspace {
    /// The island you are in.
    pub(crate) fn here(&self) -> Option<GroupId> {
        self.tabs.selected()?.group()
    }

    /// What a command from a tab's menu acts on: the marked ones if it is one
    /// of them, else it alone.
    fn members(&self, id: TabId) -> Vec<TabId> {
        let any = self.tabs.iter().any(|it| self.tabs.is_marked(it.id));
        let marked = if any { self.tabs.chosen() } else { Vec::new() };
        if marked.contains(&id) { marked } else { vec![id] }
    }

    /// Makes an island of them, with its name ready to be typed over and what
    /// else there is to decide under it.
    pub(crate) fn group_tabs(
        &mut self,
        members: &[TabId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first = self.tabs.iter().find(|it| members.contains(&it.id));
        let folder = first.and_then(|it| it.directory.clone());
        let Some(id) = self.tabs.add_to_new_group(members, None, folder.as_deref()) else {
            return;
        };
        self.tabs.clear_marks();
        self.settle(window, cx);
        self.begin_rename(id, window, cx);
        self.open_settings(id, true, cx);
    }

    pub(crate) fn open_settings(&mut self, id: GroupId, is_new: bool, cx: &mut Context<Self>) {
        let Some(group) = self.tabs.group(id) else { return };
        let named = is_new.then(|| group.name.clone());
        let first = self.tabs.in_group(id).next();
        let folder = first.and_then(|it| it.directory.clone());
        let home = self.home.clone();
        let finding = folder.clone().map(|folder| {
            let find = async move { checkout_of(&folder, home.as_deref()) };
            let found = cx.background_executor().spawn(find);
            cx.spawn(async move |this, cx| {
                let found = found.await;
                let _ = this.update(cx, |this, cx| this.found(id, found, cx));
            })
        });
        let focus = cx.focus_handle();
        self.under = Some(Under::Settings { group: id, folder, named, focus, _finding: finding });
        cx.notify();
    }

    /// What is asked under a chip needs one: the strip isn't narrowed to
    /// another island.
    pub(crate) fn show_chip(&mut self, id: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.focused_group().is_some_and(|it| it.id != id) {
            self.tabs.set_focused(None);
            self.settle(window, cx);
        }
    }

    /// Where a new island's tabs are, which it is called after unless somebody
    /// was quicker.
    fn found(&mut self, id: GroupId, checkout: PathBuf, cx: &mut Context<Self>) {
        let Some(Under::Settings { group, folder, named, .. }) = &mut self.under else { return };
        if *group != id {
            return;
        }
        let name = Group::name_for(Some(&checkout));
        *folder = Some(checkout);
        let given = named.take();
        cx.notify();
        let Some(group) = self.tabs.group_mut(id).filter(|it| Some(&it.name) == given.as_ref())
        else {
            return;
        };
        group.name.clone_from(&name);
        if let Some(field) = self.name_of(id).cloned() {
            field.update(cx, |field, cx| {
                if Some(field.text()) == given.as_deref() {
                    field.set_text(&name, cx);
                    field.select_all(cx);
                }
            });
        }
    }

    /// Puts away what stands under a chip; the keyboard, if it was there, goes
    /// back to the tab.
    pub(crate) fn end_under(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.under.take().is_some() {
            self.end_rename(true, window, cx);
            cx.notify();
        }
    }

    /// From the name on a chip to what is under it.
    pub(crate) fn walk_under(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Under::Settings { focus, .. }) = &self.under {
            window.focus(focus, cx);
            window.focus_next(cx);
        }
    }

    /// A folder as a person writes it.
    pub(crate) fn tilde(&self, folder: &Path) -> String {
        let within = self.home.as_deref().and_then(|home| folder.strip_prefix(home).ok());
        match within {
            Some(rest) if rest.as_os_str().is_empty() => "~".into(),
            Some(rest) => Path::new("~").join(rest).display().to_string(),
            None => folder.display().to_string(),
        }
    }

    /// Whether an island takes the tabs opened from it, asked of a tab that
    /// just was.
    pub(crate) fn belongs(&mut self, joins: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Under::Belongs { group, tab }) = self.under else { return };
        self.under = None;
        if let Some(group) = self.tabs.group_mut(group) {
            group.takes_new_tabs = Some(joins);
        }
        if joins {
            self.tabs.add_to_group(&[tab], group);
        }
        self.settle(window, cx);
        self.focus_front(window, cx);
    }

    /// Whatever isn't there any more takes with it what was asked about it.
    pub(crate) fn settle_groups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tabs = &self.tabs;
        let stands = |it: &Under| match it {
            Under::Settings { group, .. } => tabs.group(*group).is_some(),
            Under::Belongs { group, tab } => {
                tabs.group(*group).is_some() && tabs.selected_id() == Some(*tab)
            }
        };
        self.under = self.under.take().filter(stands);
        if let Some(Named::Group(id)) = self.renaming.as_ref().map(|it| it.what)
            && self.tabs.group(id).is_none_or(Group::is_stashed)
        {
            self.end_rename(true, window, cx);
        }
        self.settle_broadcast(window, cx);
    }

    pub(crate) fn fold(&mut self, id: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.tabs.group(id) else { return };
        let collapsed = group.is_collapsed();
        self.tabs.set_collapsed(id, !collapsed);
        self.settle(window, cx);
    }

    /// A tab after the island's last one, in its folder: the one way to say
    /// outright that it belongs there.
    pub(crate) fn new_tab_in(&mut self, id: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.tabs.in_group(id).last() else { return };
        let (after, directory) = (last.id, last.directory.clone());
        self.place_terminal(directory, Placement::Join(id), Some(after), window, cx);
    }

    /// The first tab of the island at this place in the strip, from 1.
    pub(crate) fn go_to_group(
        &mut self,
        number: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut islands = self.tabs.strip().into_iter().filter_map(|it| match it {
            Piece::Group(_, tabs) => tabs.first().copied(),
            Piece::Loose(_) => None,
        });
        let Some(first) = islands.nth(number.saturating_sub(1)) else { return };
        self.go_to(first, window, cx);
    }

    /// Only this island in the strip, or all of them again.
    pub(crate) fn toggle_focus(
        &mut self,
        id: GroupId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_it = self.tabs.focused_group().is_some_and(|it| it.id == id);
        self.tabs.set_focused((!is_it).then_some(id));
        self.settle(window, cx);
    }

    /// Out of the strip, its programs untouched.
    pub(crate) fn stash(&mut self, id: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        let directory = self.directory().map(ToOwned::to_owned);
        self.tabs.stash(id, SystemTime::now());
        // A window shows a tab: with all of them on the shelf, a new one.
        if self.tabs.strip().is_empty() {
            self.place_terminal(directory, Placement::Loose, None, window, cx);
        }
        self.settle(window, cx);
    }

    pub(crate) fn unstash(&mut self, id: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.unstash(id);
        self.set_page(None, window, cx);
        self.settle(window, cx);
    }

    /// An island's name typed on its chip, which may be filled with its
    /// colour.
    pub(crate) fn color_name(&self, id: GroupId, field: &Entity<Field>, cx: &mut Context<Self>) {
        let Some(group) = self.tabs.group(id) else { return };
        let (text, selection) = island::ink(group, self);
        field.update(cx, |it, _| {
            it.colors = FieldColors { text, dim: text.opacity(0.6), selection };
        });
    }

    // Menus.

    pub(crate) fn part_menu(
        &mut self,
        part: Part,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match part {
            Part::Tab(id) => self.tab_menu(id, at, window, cx),
            Part::Group(id) => {
                let entries = self.group_entries(id, cx);
                self.open_menu(entries, at, window, cx);
            }
        }
    }

    /// A tab's lines about islands. With tabs marked they are about all of
    /// them.
    pub(crate) fn grouping(&self, tab: &Tab, cx: &Context<Self>) -> Vec<Entry> {
        let id = tab.id;
        let members = self.members(id);
        let what = match members.len() {
            1 => "Tab".to_owned(),
            count => format!("{count} Tabs"),
        };
        let new = members.clone();
        let line = Self::line(format!("Add {what} to New Group"), cx, move |it, window, cx| {
            it.group_tabs(&new, window, cx);
        });
        let key = keys::words_of_own::<GroupTabs>(cx);
        let mut entries: Vec<Entry> =
            vec![line.key(key.filter(|_| self.tabs.selected_id() == Some(id))).into()];
        let others = self.tabs.groups().iter();
        let others = others.filter(|it| !it.is_stashed() && Some(it.id) != tab.group());
        let others: Vec<Entry> = others
            .map(|group| {
                let (members, id) = (members.clone(), group.id);
                let line = Self::line(group.name.clone(), cx, move |it, window, cx| {
                    it.tabs.add_to_group(&members, id);
                    it.tabs.clear_marks();
                    it.settle(window, cx);
                });
                line.dot(color(group.color.rgb())).into()
            })
            .collect();
        if !others.is_empty() {
            entries.push(MenuItem::open(format!("Add {what} to Group"), others).into());
        }
        if let Some(group) = self.tabs.group_of(id) {
            let line =
                Self::line(format!("Remove from {}", group.name), cx, move |it, window, cx| {
                    it.tabs.remove_from_group(&members);
                    it.settle(window, cx);
                });
            entries.push(line.into());
        }
        entries
    }

    /// A line for each colour, the one it has checked.
    pub(crate) fn colors(
        &self,
        now: Option<TabColor>,
        cx: &Context<Self>,
        pick: impl Fn(&mut Self, TabColor, &mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> Vec<Entry> {
        let line = |one: TabColor| {
            let pick = pick.clone();
            let line = Self::line(one.name(), cx, move |it, window, cx| pick(it, one, window, cx));
            // A mark is told from the colour it is beside by a check in its
            // place.
            let is_it = now == Some(one);
            if is_it { line.checked(true) } else { line.dot(color(one.rgb())) }
        };
        TabColor::ALL.into_iter().map(|it| line(it).into()).collect()
    }

    fn group_entries(&self, id: GroupId, cx: &Context<Self>) -> Vec<Entry> {
        let Some(group) = self.tabs.group(id) else { return Vec::new() };
        let key = |key: Option<String>| key.filter(|_| self.here() == Some(id));
        let rename = Self::line("Rename Group…", cx, move |it, window, cx| {
            it.begin_rename(id, window, cx);
        });
        let settings = Self::line("Group Settings…", cx, move |it, window, cx| {
            it.show_chip(id, window, cx);
            it.open_settings(id, false, cx);
        });
        let colors = self.colors(Some(group.color), cx, move |it, color, window, cx| {
            if let Some(group) = it.tabs.group_mut(id) {
                group.color = color;
            }
            it.settle(window, cx);
        });
        let restores = group.restores;
        let restore = Self::line("Restore on Launch", cx, move |it, window, cx| {
            if let Some(group) = it.tabs.group_mut(id) {
                group.restores = !restores;
            }
            it.settle(window, cx);
        });
        let fold = if group.is_collapsed() { "Expand Group" } else { "Collapse Group" };
        let fold = Self::line(fold, cx, move |it, window, cx| it.fold(id, window, cx));
        let new = Self::line("New Tab in Group", cx, move |it, window, cx| {
            it.new_tab_in(id, window, cx);
        });
        let broadcast = Self::line("Broadcast Input to Group…", cx, move |it, window, cx| {
            it.begin_broadcast(id, window, cx);
        });
        let broadcast = broadcast.key(key(keys::words_of_own::<Broadcast>(cx)));
        let mut entries: Vec<Entry> = vec![
            rename.into(),
            settings.into(),
            MenuItem::open("Color", colors).into(),
            restore.checked(restores).into(),
            Entry::Line,
            fold.into(),
            new.into(),
            broadcast.into(),
        ];
        let idle = self.idle_in(id).len();
        if idle > 0 {
            let line =
                Self::line(format!("Close Idle Tabs ({idle})"), cx, move |it, window, cx| {
                    let idle = it.idle_in(id);
                    it.close_tabs(idle, window, cx);
                });
            entries.push(line.into());
        }
        let is_focused = self.tabs.focused_group().is_some_and(|it| it.id == id);
        let focus = if is_focused { "Leave Focus" } else { "Focus on This Group" };
        let focus = Self::line(focus, cx, move |it, window, cx| it.toggle_focus(id, window, cx));
        let stash = Self::line("Stash Group", cx, move |it, window, cx| it.stash(id, window, cx));
        let ungroup = Self::line("Ungroup", cx, move |it, window, cx| {
            it.tabs.ungroup(id);
            it.settle(window, cx);
        });
        let count = self.tabs.in_group(id).count();
        let close = format!("Close Group ({count} tab{})", if count == 1 { "" } else { "s" });
        let close = Self::line(close, cx, move |it, window, cx| {
            let all = it.tabs.in_group(id).map(|it| it.id).collect();
            it.close_tabs(all, window, cx);
        });
        entries.extend([
            Entry::Line,
            focus.key(key(keys::words_of_own::<FocusGroup>(cx))).into(),
            stash.key(key(keys::words_of_own::<StashGroup>(cx))).into(),
            Entry::Line,
            ungroup.into(),
            close.into(),
        ]);
        entries
    }

    /// Those of an island where nothing works.
    fn idle_in(&self, id: GroupId) -> Vec<TabId> {
        self.tabs.in_group(id).filter(|it| !it.activity.is_working()).map(|it| it.id).collect()
    }

    /// What was stashed, to be had again; the last one first.
    pub(crate) fn shelf(&self, cx: &Context<Self>) -> Vec<Entry> {
        let mut stashed: Vec<&Group> = self.tabs.stashed().collect();
        stashed.sort_by_key(|it| std::cmp::Reverse(it.stashed_at()));
        let now = SystemTime::now();
        let line = |group: &Group| {
            let id = group.id;
            let ago = group.stashed_at().map(|then| Group::stashed_ago(then, now));
            let name = format!("Restore “{}”", group.name);
            let line = Self::line(name, cx, move |it, window, cx| it.unstash(id, window, cx));
            line.dot(color(group.color.rgb())).key(ago).into()
        };
        stashed.into_iter().map(line).collect()
    }

    // The keys.

    pub(crate) fn group_keys(content: Div, cx: &Context<Self>) -> Div {
        content
            .on_action(cx.listener(|this, _: &GroupTabs, window, cx| {
                let chosen = this.tabs.chosen();
                this.group_tabs(&chosen, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchGroup, window, cx| {
                this.toggle_switcher(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusGroup, window, cx| {
                let focused = this.tabs.focused_group().map(|it| it.id);
                if let Some(id) = focused.or_else(|| this.here()) {
                    this.toggle_focus(id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &StashGroup, window, cx| {
                if let Some(id) = this.here() {
                    this.stash(id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Broadcast, window, cx| {
                if let Some(id) = this.here() {
                    this.begin_broadcast(id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, number: &GoToGroup, window, cx| {
                this.go_to_group(number.0, window, cx);
            }))
            .on_action(|_: &Nevermind, _, _| {})
    }

    /// Before whatever has the keyboard: a question under a chip doesn't take
    /// it, so it is Esc's to answer, and gone once something else is typed.
    pub(crate) fn key_first(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.under, Some(Under::Belongs { .. })) {
            return;
        }
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            return self.belongs(false, window, cx);
        }
        self.under = None;
        cx.notify();
    }
}
