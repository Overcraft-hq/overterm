//! A file opened in another program: the last one that the person chose, or one from a
//! list of those that open it. Which there are, and how one is started, is
//! `overterm-platform`'s.

use std::path::Path;

use gpui::{Context, PathPromptOptions, Pixels, Point, Window};
use overterm_field::here;
use overterm_platform::openers::{NotOpened, Offered, Opener, Openers};
use overterm_window::{Corner, Entry, MenuItem, Workspace};

use crate::editing::Editing;

/// Where a person may choose any program there is: a Mac's are files of their own.
const OTHER: bool = cfg!(target_os = "macos");

/// `asks`: which one it is to be, also where one was chosen before.
pub fn open(
    editing: &Editing,
    file: &Path,
    asks: bool,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let (editing, file) = (editing.clone(), file.to_owned());
    let openers = editing.launch.platform.openers().clone();
    let last = editing.kept.opener().filter(|_| !asks).map(|it| it.0);
    // Where it was asked for: the answer is a moment away.
    let at = window.mouse_position();
    let own = editing.launch.platform.app().id;
    let looks = cx.background_executor().spawn({
        let file = file.clone();
        async move {
            if let Some(last) = last.and_then(|id| openers.named(&id)) {
                return Looked::Done(openers.open(&file, &last));
            }
            match openers.asks_itself() {
                true => Looked::Done(openers.ask_the_system(&file)),
                false => Looked::Offers(openers.of(&file, own)),
            }
        }
    });
    cx.spawn_in(window, async move |this, cx| {
        let looked = looks.await;
        here::update(&this, cx, |workspace, window, cx| match looked {
            Looked::Done(Ok(())) => {}
            Looked::Done(Err(error)) => say(&error.to_string(), workspace, window, cx),
            Looked::Offers(offered) => offer(&editing, &file, offered, at, workspace, window, cx),
        });
    })
    .detach();
}

enum Looked {
    Done(Result<(), NotOpened>),
    Offers(Offered),
}

fn say(words: &str, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let corner = Corner { title: "Open With".into(), words: words.to_owned().into(), open: None };
    workspace.show_corner(corner, |_, _, _| (), window, cx);
}

fn offer(
    editing: &Editing,
    file: &Path,
    offered: Offered,
    at: Point<Pixels>,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let last = editing.kept.opener().map(|it| it.0);
    let this = cx.weak_entity();
    let line = |opener: Opener| {
        let is_default = offered.default.as_ref() == Some(&opener.id);
        let name =
            if is_default { format!("{} (default)", opener.name) } else { opener.name.clone() };
        let is_last = last.as_ref() == Some(&opener.id);
        let (editing, file, this) = (editing.clone(), file.to_owned(), this.clone());
        let item = MenuItem::new(name, move |window, cx| {
            let _ = this.update(cx, |_, cx| start(&editing, &file, opener.clone(), window, cx));
        });
        Entry::from(item.checked(is_last))
    };
    let mut entries: Vec<Entry> = offered.all.iter().cloned().map(line).collect();
    if OTHER {
        let (editing, file, this) = (editing.clone(), file.to_owned(), this.clone());
        let other = MenuItem::new("Other…", move |window, cx| {
            let _ = this.update(cx, |_, cx| choose(&editing, &file, window, cx));
        });
        entries.extend((!entries.is_empty()).then_some(Entry::Line));
        entries.push(other.into());
    }
    if entries.is_empty() {
        return say("No program here says that it opens such a file", workspace, window, cx);
    }
    workspace.open_menu(entries, at, window, cx);
}

/// This one, from now on.
fn start(
    editing: &Editing,
    file: &Path,
    opener: Opener,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let kept = editing.kept.clone();
    let is_new = kept.keep_opener(&opener.id, &opener.name);
    let openers: Openers = editing.launch.platform.openers().clone();
    let file = file.to_owned();
    let opens = cx.background_executor().spawn(async move {
        if is_new {
            kept.write();
        }
        openers.open(&file, &opener)
    });
    cx.spawn_in(window, async move |this, cx| {
        if let Err(error) = opens.await {
            here::update(&this, cx, |workspace, window, cx| {
                say(&error.to_string(), workspace, window, cx);
            });
        }
    })
    .detach();
}

