//! A window whose terminals have no programs, and the list over it.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ghostty_config::Action;
use gpui::{
    App, Context, Entity, Task, TestAppContext, VisualTestContext, Window, WindowHandle, px, size,
};
use overterm_palette::rank::Group;
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::commands::CommandPalette;
use overterm_window::{Host, Item, Panel, Runs, Takes, Workspace};

use crate::{Does, Entry, Palette};

/// What the window asks of the app: the list's own rows beside its.
#[derive(Default)]
struct Scripted {
    /// What a row of ours did.
    done: Rc<RefCell<Vec<String>>>,
    /// Read only once asked, as a feature reads.
    late: RefCell<Option<Task<Vec<Entry>>>>,
    typed: RefCell<Option<crate::Typed>>,
}

impl Scripted {
    fn extra(&self) -> Vec<Entry> {
        let done = self.done.clone();
        let one = move |name: &'static str| {
            let done = done.clone();
            move |_: &mut Window, _: &mut App| done.borrow_mut().push(name.to_owned())
        };
        let mut vim = Entry::new(Group::Setting, "setting.editor.vim", "Vim mode", one("vim"))
            .subtitle("Editor ▸ Editing — Off")
            .keywords("editor.vim");
        vim.verb = Some("turn it on");
        vim.alternate = Some(("open it in Settings", Rc::new(one("vim in Settings"))));
        let mut look = Entry::new(Group::Setting, "setting.look", "Look", one("look"));
        look.does = Does::Choose(vec![
            Entry::new(Group::Setting, "look.dark", "Dark", one("dark")),
            Entry::new(Group::Setting, "look.light", "Light", one("light")),
        ]);
        let theme = Entry::new(Group::Theme, "theme.Dracula", "Dracula", one("Dracula"));
        vec![vim, look, theme]
    }
}

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        TerminalPane::scripted(TerminalSettings::default(), window, cx).map_err(|it| it.to_string())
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

    fn commands(&self) -> Vec<gpui::Menu> {
        let line = gpui::MenuItem::action("New Tab", overterm_window::commands::NewTab);
        vec![gpui::Menu::new("File").items([line])]
    }

    fn palette(&self, it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
        let late = self.late.borrow_mut().take().into_iter().collect();
        crate::toggle(it, self.extra(), late, self.typed.borrow().clone(), None, window, cx);
    }
}

struct Stage {
    cx: VisualTestContext,
    window: WindowHandle<Workspace>,
    host: Rc<Scripted>,
}

impl Stage {
    fn new(cx: &mut TestAppContext) -> Self {
        let host = Rc::new(Scripted::default());
        let made = host.clone();
        let window = cx.open_window(size(px(1_200.), px(700.)), |window, cx| {
            Workspace::new(made, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[], cx);
            window.activate_window();
        });
        let mut stage = Self { cx, window, host };
        for title in ["make", "server"] {
            let id = stage.update(|it, window, cx| it.new_tab(window, cx));
            let terminal = stage.update(|it, _, _| {
                it.terminals().find(|it| it.0 == id).map(|it| it.1.clone()).unwrap()
            });
            let bytes = format!("\x1b]0;{title}\x07");
            stage.update(|_, window, cx| {
                terminal.update(cx, |it, cx| it.feed(bytes.as_bytes(), window, cx));
            });
        }
        stage.cx.run_until_parked();
        stage
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        self.window.update(&mut self.cx, update).unwrap()
    }

    fn open(&mut self) {
        self.cx.dispatch_action(CommandPalette);
        self.cx.run_until_parked();
    }

    fn palette(&mut self) -> Option<Entity<Palette>> {
        self.update(|it, _, _| it.laid_over().and_then(|it| it.clone().downcast::<Palette>().ok()))
    }

    fn lines(&mut self) -> Vec<String> {
        let palette = self.palette().expect("the palette");
        self.cx.update(|_, cx| palette.read(cx).lines(cx))
    }

