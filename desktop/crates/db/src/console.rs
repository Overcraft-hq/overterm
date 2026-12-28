//! A connection's console (Swift's `SQLConsole`): its text, kept in a file
//! of the app's beside the connections, and what its last run answered.
//!
//! - ⌘↩ runs the selection's statements, else the one at the caret; ⇧⌘↩ all
//!   of them. They go one after another; one that fails stops the rest.
//! - A statement that destroys is asked about first (always on production,
//!   its name typed), as Settings ▸ Database says; a read-only connection
//!   refuses a write before it is sent, in the driver.
//! - Stop asks the server to stop it where the driver can, and the answer
//!   isn't waited for.
//! - A connection not open yet is opened first; what was asked runs then.

use std::collections::VecDeque;
use std::path::PathBuf;

use gpui::{
    AnyWindowHandle, AppContext as _, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent,
    Render, SharedString, Subscription, Task, WeakEntity, Window, div, prelude::*, px,
};
use overterm_database::connection::Connection;
use overterm_editor::{EditorEvent, EditorPane, Look, Options};
use overterm_window::{ChromeTheme, Confirmation, Workspace, push};

use crate::grid::{self, Grid};
use crate::session::{Ran, Session, State};
use crate::statements;

/// What the settings say of running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wishes {
    /// `database.rowLimit`.
    pub row_limit: usize,
    /// `database.confirmDestructive`.
    pub confirm: bool,
}

impl Default for Wishes {
    fn default() -> Self {
        Self { row_limit: 500, confirm: true }
    }
}

pub struct Console {
    pub connection: Connection,
    pub session: Entity<Session>,
    pub editor: Entity<EditorPane>,
    pub grid: Option<Entity<Grid>>,
    /// What the last run came to; `true` where it failed.
    pub status: Option<(String, bool)>,
    /// What waits to run: after the connection opens, or the one before.
    pending: VecDeque<String>,
    /// The connection is being opened for what waits.
    opening: bool,
    pub wishes: Wishes,
    window: WeakEntity<Workspace>,
    /// The window it is in, for what it asks.
    handle: AnyWindowHandle,
    theme: ChromeTheme,
    file: Option<PathBuf>,
    _save: Option<Task<()>>,
    _hears: Vec<Subscription>,
}

/// A console's file: `<name> — <its id's first 8>.sql`, as Swift names it.
pub fn file_name(connection: &Connection) -> String {
    let safe = connection.name.replace(['/', ':'], "-");
    let id: String = connection.id.chars().take(8).collect();
    format!("{safe} — {id}.sql")
}

/// What a console is made in.
pub struct Around {
    /// Where its text is kept; none: in memory.
    pub folder: Option<PathBuf>,
    pub workspace: WeakEntity<Workspace>,
    pub wishes: Wishes,
    pub theme: ChromeTheme,
}

impl Console {
    pub fn new(
        connection: Connection,
        session: Entity<Session>,
        around: Around,
        cx_window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Around { folder, workspace: window, wishes, theme } = around;
        let file = folder.map(|it| it.join(file_name(&connection)));
        let help = overterm_database::console::kind::help(connection.kind);
        let text = file
            .as_ref()
            .and_then(|it| std::fs::read_to_string(it).ok())
            .unwrap_or_else(|| help.to_owned());
        let language = if connection.kind.uses_server() || connection.kind.is_file() {
            overterm_syntax::Language::named("sql")
        } else {
            None
        };
        let options = Options {
            name: format!("Console of {}", connection.name).into(),
            placeholder: "A statement; ⌘↩ runs it".into(),
            language,
            ..Options::default()
        };
        let editor =
            cx.new(|cx| EditorPane::with_text(text, options, Look::default(), cx_window, cx));
        let hears = vec![
            cx.subscribe(&editor, |this, _, event, cx| {
                if let EditorEvent::Changed = event {
                    this.keep(cx);
                }
            }),
            cx.observe(&session, Self::session_changed),
        ];
        Self {
            connection,
            session,
            editor,
            grid: None,
            status: None,
            pending: VecDeque::new(),
            opening: false,
            wishes,
            window,
            handle: cx_window.window_handle(),
            theme,
            file,
            _save: None,
            _hears: hears,
        }
    }