/// Any program, from the system's dialog.
fn choose(editing: &Editing, file: &Path, window: &mut Window, cx: &mut Context<Workspace>) {
    let options = PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Open".into()),
    };
    let asks = cx.prompt_for_paths(options);
    let openers = editing.launch.platform.openers().clone();
    let (editing, file) = (editing.clone(), file.to_owned());
    cx.spawn_in(window, async move |this, cx| {
        let Ok(Ok(Some(chosen))) = asks.await else { return };
        let Some(place) = chosen.into_iter().next() else { return };
        let name = place.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let looks = cx.background_executor().spawn(async move { openers.at(&place) });
        let opener = looks.await;
        here::update(&this, cx, |workspace, window, cx| match opener {
            Some(opener) => start(&editing, &file, opener, window, cx),
            None => say(&format!("{name} is no program that opens files"), workspace, window, cx),
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use gpui::{TestAppContext, VisualTestContext, WindowHandle};

    use super::*;
    use crate::host::{First, workspace};

    fn one(id: &str, name: &str) -> Opener {
        let place = format!("/apps/{name}.app").into();
        Opener { id: id.into(), name: name.into(), place }
    }

    fn until(what: &str, cx: &mut TestAppContext, is_so: impl Fn(&mut TestAppContext) -> bool) {
        let begun = Instant::now();
        while !is_so(cx) {
            assert!(begun.elapsed().as_secs() < 20, "{what}");
            cx.run_until_parked();
        }
    }

    fn asks(window: WindowHandle<Workspace>, file: &Path, asks: bool, cx: &mut TestAppContext) {
        window.update(cx, |it, window, cx| it.open_elsewhere(file, asks, window, cx)).unwrap();
    }

    fn corner(window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> Option<String> {
        window.update(cx, |it, _, _| it.corner_words()).unwrap().map(String::from)
    }

    #[gpui::test]
    fn the_one_that_is_chosen_is_the_one_from_then_on(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let editing = cx.update(Editing::isolated);
        let openers = editing.launch.platform.openers().clone();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.rs");
        std::fs::write(&file, "a").unwrap();
        let first = First::File(file.clone());
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        cx.run_until_parked();
        let own = editing.launch.platform.app().id;
        let all = vec![one("zed", "Zed"), one("edit", "Edit"), one(own, "Overterm")];
        openers.install(Offered { all, default: Some("edit".into()) });
        // None was chosen yet: it asks, whatever it was for.
        asks(window, &file, false, cx);
        let menu =
            |cx: &mut TestAppContext| window.update(cx, |it, _, cx| it.menu_labels(cx)).unwrap();
        until("the menu", cx, |cx| menu(cx).is_some());
        let mut expected = vec!["Edit (default)", "Zed"];
        expected.extend(if OTHER { &["-", "Other…"][..] } else { &[] });
        assert_eq!(menu(cx).unwrap(), expected);
        VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("down down enter");
        until("opened", cx, |_| openers.opened().len() == 1);
        assert_eq!(openers.opened()[0], (file.clone(), "zed".to_owned()));
        assert_eq!(window.update(cx, |it, _, cx| it.opener(cx)).unwrap(), Some("Zed".into()));
        // From now on that one, from the text's menu too, and when the app is started again.
        let again = overterm_editor::Command::named("editor.openElsewhere").unwrap();
        VisualTestContext::from_window(window.into(), cx)
            .update(|window, cx| window.dispatch_action(again.action(), cx));
        until("opened again", cx, |_| openers.opened().len() == 2);
        assert_eq!(menu(cx), None);
        let kept = crate::kept::Kept::open(&editing.launch.platform);
        assert_eq!(kept.opener(), Some(("zed".into(), "Zed".into())));
        // It isn't there any more: it asks.
        openers.install(Offered { all: vec![one("edit", "Edit")], default: None });
        asks(window, &file, false, cx);
        until("the menu", cx, |cx| menu(cx).is_some());
        assert_eq!(menu(cx).unwrap()[0], "Edit");
        assert_eq!(corner(window, cx), None);
    }

    #[gpui::test]
    fn where_there_is_none(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let editing = cx.update(Editing::isolated);
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.txt");
        std::fs::write(&file, "a").unwrap();
        let first = First::File(file.clone());
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        cx.run_until_parked();
        asks(window, &file, true, cx);
        // A Mac can be shown any.
        let menu =
            |cx: &mut TestAppContext| window.update(cx, |it, _, cx| it.menu_labels(cx)).unwrap();
        until("it says something", cx, |cx| menu(cx).is_some() || corner(window, cx).is_some());
        assert_eq!(menu(cx).is_some(), OTHER);
    }
}
