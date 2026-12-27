//! A row dragged. On a folder's row, or on the header, it moves there or is copied; on
//! a terminal its path is typed; and past the window's edge it is the system's, for
//! another program, on a Mac and in Wayland.
//!
//! It is dragged as what another program drops here, which the terminals take already.

use std::path::{Path, PathBuf};

use gpui::{
    AsyncWindowContext, Context, CursorStyle, Div, DragMoveEvent, ExternalDragPayload,
    ExternalPaths, FileDragPaths, Modifiers, Pixels, Point, PromptLevel, Render, SharedString,
    Stateful, Task, WeakEntity, Window, div, prelude::*, px,
};
use overterm_field::here;
use overterm_window::{ChromeTheme, Icon, OpenFile, icon};

use crate::disk::{self, NotPut, name_of};
use crate::panel::FilesPanel;
use crate::tree::Row;

/// Whether what is let go with these keys held is copied, as in the system's own lists.
fn copies(held: Modifiers) -> bool {
    if cfg!(target_os = "macos") { held.alt } else { held.control }
}

/// What goes with the pointer.
struct Dragged {
    name: SharedString,
    kind: Icon,
    theme: ChromeTheme,
    /// Where on its row it was taken.
    taken: Point<Pixels>,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let chip = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .h(px(24.0))
            .max_w(px(260.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.menu)
            .text_size(px(12.0))
            .text_color(theme.text)
            .child(div().flex_none().child(icon(self.kind, px(14.0), theme.text2)))
            .child(div().min_w_0().text_ellipsis_middle().child(self.name.clone()));
        div().pl(self.taken.x + px(10.0)).pt(self.taken.y + px(6.0)).child(chip)
    }
}

impl FilesPanel {
    /// Has a row's line go with the pointer.
    pub fn can_be_dragged(
        &self,
        line: Stateful<Div>,
        row: &Row,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (path, is_folder, theme) = (row.path(), row.entry().is_folder, self.theme);
        let name = SharedString::from(row.entry().name.clone());
        let (began, left) = (cx.weak_entity(), cx.weak_entity());
        line.on_drag(
            ExternalPaths([path].into_iter().collect()),
            move |paths: &ExternalPaths, taken, _, cx| {
                let _ = began.update(cx, |it, _| it.dragged = paths.paths().first().cloned());
                let kind = if is_folder { Icon::FOLDER } else { Icon::FILE };
                let name = name.clone();
                cx.new(|_| Dragged { name, kind, theme, taken })
            },
        )
        .external_drag_payload(move |paths: &ExternalPaths, _, cx| {
            // Which keys are held isn't told from here on, though it may come back.
            let _ = left.update(cx, |it, _| it.dragged = None);
            let files = paths.paths().iter().map(|it| (it.clone(), is_folder));
            Some(ExternalDragPayload::Files(FileDragPaths::new(files)))
        })
    }

