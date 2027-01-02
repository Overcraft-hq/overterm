//! What an `overterm://` link does here; [`overterm_incoming`] says what it asks for. Any page
//! can hold one, so it goes to a tab or to Settings at once, which changes nothing, or it opens
//! what a person says yes to: New Task's sheet, or a question about a folder or a review. It
//! starts nothing, types nothing, and never waits behind another question: it is refused then.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

use gpui::{App, AppContext as _, Context, Window, WindowHandle};
use overterm_git::program::{Git, answer};
use overterm_git::remote::RemoteUrl;
use overterm_git::review::Source;
use overterm_incoming::{Asked, Link, is_showable};
use overterm_layout::{Opening, TabId};
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{Folder, Platform, checkout_of};
use overterm_review::Review;
use overterm_settings::schema::{Section, spec};
use overterm_settings_page::{SETTINGS, SettingsPage};
use overterm_window::commands::NewTask;
use overterm_window::{Question, Workspace, go_to_tab, wanted, windows};

use crate::APP;
use crate::editing::Editing;
use crate::tasks::say_of;

const IGNORED: &str = "A link was ignored";
const BUSY: &str = "Answer the question on screen first, then open it again.";
/// For what a checkout's own files say.
const READS: Duration = Duration::from_secs(5);

/// Whether the system's links come to this run: never to an isolated one, and so far only a
/// Mac's bundle claims any. Those of the app's own scheme, a preview's never the ones of the
/// app that people have.
pub fn come_here(platform: &Platform) -> bool {
    cfg!(target_os = "macos") && !platform.is_isolated()
}

/// The one of what the system brings at once that is done: a page can ask for many.
pub fn first(all: Vec<String>) -> Option<String> {
    all.into_iter().find(|it| overterm_incoming::is_one(it))
}

/// A tab's number is another tab's in the next run, so a link names the run, too.
static RUN: LazyLock<u64> = LazyLock::new(|| {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    u64::try_from(since.unwrap_or_default().as_millis()).unwrap_or_default()
});

/// As a link has a tab's id, a UUID: the run in its first half, the tab in its second.
fn id(run: u64, tab: u64) -> String {
    let (run, tab) = (format!("{run:016X}"), format!("{tab:016X}"));
    format!("{}-{}-{}-{}-{}", &run[..8], &run[8..12], &run[12..], &tab[..4], &tab[4..])
}

fn id_of(tab: TabId) -> String {
    id(*RUN, tab.number())
}

pub fn to_tab(tab: TabId, name: &str) -> String {
    overterm_incoming::to_tab(APP.scheme(), &id_of(tab), name)
}

pub fn open(text: &str, editing: &Editing, cx: &mut App) {
    let link = match overterm_incoming::read(text) {
        Ok(link) => link,
        Err(problem) => return refuses(problem.text(), cx),
    };
    let Some(window) = in_front(cx) else { return };
    if window.read(cx).is_ok_and(asks) {
        return refuses(BUSY.into(), cx);
    }
    match link {
        Asked::For(Link::Tab { id, name }) => match tab(id.as_deref(), name.as_deref(), cx) {
            Ok(tab) => go_to_tab(tab, cx),
            Err(why) => refuses(why, cx),
        },
        Asked::Attention => match wanted(cx).0.first().map(|it| it.tab) {
            Some(tab) => go_to_tab(tab, cx),
            None => says("Nothing needs you", "No tab waits for you.".into(), cx),
        },
        Asked::NewTask => {
            cx.activate(true);
            let _ = window.update(cx, |_, window, cx| {
                window.activate_window();
                window.dispatch_action(Box::new(NewTask), cx);
            });
        }
        Asked::For(Link::Folder(path)) => asks_for_folder(path, cx),
        Asked::For(Link::Setting(name)) => shows_setting(name.as_deref(), window, cx),
        Asked::For(Link::Review { repository, number }) => {
            asks_for_review(&repository, number, editing, cx);
        }
    }
}

