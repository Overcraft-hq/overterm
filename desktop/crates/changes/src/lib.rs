//! What changed in the checkout of the tab in front: a view at the right of
//! the window (⌥⌘D), its files and their diffs, staged, taken back, thrown
//! away and committed there.
//!
//! | Module | What |
//! |---|---|
//! | `scope` | Uncommitted or Branch, what Branch compares with, the button's counts, without git |
//! | `card` | one file's diff, its hunks' patches and the lines picked in them |
//! | `read` | git, run on the runner's threads: what is read of a checkout and what is done to it |
//! | `keys` | the sheet `?` shows: the list's keys and the lines' |
//! | `marks` | git's marks on the files' rows, from what was read for the changes |
//! | `rows` | the list as rows of one height |
//! | `pane` | the pane while it is on screen: what it reads, follows, and does |
//! | `view` | the pane drawn, the pointer and the keys |
//!
//! Nothing is read while neither the pane nor the files' panel is on screen
//! (the files' marks are made from the same status, and its counts are on the
//! pane's button), and no git runs on the interface's thread or blocks an
//! executor's: each run is the git runner's.

mod card;
mod keys;
mod marks;
mod pane;
mod read;
mod reasoned;
mod rows;
mod scope;
#[cfg(test)]
mod tests;
mod view;
mod why;
mod why_view;

use gpui::{AnyView, App, AppContext as _, Context, Entity, FocusHandle, SharedString, Window};
use overterm_files::Files;
use overterm_git::conflict::{MergeConflict, Side as ConflictSide};
use overterm_platform::Platform;
use overterm_platform::process::Processes;
use overterm_window::{About, ChromeTheme, Front, Icon, Node, Panel, Stands, Workspace};

pub use card::{Action, Card, Hunk, Picks, Side};

/// So many of the list's files are described, at most.
const FILES_DESCRIBED: usize = 500;
pub use read::{Failure, Read, Reader};
pub use scope::{Badge, Comparison, Scope};

use crate::pane::ChangesPane;

pub static CHANGES: About = About {
    id: "changes",
    name: "Changes",
    icon: Icon::CHANGES,
    key: Some(("alt-cmd-d", "ctrl-shift-x d")),
    stands: Stands::Right,
    commands: &[],
};

/// The pane as a window has it.
#[derive(Clone)]
pub struct Changes(Entity<ChangesPane>);

impl Changes {
    pub fn new(
        platform: &Platform,
        processes: &Processes,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let reader = Reader::new(processes, &platform.environment());
        let (platform, workspace) = (platform.clone(), cx.weak_entity());
        let agents = why::Agents::of(&platform);
        Self(cx.new(|cx| {
            let mut pane = ChangesPane::new(reader, platform, workspace, window, cx);
            pane.agents = Some(agents);
            pane
        }))
    }

    /// Git's marks on `files`' rows from now on, while it is on screen.
    pub fn mark(&self, files: &Files, cx: &mut App) {
        self.0.update(cx, |it, _| it.mark_files(files.clone()));
        let pane = self.0.downgrade();
        files.ask_marks_of(
            move |root, cx| {
                let _ = pane.update(cx, |it, cx| it.files_look(root, cx));
            },
            cx,
        );
    }
}

impl Panel for Changes {
    fn about(&self) -> &'static About {
        &CHANGES
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.look_at(front.directory.clone(), cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }

    fn badge(&self, cx: &App) -> Option<SharedString> {
        self.0.read(cx).badge.and_then(Badge::words).map(Into::into)
    }

