//! The app in its windows: the terminals and files in their tabs, and what is
//! asked for of the whole app.

use std::any::Any;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ghostty_config::Action;
use gpui::{
    AnyView, AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity, EntityId,
    FocusHandle, Focusable as _, SharedString, Task, Window, WindowBounds, WindowHandle,
    WindowOptions, px, size,
};
use overterm_editor::{EditorEvent, Target};
use overterm_files::{FILES, Files};
use overterm_layout::{Opening, Session, Sidebar};
use overterm_platform::Folder;
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{About, Host, Item, Panel, TAB_LIST, TabList, Workspace};

use crate::NAME;
use crate::config::Configuration;
use crate::document::Document;
use crate::editing::Editing;

/// What a window's sidebar has, before there is a window: their keys.
pub const PANELS: [&About; 2] = [&FILES, &TAB_LIST];

impl Host for Editing {
    fn terminal(
        &self,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        let settings = self.configuration.read(cx).settings().clone();
        let launch = overterm_terminal::Launch { directory, ..self.launch.clone() };
        TerminalPane::open(launch, settings, window, cx)
            .map_err(|error| format!("The terminal could not be opened: {error}."))
    }

    fn file(&self, file: &Path, window: &mut Window, cx: &mut Context<Workspace>) -> Rc<dyn Item> {
        let document = cx.new(|cx| Document::open(file.to_owned(), self, window, cx));
        cx.subscribe_in(&document, window, |workspace, document, event, window, cx| match event {
            EditorEvent::Unsaved(_) | EditorEvent::SavedAs(_) => {
                workspace.item_changed(window, cx);
            }
            EditorEvent::SaveAll => cx.defer(save_all),
            // Vim's. What is unsaved is asked about, `!` or not: closing always
            // asks.
            EditorEvent::Close { .. } => {
                let is_it = |it: &Rc<dyn Item>| document_of(it).as_ref() == Some(document);
                let pane = workspace.items().find(|(_, it)| is_it(it)).map(|it| it.0);
                let tab = pane.and_then(|it| workspace.tabs().of_pane(it)).map(|it| it.id);
                workspace.close_tabs(tab.into_iter().collect(), window, cx);
            }
            EditorEvent::CloseAll { .. } => cx.defer(overterm_window::quit),
            EditorEvent::GoTo(target) => {
                let (target, here) = (target.clone(), window.window_handle().downcast());
                cx.defer(move |cx| go_to(&target, here, cx));
            }
            // A tab shows nothing of these. Each is named, so that the next
            // one isn't left out unseen.
            EditorEvent::Opened
            | EditorEvent::NotOpened
            | EditorEvent::Changed
            | EditorEvent::Selected
            | EditorEvent::Saved
            | EditorEvent::Conflicts(_)
            | EditorEvent::Resolved
            | EditorEvent::Entered { .. } => {}
        })
        .detach();
        Rc::new(OpenFile(document))
    }

    fn home(&self) -> Option<PathBuf> {
        Some(self.launch.platform.folders().path(Folder::Home).to_owned())
    }

    fn panels(&self, _: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let files = Files::new(self.launch.platform.clone(), cx);
        vec![Rc::new(files), Rc::new(TabList::new(cx))]
    }

    fn sidebar(&self, _: &App) -> Sidebar {
        self.kept.sidebar()
    }

    fn keep_sidebar(&self, sidebar: &Sidebar, cx: &mut App) {
        if self.kept.keep_sidebar(sidebar) {
            let kept = self.kept.clone();
            cx.background_executor().spawn(async move { kept.write() }).detach();
        }
    }

    fn window_goes(&self, window: &Workspace, cx: &mut Context<Workspace>) {
        let id = cx.entity_id();
        self.session.update(cx, |session, cx| session.goes(id, window, cx));
    }

    fn perform(&self, action: &Action, asked: &Workspace, cx: &mut App) {
        match action {
            Action::NewWindow => {
                let first = First::Terminal(asked.directory().map(Path::to_owned));
                open_window(self.clone(), first, cx).detach();
            }
            Action::Quit => cx.defer(overterm_window::quit),
            Action::ReloadConfig => self.configuration.update(cx, Configuration::reload),
            _ => {}
        }
    }
}

/// A file in a tab.
struct OpenFile(Entity<Document>);

impl Item for OpenFile {
    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.focus_handle(cx)
    }

    fn name(&self, cx: &App) -> SharedString {
        self.0.read(cx).name()
    }

    fn file(&self, cx: &App) -> PathBuf {
        self.0.read(cx).file().to_owned()
    }

    fn is_unsaved(&self, cx: &App) -> bool {
        self.0.read(cx).editor().is_some_and(|editor| editor.read(cx).is_unsaved())
    }

    fn may_close(&self, window: &mut Window, cx: &mut App) -> Task<bool> {
        match self.0.read(cx).editor().cloned() {
            Some(editor) => editor.update(cx, |editor, cx| editor.may_close(window, cx)),
            None => Task::ready(true),
        }
    }

    fn save(&self, window: &mut Window, cx: &mut App) {
        if let Some(editor) = self.0.read(cx).editor().cloned() {
            editor.update(cx, |editor, cx| editor.save(window, cx)).detach();
        }
    }

    fn apply(&self, settings: &TerminalSettings, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |document, cx| document.set_settings(settings.clone(), cx));
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub fn document_of(item: &Rc<dyn Item>) -> Option<Entity<Document>> {
    item.as_any().downcast_ref::<OpenFile>().map(|it| it.0.clone())
}

