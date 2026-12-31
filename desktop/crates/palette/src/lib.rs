//! ⌘K: one list of everything to go to or to do, laid over the window
//! (docs/rust.md, The command palette). Its rows are the window's
//! (`Workspace::ask_rows`) and what the app adds beside them — settings,
//! themes —; how they are ranked and what a row says is `overterm-palette`'s,
//! which the Swift app's answers hold to.
//!
//! - **It asks as it opens**, before it takes the keyboard: what can be done is
//!   up to what has that. What is still being read comes in as it is read, and
//!   the reading ends with the list.
//! - **What is typed may make rows of its own** (`Typed`): a vault has too many
//!   notes to rank them all at a letter, and one may be made by that name.
//! - **A tab of the field is a group** (`Group::SCOPES`), shown only while it
//!   has a row; ⇥ steps from All to the next.
//! - **What this machine ran** ([`history`]) is ranked as it is typed: Return
//!   runs it again in the terminal in front, ⌥Return only types it.
//! - **Return does the row**, the list gone first so a command is done to what
//!   had the keyboard; ⌥Return its second verb, where it has one. A row with
//!   choices lists them in its place.
//! - **A history row has Forget** at the foot while it is marked: out of
//!   Overterm's history, and out of the list; the shell's own is left alone.

pub mod history;
pub mod rows;
mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui::{App, Context, SharedString, Task, Window};
pub use overterm_palette::rank::Group;
use overterm_palette::rank::Ranked;
use overterm_window::{Row, RowKind, Workspace};

pub use view::Palette;

/// What a row does.
pub type Run = Rc<dyn Fn(&mut Window, &mut App)>;

/// The rows that what is typed makes, few and found at once, and what to wait for where
/// there are more after it: they are asked for again then.
pub type Typed = Rc<dyn Fn(&str, &mut App) -> (Vec<Entry>, Option<Task<()>>)>;

/// What Return does on a row.
#[derive(Clone)]
pub enum Does {
    Run(Run),
    /// Lists these in its place.
    Choose(Vec<Entry>),
}

/// One row of the list.
#[derive(Clone)]
pub struct Entry {
    pub group: Group,
    /// The same for the same thing the next time.
    pub id: String,
    pub title: SharedString,
    /// Where it is, or how it stands.
    pub subtitle: Option<String>,
    /// More it is found by, never shown.
    pub keywords: Option<String>,
    /// The key that does it now, as a person reads one.
    pub key: Option<String>,
    /// What Return does, in the foot's words; "Open" where none is said.
    pub verb: Option<&'static str>,
    pub does: Does,
    /// What ⌥Return does, and its words.
    pub alternate: Option<(&'static str, Run)>,
    /// Marked as gone wrong: a command that failed.
    pub is_failed: bool,
    /// Forget, beside the marked row: a command out of the history.
    pub forget: Option<Forget>,
}

/// What a row's Forget does.
pub type Forget = Rc<dyn Fn(&mut App)>;

impl Entry {
    pub fn new(
        group: Group,
        id: impl Into<String>,
        title: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            group,
            id: id.into(),
            title: title.into(),
            subtitle: None,
            keywords: None,
            key: None,
            verb: None,
            does: Does::Run(Rc::new(run)),
            alternate: None,
            is_failed: false,
            forget: None,
        }
    }

    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into()).filter(|it: &String| !it.is_empty());
        self
    }

    #[must_use]
    pub fn keywords(mut self, keywords: impl Into<String>) -> Self {
        self.keywords = Some(keywords.into()).filter(|it: &String| !it.is_empty());
        self
    }

    /// One of the window's rows, in the group the palette shows it in: a
    /// command or a preset is an action, an agent is in a tab, a task or a
    /// checkout a worktree, a port is Activity's.
    pub fn of_row(row: &Row) -> Self {
        let group = match row.kind {
            RowKind::Command | RowKind::Preset => Group::Action,
            RowKind::Tab | RowKind::Agent => Group::Tab,
            RowKind::Task | RowKind::Checkout => Group::Worktree,
            RowKind::Port => Group::Activity,
            RowKind::Cluster => Group::Kubernetes,
            RowKind::Snippet => Group::Snippet,
        };
        let done = row.clone();
        let mut entry = Self::new(group, row.id.clone(), row.title.clone(), move |window, cx| {
            done.run(window, cx);
        });
        entry.subtitle = row.detail.as_ref().map(ToString::to_string);
        entry.key = row.key.clone();
        entry
    }
}

impl Ranked for Entry {
    fn group(&self) -> Group {
        self.group
    }

    fn title(&self) -> &str {
        &self.title
    }

    fn subtitle(&self) -> Option<&str> {
        self.subtitle.as_deref()
    }

    fn keywords(&self) -> Option<&str> {
        self.keywords.as_deref()
    }
}

/// Whether the palette lies over the window now: the next [`toggle`] takes it away.
pub fn is_open(workspace: &Workspace) -> bool {
    workspace.laid_over().is_some_and(|it| it.clone().downcast::<Palette>().is_ok())
}

/// Lays the list over the window with the window's rows and `extra` beside
/// them, `reading` added as each comes and `typed` asked at every letter, `tip` a line
/// above its keys; again, while it lies there, it goes.
pub fn toggle(
    workspace: &mut Workspace,
    extra: Vec<Entry>,
    reading: Vec<Task<Vec<Entry>>>,
    typed: Option<Typed>,
    tip: Option<String>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let before = workspace.laid_over().and_then(|it| it.clone().downcast::<Palette>().ok());
    if before.is_some() {
        return workspace.end_over(window, cx);
    }
    let rows = workspace.ask_rows(window, cx);
    let mut entries: Vec<Entry> = rows.at_hand.iter().map(Entry::of_row).collect();
    entries.extend(extra);
    // What this machine ran: ranked as it is typed, the front terminal's folder first.
    let typed = match history::History::global(cx) {
        None => typed,
        Some(history) => {
            entries.extend(history::clear_row(&history, cx));
            let front = workspace.front_terminal().and_then(|it| workspace.folder_of(it));
            let folder = front.map(|it| it.to_string_lossy().into_owned());
            let others = typed;
            let both: Typed = Rc::new(move |query, cx| {
                let mut made = history::rows(&history, query, folder.as_deref(), cx);
                let more = others.as_ref().and_then(|others| {
                    let (rows, more) = others(query, cx);
                    made.extend(rows);
                    more
                });
                (made, more)
            });
            Some(both)
        }
    };
    let mut all_reading: Vec<Task<Vec<Entry>>> = rows
        .reading
        .into_iter()
        .map(|task| cx.spawn(async move |_, _| task.await.iter().map(Entry::of_row).collect()))
        .collect();
    all_reading.extend(reading);
    let theme = *workspace.theme();
    let this = cx.weak_entity();
    let rows = view::Rows { entries, reading: all_reading, typed, tip };
    let view = gpui::AppContext::new(cx, |cx| Palette::new(this, theme, rows, window, cx));
    workspace.lay_over(&view, window, cx);
    let pressed = view.downgrade();
    workspace.press_over(move |id, _, cx| pressed.upgrade()?.update(cx, |it, cx| it.press(id, cx)));
    let described = view.downgrade();
    workspace.describe_over(move |window, cx| {
        described.upgrade().map_or_else(
            || overterm_window::Node::new("palette").id("palette"),
            |it| it.read(cx).describe(window, cx),
        )
    });
}
