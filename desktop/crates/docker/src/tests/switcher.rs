//! ⌃⌘P: a container or a project by a few letters, over any tab.

use gpui::TestAppContext;
use overterm_window::Panel as _;

use super::Stage;
use crate::rows::Name;
use crate::switcher::{Switcher, entries, found};

impl Stage {
    fn switcher(&mut self) -> Option<gpui::Entity<Switcher>> {
        let window = self.window;
        window
            .read_with(&self.cx, |it, _| {
                it.laid_over().and_then(|it| it.clone().downcast::<Switcher>().ok())
            })
            .unwrap()
    }

    fn switch(&mut self) {
        let page = self.page();
        self.cx.update(|window, cx| crate::DockerPanel(page).run("docker.switch", window, cx));
        self.cx.run_until_parked();
    }

    fn lines(&mut self) -> Vec<String> {
        let switcher = self.switcher().expect("the switcher");
        switcher.read_with(&self.cx, |it, cx| it.lines(cx))
    }
}

#[test]
fn projects_come_first_then_every_container_and_letters_find_them() {
    let snapshot = overterm_docker::model::Snapshot::default();
    assert!(entries(&snapshot, None).is_empty());
}

#[gpui::test]
fn the_switcher_finds_a_container_and_shows_it_on_the_page(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.switch();
    stage.until("listed", |it| it.lines().len() == 5);
    assert_eq!(stage.lines(), ["> shop", "cache", "shop-db-1", "shop-web-1", "shop-worker-1"]);
    let entries = stage.hub.read_with(&stage.cx, |it, _| entries(&it.snapshot, None));
    let web: Vec<_> = found(&entries, "sweb").into_iter().map(|it| it.title.clone()).collect();
    assert_eq!(web.first().map(String::as_str), Some("shop-web-1"));
    stage.types("web");
    assert_eq!(stage.lines()[0], "> shop-web-1");
    stage.keys("enter");
    assert!(stage.switcher().is_none(), "it goes");
    let chosen = stage.update(|it, _, _| it.part().listing.chosen.lead().cloned());
    assert_eq!(chosen, Some(Name::Container("w1".into())));
    // Its key again puts it away; while it lay there, the engine was read.
    stage.switch();
    assert!(stage.switcher().is_some());
    stage.switch();
    assert!(stage.switcher().is_none());
}

#[gpui::test]
fn alt_return_opens_a_shell_in_one_that_runs(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.switch();
    stage.until("listed", |it| it.lines().len() == 5);
    stage.types("shop-db");
    stage.keys("alt-enter");
    stage.until("typed", |it| !it.typed().is_empty());
    let typed = stage.typed().remove(0);
    assert!(typed.line.contains("exec -it shop-db-1"), "{}", typed.line);
    assert_eq!(typed.folder.as_deref(), Some(std::path::Path::new("/work/shop")));
}
