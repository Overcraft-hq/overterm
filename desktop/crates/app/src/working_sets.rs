//! A checkout's working set (issue-tracker#189; Swift's `WorkingSet`,
//! `TerminalWindowController+WorkingSet`): what the front tab's checkout is worked with —
//! the tab's browser pages, the API environment picked for a collection in it, the database
//! connection the page's keyboard is on, its compose project — remembered from ⌘K in
//! `working-sets.json` (`overterm-saved-layouts`' `working_set`, Swift's file), by the
//! checkout's real path, over the one before; put back from ⌘K once what it puts back is
//! shown: the pages opened beside the tab, the environment picked, the connection chosen on
//! the Databases page, the project on the Docker page. Nothing is started, connected or run.
//!
//! - **Each page says what it shows** through a small hook of its own
//!   (`overterm_browser_column::addresses`, `Apis::picked_within`,
//!   `overterm_database_page::chosen_connection`, the Docker hub's snapshot) and is put back
//!   through one (`overterm_browser_column::open`, `Apis::pick`,
//!   `overterm_database_page::show_connection`, `overterm_docker_page::show_project`).
//! - **Never a repository's file**: the file is in the support folder, readable by its owner
//!   alone; a page's address is kept only to its first path segment.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{App, Entity, Window};
use overterm_browser::url::Url;
use overterm_docker::tools::Scope;
use overterm_palette_view::{Entry, Group};
use overterm_saved_layouts::working_set::{self, Store, WorkingSet};
use overterm_window::{Corner, Question, Workspace};

use crate::editing::Editing;

const NAME: &str = "Working Set";

/// ⌘K's rows: Remember and Restore, for the front tab's checkout.
pub fn rows(editing: &Editing, workspace: &Workspace) -> Vec<Entry> {
    if workspace.tabs().selected_id().is_none() {
        return Vec::new();
    }
    let (remembered, restored) = (editing.clone(), editing.clone());
    let remember = move |window: &mut Window, cx: &mut App| {
        let editing = remembered.clone();
        window.defer(cx, move |window, cx| remember(&editing, window, cx));
    };
    let restore = move |window: &mut Window, cx: &mut App| {
        let editing = restored.clone();
        window.defer(cx, move |window, cx| ask_restore(&editing, window, cx));
    };
    let says = "Its browser pages, API environment, database connection and compose project";
    let mut first = Entry::new(
        Group::Action,
        "workingSet.remember",
        "Remember This Checkout's Working Set",
        remember,
    )
    .subtitle(says);
    first.verb = Some("remember it");
    let mut second = Entry::new(
        Group::Action,
        "workingSet.restore",
        "Restore This Checkout's Working Set…",
        restore,
    )
    .subtitle("Shown first; nothing is started or connected");
    second.verb = Some("restore it");
    vec![first, second]
}

fn file(editing: &Editing) -> PathBuf {
    working_set::file(editing.launch.platform.folders())
}

/// The front tab's checkout: git's word where the window has it, else the folder above the
/// tab's that holds a `.git`, as the API client finds it.
fn checkout_of(editing: &Editing, workspace: &Workspace) -> Option<PathBuf> {
    let tab = workspace.tabs().selected()?;
    if let Some(checkout) = workspace.checkout(tab) {
        return Some(checkout.top.clone());
    }
    let home = editing.launch.platform.folders().path(overterm_platform::Folder::Home);
    let top = overterm_platform::checkout_of(tab.directory.as_deref()?, Some(home));
    // A folder in none is its own answer: no checkout.
    top.join(".git").exists().then_some(top)
}

fn is_on(editing: &Editing, key: &str, cx: &App) -> bool {
    editing.settings.read(cx).is_on(key)
}

fn name_of(checkout: &Path) -> String {
    checkout.file_name().map_or_else(
        || checkout.to_string_lossy().into_owned(),
        |it| it.to_string_lossy().into_owned(),
    )
}

/// What the window shows of `checkout` now, as a working set; empty where it shows nothing.
pub fn working_set_of(
    editing: &Editing,
    workspace: &Entity<Workspace>,
    checkout: &Path,
    cx: &App,
) -> WorkingSet {
    let id = workspace.entity_id();
    let workspace = workspace.read(cx);
    let pages: Vec<Url> = match workspace.tabs().selected_id() {
        Some(tab) if is_on(editing, "browser.enabled", cx) => {
            let addresses = overterm_browser_column::addresses(id, tab, cx);
            addresses.iter().filter_map(|it| Url::parse(it)).collect()
        }
        _ => Vec::new(),
    };
    let saved = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |it| it.as_secs());
    let saved = i64::try_from(saved).unwrap_or(i64::MAX);
    let mut set = WorkingSet::new(checkout.to_string_lossy(), &pages, saved);
    if is_on(editing, "api.enabled", cx) {
        set.api_environment = editing.apis.read(cx).picked_within(checkout);
    }
    if is_on(editing, "database.enabled", cx) {
        let chosen = overterm_database_page::chosen_connection(workspace, cx);
        let connection = chosen.and_then(|it| editing.databases.read(cx).connection(&it));
        if let Some(connection) = connection {
            set.database = Some(connection.id);
            set.database_name = Some(connection.name);
        }
    }
    if is_on(editing, "docker.enabled", cx) {
        let top = checkout.to_string_lossy();
        let docker = editing.docker.read(cx);
        let here =
            docker.snapshot.projects.iter().find(|it| Scope::of_project(it, &top) == Scope::Here);
        set.compose_project = here.map(|it| it.name.clone());
    }
    set
}