    /// Has an element take what is dropped on it, into this folder.
    pub fn takes_drops<E: InteractiveElement>(
        &self,
        element: E,
        folder: PathBuf,
        cx: &Context<Self>,
    ) -> E {
        element.on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
            let is_ours = this.dragged.take().is_some_and(|it| *paths.paths() == [it]);
            let copies = is_ours.then(|| copies(window.modifiers()));
            this.put(paths.paths(), &folder, copies, window, cx);
        }))
    }

    /// The pointer says that it would be a copy.
    pub fn drag_moved(
        event: &DragMoveEvent<ExternalPaths>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let is_here = event.bounds.contains(&event.event.position);
        let is_copy = is_here && copies(event.event.modifiers);
        let style = if is_copy { CursorStyle::DragCopy } else { CursorStyle::Arrow };
        if cx.active_drag_cursor_style() != Some(style) {
            cx.set_active_drag_cursor_style(style, window);
        }
    }

    /// Into a folder, one after the other. `copies`: or moved; asked where that isn't
    /// known.
    pub fn put(
        &mut self,
        paths: &[PathBuf],
        folder: &Path,
        copies: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.failed = None;
        cx.notify();
        // Let go where it was taken: nothing was meant.
        let paths: Vec<_> = paths.iter().filter(|it| *it != folder).cloned().collect();
        let refusal = |path: &PathBuf| disk::refusal(path, folder, self.tree.root());
        if let Some(why) = paths.iter().find_map(refusal) {
            self.failed = Some(why.into());
            return;
        }
        let Some(first) = paths.first().map(|it| name_of(it).into_owned()) else { return };
        let question = copies.is_none().then(|| {
            let others = match paths.len() - 1 {
                0 => String::new(),
                1 => " and another".into(),
                number => format!(" and {number} others"),
            };
            let question = format!("Move or copy “{first}”{others} into “{}”?", name_of(folder));
            window.prompt(PromptLevel::Info, &question, None, &["Move", "Copy", "Cancel"], cx)
        });
        let folder = folder.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let copies = match question {
                Some(answer) => match answer.await {
                    Ok(answer @ (0 | 1)) => answer == 1,
                    _ => return,
                },
                None => copies == Some(true),
            };
            for path in paths {
                if put_one(&this, cx, &path, &folder, copies).await.is_none() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Has the disk do it; none when it may not be.
    fn begin_to_put(
        &mut self,
        [from, to]: [&Path; 2],
        copies: bool,
        cx: &mut Context<Self>,
    ) -> Option<Begun> {
        let paths = (from.to_owned(), to.to_owned());
        if copies {
            let does = move |stop: &_| disk::put(&paths.0, &paths.1, Some(stop));
            return Some(Begun { done: self.copying(from, cx, does), open: Vec::new() });
        }
        let open = self.open_files(from, cx);
        if self.has_unsaved(&open, cx) {
            return None;
        }
        let does = async move { Some(disk::put(&paths.0, &paths.1, None)) };
        Some(Begun { done: cx.background_executor().spawn(does), open })
    }

    fn is_put(
        &mut self,
        [from, to]: [&Path; 2],
        open: Vec<OpenFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for folder in [from, to].into_iter().filter_map(Path::parent) {
            self.tree.changed(folder);
        }
        // A closed folder stays closed, and is what is selected.
        let folder = to.parent().unwrap_or(to);
        let is_open = self.tree.root() == Some(folder)
            || self.tree.rows().iter().any(|it| it.is_open && it.path() == folder);
        if is_open {
            self.reveal(to, cx);
        } else {
            self.tree.select(folder.to_owned());
            self.read(cx);
        }
        if !open.is_empty() {
            let (from, to) = (from.to_owned(), to.to_owned());
            self.ask(window, cx, move |it, window, cx| it.moved(&open, [&from, &to], window, cx));
        }
        cx.notify();
    }
}

/// What the disk is at.
struct Begun {
    /// None when the panel went meanwhile.
    done: Task<Option<Result<(), NotPut>>>,
    /// The files in it that are open here.
    open: Vec<OpenFile>,
}

/// None when nothing more is to be done, of the others neither.
async fn put_one(
    this: &WeakEntity<FilesPanel>,
    cx: &mut AsyncWindowContext,
    path: &Path,
    folder: &Path,
    copies: bool,
) -> Option<()> {
    let mut to = folder.join(path.file_name()?);
    if to == path && !copies {
        return Some(());
    }
    loop {
        let begun = here::update(this, cx, |it, _, cx| it.begin_to_put([path, &to], copies, cx));
        let Begun { done, open } = begun??;
        match done.await? {
            Ok(()) => {
                return here::update(this, cx, |it, window, cx| {
                    it.is_put([path, &to], open, window, cx);
                });
            }
            Err(NotPut::Said(why)) => {
                here::update(this, cx, |it, _, cx| {
                    // What was copied until then is there.
                    it.tree.changed(folder);
                    it.read(cx);
                    it.failed = Some(why);
                    cx.notify();
                });
                return None;
            }
            Err(NotPut::Taken { free }) => {
                let (question, detail) = is_taken(path, folder, &free, copies);
                let answers = ["Keep Both", "Cancel"];
                let answer = here::update(this, cx, |_, window, cx| {
                    window.prompt(PromptLevel::Warning, &question, Some(&detail), &answers, cx)
                })?;
                if !matches!(answer.await, Ok(0)) {
                    return None;
                }
                to = free;
            }
        }
    }
}

/// What is asked when a folder has something of that name.
fn is_taken(path: &Path, folder: &Path, free: &Path, copies: bool) -> (String, String) {
    let question = format!("“{}” is already in “{}”", name_of(path), name_of(folder));
    let does = if copies { "copies" } else { "moves" };
    let free = name_of(free);
    (question, format!("Keep Both {does} it there as “{free}”. Nothing is replaced."))
}
