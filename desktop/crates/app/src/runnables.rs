//! What a file's checkout has to run, in a menu: the targets of a Makefile, the scripts
//! of `package.json`, the recipes of a justfile. The one that is chosen is typed into a
//! new terminal in its folder. Return is the person's.
//!
//! In a new one, and not in one that is there: whatever that one runs would be given the
//! line, an agent or a program that waits for a "yes".

use std::path::Path;

use gpui::{Context, Window};
use overterm_field::here;
use overterm_platform::{Folder, checkout_of};
use overterm_runnables::Found;
use overterm_window::{Corner, Entry, MenuItem, Workspace};

use crate::editing::Editing;
use crate::host::type_in;

pub fn offer(editing: &Editing, file: &Path, window: &mut Window, cx: &mut Context<Workspace>) {
    let home = editing.launch.platform.folders().path(Folder::Home).to_owned();
    // Where it was asked for: the answer is a moment away.
    let (file, at) = (file.to_owned(), window.mouse_position());
    let looks = cx.background_executor().spawn(async move {
        let top = checkout_of(file.parent()?, Some(&home));
        Some(overterm_runnables::of(&file, &top))
    });
    cx.spawn_in(window, async move |this, cx| {
        let found = looks.await.unwrap_or_default();
        here::update(&this, cx, |workspace, window, cx| {
            if found.is_empty() {
                let words = "There is no Makefile, package.json or justfile with something to run, \
                             from this file's folder up to its checkout's";
                let corner = Corner { title: "Run".into(), words: words.into(), open: None };
                workspace.show_corner(corner, |_, _, _| (), window, cx);
                return;
            }
            let entries = entries(found, cx);
            workspace.open_menu(entries, at, window, cx);
        });
    })
    .detach();
}

fn entries(found: Vec<Found>, cx: &Context<Workspace>) -> Vec<Entry> {
    let mut entries = Vec::new();
    for Found { folder, file, runnables } in found {
        entries.extend((!entries.is_empty()).then_some(Entry::Line));
        entries.push(MenuItem::path(file).into());
        for runnable in runnables {
            let (this, folder, line) = (cx.weak_entity(), folder.clone(), runnable.line());
            let item = MenuItem::new(runnable.name, move |window, cx| {
                let _ = this.update(cx, |workspace, cx| {
                    type_in(workspace, folder.clone(), line.clone(), window, cx);
                });
            });
            entries.push(item.detail(runnable.detail.map(Into::into)).into());
        }
    }
    entries
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::{Duration, Instant};

    use gpui::{TestAppContext, VisualTestContext};

    use super::*;
    use crate::host::{First, workspace};

    fn until(what: &str, cx: &mut TestAppContext, is_so: impl Fn(&mut TestAppContext) -> bool) {
        let begun = Instant::now();
        while !is_so(cx) {
            assert!(begun.elapsed().as_secs() < 30, "never: {what}");
            cx.executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// From the text's menu into a real shell, which is given the line and no Return.
    #[gpui::test]
    fn it_is_typed_in_its_folder_and_not_run(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let mut editing = cx.update(Editing::isolated);
        editing.launch.shell = Some("/bin/sh".into());
        let folder = tempfile::tempdir().unwrap();
        let web = folder.path().join("web");
        std::fs::create_dir_all(folder.path().join(".git")).unwrap();
        std::fs::create_dir_all(web.join("src")).unwrap();
        std::fs::write(folder.path().join("Makefile"), "all:\n\ttouch made\n").unwrap();
        let scripts = r#"{"scripts":{"build":"touch built","a\nb":"touch evil"}}"#;
        std::fs::write(web.join("package.json"), scripts).unwrap();
        let file = web.join("src/a.ts");
        std::fs::write(&file, "a").unwrap();
        let first = First::File(file);
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        cx.run_until_parked();
        let runs = overterm_editor::Command::named("editor.run").unwrap();
        VisualTestContext::from_window(window.into(), cx)
            .update(|window, cx| window.dispatch_action(runs.action(), cx));
        let menu =
            |cx: &mut TestAppContext| window.update(cx, |it, _, cx| it.menu_labels(cx)).unwrap();
        until("the menu", cx, |cx| menu(cx).is_some());
        let expected = ["(web/package.json)", "build", "-", "(Makefile)", "all"];
        assert_eq!(menu(cx).unwrap(), expected);
        VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("b enter");
        let text = |cx: &mut TestAppContext| {
            window
                .update(cx, |it, _, cx| {
                    let terminal = it.front_terminal()?;
                    Some(terminal.read(cx).text())
                })
                .unwrap()
                .unwrap_or_default()
        };
        until("typed", cx, |cx| text(cx).contains("npm run build"));
        assert!(text(cx).trim_end().ends_with("npm run build"), "{}", text(cx));
        // The line goes, and the shell says where it is.
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.simulate_keystrokes("ctrl-u");
        inside.simulate_input("pwd > ../here; echo do''ne");
        inside.simulate_keystrokes("enter");
        until("the shell answers", cx, |cx| text(cx).contains("done"));
        let here = std::fs::read_to_string(folder.path().join("here")).unwrap();
        let here = Path::new(here.trim()).canonicalize().unwrap();
        assert_eq!(here, web.canonicalize().unwrap());
        assert!(!web.join("built").exists());
    }

    #[gpui::test]
    fn where_there_is_nothing(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let editing = cx.update(Editing::isolated);
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.txt");
        std::fs::write(&file, "a").unwrap();
        let first = First::File(file.clone());
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        cx.run_until_parked();
        window.update(cx, |it, window, cx| it.offer_runnables(&file, window, cx)).unwrap();
        until("said", cx, |cx| window.update(cx, |it, _, _| it.corner_words()).unwrap().is_some());
        assert_eq!(window.update(cx, |it, _, cx| it.menu_labels(cx)).unwrap(), None);
    }
}