    /// The conflicts of an operation that stopped: `changes.conflicts` says the operation and
    /// how many are resolved, with its `.ask`, `.abort` and `.continue` (disabled while any is
    /// left); a row a file still in conflict, `changes.conflict.<path>`, with its `.detail` and
    /// its `.ours`, `.theirs`, `.resolved` and `.open`; a row each resolved one,
    /// `changes.resolved.<path>`. And every file the list has, `changes.file.<path>`, its kind
    /// its state: what is in conflict is there once.
    fn nodes(&self, cx: &App) -> Vec<Node> {
        let pane = self.0.read(cx);
        if pane.shown_scope() != Scope::Uncommitted {
            return Vec::new();
        }
        let Some(Ok(read)) = pane.read.as_ref() else { return Vec::new() };
        let kind = |it: &overterm_git::status::ChangedFile| format!("{:?}", it.kind).to_lowercase();
        let mut files = Node::new("list").id("changes.files");
        for file in read.files.iter().take(FILES_DESCRIBED) {
            let mut row = Node::new("row").id(&format!("changes.file.{}", file.path));
            if let Some(edit) = pane.why.of(&file.path).first() {
                let id = format!("changes.why.{}", file.path);
                row = row.child(Node::new("said").id(&id).text(&edit.reason.text));
            }
            files = files.child(row.text(&file.path).state(&kind(file)));
        }
        let reasons = reason_nodes(pane, cx);
        let Some(progress) = read.conflicts.as_ref() else {
            return reasons.into_iter().chain([files]).collect();
        };
        let words = match progress.operation {
            Some(it) => format!("{} · {}", it.title(), progress.counter()),
            None => format!("Conflicts · {}", progress.counter()),
        };
        let mut node = Node::new("group").id("changes.conflicts").text(&words);
        let button = |id: &str, words: &str| Node::new("button").id(id).text(words);
        if !progress.unresolved.is_empty() {
            node = node.child(button("changes.conflicts.ask", "Ask an Agent"));
        }
        if progress.operation.is_some() {
            let mut go_on = button("changes.conflicts.continue", "Continue");
            if !progress.unresolved.is_empty() {
                go_on = go_on.state("disabled");
            }
            node = node.child(button("changes.conflicts.abort", "Abort")).child(go_on);
        }
        let operation = progress.operation.unwrap_or(overterm_git::state::InProgress::Merge);
        let titles = operation.side_titles(read.branch.as_deref());
        for file in &progress.unresolved {
            let id = format!("changes.conflict.{}", file.path);
            let conflict = MergeConflict::of(file);
            let take =
                |side| MergeConflict::take_title(side, conflict.as_ref(), (&titles.0, &titles.1));
            let detail = Node::new("said").id(&format!("{id}.detail")).text(&progress.detail(file));
            let row = Node::new("row").id(&id).text(&file.path).child(detail);
            node = node.child(
                row.child(button(&format!("{id}.ours"), &take(ConflictSide::Ours)))
                    .child(button(&format!("{id}.theirs"), &take(ConflictSide::Theirs)))
                    .child(button(&format!("{id}.resolved"), "Resolved"))
                    .child(button(&format!("{id}.open"), "Open")),
            );
        }
        for path in progress.resolved() {
            node = node.child(Node::new("row").id(&format!("changes.resolved.{path}")).text(&path));
        }
        reasons.into_iter().chain([node, files]).collect()
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        let pane = self.0.clone();
        if let Some(pressed) = press_reasons(&pane, id, window, cx) {
            return Some(pressed);
        }
        let verb = id.strip_prefix("changes.conflicts.");
        if let Some(verb) = verb.filter(|it| ["ask", "abort", "continue"].contains(it)) {
            let verb = verb.to_owned();
            window.defer(cx, move |window, cx| {
                pane.update(cx, |it, cx| match verb.as_str() {
                    "ask" => it.ask_agent_about_conflicts(window, cx),
                    "abort" => it.abort_operation(window, cx),
                    _ => it.continue_operation(cx),
                });
            });
            return Some(Ok(()));
        }
        let (path, verb) = id.strip_prefix("changes.conflict.")?.rsplit_once('.')?;
        if !["ours", "theirs", "resolved", "open"].contains(&verb) {
            return None;
        }
        let (path, verb) = (path.to_owned(), verb.to_owned());
        window.defer(cx, move |window, cx| {
            pane.update(cx, |it, cx| match verb.as_str() {
                "ours" => it.take_side(&path, ConflictSide::Ours, window, cx),
                "theirs" => it.take_side(&path, ConflictSide::Theirs, window, cx),
                "resolved" => it.mark_resolved(&path, window, cx),
                _ => it.open_file(&path, window, cx),
            });
        });
        Some(Ok(()))
    }
}

/// By Reason's switch, its cards with their Stage and Commit Alone, Commit… and, while the
/// message is written, the message and Draft.
fn reason_nodes(pane: &ChangesPane, cx: &App) -> Vec<Node> {
    let button = |id: &str, words: &str| Node::new("button").id(id).text(words);
    let on = if pane.by_reason { "on" } else { "off" };
    let mut nodes = vec![
        button("changes.byReason", "By Reason").state(on),
        button("changes.keysButton", "Keys"),
    ];
    if pane.shows_keys {
        let mut sheet = Node::new("dialog").id("changes.keys").text("Keys in the changes");
        for (key, says) in keys::KEYS {
            sheet = sheet.child(Node::new("row").id(&format!("changes.keys.{key}")).text(says));
        }
        nodes.push(sheet);
    }
    if !pane.composing {
        nodes.push(button("changes.commit", "Commit…"));
    } else {
        let message = pane.message.read(cx).text().to_owned();
        nodes.push(Node::new("field").id("changes.message").text(&message));
        let mut draft = button("changes.draft", "Draft");
        if !pane.can_draft(cx) {
            draft = draft.state("disabled");
        }
        nodes.push(draft);
    }
    for (at, group) in pane.groups().unwrap_or_default().iter().enumerate() {
        let id = format!("changes.reason.{at}");
        let words = group.reason.as_ref().map_or("No reason found", |it| it.text.as_str());
        let mut card = Node::new("group").id(&id).text(words);
        for item in &group.items {
            card = card.child(
                Node::new("row").id(&format!("{id}.item.{}", item.id())).text(&item.label()),
            );
        }
        card = card.child(button(&format!("{id}.stage"), "Stage"));
        if group.reason.is_some() {
            card = card.child(button(&format!("{id}.commitAlone"), "Commit Alone…"));
        }
        nodes.push(card);
    }
    nodes
}

fn press_reasons(
    pane: &Entity<ChangesPane>,
    id: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<(), String>> {
    let pane = pane.clone();
    let id = id.to_owned();
    let known = ["changes.byReason", "changes.commit", "changes.draft", "changes.keysButton"]
        .contains(&id.as_str());
    let (at, verb) = match id.strip_prefix("changes.reason.").and_then(|it| it.split_once('.')) {
        Some((at, verb)) => (at.parse::<usize>().ok()?, verb.to_owned()),
        None if known => (0, String::new()),
        None => return None,
    };
    if !known && !["stage", "commitAlone"].contains(&verb.as_str()) {
        return None;
    }
    let group = pane.read(cx).groups().and_then(|it| it.get(at)).map(|it| it.id());
    if !known && group.is_none() {
        return Some(Err(format!("no reason {at}")));
    }
    window.defer(cx, move |window, cx| {
        pane.update(cx, |it, cx| match (id.as_str(), verb.as_str()) {
            ("changes.byReason", _) => it.set_by_reason(!it.by_reason, cx),
            ("changes.commit", _) => it.compose(window, cx),
            ("changes.draft", _) => it.draft(cx),
            ("changes.keysButton", _) => it.toggle_keys(cx),
            (_, "stage") => it.stage_reason(&group.unwrap_or_default(), cx),
            _ => it.commit_alone(&group.unwrap_or_default(), window, cx),
        });
    });
    Some(Ok(()))
}