    fn typed(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn its_key_shows_it_and_puts_it_away(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.open();
    assert!(stage.palette().is_some(), "shown");
    let lines: Vec<String> =
        stage.lines().iter().map(|it| it.trim_start_matches("> ").to_owned()).collect();
    assert!(lines.iter().any(|it| it == "New Tab"), "an action: {lines:?}");
    assert!(lines.iter().any(|it| it == "make"), "a tab: {lines:?}");
    assert!(lines.iter().any(|it| it == "Vim mode"), "the app's own: {lines:?}");
    stage.open();
    assert!(stage.palette().is_none(), "again: gone");
}

#[gpui::test]
fn what_is_typed_ranks_the_rows(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.open();
    stage.typed("vim");
    assert_eq!(stage.lines().first().map(String::as_str), Some("> Vim mode"));
    stage.keys("escape");
    assert!(stage.palette().is_some(), "esc empties the field first");
    assert!(stage.lines().len() > 3);
    stage.keys("escape");
    assert!(stage.palette().is_none(), "then closes");
}

#[gpui::test]
fn tab_steps_from_all_to_the_next_scope(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.open();
    let palette = stage.palette().unwrap();
    let scopes = stage.cx.update(|_, cx| palette.read(cx).scope_titles().1);
    // Tabs aren't a scope of the field; actions and settings are.
    assert_eq!(scopes, ["Action", "Setting"]);
    stage.keys("tab");
    let now = stage.cx.update(|_, cx| palette.read(cx).scope_titles().0);
    assert_eq!(now, Some("Action"));
    assert!(!stage.lines().iter().any(|it| it.ends_with("make")), "only actions");
    stage.keys("tab");
    assert_eq!(stage.lines(), ["> Vim mode", "Look"]);
    stage.keys("tab");
    let now = stage.cx.update(|_, cx| palette.read(cx).scope_titles().0);
    assert_eq!(now, None, "around to All");
}

#[gpui::test]
fn return_does_the_row_once_the_list_is_gone(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.open();
    stage.typed("vim");
    stage.keys("enter");
    assert!(stage.palette().is_none());
    assert_eq!(*stage.host.done.borrow(), ["vim"]);
    stage.open();
    stage.typed("vim");
    stage.keys("alt-enter");
    assert_eq!(*stage.host.done.borrow(), ["vim", "vim in Settings"]);
}

#[gpui::test]
fn a_row_of_choices_lists_them(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.open();
    stage.typed("look");
    stage.keys("enter");
    assert!(stage.palette().is_some(), "still there");
    assert_eq!(stage.lines(), ["> Dark", "Light"]);
    stage.keys("escape");
    assert!(stage.lines().len() > 2, "back to the rows");
    stage.typed("look");
    stage.keys("enter down enter");
    assert!(stage.palette().is_none());
    assert_eq!(*stage.host.done.borrow(), ["light"]);
}

#[gpui::test]
fn a_tab_row_goes_to_it(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let first = stage.update(|it, _, _| it.tabs().iter().next().unwrap().id);
    stage.open();
    stage.typed("make");
    assert_eq!(stage.lines().first().map(String::as_str), Some("> make"));
    stage.keys("enter");
    assert_eq!(stage.update(|it, _, _| it.tabs().selected_id()), Some(first));
}

#[gpui::test]
fn what_is_read_later_comes_in(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let (tell, told) = futures::channel::oneshot::channel::<()>();
    let late = stage.cx.update(|_, cx| {
        cx.spawn(async move |_| {
            let _ = told.await;
            vec![Entry::new(Group::Container, "container.web", "web", |_, _| {})]
        })
    });
    stage.host.late.replace(Some(late));
    stage.open();
    assert!(!stage.lines().iter().any(|it| it == "web"));
    tell.send(()).unwrap();
    stage.cx.run_until_parked();
    assert!(stage.lines().iter().any(|it| it == "web"), "{:?}", stage.lines());
}

/// Made anew at every letter, and once more when there is more to know.
#[gpui::test]
fn what_is_typed_makes_rows(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let (tell, told) = futures::channel::oneshot::channel::<()>();
    let told = RefCell::new(Some(told));
    let is_read = Rc::new(std::cell::Cell::new(false));
    let reads = is_read.clone();
    let typed: crate::Typed = Rc::new(move |text, cx| {
        let entry = Entry::new(Group::Note, "note.create", format!("Create “{text}”"), |_, _| {});
        // A row of that name would be before the one with choices.
        let made = if text.is_empty() || text == "look" || !reads.get() {
            Vec::new()
        } else {
            vec![entry]
        };
        // Asked as it opens too, with nothing typed: the wait is the first letter's.
        let more = (!text.is_empty()).then(|| told.borrow_mut().take()).flatten().map(|told| {
            cx.background_executor().spawn(async move {
                let _ = told.await;
            })
        });
        (made, more)
    });
    stage.host.typed.replace(Some(typed));
    let has = |stage: &mut Stage, title: &str| {
        stage.lines().iter().filter(|it| it.trim_start_matches("> ").starts_with(title)).count()
    };
    stage.open();
    stage.typed("p");
    assert_eq!(has(&mut stage, "Create"), 0);
    is_read.set(true);
    tell.send(()).unwrap();
    stage.cx.run_until_parked();
    assert_eq!(has(&mut stage, "Create “p”"), 1, "it came in");
    stage.typed("lan");
    assert_eq!((has(&mut stage, "Create"), has(&mut stage, "Create “plan”")), (1, 1));
    stage.keys("escape");
    assert_eq!(has(&mut stage, "Create"), 0, "nothing is typed");
    // Never among a row's choices, nor left over from before them.
    stage.typed("look");
    stage.keys("enter");
    stage.typed("i");
    assert_eq!(has(&mut stage, "Create"), 0);
    stage.keys("escape escape");
    assert_eq!(has(&mut stage, "Create"), 0);
}

/// Every setting at its default, and what was set.
#[gpui::test]
fn a_setting_is_turned_or_chosen_in_place_and_a_guarded_one_never(cx: &mut TestAppContext) {
    use overterm_settings::schema::spec;
    use overterm_settings::value::Value;
    let values = |key: &str| spec(key).and_then(|it| it.default_value());
    type Said = Vec<(&'static str, Option<Value>)>;
    let said: Rc<RefCell<Said>> = Rc::default();
    let heard = said.clone();
    let set: crate::rows::Set = Rc::new(move |key, value, _| heard.borrow_mut().push((key, value)));
    let opened: Rc<RefCell<Vec<&'static str>>> = Rc::default();
    let told = opened.clone();
    let open: crate::rows::Open = Rc::new(move |key, _, _| told.borrow_mut().push(key));
    let entries = crate::rows::setting_entries(&values, &set, &open);
    let guarded = entries.iter().find(|it| it.id == "setting.general.confirmClose");
    let guarded = guarded.expect("a guarded one is a row");
    assert_eq!(guarded.verb, None, "it only opens");
    assert!(guarded.alternate.is_none());
    let vim = entries.iter().find(|it| it.id == "setting.editor.vimMode").expect("Vim mode");
    assert_eq!(vim.verb, Some("turn it on"));
    let Does::Run(run) = &vim.does else { panic!("turned in place") };
    let window = cx.add_empty_window();
    window.update(|window, cx| run(window, cx));
    assert_eq!(*said.borrow(), [("editor.vimMode", Some(Value::Bool(true)))]);
    let (_, opens) = vim.alternate.clone().expect("⌥Return opens it in Settings");
    window.update(|window, cx| opens(window, cx));
    let Does::Run(opens) = &guarded.does else { panic!("Return opens it") };
    window.update(|window, cx| opens(window, cx));
    assert_eq!(*opened.borrow(), ["editor.vimMode", "general.confirmClose"]);
    let chosen = entries.iter().find_map(|it| match &it.does {
        Does::Choose(choices) => Some((it.id.clone(), choices.clone())),
        Does::Run(_) => None,
    });
    let (id, choices) = chosen.expect("a choice in place");
    let key = id.strip_prefix("setting.").unwrap();
    let now = values(key).and_then(|it| it.as_str().map(str::to_owned)).unwrap();
    assert_eq!(choices.iter().filter(|it| it.subtitle.as_deref() == Some("now")).count(), 1);
    let other = choices.iter().find(|it| !it.id.ends_with(&format!("={now}"))).unwrap();
    let Does::Run(run) = &other.does else { panic!("a choice is done") };
    window.update(|window, cx| run(window, cx));
    assert_eq!(said.borrow()[1].0, key);
}

/// What ran is a row of its own, ranked as it is typed: Return types it into the
/// terminal in front and runs it, ⌥Return only types it; the same command again
/// is one row; a secret never one.
#[gpui::test]
fn what_ran_is_run_again_from_the_list(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("history.json");
    let mut stage = Stage::new(cx);
    let history = stage.cx.update(|_, cx| crate::history::History::open(file.clone(), None, cx));
    for _ in 0..50 {
        stage.cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    stage.cx.update(|_, cx| {
        history.update(cx, |it, cx| {
            it.record("cargo test -p overterm-palette", None, Some(1), Some(3.0), cx);
            it.record("git status", None, Some(0), Some(0.1), cx);
            it.record("git status", None, Some(0), Some(0.1), cx);
            it.record(" git push --force", None, Some(0), None, cx);
            it.record("export GITHUB_TOKEN=ghp_abc123", None, Some(0), None, cx);
        });
    });
    let kept: Vec<String> = stage
        .cx
        .update(|_, cx| history.read(cx).entries().iter().map(|it| it.command.clone()).collect());
    assert_eq!(kept, ["git status", "cargo test -p overterm-palette"]);
    stage.open();
    let lines = stage.lines();
    assert!(lines.iter().any(|it| it.ends_with("git status")), "before typing: {lines:?}");
    assert!(lines.iter().any(|it| it.ends_with("Clear Command History…")), "{lines:?}");
    stage.typed("cargo tst");
    assert_eq!(stage.lines().first().map(String::as_str), Some("> cargo test -p overterm-palette"));
    let terminal = stage.update(|it, _, _| it.front_terminal().cloned().unwrap());
    stage.keys("alt-enter");
    let written = stage.cx.update(|_, cx| terminal.read(cx).written());
    let text = String::from_utf8_lossy(&written).into_owned();
    assert!(text.contains("cargo test -p overterm-palette"), "{text:?}");
    assert!(!text.ends_with('\r'), "⌥Return only types it: {text:?}");
    stage.open();
    stage.typed("git sta");
    stage.keys("enter");
    let written = stage.cx.update(|_, cx| terminal.read(cx).written());
    assert!(String::from_utf8_lossy(&written).ends_with('\r'), "Return runs it");

    stage.cx.update(|_, cx| history.update(cx, |it, _| it.save_now())).unwrap();
    let saved = overterm_palette::history_file::decode(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved.len(), 2);

    // Forget, on the marked row: out of the history and out of the list.
    stage.open();
    stage.typed("git sta");
    assert_eq!(stage.lines().first().map(String::as_str), Some("> git status"));
    let forgot = stage.update(|it, window, cx| it.press_node("palette.forget", window, cx));
    assert_eq!(forgot, Ok(()));
    stage.cx.run_until_parked();
    let left = stage.cx.update(|_, cx| history.read(cx).entries().len());
    assert_eq!(left, 1);
    let lines = stage.lines();
    assert!(!lines.iter().any(|it| it.ends_with("git status")), "out of the list: {lines:?}");
    stage.keys("escape escape");
    stage.open();
    stage.typed("New Tab");
    let none = stage.update(|it, window, cx| it.press_node("palette.forget", window, cx));
    assert!(none.is_err(), "a row that isn't the history's has no Forget");
}
