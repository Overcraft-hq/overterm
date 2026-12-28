//! The detail's Files tab (`f`): a container's folders a folder at a time,
//! listed through `exec` (a read, on a read-only engine too); a file saved to
//! this computer, files and folders copied in (asked first: a write); or
//! what changed since it started. Read only while the tab shows.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, ClickEvent, Context, PathPromptOptions, SharedString, Task, Window, div,
    prelude::*, px, uniform_list,
};
use overterm_docker::exec::Change;
use overterm_docker::files::{self, Entry, Kind};
use overterm_window::{Confirmation, color, push, status, tip};

use crate::page::DockerPage;

/// What the tab has read, and where it is.
#[derive(Default)]
pub struct Files {
    /// Whose folders they are.
    pub of: Option<String>,
    pub folder: String,
    pub entries: Option<Result<Vec<Entry>, String>>,
    pub showing_changes: bool,
    pub changes: Option<Result<Vec<Change>, String>>,
    /// The row chosen, by its place.
    pub chosen: Option<usize>,
    /// A copy or a save on its way: it says so.
    pub busy: Option<String>,
    task: Option<Task<()>>,
    working: Option<Task<()>>,
}

impl DockerPage {
    /// The folder shown read again, or the changes — the opened container's.
    pub fn read_files(&mut self, cx: &mut Context<Self>) {
        let Some(container) = self.opened_container(cx) else { return };
        let Some(engine) = self.hub.read(cx).engine() else {
            self.files.entries = Some(Err("The engine isn't reached.".into()));
            return;
        };
        if self.files.of.as_deref() != Some(container.id.as_str()) {
            self.files = Files { folder: "/".into(), ..Files::default() };
            self.files.of = Some(container.id.clone());
        }
        let (id, folder) = (container.id.clone(), self.files.folder.clone());
        if self.files.showing_changes {
            let read = cx.background_spawn(async move {
                futures::executor::block_on(engine.changes(&id)).map_err(|it| it.message)
            });
            let id = container.id;
            self.files.task = Some(cx.spawn(async move |page, cx| {
                let read = read.await;
                let _ = page.update(cx, |page, cx| {
                    if page.files.of.as_deref() == Some(id.as_str()) {
                        page.files.changes = Some(read);
                        cx.notify();
                    }
                });
            }));
            return;
        }
        let read = cx.background_spawn(async move {
            futures::executor::block_on(engine.list_folder(&id, &folder)).map_err(|it| it.message)
        });
        let (id, folder) = (container.id, self.files.folder.clone());
        self.files.task = Some(cx.spawn(async move |page, cx| {
            let read = read.await;
            let _ = page.update(cx, |page, cx| {
                let files = &mut page.files;
                if files.of.as_deref() == Some(id.as_str()) && files.folder == folder {
                    files.entries = Some(read);
                    files.chosen = None;
                    cx.notify();
                }
            });
        }));
    }

    /// Into a folder (`..` up), and read.
    pub fn go_to_folder(&mut self, folder: String, cx: &mut Context<Self>) {
        self.files.folder = folder;
        self.files.entries = None;
        self.read_files(cx);
        cx.notify();
    }

    pub(crate) fn entry_pressed(
        &mut self,
        at: usize,
        twice: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.files.chosen = Some(at);
        let entry = match &self.files.entries {
            Some(Ok(entries)) => entries.get(at).cloned(),
            _ => None,
        };
        if twice && let Some(entry) = entry {
            let path = files::join(&self.files.folder, &entry.name);
            match entry.kind {
                Kind::Folder => self.go_to_folder(path, cx),
                Kind::File => self.save_file(path, window, cx),
                _ => {}
            }
        }
        cx.notify();
    }

