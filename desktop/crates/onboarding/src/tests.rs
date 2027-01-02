//! The sheet over a window with no tabs, its settings a map of the test's own.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ghostty_config::Action;
use gpui::{
    App, Context, Entity, TestAppContext, VisualTestContext, Window, WindowHandle, px, size,
};
use overterm_onboarding::Panel;
use overterm_onboarding::fresh_install::{DARK_THEME, LIGHT_THEME};
use overterm_settings::value::Value;
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Host, Item, Panel as SidebarPanel, Runs, Takes, Workspace};

use crate::{Choices, show};

struct Bare;

impl Host for Bare {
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

    fn panels(&self, _: &mut Window, _: &mut Context<Workspace>) -> Vec<Rc<dyn SidebarPanel>> {
        Vec::new()
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

type Kept = Rc<RefCell<BTreeMap<String, Value>>>;

fn stage(cx: &mut TestAppContext) -> (VisualTestContext, WindowHandle<Workspace>, Kept) {
    let window = cx.open_window(size(px(1_000.), px(800.)), |window, cx| {
        Workspace::new(Rc::new(Bare), TerminalSettings::default(), true, window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let kept: Kept = Rc::default();
    kept.borrow_mut().insert("docker.enabled".into(), Value::Bool(true));
    let (read, write) = (kept.clone(), kept.clone());
    let choices = Choices {
        read: Rc::new(move |key, _| read.borrow().get(key).cloned()),
        write: Rc::new(move |key, value, _| {
            let mut kept = write.borrow_mut();
            match value {
                Some(value) => kept.insert(key.to_owned(), value),
                None => kept.remove(key),
            };
        }),
        not_found: Rc::new(|_| vec![Panel::Kubernetes]),
        more_themes: Rc::new(|_, _| {}),
        check_setup: None,
    };
    window.update(&mut cx, |it, window, cx| show(it, choices, window, cx)).unwrap();
    cx.run_until_parked();
    (cx, window, kept)
}

fn states(cx: &mut VisualTestContext, window: WindowHandle<Workspace>, id: &str) -> Vec<String> {
    let view = window.update(cx, |it, window, cx| it.describe(window, cx)).unwrap();
    view.find(id).map(|it| it.states.clone()).unwrap_or_default()
}

#[gpui::test]
fn each_choice_is_its_setting_at_once(cx: &mut TestAppContext) {
    let (mut cx, window, kept) = stage(cx);
    assert!(states(&mut cx, window, "welcome.panel.docker").contains(&"on".to_owned()));
    let kubernetes = states(&mut cx, window, "welcome.panel.kubernetes");
    assert!(kubernetes.contains(&"off".to_owned()) && kubernetes.contains(&"not found".to_owned()));

    // Docker is first, and focused: Space turns it off.
    cx.simulate_keystrokes("space");
    assert_eq!(kept.borrow().get("docker.enabled"), Some(&Value::Bool(false)));
    cx.simulate_keystrokes("right space");
    assert_eq!(kept.borrow().get("kubernetes.enabled"), Some(&Value::Bool(true)));

    // Down to the looks: Match macOS writes both themes and following the system.
    for _ in 0..5 {
        cx.simulate_keystrokes("down");
    }
    cx.simulate_keystrokes("space");
    assert_eq!(kept.borrow().get("appearance.theme"), Some(&Value::String(DARK_THEME.into())));
    assert_eq!(
        kept.borrow().get("appearance.themeLight"),
        Some(&Value::String(LIGHT_THEME.into()))
    );
    assert!(states(&mut cx, window, "welcome.theme.system").contains(&"selected".to_owned()));
    cx.simulate_keystrokes("right space");
    assert_eq!(kept.borrow().get("appearance.followSystemAppearance"), None);
    assert!(states(&mut cx, window, "welcome.theme.dark").contains(&"selected".to_owned()));

    // Return is Continue: the sheet goes, and nothing else is written.
    let before = kept.borrow().clone();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(window.update(&mut cx, |it, _, _| it.laid_over().is_none()).unwrap());
    assert_eq!(*kept.borrow(), before);
}

// The Start card and its tip, in a window with one panel beside the rail.

mod start {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::time::{Duration, SystemTime};

    use ghostty_config::Action;
    use gpui::{
        AnyView, App, AppContext as _, Context, Entity, FocusHandle, IntoElement, Render, Task,
        TestAppContext, VisualTestContext, Window, WindowHandle, div, px, size,
    };
    use overterm_onboarding::first_run::Launch;
    use overterm_onboarding::setup_check::{Found, SetupFacts};
    use overterm_onboarding::setup_panels::{KubernetesFacts, LanguageServer, PanelFacts};
    use overterm_onboarding::start_state::{Event, Mark, Production};
    use overterm_onboarding::{Agent, Panel as SidebarPanelName};
    use overterm_settings::value::Value;
    use overterm_terminal::{TerminalPane, TerminalSettings};
    use overterm_window::{
        About, ChromeTheme, Front, Host, Icon, Item, Panel, Runs, SlotPlace, Stands, Takes,
        Workspace, set_slot,
    };
    use serde_json::{Map, Value as Json};

    use crate::{Acts, Ground, Start, slots};

    static FILES: About = About {
        id: "files",
        name: "Files",
        icon: Icon::FILES,
        key: None,
        stands: Stands::Beside,
        commands: &[],
    };

    struct Empty;

    impl Render for Empty {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    struct Files {
        view: Entity<Empty>,
        focus: FocusHandle,
    }

    impl Panel for Files {
        fn about(&self) -> &'static About {
            &FILES
        }
        fn view(&self) -> AnyView {
            self.view.clone().into()
        }
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.focus.clone()
        }
        fn set_shown(&self, _: bool, _: &mut Window, _: &mut App) {}
        fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}
        fn apply(&self, _: &ChromeTheme, _: &mut App) {}
    }

    struct OnePanel;

    impl Host for OnePanel {
        fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

        fn terminal(
            &self,
            _: Option<PathBuf>,
            window: &mut Window,
            cx: &mut App,
        ) -> Result<Entity<TerminalPane>, String> {
            TerminalPane::scripted(TerminalSettings::default(), window, cx)
                .map_err(|it| it.to_string())
        }

        fn runs(&self, _: &Entity<TerminalPane>, _: &App) -> Runs {
            Box::new(|| false)
        }

        fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
            unreachable!("no file is opened here")
        }

        fn panels(&self, _: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
            let files = Files { view: cx.new(|_| Empty), focus: cx.focus_handle() };
            vec![Rc::new(files)]
        }

        fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
    }

    type Settings = Rc<RefCell<BTreeMap<String, Value>>>;
    type Kept = Rc<RefCell<Map<String, Json>>>;
    type Commands = Rc<RefCell<Vec<String>>>;

    struct Stage {
        cx: VisualTestContext,
        window: WindowHandle<Workspace>,
        start: Entity<Start>,
        settings: Settings,
        kept: Kept,
        commands: Commands,
    }

    fn facts() -> SetupFacts {
        let mut facts = SetupFacts::new(true);
        let found = |path: &str| Found::Found { path: path.into(), on_path: true };
        facts.agents.insert(Agent::Claude, found("/usr/local/bin/claude"));
        facts.agents.insert(Agent::Codex, Found::Missing);
        facts
    }

    fn stage(cx: &mut TestAppContext, before: Map<String, Json>) -> Stage {
        let window = cx.open_window(size(px(1_000.), px(800.)), |window, cx| {
            Workspace::new(Rc::new(OnePanel), TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        let settings: Settings = Rc::default();
        let kept: Kept = Rc::new(RefCell::new(before.clone()));
        let commands: Commands = Rc::default();
        let (read, write, keep) = (settings.clone(), settings.clone(), kept.clone());
        let clock = Rc::new(RefCell::new(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000)));
        let ground = Ground {
            read: Rc::new(move |key, _| read.borrow().get(key).cloned()),
            write: Rc::new(move |key, value, _| {
                let mut settings = write.borrow_mut();
                match value {
                    Some(value) => settings.insert(key.to_owned(), value),
                    None => settings.remove(key),
                };
            }),
            keep: Rc::new(move |writes, _| {
                let mut kept = keep.borrow_mut();
                for (key, value) in writes {
                    match value {
                        Some(value) => kept.insert(key.to_owned(), value),
                        None => kept.remove(key),
                    };
                }
            }),
            probe: Rc::new(|_, _| Task::ready(facts())),
            home: "/Users/someone".into(),
            permission: Rc::new(|_| None),
            now: Rc::new(move || {
                let mut now = clock.borrow_mut();
                *now += Duration::from_secs(5);
                *now
            }),
        };
        let ran = commands.clone();
        let acts = Acts {
            command: Rc::new(move |id, _, _| ran.borrow_mut().push(id.to_owned())),
            settings: Rc::new(|_, _, _, _| {}),
            setup: Rc::new(|_, _| {}),
            allow_notifications: Rc::new(|_| {}),
            key: Rc::new(|_, _| None),
        };
        let start = cx.update(|_, cx| {
            let start = Start::install(true, &before, ground, cx);
            let (card, tip) = slots(start.clone(), acts);
            set_slot(SlotPlace::SidebarFoot, Some(card), cx);
            set_slot(SlotPlace::UnderStrip, Some(tip), cx);
            start
        });
        window.update(&mut cx, |it, window, cx| it.show_panel("files", window, cx)).unwrap();
        cx.run_until_parked();
        Stage { cx, window, start, settings, kept, commands }
    }

    impl Stage {
        fn view(&mut self) -> overterm_e2e::View {
            self.window.update(&mut self.cx, |it, window, cx| it.describe(window, cx)).unwrap()
        }

        fn press(&mut self, id: &str) -> Result<(), String> {
            let id = id.to_owned();
            let done =
                self.window.update(&mut self.cx, |it, window, cx| it.press_node(&id, window, cx));
            self.cx.run_until_parked();
            done.unwrap()
        }

        fn states(&mut self, id: &str) -> Vec<String> {
            self.view().find(id).map(|it| it.states.clone()).unwrap_or_default()
        }

        fn begin(&mut self, launch: Launch) {
            let start = self.start.clone();
            self.cx.update(|_, cx| start.update(cx, |it, cx| it.begin(&launch, cx)));
            self.cx.run_until_parked();
        }

        fn note(&mut self, event: Event) {
            let start = self.start.clone();
            self.cx.update(|_, cx| start.update(cx, |it, cx| it.note(event, cx)));
            self.cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn a_fresh_install_opens_the_card_and_its_steps_go_by(cx: &mut TestAppContext) {
        let mut stage = stage(cx, Map::new());
        assert!(stage.view().find("start.card").is_none(), "nothing before a launch");
        stage.begin(Launch::Fresh);
        assert!(stage.view().find("start.card").is_some());
        assert!(stage.kept.borrow().contains_key(crate::FIRST_LAUNCH_KEY));
        assert_eq!(stage.kept.borrow().get("onboarding.card"), Some(&Json::from("open")));
        assert!(stage.states("start.step.repository").contains(&"current".into()));
        // Not in a checkout: New Task is two steps on, and Open Folder… is the button.
        stage.press("start.button.file.openFolder").unwrap();
        assert_eq!(*stage.commands.borrow(), ["file.openFolder"]);

        stage.note(Event::InRepository);
        assert!(stage.states("start.step.repository").contains(&"done".into()));
        // The second step asked the probe: Claude Code found, and a shell.
        assert!(stage.view().find("start.agent.claude").is_some());
        assert!(stage.view().find("start.agent.shell").is_some());
        stage.press("start.agent.shell").unwrap();
        assert_eq!(
            stage.settings.borrow().get("agents.newTaskAgent"),
            Some(&Value::String("shell".into()))
        );
        assert!(stage.states("start.step.agent").contains(&"done".into()));
        let steps = stage.kept.borrow().get("onboarding.steps").cloned().unwrap();
        assert_eq!(steps.as_object().map(|it| it.len()), Some(2));

        // Collapsed, then open again; closed for good.
        stage.press("start.chevron").unwrap();
        assert_eq!(
            stage.view().find("start.collapsed").map(|it| it.text.clone()),
            Some("Getting started · 2 of 5".into())
        );
        stage.press("start.collapsed").unwrap();
        assert!(stage.view().find("start.title").is_some());
        stage.press("start.close").unwrap();
        assert!(stage.view().find("start.card").is_none());
        assert_eq!(stage.kept.borrow().get("onboarding.card"), Some(&Json::from("closed")));
    }

    #[gpui::test]
    fn new_task_is_greyed_outside_a_checkout(cx: &mut TestAppContext) {
        let mut before = Map::new();
        let steps: Map<String, Json> =
            [("repository".to_owned(), Json::from(10.0)), ("agent".to_owned(), Json::from(20.0))]
                .into_iter()
                .collect();
        before.insert("onboarding.steps".into(), steps.into());
        before.insert("onboarding.card".into(), "collapsed".into());
        let mut stage = stage(cx, before);
        stage.begin(Launch::Same);
        stage.press("start.collapsed").unwrap();
        assert!(stage.states("start.button.tasks.new").contains(&"disabled".into()));
        assert!(stage.press("start.button.tasks.new").is_err());
        assert!(stage.commands.borrow().is_empty());
    }

    #[gpui::test]
    fn every_step_done_offers_the_panels(cx: &mut TestAppContext) {
        let mut stage = stage(cx, Map::new());
        stage.begin(Launch::Fresh);
        for event in [
            Event::InRepository,
            Event::AgentChosen,
            Event::TaskCreated,
            Event::InboxOpened { waiting: true },
            Event::ChangesShown,
        ] {
            stage.note(event);
        }
        assert!(stage.view().find("start.doneTitle").is_some());
        stage.settings.borrow_mut().insert("docker.enabled".into(), Value::Bool(true));
        stage.press("start.panel.docker").unwrap();
        assert_eq!(stage.settings.borrow().get("docker.enabled"), Some(&Value::Bool(false)));
        let line = stage.view().find("start.theme").map(|it| it.text.clone());
        assert_eq!(line.as_deref(), Some("Theme: Ghostty's default"));
        stage.press("start.done").unwrap();
        assert!(stage.view().find("start.card").is_none());
    }

    #[gpui::test]
    fn a_panel_hidden_at_install_is_said_and_shown_again(cx: &mut TestAppContext) {
        let mut before = Map::new();
        before.insert("onboarding.panelsHidden".into(), Json::from(vec!["kubernetes"]));
        let mut stage = stage(cx, before);
        stage.settings.borrow_mut().insert("kubernetes.enabled".into(), Value::Bool(false));
        stage.begin(Launch::Fresh);
        let line = stage.view().find("start.hiddenPanels").map(|it| it.text.clone());
        assert_eq!(line.as_deref(), Some("Kubernetes hidden — not found on this Mac"));
        stage.press("start.showHidden").unwrap();
        assert_eq!(stage.settings.borrow().get("kubernetes.enabled"), None);
        assert!(stage.view().find("start.hiddenPanels").is_none());
        let start = stage.start.clone();
        let hidden = stage.cx.update(|_, cx| start.read(cx).hidden_at_install().to_vec());
        assert_eq!(hidden, [SidebarPanelName::Kubernetes]);
    }

    #[gpui::test]
    fn a_mark_raises_its_tip_once(cx: &mut TestAppContext) {
        let mut stage = stage(cx, Map::new());
        stage.begin(Launch::Same);
        let raised =
            Event::MarkRaised { mark: Mark::Waiting, tab: "api".into(), id: Some("1".into()) };
        stage.note(raised.clone());
        let tip = stage.view().find("tip").map(|it| it.text.clone()).unwrap_or_default();
        assert!(tip.starts_with("“api” needs you."), "{tip}");
        assert_eq!(
            stage.kept.borrow().get("onboarding.tipsSeen"),
            Some(&Json::from(vec!["needsYou"]))
        );
        stage.press("tip.openInbox").unwrap();
        assert_eq!(*stage.commands.borrow(), ["inbox.show"]);
        stage.press("tip.close").unwrap();
        assert!(stage.view().find("tip").is_none());
        stage.note(raised.clone());
        assert!(stage.view().find("tip").is_none(), "seen: never again");

        // Reset, it comes again; turned off, none at all, and the setting says so.
        let start = stage.start.clone();
        stage.cx.update(|_, cx| start.update(cx, |it, cx| it.reset_tips(cx)));
        stage.note(Event::MarkRaised { mark: Mark::Failed, tab: "api".into(), id: None });
        assert!(stage.view().find("tip").is_some());
        let start = stage.start.clone();
        stage.cx.update(|_, cx| start.update(cx, |it, cx| it.turn_off_tips(cx)));
        stage.cx.run_until_parked();
        assert!(stage.view().find("tip").is_none());
        assert_eq!(stage.settings.borrow().get("general.tips"), Some(&Value::Bool(false)));
    }

    #[gpui::test]
    fn the_palette_says_its_tip_on_its_first_three_showings(cx: &mut TestAppContext) {
        let mut stage = stage(cx, Map::new());
        stage.begin(Launch::Same);
        let start = stage.start.clone();
        let key: crate::KeyOf = Rc::new(|id, _| (id == "terminal.clear").then(|| "⇧⌘K".into()));
        let tip = |stage: &mut Stage| {
            stage.cx.update(|_, cx| crate::palette_tip(start.read(cx), &key, cx))
        };
        assert_eq!(tip(&mut stage), None, "not before the palette shows");
        for showing in 1..=3 {
            stage.note(Event::PaletteOpened);
            assert_eq!(
                tip(&mut stage).as_deref(),
                Some("Clear the screen is ⇧⌘K here."),
                "{showing}"
            );
            stage.note(Event::InRepository);
            assert_eq!(tip(&mut stage), None, "only the showing just now");
        }
        assert_eq!(stage.kept.borrow().get("onboarding.paletteOpens"), Some(&Json::from(3)));
        stage.note(Event::PaletteOpened);
        assert_eq!(tip(&mut stage), None, "three showings, then never");
    }

    #[gpui::test]
    fn a_production_pane_raises_its_tip_even_past_the_limit(cx: &mut TestAppContext) {
        let mut stage = stage(cx, Map::new());
        stage.begin(Launch::Same);
        stage.note(Event::AgentTabStarted);
        assert!(stage.view().find("tip").is_some(), "this launch's one tip");
        stage.press("tip.close").unwrap();
        let production = Production::Kubernetes { context: "acme".into() };
        stage.note(Event::ProductionPane(production.clone()));
        let tip = stage.view().find("tip").map(|it| it.text.clone()).unwrap_or_default();
        assert!(tip.starts_with("This pane's kubectl points at production (acme)."), "{tip}");
        stage.press("tip.close").unwrap();
        stage.note(Event::ProductionPane(production));
        assert!(stage.view().find("tip").is_none(), "seen: never again");
    }

    #[gpui::test]
    fn the_setup_page_says_what_was_found_and_where(cx: &mut TestAppContext) {
        let mut stage = stage(cx, Map::new());
        let copied: Commands = Rc::default();
        let copies = copied.clone();
        let reset = Rc::new(RefCell::new(false));
        let resets = reset.clone();
        let (read, write) = (stage.settings.clone(), stage.settings.clone());
        let ground = crate::SetupGround {
            probe: Rc::new(|_, _| Task::ready(facts())),
            home: "/Users/someone".into(),
            read: Rc::new(move |key, _| read.borrow().get(key).cloned()),
            write: Rc::new(move |key, value, _| {
                if let Some(value) = value {
                    write.borrow_mut().insert(key.to_owned(), value);
                }
            }),
            copy: Rc::new(move |text, _, _| copies.borrow_mut().push(text)),
            new_tab: Rc::new(|_, _, _| {}),
            open_url: Rc::new(|_, _| {}),
            settings: Rc::new(|_, _, _, _| {}),
            allow_notifications: Rc::new(|_| {}),
            reset_tips: Rc::new(move |_| *resets.borrow_mut() = true),
            steps: Rc::new(|_| Default::default()),
            panels: Rc::new(|_| {
                let kubernetes =
                    KubernetesFacts { contexts: Some(2), ..KubernetesFacts::default() };
                let servers = vec![
                    LanguageServer {
                        id: "go".into(),
                        found: Some("/opt/homebrew/bin/gopls".into()),
                    },
                    LanguageServer { id: "rust".into(), found: None },
                ];
                let facts = PanelFacts {
                    kubernetes: Some(kubernetes),
                    language_servers: Some(servers),
                    ..PanelFacts::default()
                };
                Task::ready(Some(facts))
            }),
        };
        stage
            .window
            .update(&mut stage.cx, |it, window, cx| crate::show_setup(it, ground, window, cx))
            .unwrap();
        stage.cx.run_until_parked();
        let view = stage.view();
        let claude = view.find("setup.row.agent.claude").expect("a row for each agent");
        assert!(claude.states.contains(&"found".into()), "{claude:?}");
        let codex = view.find("setup.row.agent.codex").expect("a row for each agent");
        assert!(codex.states.contains(&"not found".into()), "{codex:?}");
        assert!(view.find("setup.row.agent.codex.page").is_some(), "its install page");
        assert_eq!(
            view.find("setup.steps").map(|it| it.text.clone()).as_deref(),
            Some("No step of Getting Started done yet.")
        );
        // The panels' tools: folded, and read only once opened.
        let folded = view.find("setup.panels").expect("the section");
        assert!(folded.states.contains(&"folded".into()), "{folded:?}");
        assert!(view.find("setup.row.kubectl").is_none(), "nothing read while folded");
        stage.press("setup.panels").unwrap();
        let view = stage.view();
        assert!(view.find("setup.panels").is_some_and(|it| it.states.contains(&"open".into())));
        let kubectl = view.find("setup.row.kubectl").expect("Kubernetes is on: its rows");
        assert!(kubectl.states.contains(&"problem".into()), "{kubectl:?}");
        assert!(view.find("setup.row.kubectl.copy").is_some(), "its install command");
        let contexts = view.find("setup.row.kubeconfig").map(|it| it.text.clone());
        assert_eq!(contexts.as_deref(), Some("Kubernetes — 2 contexts"));
        assert!(view.find("setup.row.docker").is_none(), "Docker off: no rows of its own");
        let servers = view.find("setup.row.languageServers").expect("the language servers' row");
        assert!(servers.text.contains("1 of 2 found"), "{servers:?}");
        let said: Vec<&str> = servers.children.iter().map(|it| it.text.as_str()).collect();
        let said = said.join("\n");
        assert!(said.contains("go — /opt/homebrew/bin/gopls"), "{said}");
        assert!(said.contains("rust — not found"), "{said}");
        stage.press("setup.panels").unwrap();
        assert!(stage.view().find("setup.row.kubectl").is_none(), "folded again: dropped");
        // Esc gives the keyboard back.
        stage.cx.simulate_keystrokes("escape");
        stage.cx.run_until_parked();
        assert!(stage.view().find("setup").is_none());
        let _ = (copied, reset);
    }
}
