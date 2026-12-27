//! What a file's checkout has to run, in a menu: the targets of a Makefile, the scripts
//! of `package.json`, the recipes of a justfile. The one that is chosen is typed at a
//! prompt in its folder. Return is the person's.
//!
//! At the prompt that is in front, where it is certain that there is one with nothing
//! typed and nothing else to hear the line; in a new terminal wherever it isn't.

use std::path::{Path, PathBuf};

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
                    put(workspace, folder.clone(), line.clone(), window, cx);
                });
            });
            entries.push(item.detail(runnable.detail.map(Into::into)).into());
        }
    }
    entries
}

fn put(
    workspace: &Workspace,
    folder: PathBuf,
    line: String,
    window: &Window,
    cx: &mut Context<Workspace>,
) {
    let mut free = workspace.free_terminals(cx);
    let asks: Vec<_> =
        free.iter().map(|(it, its)| (its.clone(), it.read(cx).is_shells())).collect();
    let wanted = folder.clone();
    let looks = cx.background_executor().spawn(async move {
        let wanted = wanted.canonicalize().ok()?;
        let is_there = |its: &Path| its.canonicalize().is_ok_and(|it| it == wanted);
        asks.iter().position(|(its, is_shells)| is_there(its) && is_shells())
    });
    cx.spawn_in(window, async move |this, cx| {
        let found = looks.await.map(|it| free.swap_remove(it));
        here::update(&this, cx, |workspace, window, cx| {
            // A moment has gone by.
            match found.filter(|it| workspace.free_terminals(cx).contains(it)) {
                Some((terminal, _)) => {
                    workspace.go_to_terminal(&terminal, window, cx);
                    terminal.update(cx, |it, cx| it.paste_text(&line, cx));
                }
                None => {
                    type_in(workspace, folder, line, false, window, cx);
                }
            }
        });
    })
    .detach();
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

    /// The shells there are here whose marks say when they wait.
    fn shells() -> Vec<&'static str> {
        let known = ["/bin/zsh", "/usr/bin/zsh", "/bin/bash", "/usr/bin/bash"];
        known.into_iter().filter(|it| Path::new(it).is_file()).collect()
    }

    /// At the prompt that is there, while nothing else could hear it.
    #[gpui::test]
    fn at_the_prompt_in_front_only_where_it_is_the_shells(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        for shell in shells() {
            let mut editing = cx.update(Editing::isolated);
            editing.launch.shell = Some(shell.into());
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("Makefile");
            std::fs::write(&file, "all:\n\ttouch made\n").unwrap();
            std::fs::create_dir(folder.path().join("other")).unwrap();
            let first = First::Terminal(Some(folder.path().to_owned()));
            let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
            let tabs = |cx: &mut TestAppContext| {
                window.update(cx, |it, _, _| it.tabs().iter().count()).unwrap()
            };
            let text = |cx: &mut TestAppContext| {
                let text = |it: &Workspace, cx: &gpui::App| {
                    Some(it.front_terminal()?.read(cx).text().trim_end().to_owned())
                };
                window.update(cx, |it, _, cx| text(it, cx)).unwrap().unwrap_or_default()
            };
            let waits = |cx: &mut TestAppContext| {
                window.update(cx, |it, _, cx| !it.free_terminals(cx).is_empty()).unwrap()
            };
            let types = |line: &str, cx: &mut TestAppContext| {
                let mut inside = VisualTestContext::from_window(window.into(), cx);
                inside.simulate_input(line);
            };
            let runs = |cx: &mut TestAppContext| {
                window.update(cx, |it, window, cx| it.offer_runnables(&file, window, cx)).unwrap();
                until("the menu", cx, |cx| {
                    window.update(cx, |it, _, cx| it.menu_labels(cx)).unwrap().is_some()
                });
                VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("a enter");
            };
            let goes = |tab: usize, cx: &mut TestAppContext| {
                window
                    .update(cx, |it, window, cx| {
                        let id = it.tabs().iter().nth(tab).unwrap().id;
                        it.go_to(id, window, cx);
                    })
                    .unwrap();
            };

            until("a prompt", cx, waits);
            runs(cx);
            until("typed", cx, |cx| text(cx).ends_with("make all"));
            assert_eq!(tabs(cx), 1, "{shell}");
            // There is a line there now: the next goes elsewhere, and this one stays.
            runs(cx);
            until("a second tab", cx, |cx| tabs(cx) == 2 && text(cx).ends_with("make all"));
            goes(0, cx);
            assert_eq!(text(cx).matches("make all").count(), 1, "{shell}");

            // A program that asks.
            let mut inside = VisualTestContext::from_window(window.into(), cx);
            inside.simulate_keystrokes("ctrl-u");
            until("taken back", cx, waits);
            types("echo asks; cat", cx);
            VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("enter");
            // By the shell's and the system's word, not by how the screen ends: a loaded
            // system may refuse the Mac's old bash a group for what it starts, which then
            // runs all the same, and bash says so under its line.
            until("it runs", cx, |cx| {
                let has_it = window.update(cx, |it, _, cx| {
                    let terminal = it.front_terminal().unwrap().read(cx);
                    let runs = terminal.runs_something();
                    runs()
                });
                has_it.unwrap() && !waits(cx) && text(cx).contains("\nasks")
            });
            let given = |cx: &mut TestAppContext| text(cx).matches("make all").count();
            let before = given(cx);
            runs(cx);
            until("a third tab", cx, |cx| tabs(cx) == 3 && text(cx).ends_with("make all"));
            goes(0, cx);
            assert_eq!(given(cx), before, "{shell}: nobody gave it anything");

            // Back at the prompt, and in another folder.
            VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("ctrl-d");
            until("the prompt again", cx, waits);
            types("cd other", cx);
            VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("enter");
            until("it is there", cx, |cx| {
                window
                    .update(cx, |it, _, cx| {
                        it.free_terminals(cx).iter().any(|(_, its)| its.ends_with("other"))
                    })
                    .unwrap()
            });
            runs(cx);
            until("a fourth tab", cx, |cx| tabs(cx) == 4 && text(cx).ends_with("make all"));
            goes(0, cx);
            assert!(!text(cx).ends_with("make all"), "{shell}: {}", text(cx));
            assert!(!folder.path().join("made").exists(), "{shell}");
            window.update(cx, |_, window, _| window.remove_window()).unwrap();
            cx.run_until_parked();
        }
    }

    /// A new shell's own files may ask something, as oh-my-zsh does of its updates: the line
    /// is no answer to that, and comes once there is a prompt.
    #[gpui::test]
    fn what_a_new_shell_asks_first_is_given_nothing(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        for shell in shells() {
            let mut editing = cx.update(Editing::isolated);
            editing.launch.shell = Some(shell.into());
            let home = editing.launch.platform.folders().make(Folder::Home).unwrap();
            let asks = "echo 'update now?'; IFS= read -r -t 2 it; echo \"heard <$it>\"\n";
            for file in [".zshrc", ".profile"] {
                std::fs::write(home.join(file), asks).unwrap();
            }
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("Makefile");
            std::fs::write(&file, "all:\n\ttouch made\n").unwrap();
            let first = First::File(file.clone());
            let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
            cx.run_until_parked();
            window.update(cx, |it, window, cx| it.offer_runnables(&file, window, cx)).unwrap();
            until("the menu", cx, |cx| {
                window.update(cx, |it, _, cx| it.menu_labels(cx)).unwrap().is_some()
            });
            VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("a enter");
            let text = |cx: &mut TestAppContext| {
                let text = |it: &Workspace, cx: &gpui::App| {
                    Some(it.front_terminal()?.read(cx).text().trim_end().to_owned())
                };
                window.update(cx, |it, _, cx| text(it, cx)).unwrap().unwrap_or_default()
            };
            until("it asks", cx, |cx| text(cx).contains("update now?"));
            until("typed", cx, |cx| text(cx).ends_with("make all"));
            let text = text(cx);
            assert!(text.contains("heard <>"), "{shell}: {text}");
            assert_eq!(text.matches("make all").count(), 1, "{shell}: {text}");
            window.update(cx, |_, window, _| window.remove_window()).unwrap();
            cx.run_until_parked();
        }
    }

    /// What a shell without marks runs isn't known here, and a program can print them.
    #[gpui::test]
    fn a_program_that_looks_like_a_prompt_is_given_nothing(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let mut editing = cx.update(Editing::isolated);
        editing.launch.shell = Some("/bin/sh".into());
        let folder = tempfile::tempdir().unwrap();
        let here = folder.path().canonicalize().unwrap();
        let file = here.join("Makefile");
        std::fs::write(&file, "all:\n\ttouch made\n").unwrap();
        let says = format!("\x1b]7;file://{}\x07\x1b]133;A\x07? \x1b]133;B\x07", here.display());
        std::fs::write(here.join("says"), says).unwrap();
        let first = First::Terminal(Some(here.clone()));
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        let front = |cx: &mut TestAppContext| {
            window.update(cx, |it, _, _| it.front_terminal().cloned()).unwrap()
        };
        until("the shell", cx, |cx| {
            front(cx).is_some_and(|it| it.read_with(cx, |it, _| !it.text().trim().is_empty()))
        });
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.simulate_input("cat says -");
        inside.simulate_keystrokes("enter");
        let free =
            |cx: &mut TestAppContext| window.update(cx, |it, _, cx| it.free_terminals(cx)).unwrap();
        until("it says so", cx, |cx| !free(cx).is_empty());
        let (terminal, its) = free(cx).remove(0);
        assert_eq!(its, here);
        assert!(!terminal.read_with(cx, |it, _| it.is_shells())());
        window.update(cx, |it, window, cx| it.offer_runnables(&file, window, cx)).unwrap();
        until("the menu", cx, |cx| {
            window.update(cx, |it, _, cx| it.menu_labels(cx)).unwrap().is_some()
        });
        VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("a enter");
        until("a new one", cx, |cx| {
            front(cx).is_some_and(|it| {
                it != terminal && it.read_with(cx, |it, _| it.text().contains("make all"))
            })
        });
        assert!(!terminal.read_with(cx, |it, _| it.text()).contains("make"));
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
