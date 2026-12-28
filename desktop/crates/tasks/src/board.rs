//! The board: a row a worktree, in the column that says what it needs.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, FontWeight, Hsla,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, Render, ScrollHandle,
    Task, Window, div, prelude::*, px,
};
use overterm_layout::TabId;
use overterm_tasks::PullRequestState;
use overterm_tasks::board::{Column, Row};
use overterm_window::{
    About, ChromeTheme, Entry, Front, Icon, MenuItem, Panel, Stands, color, go_to_tab, icon, push,
    status, tip,
};

use crate::known::{Does, Known, Viewer, show_comparison, summary};
use crate::rows;

const WIDE: Pixels = px(240.0);

/// Its key is the one that Swift's overview has, whose tasks these are.
pub static BOARD: About = About {
    id: "tasks",
    name: "Tasks",
    icon: Icon::BRANCH,
    key: Some(("shift-cmd-a", "ctrl-shift-x shift-a")),
    stands: Stands::Over,
    commands: &[],
};

pub struct Board(pub(crate) Entity<List>);

impl Board {
    pub fn new(known: Entity<Known>, cx: &mut App) -> Self {
        Self(cx.new(|cx| {
            cx.observe(&known, |this: &mut List, _, cx| this.settle(cx)).detach();
            List {
                known,
                theme: ChromeTheme::default(),
                focus: cx.focus_handle(),
                scroll: ScrollHandle::new(),
                highlighted: None,
            }
        }))
    }
}

impl Board {
    /// What it shows, for whoever stands beside it.
    pub fn known(&self, cx: &App) -> Entity<Known> {
        self.0.read(cx).known.clone()
    }
}

impl Panel for Board {
    fn about(&self) -> &'static About {
        &BOARD
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        let known = self.0.read(cx).known.clone();
        known.update(cx, |it, cx| it.set_shown(Viewer::Board, shown, cx));
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        let known = self.0.read(cx).known.clone();
        known.update(cx, |it, cx| it.look_at(front, cx));
    }

    fn rows(&self, front: &Front, cx: &mut App) -> Option<Task<Vec<overterm_window::Row>>> {
        let known = self.0.read(cx).known.clone();
        Some(rows::rows(&known, front.directory.clone(), cx))
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }
}

/// By its worktree, and for an archived one by when that was too: another may be there.
type Key = (PathBuf, Option<jiff::Timestamp>);

fn key(row: &Row<'_, TabId>) -> Key {
    let archived = row.task.and_then(|it| it.archived.as_ref());
    (row.worktree.to_owned(), archived.map(|it| it.at))
}

pub(crate) struct List {
    known: Entity<Known>,
    theme: ChromeTheme,
    focus: FocusHandle,
    scroll: ScrollHandle,
    pub(crate) highlighted: Option<Key>,
}

