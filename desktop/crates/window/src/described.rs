//! The window as a scenario reads it and drives it (issue-tracker#188):
//! [`View`], a tree of what is drawn as text, and a command done by its id or a
//! node pressed by its id, each the way its menu item or a click does it.
//! Never the desktop's input.
//!
//! The ids are the code's: `tab.<n>` (`tab.<n>.close` its ×, `.menu` a
//! right press on it, `.mark` a ⌘-press), `island.<n>`, `pane.<n>` by the numbers
//! the strip and the panes go by while the window lives, `panel.<id>`,
//! `aside.<id>` and `page.<id>` by the panel's (`icon.<id>` its icon in the
//! rail), `menu.<label>` a line of the
//! menu that is open, `answer.<n>` a button of what the window asks, `confirmation.yes`/`.no`
//! those of what it confirms. What a panel
//! says of itself has the ids it gives ([`Panel::nodes`](crate::Panel::nodes)), and so has a
//! file in a pane ([`Item::nodes`](crate::Item::nodes)), under its pane.

use gpui::{Context, Focusable as _, Window};
use overterm_e2e::{Node, View};
use overterm_layout::{GroupId, Mark, PaneId, Piece, TabId};

use crate::commands;
use crate::workspace::{Named, Workspace};

impl Workspace {
    /// The window as it is drawn now, as text.
    pub fn describe(&self, window: &Window, cx: &gpui::App) -> View {
        let title = self.tabs.selected().map_or("Overterm", |it| it.title());
        let mut root = Node::new("window").id("window").text(title);
        // How the chrome is drawn, where the accessibility settings change it.
        if self.theme.high_contrast {
            root = root.state("high contrast");
        }
        if self.theme.shapes {
            root = root.state("status shapes");
        }
        root = root.child(self.strip_node(cx));
        // The rail: every panel's icon, the sidebar's, the pages' and the views'.
        let mut rail = Node::new("rail").id("rail");
        for panel in &self.panels {
            let about = panel.about();
            rail =
                rail.child(Node::new("button").id(&format!("icon.{}", about.id)).text(about.name));
        }
        root = root.child(rail);
        if let Some(panel) = self.shown_panel() {
            let about = panel.about();
            let mut node = Node::new("panel").id(&format!("panel.{}", about.id)).text(about.name);
            // Where the window told it the tab in front is: what it follows.
            if let Some(folder) = self.told.get(about.id).and_then(|it| it.directory.as_ref()) {
                node = node.child(Node::new("folder").text(&folder.to_string_lossy()));
            }
            node.children.extend(panel.nodes(cx));
            root = root.child(focused(node, panel.focus_handle(cx).contains_focused(window, cx)));
        }
        match self.shown_page() {
            Some(page) => {
                let about = page.about();
                let mut node = Node::new("page").id(&format!("page.{}", about.id)).text(about.name);
                for child in page.nodes(cx) {
                    node = node.child(child);
                }
                root =
                    root.child(focused(node, page.focus_handle(cx).contains_focused(window, cx)));
            }
            None => root = root.child(self.panes_node(window, cx)),
        }
        if let Some(aside) = self.shown_aside() {
            let about = aside.about();
            let mut node = Node::new("aside").id(&format!("aside.{}", about.id)).text(about.name);
            node.children.extend(aside.nodes(cx));
            root = root.child(focused(node, aside.focus_handle(cx).contains_focused(window, cx)));
        }
        root.children.extend(self.slot_nodes(cx));
        if let Some(question) = self.question() {
            let mut node = Node::new("question")
                .id("question")
                .text(&format!("{}\n{}", question.title, question.words));
            for (at, answer) in question.answers.iter().enumerate() {
                node = node.child(Node::new("button").id(&format!("answer.{at}")).text(answer));
            }
            root = root.child(node);
        }
        if let Some(describe) = self.over.as_ref().and_then(|it| it.describe.clone()) {
            root = root.child(describe(window, cx));
        }
        if let Some(asks) = self.confirmation(cx) {
            let mut words = vec![asks.title.to_string()];
            words.extend(asks.lines.iter().map(ToString::to_string));
            let mut node = Node::new("question").id("confirmation").text(&words.join("\n"));
            // A yes that a name or a box has to come before isn't pressed from here.
            let mut yes = Node::new("button").id("confirmation.yes").text(&asks.button);
            if asks.typed.is_some() || asks.agreement.is_some() {
                yes = yes.state("disabled");
            }
            let no = asks.refusal.clone().unwrap_or_else(|| "Cancel".into());
            node = node.child(yes).child(Node::new("button").id("confirmation.no").text(&no));
            root = root.child(node);
        }
        if self.has_sheet() {
            let mut sheet = Node::new("sheet").id("sheet");
            sheet.children.extend(self.sheet_nodes(cx));
            root = root.child(sheet);
        }
        if let Some(menu) = self.menu() {
            let mut node = Node::new("menu").id("menu");
            for label in menu.read(cx).labels() {
                // A line between two, and what can't be done, in brackets.
                let (row, disabled) =
                    match label.strip_prefix('(').and_then(|it| it.strip_suffix(')')) {
                        Some(it) => (Node::new("row").id(&format!("menu.{it}")).text(it), true),
                        None if label == "-" => (Node::new("separator"), false),
                        None => (Node::new("row").id(&format!("menu.{label}")).text(&label), false),
                    };
                node = node.child(if disabled { row.state("disabled") } else { row });
            }
            root = root.child(node);
        }
        if let Some(renaming) = &self.renaming {
            let what = match renaming.what {
                Named::Tab(id) => format!("rename.tab.{}", id.number()),
                Named::Group(id) => format!("rename.island.{}", id.number()),
                Named::Pane(id) => format!("rename.pane.{}", id.number()),
            };
            let field = renaming.field.read(cx);
            let node = Node::new("field").id(&what).text(field.text());
            root = root.child(focused(node, field.focus_handle(cx).contains_focused(window, cx)));
        }
        View { roots: vec![root] }
    }