    pub fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.editor.focus_handle(cx)
    }

    pub fn text(&self, cx: &gpui::App) -> String {
        self.editor.read(cx).text().to_string()
    }

    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.editor.update(cx, |it, cx| it.set_text(text, window, cx));
    }

    pub fn is_running(&self, cx: &gpui::App) -> bool {
        self.session.read(cx).is_running
    }

    /// The text to its file, a little after the last key.
    fn keep(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.file.clone() else { return };
        let text = self.text(cx);
        self._save = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
            cx.background_spawn(async move {
                if let Some(folder) = file.parent() {
                    let _ = std::fs::create_dir_all(folder);
                }
                let _ = std::fs::write(&file, text);
            })
            .await;
        }));
    }

    /// The connection opened, or failed to: what waits runs, or is let go.
    fn session_changed(&mut self, session: Entity<Session>, cx: &mut Context<Self>) {
        if !self.opening {
            return cx.notify();
        }
        match session.read(cx).state.clone() {
            State::Open => {
                self.opening = false;
                self.next(cx);
            }
            State::Failed(why) => {
                (self.opening, self.status) = (false, Some((why, true)));
                self.pending.clear();
            }
            State::Closed => {
                self.opening = false;
                self.pending.clear();
            }
            State::Opening => {}
        }
        cx.notify();
    }

    /// ⌘↩: the selection's statements, else the one at the caret.
    pub fn run(&mut self, all: bool, cx: &mut Context<Self>) {
        let kind = self.connection.kind;
        let text = self.text(cx);
        let statements = if all {
            statements::all(kind, &text)
        } else {
            let selected = self.editor.read(cx).selections(cx).first().cloned().unwrap_or(0..0);
            statements::to_run(kind, &text, selected)
        };
        self.send(statements, cx);
    }

    /// Runs these, one after another.
    pub fn send(&mut self, statements: Vec<String>, cx: &mut Context<Self>) {
        if statements.is_empty() || self.is_running(cx) || !self.pending.is_empty() {
            return;
        }
        self.pending = statements.into();
        let state = self.session.read(cx).state.clone();
        match state {
            State::Open => self.next(cx),
            State::Opening => {
                self.opening = true;
                self.status = Some(("Connecting…".into(), false));
            }
            State::Closed | State::Failed(_) => {
                self.opening = true;
                self.status = Some(("Connecting…".into(), false));
                self.session.update(cx, |it, cx| it.open(cx));
            }
        }
        cx.notify();
    }

    /// The next statement: asked first where it destroys, then sent.
    fn next(&mut self, cx: &mut Context<Self>) {
        let Some(statement) = self.pending.pop_front() else { return };
        let Some(asked) = statements::question(&statement, &self.connection, self.wishes.confirm)
        else {
            return self.go(statement, cx);
        };
        let confirmation = Confirmation {
            title: asked.title.into(),
            scope: Some(asked.scope.into()),
            is_grave: asked.is_grave,
            lines: asked.lines.into_iter().map(SharedString::from).collect(),
            typed: asked.typed.map(SharedString::from),
            button: "Run".into(),
            refusal: Some("Don't Run".into()),
            is_destructive: true,
            ..Confirmation::default()
        };
        let console = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
            let _ = console.update(cx, |it, cx| {
                if yes {
                    it.go(statement, cx);
                } else {
                    it.pending.clear();
                    it.status = Some(("Not run.".into(), false));
                    cx.notify();
                }
            });
        };
        let (workspace, handle) = (self.window.clone(), self.handle);
        // Outside of what is being done now: the window may be at work.
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ =
                    workspace.update(cx, |it, cx| it.confirm(confirmation, answered, window, cx));
            });
        });
    }

    fn go(&mut self, statement: String, cx: &mut Context<Self>) {
        let console = cx.weak_entity();
        let limit = self.wishes.row_limit;
        self.status = Some(("Running…".into(), false));
        let sent = self.session.update(cx, |it, cx| {
            it.run(statement, limit, cx, move |ran, cx| {
                let _ = console.update(cx, |it, cx| it.answered(ran, cx));
            })
        });
        if !sent {
            self.pending.clear();
            self.status = Some(("The connection isn't open.".into(), true));
        }
        cx.notify();
    }

    fn answered(&mut self, ran: Ran, cx: &mut Context<Self>) {
        match ran {
            Ran::Answered(result) => {
                self.status = Some((grid::words(&result), false));
                if result.has_rows() || !result.columns.is_empty() {
                    let (window, theme) = (self.window.clone(), self.theme);
                    self.grid = Some(cx.new(|cx| Grid::new(result, window, theme, cx)));
                }
                self.next(cx);
            }
            Ran::Failed(error) => {
                self.pending.clear();
                self.status = Some((error.to_string(), true));
            }
        }
        cx.notify();
    }

    /// Stop: what waits is let go, and the server asked to stop what runs.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.pending.clear();
        self.opening = false;
        let asked = self.session.update(cx, |it, cx| it.stop(cx));
        self.status = Some((
            if asked { "Stopped — the server was asked to stop it." } else { "Stopped." }.into(),
            false,
        ));
        cx.notify();
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        if let Some(grid) = &self.grid {
            grid.update(cx, |it, cx| {
                it.theme = *theme;
                cx.notify();
            });
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.key == "enter" && keys.modifiers.secondary(cx) {
            self.run(keys.modifiers.shift, cx);
            cx.stop_propagation();
        } else if keys.key == "." && keys.modifiers.secondary(cx) && self.is_running(cx) {
            self.stop(cx);
            cx.stop_propagation();
        }
    }
}

impl Render for Console {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let running = self.is_running(cx);
        let run = push(if running { "Stop" } else { "Run" }, !running, &theme)
            .debug_selector(|| "run".into())
            .on_click(cx.listener(move |this, _, _, cx| match running {
                true => this.stop(cx),
                false => this.run(false, cx),
            }));
        let status = self.status.clone().map(|(words, failed)| {
            let color = if failed { theme.orange_text } else { theme.text3 };
            div().flex_1().min_w_0().text_color(color).child(words)
        });
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(6.0))
            .child(
                div().font_weight(gpui::FontWeight::SEMIBOLD).child(self.connection.name.clone()),
            )
            .children(
                self.connection.read_only.then(|| div().text_color(theme.text3).child("read-only")),
            )
            .child(div().flex_1())
            .child(run);
        let result = match &self.grid {
            Some(grid) => div().flex_1().min_h_0().child(grid.clone()),
            None => div().flex_1(),
        };
        div()
            .id("console")
            .capture_key_down(cx.listener(Self::key))
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(div().h(px(220.0)).flex_none().child(self.editor.clone()))
            .child(div().h(px(1.0)).flex_none().bg(theme.border))
            .children(status.map(|it| div().flex().flex_none().px(px(10.0)).py(px(4.0)).child(it)))
            .child(result)
    }
}
