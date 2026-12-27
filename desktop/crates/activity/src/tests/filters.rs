//! The filters with a name.

use super::verbs::{Desk, desk};
use super::*;
use crate::filters::Filters;
use crate::typed::Typed;

impl Desk {
    pub fn typed(&mut self) -> Option<Entity<Typed>> {
        let view = self.window.read_with(&self.cx, |it, _| it.laid_over().cloned()).unwrap();
        view.and_then(|it| it.downcast().ok())
    }

    pub fn why(&mut self) -> Option<String> {
        self.typed()?.read_with(&self.cx, |it, _| it.why().map(str::to_owned))
    }

    /// Its lines, once it is opened by a press beside the filter.
    fn menu(&mut self) -> Vec<String> {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        let at = self.cx.debug_bounds("saved filters").unwrap().center();
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
        self.window.read_with(&self.cx, |it, cx| it.menu_labels(cx)).unwrap().unwrap_or_default()
    }

    /// Chooses a line of it by the keys.
    fn picks(&mut self, label: &str) {
        let lines = self.menu();
        let is_one = |it: &&String| *it != "-" && !it.starts_with('(');
        let at = lines.iter().filter(is_one).position(|it| it == label);
        let at = at.unwrap_or_else(|| panic!("no {label} in {lines:?}"));
        (0..=at).for_each(|_| self.cx.simulate_keystrokes("down"));
        self.cx.simulate_keystrokes("enter");
        self.cx.run_until_parked();
    }

    fn names_of_filters(&mut self) -> Vec<String> {
        let all = self.reads.filters.clone();
        all.read_with(&self.cx, |it, _| it.all().iter().map(|it| it.name.clone()).collect())
    }
}

#[gpui::test]
fn one_is_saved_by_a_name_shown_and_removed(cx: &mut TestAppContext) {
    let platform = Platform::isolated(App::PREVIEW).unwrap();
    let path = platform.folders().path(overterm_platform::Folder::Support).join("filters.json");
    let mut it = desk(cx);
    let filters = it.reads.filters.clone();
    filters.update(&mut it.cx, |it, cx| *it = Filters::over(path.clone(), cx));
    it.until(|it| it.names_of_filters().len() == 5);
    assert_eq!(it.menu()[0], "(Save This Filter…)");
    it.cx.simulate_keystrokes("escape");
    it.page.update(&mut it.cx, |it, cx| it.set_filter(" name:node ", cx));
    it.picks("Save This Filter…");
    assert_eq!(it.typed().unwrap().read_with(&it.cx, |it, _| it.title()), "Save This Filter");
    // One of Overterm's own names: why not, and it stays to be changed.
    it.cx.simulate_input("Strays");
    it.cx.simulate_keystrokes("enter");
    it.until(|it| it.why().is_some());
    assert!(it.why().unwrap().contains("one of Overterm’s own"));
    it.cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    it.cx.simulate_input("  ");
    assert_eq!(it.why(), None);
    it.cx.simulate_keystrokes("enter");
    it.until(|it| it.why().is_some());
    it.cx.simulate_input("nodes");
    it.cx.simulate_keystrokes("enter");
    it.until(|it| it.typed().is_none());
    it.until(|it| it.names_of_filters().iter().any(|it| it == "nodes"));
    // Another run of the app has it too, and it shows what it showed.
    it.page.update(&mut it.cx, |it, cx| it.go(Section::Listening, cx));
    it.picks("nodes — Processes · name:node");
    it.read(|it| {
        assert_eq!((it.section, it.part().filter.as_str()), (Section::Processes, "name:node"));
    });
    let again = it.cx.update(|_, cx| cx.new(|cx| Filters::over(path.clone(), cx)));
    it.until(|it| again.read_with(&it.cx, |it, _| it.all().len() == 6));
    let id = again.read_with(&it.cx, |it, _| it.all().last().unwrap().id.clone());
    it.page.update(&mut it.cx, |it, cx| it.remove_filter(id, cx));
    it.until(|it| it.names_of_filters().len() == 5);
}