    fn strip_node(&self, cx: &gpui::App) -> Node {
        let mut strip = Node::new("strip").id("strip");
        let drawn = self.tabs.drawn();
        for piece in self.tabs.focused_strip() {
            match piece {
                Piece::Loose(id) => strip = strip.child(self.tab_node(id, &drawn, cx)),
                Piece::Group(id, tabs) => {
                    let Some(group) = self.tabs.group(id) else { continue };
                    let mut island = Node::new("island").id(&island_id(id)).text(&group.name);
                    island = island.state(&group.color.name().to_lowercase());
                    if group.is_collapsed() {
                        island = island.state("collapsed");
                    }
                    for tab in tabs.into_iter().filter(|it| drawn.contains(it)) {
                        island = island.child(self.tab_node(tab, &drawn, cx));
                    }
                    strip = strip.child(island);
                }
            }
        }
        for group in self.tabs.stashed() {
            let node = Node::new("island").id(&island_id(group.id)).text(&group.name);
            strip = strip.child(node.state("stashed"));
        }
        let note = self.front_branch().and_then(|(it, branch)| self.branch_note(it, branch, cx));
        if let Some(note) = note.filter(|it| it.in_strip) {
            strip = strip.child(Node::new("button").id("strip.branchNote").text(&note.says));
        }
        if let Some(notice) = crate::notice(cx) {
            let id = format!("notice.{}", notice.id);
            let mut node = Node::new("button").id(&id).text(&notice.words);
            if notice.dismiss.is_some() {
                node = node.child(Node::new("button").id(&format!("{id}.dismiss")));
            }
            strip = strip.child(node);
        }
        strip
    }

    fn tab_node(&self, id: TabId, drawn: &[TabId], cx: &gpui::App) -> Node {
        let _ = cx;
        let Some(tab) = self.tabs.get(id) else { return Node::new("tab") };
        let mut node = Node::new("tab").id(&tab_id(id)).text(tab.title());
        let states = [
            (self.tabs.selected_id() == Some(id), "selected"),
            (tab.is_pinned(), "pinned"),
            (tab.muted, "muted"),
            (self.tabs.is_marked(id), "marked"),
            (tab.is_split(), "split"),
            (!drawn.contains(&id), "hidden"),
            (tab.activity.mark() == Mark::Waiting, "waiting"),
            (tab.activity.mark() == Mark::Done, "done"),
            (tab.activity.mark() == Mark::Failed, "failed"),
            (tab.activity.is_working(), "working"),
        ];
        for (is, state) in states {
            if is {
                node = node.state(state);
            }
        }
        if let Some(color) = tab.color {
            node = node.state(&color.name().to_lowercase());
        }
        node
    }

    fn panes_node(&self, window: &Window, cx: &gpui::App) -> Node {
        let mut panes = Node::new("panes").id("panes");
        let Some(tab) = self.tabs.selected() else { return panes };
        for id in tab.panes.leaves() {
            let Some(pane) = self.panes.get(&id) else { continue };
            let words = pane.words(pane.name.as_deref(), self.home.as_deref(), cx);
            let text = match &words.folder {
                Some(folder) => format!("{} {folder}", words.name),
                None => words.name.clone(),
            };
            let mut node = Node::new("pane").id(&pane_id(id)).text(&text);
            if tab.focused == id {
                node = node.state("front");
            }
            if tab.zoomed == Some(id) {
                node = node.state("zoomed");
            }
            if !tab.shown().contains(&id) {
                node = node.state("hidden");
            }
            if let Some(item) = pane.item() {
                node = node.state("file");
                node.children.extend(item.nodes(cx));
            }
            panes = panes.child(focused(node, pane.focus.contains_focused(window, cx)));
        }
        panes
    }