/// What a window opens with.
pub enum First {
    Terminal(Option<PathBuf>),
    File(PathBuf),
    /// What was open the last time.
    Session(Box<Session>),
}

pub fn window_options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(480.), px(300.))),
        ..Default::default()
    };
    overterm_window::options(NAME, options)
}

/// What a window of the app's is made of.
pub fn workspace(
    editing: &Editing,
    first: First,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Workspace {
    let configuration = &editing.configuration;
    let settings = configuration.read(cx).settings().clone();
    let isolated = editing.launch.platform.is_isolated();
    let host = Rc::new(editing.clone());
    let mut workspace = Workspace::new(host, settings, isolated, window, cx);
    match first {
        First::Terminal(directory) => {
            workspace.open_terminal(directory, Opening::Here, None, window, cx);
        }
        First::File(file) => {
            workspace.open_file(&file, window, cx);
        }
        First::Session(session) => {
            let left = editing.session.clone();
            let recalled =
                |pane, name: &str, cx: &mut App| left.update(cx, |left, _| left.recall(pane, name));
            workspace.restore(&session, recalled, window, cx);
        }
    }
    let this = cx.entity();
    editing.session.update(cx, |session, cx| session.follow(&this, cx));
    cx.observe_in(configuration, window, |workspace, configuration, window, cx| {
        let settings = configuration.read(cx).settings().clone();
        workspace.apply(&settings, window, cx);
    })
    .detach();
    let configuration = configuration.clone();
    cx.observe_window_appearance(window, move |_, window, cx| {
        let appearance = window.appearance();
        configuration.update(cx, |configuration, cx| configuration.look(appearance, cx));
    })
    .detach();
    workspace
}

/// Another window; none when the system gave none.
pub fn open_window(
    editing: Editing,
    first: First,
    cx: &mut App,
) -> Task<Option<WindowHandle<Workspace>>> {
    let options = window_options(cx);
    let window = cx.open_window(options, move |window, cx| {
        crate::appearance::true_colors(window);
        cx.new(|cx| workspace(&editing, first, window, cx))
    });
    cx.spawn(async move |_: &mut AsyncApp| {
        let opened = window.await;
        if let Err(error) = &opened {
            eprintln!("overterm: no window could be opened: {error:#}");
        }
        opened.ok()
    })
}

/// A place in another file, or that file: in the tab that has it, whichever
/// window that is in, or in one of its own beside the one that asks.
fn go_to(target: &Target, here: Option<WindowHandle<Workspace>>, cx: &mut App) {
    // A server may know the file by another name than the person gave.
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let file = real(target.file());
    let windows = overterm_window::windows(cx);
    let has = |it: &WindowHandle<Workspace>| {
        it.read(cx).is_ok_and(|it| it.items().any(|(_, it)| real(&it.file(cx)) == file))
    };
    let there = here.filter(has).or_else(|| windows.iter().copied().find(has));
    // The window that asked may be gone by now.
    let Some(window) = there.or(here).or(windows.first().copied()) else { return };
    let _ = window.update(cx, |workspace, window, cx| {
        if Some(window.window_handle()) != here.map(AnyWindowHandle::from) {
            window.activate_window();
        }
        let item = workspace.open_file(target.file(), window, cx);
        if let Some(document) = document_of(&item) {
            document.update(cx, |document, cx| document.go_to(target, window, cx));
        }
    });
}

/// Whether a file is open in another editor than the one that asks, in
/// whatever window.
pub fn is_open_elsewhere(file: &Path, asks: EntityId, cx: &App) -> bool {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let file = real(file);
    let has = |item: &Rc<dyn Item>| {
        let document = document_of(item);
        let own = document.and_then(|it| it.read(cx).editor().map(Entity::entity_id));
        own != Some(asks) && real(&item.file(cx)) == file
    };
    let windows = overterm_window::windows(cx);
    let has =
        |it: &WindowHandle<Workspace>| it.read(cx).is_ok_and(|it| it.items().any(|it| has(it.1)));
    windows.iter().any(has)
}

/// Writes what is unsaved in every window.
fn save_all(cx: &mut App) {
    for window in overterm_window::windows(cx) {
        let _ = window.update(cx, |workspace, window, cx| {
            let unsaved: Vec<Rc<dyn Item>> =
                workspace.items().map(|it| it.1.clone()).filter(|it| it.is_unsaved(cx)).collect();
            for item in unsaved {
                item.save(window, cx);
            }
        });
    }
}

#[cfg(test)]
mod tests;