/// What a press on a row does, and what that is called.
fn opens(row: &Row<'_, TabId>) -> &'static str {
    match (row.column, row.tab, row.task.and_then(|it| it.agent)) {
        (Column::Archived, ..) => "Restore",
        (_, Some(_), _) => "Go to Tab",
        (_, None, Some(_)) => "Open Again",
        (_, None, None) => "Open",
    }
}

fn spoken(row: &Row<'_, TabId>) -> String {
    let on = format!("on {}", row.branch);
    let mut all = vec![row.title.to_owned(), row.column.title().to_owned(), on];
    all.extend(row.task.and_then(|it| it.agent).map(|it| it.name().to_owned()));
    all.extend(
        row.pull_request.map(|it| format!("pull request {}, {}", it.number, it.state.name())),
    );
    if row.column != Column::Archived {
        all.push(match row.tabs {
            0 => "no tab open".to_owned(),
            1 => "a tab open".to_owned(),
            many => format!("{many} tabs"),
        });
    }
    all.join(", ")
}

impl List {
    /// The highlighted one may be gone, or none is yet.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let known = self.known.read(cx);
        let rows = known.rows();
        let is_there = |it: &Key| rows.iter().any(|row| key(row) == *it);
        if !self.highlighted.as_ref().is_some_and(is_there) {
            self.highlighted = rows.first().map(key);
        }
        cx.notify();
    }

    fn walk(&mut self, by: isize, cx: &mut Context<Self>) {
        let known = self.known.read(cx);
        let rows = known.rows();
        let at = rows.iter().position(|it| Some(key(it)) == self.highlighted);
        let last = rows.len().saturating_sub(1);
        let to = at.map_or(0, |it| it.saturating_add_signed(by).min(last));
        self.highlighted = rows.get(to).map(key);
        cx.notify();
    }

    fn with<R>(&self, of: &Key, cx: &App, does: impl FnOnce(&Row<'_, TabId>) -> R) -> Option<R> {
        self.known.read(cx).rows().iter().find(|it| key(it) == *of).map(does)
    }

    pub(crate) fn open(&self, of: &Key, window: &mut Window, cx: &mut Context<Self>) {
        let what = self.with(of, cx, |row| match (row.column, row.tab, row.task) {
            (Column::Archived, _, Some(task)) => Err(Does::Restore(Box::new(task.clone()))),
            (_, Some(tab), _) => Ok(*tab),
            _ => Err(Does::Open(row.worktree.to_owned())),
        });
        match what {
            Some(Ok(tab)) => cx.defer(move |cx| go_to_tab(tab, cx)),
            Some(Err(what)) => self.does(what, window, cx),
            None => {}
        }
    }

    fn does(&self, what: Does, window: &mut Window, cx: &mut Context<Self>) {
        self.known.clone().update(cx, |it, cx| it.asks(what, window, cx));
    }

    fn menu(&self, of: &Key, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let list = cx.weak_entity();
        let entries = self.with(of, cx, |row| {
            let key = key(row);
            let opens = {
                let (list, key) = (list.clone(), key.clone());
                MenuItem::new(opens(row), move |window, cx| {
                    let _ = list.update(cx, |it, cx| it.open(&key, window, cx));
                })
            };
            let does = |name: &'static str, what: Does| {
                let list = list.clone();
                MenuItem::new(name, move |window, cx| {
                    let _ = list.update(cx, |it, cx| it.does(what.clone(), window, cx));
                })
            };
            let folder = row.worktree.to_owned();
            let mut entries: Vec<Entry> = vec![opens.into()];
            if let Some(id) = row.task.and_then(|it| it.comparison.clone()) {
                let list = list.clone();
                let compares = MenuItem::new("Compare Agents", move |window, cx| {
                    let _ = list.update(cx, |it, cx| it.compare(id.clone(), window, cx));
                });
                entries.push(compares.into());
            }
            if row.column != Column::Archived {
                entries.push(Entry::Line);
                if row.task.is_some() {
                    entries.push(does("Archive Task…", Does::Archive(folder.clone())).into());
                }
                entries.push(does("Remove Worktree…", Does::Remove(folder)).into());
            }
            if let Some(task) = row.task {
                let forgets = Does::Forget(Box::new(task.clone()));
                entries.extend([Entry::Line, does("Forget Task", forgets).into()]);
            }
            entries
        });
        let (Some(entries), workspace) = (entries, self.known.read(cx).workspace.clone()) else {
            return;
        };
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
    }

    fn compare(&self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.known.read(cx).workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| show_comparison(id, it, window, cx));
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "j" | "down" => self.walk(1, cx),
            "k" | "up" => self.walk(-1, cx),
            "enter" => {
                if let Some(key) = self.highlighted.clone() {
                    self.open(&key, window, cx);
                }
            }
            "escape" => {
                let workspace = self.known.read(cx).workspace.clone();
                window.defer(cx, move |window, cx| {
                    let _ = workspace.update(cx, |it, cx| it.show_panel(BOARD.id, window, cx));
                });
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn tile(&self, row: &Row<'_, TabId>, is_away: bool, cx: &Context<Self>) -> AnyElement {
        let (theme, of) = (&self.theme, key(row));
        let is_highlighted = self.highlighted.as_ref() == Some(&of);
        let small = || div().text_size(px(11.0)).text_color(theme.text2);
        let request = row.pull_request.map(|it| {
            let tone = tone(it.state, theme);
            div().flex_none().text_color(tone).child(format!("#{}", it.number))
        });
        let branch = small()
            .flex()
            .items_center()
            .gap(px(5.0))
            .child(icon(Icon::BRANCH, px(11.0), theme.text3))
            .child(div().min_w_0().text_ellipsis_middle().child(row.branch.to_owned()))
            .children(request);
        let agent = row.task.and_then(|it| it.agent).map(|it| it.name());
        let does = match (row.tab, row.tabs) {
            (Some(_), 0..=1) => None,
            (Some(_), many) => Some(div().child(format!("{many} tabs")).into_any_element()),
            (None, _) => {
                let (name, of) = (opens(row), of.clone());
                let more = match (row.column, row.task.and_then(|it| it.agent)) {
                    (Column::Archived, _) => "Its worktree made again from its branch",
                    (_, Some(_)) => "A tab in its worktree, its agent back in its own conversation",
                    (_, None) => "A tab in its worktree",
                };
                let push = push(name, false, theme).tooltip(tip(more, theme));
                let push = push.debug_selector(|| format!("{name} {}", row.branch));
                // Its press isn't the row's too.
                let push = push.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                let push = push.on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open(&of, window, cx);
                }));
                Some(push.into_any_element())
            }
        };
        let last = small()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().flex_1().min_w_0().truncate().child(agent.unwrap_or_default()))
            .children(does);
        let away = is_away.then(|| {
            let words = "Its folder can’t be reached: its disk may not be connected.";
            small().text_color(theme.orange_text).child(words)
        });
        let edge = match (is_highlighted, row.column) {
            (true, _) => theme.accent,
            (_, Column::NeedsYou) => color(status::SIGNAL).opacity(0.8),
            _ => theme.border,
        };
        let text = row.task.map(|it| it.text.trim()).filter(|it| !it.is_empty());
        let folder = row.worktree.display().to_string();
        let says = text.map_or_else(|| folder.clone(), |it| format!("{it}\n\n{folder}"));
        let (hovered, pressed, asked) = (theme.row_hovered, of.clone(), of);
        let branch_name = row.branch.to_owned();
        div()
            .id(("a task", hash(row.worktree)))
            .debug_selector(move || format!("task {branch_name}"))
            .role(Role::ListItem)
            .aria_label(spoken(row))
            .aria_selected(is_highlighted)
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(5.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(edge)
            .bg(theme.row_selected)
            .hover(move |it| it.bg(hovered))
            .tooltip(tip(says, theme))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(row.title.to_owned()),
            )
            .child(branch)
            .children(away)
            .child(last)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.highlighted = Some(pressed.clone());
                this.open(&pressed, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.highlighted = Some(asked.clone());
                    this.menu(&asked, event.position, window, cx);
                    cx.notify();
                }),
            )
            .into_any_element()
    }
}

