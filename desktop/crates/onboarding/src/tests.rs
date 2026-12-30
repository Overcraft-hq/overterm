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
        not_found: vec![Panel::Kubernetes],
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
