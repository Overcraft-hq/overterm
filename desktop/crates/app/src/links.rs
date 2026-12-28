//! What an `overterm://` link does here (`overterm_links` reads it). Any page can hold one, so
//! it goes to a tab at once, which changes nothing, or it opens what a person says yes to: New
//! Task's sheet, or a question about a folder. It starts nothing, types nothing, and never
//! waits behind another question: it is refused then.

use std::sync::LazyLock;
use std::time::SystemTime;

use gpui::{App, AppContext as _, Context, Window, WindowHandle};
use overterm_layout::{Opening, TabId};
use overterm_links::Link;
use overterm_platform::Platform;
use overterm_window::commands::NewTask;
use overterm_window::{Question, Workspace, go_to_tab, wanted, windows};

use crate::APP;
use crate::tasks::say_of;

const IGNORED: &str = "A link was ignored";

/// Whether the system's links come to this run. Never to a preview or an isolated one: the
/// person's own Overterm has them.
pub fn come_here(platform: &Platform) -> bool {
    APP == overterm_platform::App::OVERTERM && !platform.is_isolated()
}

/// A tab's number is another tab's in the next run, so a link names the run, too.
static RUN: LazyLock<u128> = LazyLock::new(|| {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.unwrap_or_default().as_millis()
});

fn id_of(tab: TabId) -> String {
    format!("{:x}-{}", *RUN, tab.number())
}

pub fn to_tab(tab: TabId, name: &str) -> String {
    Link::to_tab(&id_of(tab), name)
}

pub fn open(text: &str, cx: &mut App) {
    let link = match Link::read(text) {
        Ok(link) => link,
        Err(problem) => return refuses(problem.to_string(), cx),
    };
    let Some(window) = in_front(cx) else { return };
    let asks = |it: &Workspace| it.has_sheet() || it.question().is_some();
    if window.read(cx).is_ok_and(asks) {
        return refuses("Answer the question on screen first, then open it again.".into(), cx);
    }
    match link {
        Link::Tab { id, name } => match tab(id.as_deref(), name.as_deref(), cx) {
            Ok(tab) => go_to_tab(tab, cx),
            Err(why) => refuses(why, cx),
        },
        Link::Attention => match wanted(cx).0.first().map(|it| it.tab) {
            Some(tab) => go_to_tab(tab, cx),
            None => says("Nothing needs you", "No tab waits for you.".into(), cx),
        },
        Link::NewTask => {
            cx.activate(true);
            let _ = window.update(cx, |_, window, cx| {
                window.activate_window();
                window.dispatch_action(Box::new(NewTask), cx);
            });
        }
        Link::Folder(path) => asks_for(path, window, cx),
        Link::Setting(_) => refuses("This version has no settings page yet.".into(), cx),
        Link::Review { .. } => refuses("This version has no reviews yet.".into(), cx),
    }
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

/// Where the folder really is: one way there could name one place and lead to another.
fn real(path: &str) -> Option<String> {
    let real = std::fs::canonicalize(path).ok().filter(|it| it.is_dir())?;
    let real = real.to_str()?;
    // As Windows says a whole path.
    overterm_links::folder(real.strip_prefix(r"\\?\").unwrap_or(real))
}

fn asks_for(path: String, window: WindowHandle<Workspace>, cx: &mut App) {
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
            cx.activate(true);
            let _ = window.update(cx, |it, window, cx| {
                window.activate_window();
                // Something else is asked since.
                if it.has_sheet() || it.question().is_some() {
                    return;
                }
                let opens = move |it: &mut Workspace,
                                  answer: Option<usize>,
                                  window: &mut Window,
                                  cx: &mut Context<Workspace>| {
                    if answer == Some(0) {
                        let after = it.tabs().selected_id();
                        it.open_terminal(Some(folder.into()), Opening::Folder, after, window, cx);
                    }
                };
                it.ask_corner(question, opens, window, cx);
            });
        });
    })
    .detach();
}

fn refuses(why: String, cx: &mut App) {
    says(IGNORED, why, cx);
}

fn says(title: &'static str, words: String, cx: &mut App) {
    let Some(window) = in_front(cx) else { return };
    let _ = window.update(cx, |it, window, cx| say_of(title, it, words, window, cx));
}

// With shells in the tabs, which on Windows take their time.
#[cfg(all(test, unix))]
mod tests;