pub(crate) fn hash(path: &Path) -> u64 {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish()
}

fn tone(state: PullRequestState, theme: &ChromeTheme) -> Hsla {
    match state {
        PullRequestState::Open => theme.green_text,
        PullRequestState::Draft => theme.text3,
        PullRequestState::Merged => theme.accent_text,
        PullRequestState::Closed => color(status::FAILED),
    }
}

impl Render for List {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let known = self.known.read(cx);
        let rows = known.rows();
        let dim = || div().text_size(px(12.0)).text_color(theme.text2);
        let columns = Column::ALL.into_iter().filter_map(|column| {
            let these: Vec<_> = rows.iter().filter(|it| it.column == column).collect();
            if these.is_empty() {
                return None;
            }
            let needs = column == Column::NeedsYou;
            let tone = if needs { theme.orange_text } else { theme.text };
            let count = div().text_size(px(11.0)).text_color(theme.text2);
            let title = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .child(
                    div().font_weight(FontWeight::SEMIBOLD).text_color(tone).child(column.title()),
                )
                .child(count.child(these.len().to_string()));
            let tiles = these.into_iter().map(|it| self.tile(it, known.is_away(it.worktree), cx));
            let tiles: Vec<_> = tiles.collect();
            Some(
                div()
                    .id(column.title())
                    .debug_selector(|| format!("column {}", column.title()))
                    .role(Role::List)
                    .aria_label(column.title())
                    .flex()
                    .flex_none()
                    .flex_col()
                    .w(WIDE)
                    .gap(px(8.0))
                    .child(title)
                    .children(tiles),
            )
        });
        let columns: Vec<_> = columns.collect();
        let is_empty = columns.is_empty();
        let body = match (&known.read, is_empty) {
            (None, _) => dim().child("Reading the tasks…").into_any_element(),
            (Some(_), true) => div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(div().font_weight(FontWeight::SEMIBOLD).child("No tasks yet"))
                .child(dim().child(
                    "New Task makes a worktree on its own branch with an agent in it; each is a \
                     row here, kept after its tab is closed.",
                ))
                .into_any_element(),
            (Some(_), false) => div()
                .id("the columns")
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0()
                .overflow_scroll()
                .child(div().flex().items_start().gap(px(12.0)).pb(px(12.0)).children(columns))
                .into_any_element(),
        };
        // Its name is over it, on the page that it is a view of.
        let head = (!is_empty).then(|| dim().flex_none().child(summary(&rows)));
        let note = known.read.as_ref().and_then(|it| it.note.clone());
        let note = note.map(|it| dim().flex_none().text_color(theme.orange_text).child(it));
        div()
            .id("the board")
            .debug_selector(|| "the board".into())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(16.0))
            .text_size(px(12.5))
            .text_color(theme.text)
            .children(head)
            .children(note)
            .child(body)
    }
}

/// The two views of a window, which show what is known once.
pub fn panels(
    source: Rc<dyn crate::Source>,
    cx: &mut Context<overterm_window::Workspace>,
) -> (Board, crate::Comparison) {
    let known = Known::new(source, cx);
    (Board::new(known.clone(), cx), crate::Comparison::new(known, cx))
}
