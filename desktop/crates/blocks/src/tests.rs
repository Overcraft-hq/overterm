//! A window whose terminals have no programs: what a shell says of its commands is fed to
//! them as it would print it.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ghostty_config::Action;
use gpui::{
    App, Context, Entity, TestAppContext, VisualTestContext, Window, WindowHandle, px, size,
};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::commands::{Blocks, CopyLastOutput, PaneCommands, RerunLastCommand};
use overterm_window::{Host, Item, Panel, Runs, Takes, Workspace};

use crate::CommandList;

struct Scripted;

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        let pane = TerminalPane::scripted(TerminalSettings::default(), window, cx)
            .map_err(|it| it.to_string())?;
        crate::follow(&pane, cx);
        Ok(pane)
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &App) -> Runs {
        Box::new(|| false)
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, _: &mut Window, _: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        Vec::new()
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}

    fn pane_commands(
        &self,
        asked: Blocks,
        it: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        crate::act(asked, it, window, cx);
    }
}

struct Stage {
    cx: VisualTestContext,
    window: WindowHandle<Workspace>,
    terminal: Entity<TerminalPane>,
}

impl Stage {
    fn new(cx: &mut TestAppContext) -> Self {
        let window = cx.open_window(size(px(1_200.), px(700.)), |window, cx| {
            Workspace::new(Rc::new(Scripted), TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[], cx);
            window.activate_window();
        });
        let id = window.update(&mut cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
        let terminal = window
            .update(&mut cx, |it, _, _| it.terminals().find(|it| it.0 == id).map(|it| it.1.clone()))
            .unwrap()
            .unwrap();
        cx.run_until_parked();
        Self { cx, window, terminal }
    }

    fn feed(&mut self, text: &str) {
        let terminal = self.terminal.clone();
        self.window
            .update(&mut self.cx, |_, window, cx| {
                terminal.update(cx, |it, cx| it.feed(text.as_bytes(), window, cx));
            })
            .unwrap();
        self.cx.run_until_parked();
    }

    /// A command at a prompt, as bash's integration says it, what it printed and its exit.
    fn ran(&mut self, command: &str, printed: &str, exit: i32) {
        let url = command.replace(' ', "%20");
        self.feed(&format!("\x1b]133;A\x07$ \x1b]133;B\x07{command}\r\n"));
        self.feed(&format!("\x1b]133;C;cmdline_url={url}\x07{printed}"));
        self.feed(&format!("\x1b]133;D;{exit}\x07"));
    }

    fn prompt(&mut self) {
        self.feed("\x1b]133;A\x07$ \x1b]133;B\x07");
    }

    fn read<R>(&mut self, read: impl FnOnce(&Workspace, &App) -> R) -> R {
        self.window.update(&mut self.cx, |it, _, cx| read(it, cx)).unwrap()
    }

    fn list(&mut self) -> Option<Entity<CommandList>> {
        self.read(|it, _| it.laid_over().and_then(|it| it.clone().downcast::<CommandList>().ok()))
    }

    fn lines(&mut self) -> Vec<String> {
        let list = self.list().expect("the list");
        self.cx.update(|_, cx| list.read(cx).lines(cx))
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn written(&mut self) -> String {
        let terminal = self.terminal.clone();
        let written = self.cx.update(|_, cx| terminal.read(cx).written());
        String::from_utf8_lossy(&written).into_owned()
    }
}

#[gpui::test]
fn the_last_commands_output_is_copied(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.ran("echo one", "one\r\n", 0);
    stage.ran("make it", "second line\r\nthird\r\n", 2);
    stage.prompt();
    stage.cx.dispatch_action(CopyLastOutput);
    stage.cx.run_until_parked();
    assert_eq!(stage.read(|it, cx| it.copied(cx)).as_deref(), Some("second line\nthird"));
    let said = stage.read(|it, _| it.corner_words().map(|it| it.to_string()));
    assert_eq!(said.as_deref(), Some("Copied 2 lines of make it"));
}

#[gpui::test]
fn nothing_recorded_is_said(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.cx.dispatch_action(CopyLastOutput);
    stage.cx.run_until_parked();
    let said = stage.read(|it, _| it.corner_words().map(|it| it.to_string()));
    let words = "No commands recorded here. Shell integration isn't loaded";
    assert_eq!(said.as_deref(), Some(words));
    stage.prompt();
    stage.cx.dispatch_action(PaneCommands);
    stage.cx.run_until_parked();
    assert!(stage.list().is_none(), "no list of nothing");
    let said = stage.read(|it, _| it.corner_words().map(|it| it.to_string()));
    assert_eq!(said.as_deref(), Some("No command recorded here yet"));
}

#[gpui::test]
fn the_last_command_is_typed_and_not_run(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.ran("ls -la", "total 0\r\n", 0);
    stage.prompt();
    stage.cx.dispatch_action(RerunLastCommand);
    stage.cx.run_until_parked();
    let written = stage.written();
    assert!(written.contains("ls -la"), "{written:?}");
    assert!(!written.contains('\r'), "no Return: {written:?}");
}

#[gpui::test]
fn the_list_is_newest_first_and_filters(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.ran("echo one", "one\r\n", 0);
    stage.ran("make test", "broke\r\n", 2);
    stage.ran("echo three", "three\r\n", 0);
    stage.prompt();
    stage.cx.dispatch_action(PaneCommands);
    stage.cx.run_until_parked();
    let lines = stage.lines();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with("> echo three — "), "{lines:?}");
    assert!(lines[1].starts_with("make test — exit 2 · "), "{lines:?}");
    stage.keys("tab");
    let lines = stage.lines();
    assert_eq!(lines.len(), 1, "failures only: {lines:?}");
    stage.keys("tab");
    stage.cx.simulate_input("echo");
    assert_eq!(stage.lines().len(), 2, "filtered");
    stage.keys("down");
    assert!(stage.lines()[1].starts_with("> echo one"), "{:?}", stage.lines());
    stage.keys("alt-enter");
    assert!(stage.list().is_none(), "gone");
    assert_eq!(stage.read(|it, cx| it.copied(cx)).as_deref(), Some("one"));
    stage.cx.dispatch_action(PaneCommands);
    stage.cx.run_until_parked();
    stage.keys("enter");
    assert!(stage.written().contains("echo three"), "rerun typed");
}

/// Every command that ends is told, with the folder its shell said last; one typed
/// with a space first is kept out, as the shells keep it out of their history.
#[gpui::test]
fn a_command_that_ends_is_told_with_its_folder(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let heard = Rc::new(std::cell::RefCell::new(Vec::new()));
    let hears = heard.clone();
    stage.cx.update(|_, cx| {
        crate::on_finished(move |done, _| hears.borrow_mut().push(done.clone()), cx);
    });
    stage.feed("\x1b]7;file:///tmp/app\x07");
    stage.ran("make test", "ok\r\n", 2);
    stage.ran(" secret thing", "", 0);
    let heard = heard.borrow();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0].command, "make test");
    assert_eq!(heard[0].exit, Some(2));
    // A folder of this machine's: on Windows that one isn't.
    if cfg!(unix) {
        assert_eq!(heard[0].folder.as_deref(), Some(Path::new("/tmp/app")));
    }
}