/// As far as the system lets it.
pub fn comes_to_the_front(cx: &mut App) {
    let Some(window) = in_front(cx) else { return };
    cx.activate(true);
    let _ = window.update(cx, |_, window, _| window.activate_window());
}

/// A file that another start of the app was given, by its whole path.
pub fn opens_file(file: &Path, cx: &mut App) {
    let Some(window) = in_front(cx) else { return };
    if window.read(cx).is_ok_and(asks) {
        return says("A file wasn’t opened", BUSY.into(), cx);
    }
    let _ = window.update(cx, |it, window, cx| {
        it.open_file(file, window, cx);
    });
}

fn asks(it: &Workspace) -> bool {
    it.has_sheet() || it.question().is_some()
}

fn in_front(cx: &App) -> Option<WindowHandle<Workspace>> {
    let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
    front.or_else(|| windows(cx).into_iter().next())
}

/// The one of this id, else the only one that is open under this name.
fn tab(id: Option<&str>, name: Option<&str>, cx: &App) -> Result<TabId, String> {
    let all: Vec<(TabId, String)> = windows(cx)
        .into_iter()
        .filter_map(|it| it.read(cx).ok())
        .flat_map(|it| it.tabs().iter().map(|it| (it.id, it.title().to_lowercase())))
        .collect();
    if let Some((tab, _)) = all.iter().find(|it| id == Some(id_of(it.0).as_str())) {
        return Ok(*tab);
    }
    let name = name.map(str::to_lowercase);
    let named: Vec<TabId> =
        all.into_iter().filter(|it| Some(&it.1) == name.as_ref()).map(|it| it.0).collect();
    match named[..] {
        [tab] => Ok(tab),
        [] => Err("The tab it names isn’t open.".into()),
        _ => Err(format!("{} open tabs have the name it gives.", named.len())),
    }
}

/// The page as it was, or at a section, or at one setting found there.
fn shows_setting(name: Option<&str>, window: WindowHandle<Workspace>, cx: &mut App) {
    let at = match name {
        None => None,
        Some(name) => {
            let section = Section::ALL.into_iter().find(|it| it.id() == name);
            let found = spec(name).map(|it| (it.section, it.title));
            let Some(at) = found.or_else(|| section.map(|it| (it, ""))) else {
                return refuses("This version has no setting of that name.".into(), cx);
            };
            Some(at)
        }
    };
    cx.activate(true);
    let _ = window.update(cx, |it, window, cx| {
        window.activate_window();
        let view = it.show_page(SETTINGS.id, window, cx);
        let Some(page) = view.and_then(|it| it.downcast::<SettingsPage>().ok()) else { return };
        if let Some((section, title)) = at {
            page.update(cx, |it, cx| {
                it.go(section, cx);
                it.search(title, cx);
            });
        }
    });
}