fn tell(title: String, words: String, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    workspace.update(cx, |it, cx| {
        let corner = Corner { title: title.into(), words: words.into(), open: None };
        it.show_corner(corner, |_, _, _| (), window, cx);
    });
}

fn remember(editing: &Editing, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    let Some(checkout) = checkout_of(editing, workspace.read(cx)) else {
        let words = "A working set is a checkout's: select a tab in one.";
        return tell("No checkout here".into(), words.into(), window, cx);
    };
    let set = working_set_of(editing, &workspace, &checkout, cx);
    let name = name_of(&checkout);
    if set.is_empty() {
        let words = "Open its pages in the browser, pick its API environment, a database \
                     connection or start its compose project, then remember them.";
        return tell(format!("Nothing to remember in {name}"), words.into(), window, cx);
    }
    let lines = set.lines().join("\n");
    match Store::new(file(editing)).remember(set, &checkout) {
        Ok(()) => tell(format!("Remembered {name}'s working set"), lines, window, cx),
        Err(error) => {
            let words = format!("working-sets.json couldn’t be written: {error}");
            tell(NAME.into(), words, window, cx);
        }
    }
}

/// The question Restore asks: what it puts back, then what it does.
pub fn question(set: &WorkingSet, checkout: &Path) -> Question {
    let mut words = set.lines().join("\n");
    words.push_str(
        "\n\nPages open, the environment is picked, the connection is chosen; nothing is \
         started or connected.",
    );
    Question {
        title: format!("Restore {}'s working set?", name_of(checkout)).into(),
        words: words.into(),
        answers: vec!["Restore".into(), "Cancel".into()],
    }
}

fn ask_restore(editing: &Editing, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    let checkout = checkout_of(editing, workspace.read(cx));
    let set = checkout.as_ref().and_then(|it| Store::new(file(editing)).working_set(it));
    let (Some(checkout), Some(set)) = (checkout, set) else {
        let words = "Remember This Checkout's Working Set keeps its pages, API environment, \
                     database connection and compose project.";
        return tell("No working set for this checkout".into(), words.into(), window, cx);
    };
    let editing = editing.clone();
    workspace.update(cx, |it, cx| {
        it.ask_corner(
            question(&set, &checkout),
            move |_, answer, window, cx| {
                if answer == Some(0) {
                    window.defer(cx, move |window, cx| {
                        restore(&editing, &set, &checkout, window, cx)
                    });
                }
            },
            window,
            cx,
        );
    });
}

fn restore(
    editing: &Editing,
    set: &WorkingSet,
    checkout: &Path,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    if is_on(editing, "browser.enabled", cx) && overterm_browser_column::can_lay_pages() {
        let tab = workspace.read(cx).tabs().selected_id();
        let open: Vec<String> = tab
            .map(|tab| overterm_browser_column::addresses(workspace.entity_id(), tab, cx))
            .unwrap_or_default()
            .iter()
            .filter_map(|it| working_set::kept(&Url::parse(it)?))
            .collect();
        for page in set.pages.iter().filter(|it| !open.contains(it)) {
            overterm_browser_column::open(page.clone(), window, cx);
        }
    }
    if let Some(environment) = set.api_environment.clone()
        && is_on(editing, "api.enabled", cx)
    {
        pick_environment(editing, checkout.to_owned(), environment, cx);
    }
    if is_on(editing, "database.enabled", cx) {
        let connections = editing.databases.read(cx).connections();
        let pairs: Vec<(String, String)> =
            connections.into_iter().map(|it| (it.id, it.name)).collect();
        if let Some(id) = set.database_connection(&pairs) {
            overterm_database_page::show_connection(id, window, cx);
        }
    }
    if let Some(project) = set.compose_project.clone()
        && is_on(editing, "docker.enabled", cx)
    {
        overterm_docker_page::show_project(project, window, cx);
    }
}

/// The environment picked for the first collection in `checkout` that has it, its files
/// read off this thread.
fn pick_environment(editing: &Editing, checkout: PathBuf, environment: String, cx: &mut App) {
    let apis = editing.apis.clone();
    let read = cx.background_executor().spawn(async move {
        let mut collections = overterm_api_page::read_collections(&checkout);
        collections.sort_by(|a, b| a.root.cmp(&b.root));
        collections
            .into_iter()
            .find(|it| it.environments.iter().any(|it| it.name == environment))
            .map(|it| (it.root, environment))
    });
    cx.spawn(async move |cx| {
        let Some((root, environment)) = read.await else { return };
        apis.update(cx, |it, cx| it.pick(&root, Some(environment), cx));
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_says_what_it_puts_back_before_it_does() {
        let pages = [Url::parse("http://localhost:3000/orders/42?token=abc").unwrap()];
        let mut set = WorkingSet::new("/work/shop", &pages, 0);
        set.api_environment = Some("Local".into());
        set.database_name = Some("Shop".into());
        let asked = question(&set, Path::new("/work/shop"));
        assert_eq!(asked.title.as_ref(), "Restore shop's working set?");
        let words = asked.words.to_string();
        assert!(words.starts_with(
            "Browser: http://localhost:3000/orders\nAPI environment: Local\nDatabase: Shop\n\n"
        ));
        assert!(!words.contains("token"));
        assert!(words.ends_with("nothing is started or connected."));
        assert_eq!(asked.answers.len(), 2);
    }
}