    /// A file of the container's written to this computer, where the person
    /// says.
    pub fn save_file(&mut self, path: String, _: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(engine)) = (self.files.of.clone(), self.hub.read(cx).engine()) else {
            return;
        };
        let name = path.rsplit('/').next().unwrap_or("file").to_owned();
        let downloads = self.hub.read(cx).home().map(|it| it.join("Downloads"));
        let folder = downloads.unwrap_or_else(std::env::temp_dir);
        let asked = cx.prompt_for_new_path(&folder, Some(&name));
        self.files.working = Some(cx.spawn(async move |page, cx| {
            let Ok(Ok(Some(to))) = asked.await else { return };
            let _ = page.update(cx, |it, cx| {
                it.files.busy = Some(format!("Saving {name}…"));
                cx.notify();
            });
            let saved = cx
                .background_spawn(async move {
                    let entry = futures::executor::block_on(engine.read_entry(&id, &path))
                        .map_err(|it| it.message)?;
                    std::fs::write(&to, entry.data).map_err(|it| it.to_string())?;
                    Ok::<PathBuf, String>(to)
                })
                .await;
            let _ = page.update(cx, |it, cx| {
                it.files.busy = None;
                let said = match saved {
                    Ok(to) => format!("Saved to {}.", to.display()),
                    Err(why) => format!("{name} wasn't saved: {why}"),
                };
                it.refuse(said, cx);
            });
        }));
    }

    /// Files and folders of this computer's, picked, copied into the folder
    /// shown — asked first, saying where it goes.
    pub fn copy_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Copy In".into()),
        };
        let asked = cx.prompt_for_paths(options);
        self.files.working = Some(cx.spawn_in(window, async move |page, cx| {
            let Ok(Ok(Some(paths))) = asked.await else { return };
            let planned =
                cx.background_spawn(async move { overterm_docker::copy_in::plan(&paths) }).await;
            let _ = page.update_in(cx, |it, window, cx| match planned {
                Err(why) => it.refuse(why, cx),
                Ok(plan) if plan.items.is_empty() => it.refuse("Nothing there can be copied.", cx),
                Ok(plan) => it.ask_copy_in(plan, window, cx),
            });
        }));
    }

    pub(crate) fn ask_copy_in(
        &mut self,
        plan: overterm_docker::copy_in::Plan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(container) = self.opened_container(cx) else { return };
        let folder = self.files.folder.clone();
        let what = overterm_docker::tar::summary(&plan.tops);
        let mut lines: Vec<SharedString> = vec![
            format!(
                "Into {folder} in “{}”: what is there by the same name is replaced.",
                container.name()
            )
            .into(),
        ];
        if !plan.skipped.is_empty() {
            let left = overterm_docker::tar::summary(&plan.skipped);
            lines.push(
                format!(
                    "{left} stays here: links that point above it, sockets and devices can't go."
                )
                .into(),
            );
        }
        let snapshot = &self.hub.read(cx).snapshot;
        let scope =
            snapshot.endpoint.as_ref().map(|it| it.confirmation_scope(snapshot.runtime).into());
        let asks = Confirmation {
            title: format!("Copy {what} into the container?").into(),
            scope,
            lines,
            button: "Copy".into(),
            ..Confirmation::default()
        };
        let (page, id) = (cx.weak_entity(), container.id);
        let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
            if yes {
                let _ = page.update(cx, |it, cx| {
                    it.send_copy(id.clone(), folder.clone(), plan.clone(), cx)
                });
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    fn send_copy(
        &mut self,
        id: String,
        folder: String,
        plan: overterm_docker::copy_in::Plan,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.hub.read(cx).engine() else { return };
        let what = overterm_docker::tar::summary(&plan.tops);
        self.files.busy = Some(format!("Copying {what}…"));
        let sent = cx.background_spawn(async move {
            let archive = overterm_docker::copy_in::archive(&plan)?;
            futures::executor::block_on(engine.put_archive(&id, &folder, archive))
                .map_err(|it| it.message)
        });
        self.files.working = Some(cx.spawn(async move |page, cx| {
            let sent = sent.await;
            let _ = page.update(cx, |it, cx| {
                it.files.busy = None;
                match sent {
                    Ok(()) => it.refuse(format!("Copied {what}."), cx),
                    Err(why) => it.refuse(format!("{what} wasn't copied: {why}"), cx),
                }
                it.read_files(cx);
            });
        }));
        cx.notify();
    }

    /// The tab as drawn: Folders or Changes, the folder's crumbs, the rows.
    pub fn files_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let showing_changes = self.files.showing_changes;
        let turn = |words: &'static str, changes: bool, cx: &mut Context<Self>| {
            push(words, showing_changes == changes, &theme).h(px(22.0)).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.files.showing_changes = changes;
                    this.read_files(cx);
                    cx.notify();
                },
            ))
        };
        let crumbs = (!showing_changes).then(|| {
            let parts = files::crumbs(&self.files.folder);
            div().flex().flex_1().min_w_0().items_center().gap(px(2.0)).children(
                parts.into_iter().enumerate().map(|(at, (name, path))| {
                    div()
                        .id(("crumb", at))
                        .px(px(4.0))
                        .rounded(px(4.0))
                        .text_color(theme.text2)
                        .hover(move |it| it.bg(theme.row_hovered))
                        .child(if at == 0 { "/".to_owned() } else { format!("{name} /") })
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.go_to_folder(path.clone(), cx);
                        }))
                }),
            )
        });
        let copy_in = (!showing_changes).then(|| {
            push("Copy In…", false, &theme)
                .h(px(22.0))
                .debug_selector(|| "docker.files.copyIn".into())
                .tooltip(tip(
                    "Files or folders of this computer's, into this folder; asked first",
                    &theme,
                ))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.copy_in(window, cx)))
        });
        let tools = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .child(turn("Folders", false, cx))
            .child(turn("Changes", true, cx))
            .children(crumbs)
            .children(self.files.busy.clone().map(|it| div().text_color(theme.text3).child(it)))
            .children(copy_in);
        let note = |words: String, is_bad: bool| {
            let ink = if is_bad { color(status::FAILED) } else { theme.text3 };
            div().p(px(12.0)).text_color(ink).child(words).into_any_element()
        };
        let body = if showing_changes {
            match &self.files.changes {
                None => note("Reading…".into(), false),
                Some(Err(why)) => note(why.clone(), true),
                Some(Ok(changes)) if changes.is_empty() => {
                    note("Nothing changed since it started.".into(), false)
                }
                Some(Ok(changes)) => div()
                    .id("changes")
                    .size_full()
                    .overflow_y_scroll()
                    .p(px(8.0))
                    .children(changes.iter().map(|change| {
                        let ink = match change.kind {
                            1 => color(status::DONE),
                            2 => color(status::FAILED),
                            _ => theme.orange_text,
                        };
                        div()
                            .flex()
                            .gap(px(8.0))
                            .font_family(overterm_fonts::TEXT)
                            .text_size(px(11.5))
                            .child(div().w(px(14.0)).text_color(ink).child(change.mark()))
                            .child(div().text_color(theme.text).child(change.path.clone()))
                    }))
                    .into_any_element(),
            }
        } else {
            match &self.files.entries {
                None => note("Reading…".into(), false),
                Some(Err(why)) => note(why.clone(), true),
                Some(Ok(entries)) if entries.is_empty() => note("An empty folder.".into(), false),
                Some(Ok(entries)) => {
                    let entries = Rc::new(entries.clone());
                    let chosen = self.files.chosen;
                    let page = cx.weak_entity();
                    uniform_list("docker files", entries.len(), move |range, _, _| {
                        range
                            .map(|at| {
                                let entry = &entries[at];
                                let page = page.clone();
                                let size = entry
                                    .size
                                    .map(|it| overterm_docker::bytes::string(it, false))
                                    .unwrap_or_default();
                                let name = match entry.kind {
                                    Kind::Folder => format!("{}/", entry.name),
                                    Kind::Link => format!("{} →", entry.name),
                                    _ => entry.name.clone(),
                                };
                                div()
                                    .id(at)
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .h(px(22.0))
                                    .px(px(12.0))
                                    .when(chosen == Some(at), |it| it.bg(theme.row_selected))
                                    .hover(move |it| it.bg(theme.row_hovered))
                                    .child(div().flex_1().min_w_0().truncate().child(name))
                                    .child(div().flex_none().text_color(theme.text3).child(size))
                                    .on_click(move |event: &ClickEvent, window, cx| {
                                        let twice = event.click_count() >= 2;
                                        let _ = page.update(cx, |it, cx| {
                                            it.entry_pressed(at, twice, window, cx);
                                        });
                                    })
                            })
                            .collect()
                    })
                    .size_full()
                    .into_any_element()
                }
            }
        };
        let up = (!showing_changes && self.files.folder != "/").then(|| {
            div()
                .id("up")
                .px(px(12.0))
                .py(px(4.0))
                .text_color(theme.text2)
                .hover(move |it| it.bg(theme.row_hovered))
                .child("..")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let up = files::parent(&this.files.folder);
                    this.go_to_folder(up, cx);
                }))
        });
        div()
            .id("files tab")
            .debug_selector(|| "docker.files".into())
            .flex()
            .flex_col()
            .size_full()
            .child(tools)
            .children(up)
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }
}