/// Where the folder really is: one way there could name one place and lead to another.
fn real(path: &str) -> Option<String> {
    let real = std::fs::canonicalize(path).ok().filter(|it| it.is_dir())?;
    let real = real.to_str()?;
    // As Windows says a whole path.
    overterm_incoming::folder(real.strip_prefix(r"\\?\").unwrap_or(real))
}

fn asks_for_folder(path: String, cx: &mut App) {
    let looks = cx.background_spawn(async move { real(&path) });
    cx.spawn(async move |cx| {
        let real = looks.await;
        cx.update(|cx| {
            let Some(folder) = real else {
                return refuses("The folder it names isn’t on this computer.".into(), cx);
            };
            let question = Question {
                title: "Open this folder in a new tab?".into(),
                words: format!(
                    "{folder}\nA link asks for it. A shell starts there; nothing is run in it. \
                     Open only a folder you know."
                )
                .into(),
                answers: vec!["Open Folder".into(), "Cancel".into()],
            };
            asks_first(question, cx, move |it, window, cx| {
                let after = it.tabs().selected_id();
                it.open_terminal(Some(folder.into()), Opening::Folder, after, window, cx);
            });
        });
    })
    .detach();
}

/// Only of a repository that a tab is in: which it is, that checkout's remotes say.
fn asks_for_review(repository: &str, number: i64, editing: &Editing, cx: &mut App) {
    let Some(wanted) = RemoteUrl::parse(&format!("https://github.com/{repository}")) else {
        return refuses("The repository it names can’t be read.".into(), cx);
    };
    let launch = &editing.launch;
    let Some(git) = Git::new(&launch.processes, &launch.platform.environment()) else {
        return refuses("A review needs git, and it isn’t on this computer.".into(), cx);
    };
    let home = launch.platform.folders().path(Folder::Home).to_owned();
    let folders: Vec<PathBuf> = windows(cx)
        .into_iter()
        .filter_map(|it| it.read(cx).ok())
        .flat_map(|it| it.tabs().iter().filter_map(|it| it.directory.clone()))
        .collect();
    let (processes, named) = (launch.processes.clone(), wanted.to_string());
    let looks = cx.background_spawn(async move {
        let mut roots: Vec<PathBuf> = Vec::new();
        for folder in folders {
            let root = checkout_of(&folder, Some(&home));
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
        roots.into_iter().find(|it| is_of(it, &wanted, &git, &processes))
    });
    cx.spawn(async move |cx| {
        let root = looks.await;
        cx.update(|cx| {
            let shown = root.as_ref().and_then(|it| it.to_str()).filter(|it| is_showable(it));
            let (Some(root), Some(shown)) = (root.clone(), shown) else {
                let why = "No open tab is in the repository it names. Open its checkout first.";
                return refuses(why.into(), cx);
            };
            let question = Question {
                title: format!("Open a review of pull request #{number}?").into(),
                words: format!(
                    "{named}\n{shown}\nA link asks for it. gh reads the pull request; nothing is \
                     checked out or changed."
                )
                .into(),
                answers: vec!["Open Review".into(), "Cancel".into()],
            };
            asks_first(question, cx, move |it, window, cx| {
                if let Some(review) = Review::of(it) {
                    review.open(root, Source::PullRequest(number), window, cx);
                }
            });
        });
    })
    .detach();
}

/// Whether gh would take `root`'s pull requests from `wanted`. Nothing but git's own
/// settings is read.
fn is_of(root: &Path, wanted: &RemoteUrl, git: &Git, processes: &Processes) -> bool {
    const REMOTES: [&str; 3] = ["config", "--get-regexp", r"^remote\."];
    let run = git.read(root, &REMOTES).timeout(Some(READS));
    let said = answer(&REMOTES, processes.run(run, &Cancel::new()));
    said.is_ok_and(|it| overterm_incoming::reviewed(&it.text).as_ref() == Some(wanted))
}

/// `does` it once the person has pressed the first answer, in the window that is in front by
/// now. What another asked since stays: this one isn't laid over it.
fn asks_first(
    question: Question,
    cx: &mut App,
    does: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) {
    let Some(window) = in_front(cx) else { return };
    if window.read(cx).is_ok_and(asks) {
        return refuses(BUSY.into(), cx);
    }
    cx.activate(true);
    let _ = window.update(cx, |it, window, cx| {
        window.activate_window();
        let answered = move |it: &mut Workspace,
                             answer: Option<usize>,
                             window: &mut Window,
                             cx: &mut Context<Workspace>| {
            if answer == Some(0) {
                does(it, window, cx);
            }
        };
        it.ask_corner(question, answered, window, cx);
    });
}

fn refuses(why: String, cx: &mut App) {
    says(IGNORED, why, cx);
}

fn says(title: &'static str, words: String, cx: &mut App) {
    let Some(window) = in_front(cx) else { return };
    let _ = window.update(cx, |it, window, cx| say_of(title, it, words, window, cx));
}

#[cfg(test)]
mod tests;