    /// Does a command by its id (`tabs.new`, the ids `keybindings.json` names),
    /// as its menu item does: not when there is nothing to do it for.
    pub fn perform_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let command = commands::named(id).ok_or_else(|| format!("{id} isn't the window's"))?;
        command.perform(self, window, cx)
    }

    /// As a click on the node with this id.
    pub fn press_node(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let nothing = || format!("nothing is {id}");
        if let Some(label) = id.strip_prefix("menu.") {
            let menu = self.menu().cloned().ok_or_else(nothing)?;
            if !menu.read(cx).labels().iter().any(|it| it == label) {
                return Err(nothing());
            }
            menu.update(cx, |menu, cx| menu.press(label, window, cx));
            return Ok(());
        }
        if let Some(rest) = id.strip_prefix("notice.") {
            let notice = crate::notice(cx).cloned().ok_or_else(nothing)?;
            let press = match rest.strip_suffix(".dismiss") {
                Some(own) if own == notice.id => notice.dismiss.ok_or_else(nothing)?,
                None if rest == notice.id => notice.press,
                _ => return Err(nothing()),
            };
            // What it does may read the window, which is busy now.
            window.defer(cx, move |window, cx| press(window, cx));
            return Ok(());
        }
        if let Some(answer) = id.strip_prefix("confirmation.") {
            let asks = self.confirmation(cx).ok_or_else(nothing)?;
            let is_held = asks.typed.is_some() || asks.agreement.is_some();
            match answer {
                "no" => self.decide(false, window, cx),
                "yes" if !is_held => self.decide(true, window, cx),
                _ => return Err(nothing()),
            }
            return Ok(());
        }
        if let Some(at) = id.strip_prefix("answer.") {
            let at: usize = at.parse().map_err(|_| nothing())?;
            let count = self.question().map(|it| it.answers.len()).ok_or_else(nothing)?;
            if at >= count {
                return Err(nothing());
            }
            self.answer(Some(at), window, cx);
            return Ok(());
        }
        if let Some(number) = id.strip_prefix("tab.") {
            // Its ×, a right press on it, a ⌘-press on it, or a press.
            let (number, part) = match number.split_once('.') {
                Some((number, part)) => (number, part),
                None => (number, ""),
            };
            let tab = self.tab_numbered(number).ok_or_else(nothing)?;
            match part {
                "close" => self.close_tabs(vec![tab], window, cx),
                "menu" => self.tab_menu(tab, gpui::Point::default(), window, cx),
                "mark" => self.tabs.toggle_mark(tab),
                "" => self.go_to(tab, window, cx),
                _ => return Err(nothing()),
            }
            cx.notify();
            return Ok(());
        }
        if let Some(panel) = id.strip_prefix("icon.") {
            if !self.panels.iter().any(|it| it.about().id == panel) {
                return Err(nothing());
            }
            self.press_icon(panel, window, cx);
            return Ok(());
        }
        if let Some(number) = id.strip_prefix("island.") {
            let group = self.island_numbered(number).ok_or_else(nothing)?;
            // A stashed one is pressed on its shelf: it comes back.
            match self.tabs.group(group).is_some_and(overterm_layout::Group::is_stashed) {
                true => self.unstash(group, window, cx),
                false => self.fold(group, window, cx),
            }
            return Ok(());
        }
        if let Some(number) = id.strip_prefix("pane.") {
            let pane = self.pane_numbered(number).ok_or_else(nothing)?;
            self.go_to_pane(pane, window, cx);
            return Ok(());
        }
        if let Some(done) = self.slot_press(id, window, cx) {
            cx.notify();
            return done;
        }
        if let Some(press) = self.over.as_ref().and_then(|it| it.press.clone())
            && let Some(done) = press(id, window, cx)
        {
            cx.notify();
            return done;
        }
        // What a file in a pane of the tab in front draws: its own to press.
        let items: Vec<_> = self.tabs.selected().map_or_else(Vec::new, |tab| {
            let panes = tab.panes.leaves().into_iter().filter_map(|it| self.panes.get(&it));
            panes.filter_map(|it| it.item().cloned()).collect()
        });
        for item in items {
            if let Some(done) = item.press(id, window, cx) {
                cx.notify();
                return done;
            }
        }
        // What is drawn of a page, a panel or an aside: theirs to press.
        let shown = [self.shown_page(), self.shown_panel(), self.shown_aside()];
        for panel in shown.into_iter().flatten().cloned().collect::<Vec<_>>() {
            if let Some(done) = panel.press(id, window, cx) {
                cx.notify();
                return done;
            }
        }
        Err(nothing())
    }

    fn tab_numbered(&self, number: &str) -> Option<TabId> {
        let number: u64 = number.parse().ok()?;
        self.tabs.iter().map(|it| it.id).find(|it| it.number() == number)
    }

    fn island_numbered(&self, number: &str) -> Option<GroupId> {
        let number: u64 = number.parse().ok()?;
        self.tabs.groups().iter().map(|it| it.id).find(|it| it.number() == number)
    }

    fn pane_numbered(&self, number: &str) -> Option<PaneId> {
        let number: u64 = number.parse().ok()?;
        self.panes.keys().copied().find(|it| it.number() == number)
    }
}

fn focused(node: Node, is: bool) -> Node {
    if is { node.state("focused") } else { node }
}

/// A tab's id in the text.
pub fn tab_id(id: TabId) -> String {
    format!("tab.{}", id.number())
}

/// An island's.
pub fn island_id(id: GroupId) -> String {
    format!("island.{}", id.number())
}

/// A pane's.
pub fn pane_id(id: PaneId) -> String {
    format!("pane.{}", id.number())
}
