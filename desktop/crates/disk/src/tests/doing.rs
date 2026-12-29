//! What goes and what stays, in a real window over a home and a trash of the
//! test's own. Which system it may be done on is the core's to say.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ghostty_config::Action;
use gpui::{Context, Task, TestAppContext, Window, WindowHandle};
use overterm_disk::caches;
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Confirmation, Host, Item, Panel, Runs, Takes, Workspace};

use super::*;
use crate::around::{Around, Container, Docker, Terraform};
use crate::reads::Production;
use crate::{DISK, Disk, Hands, Link, Low};

/// The lines that were typed, none of them run, and the worktrees that were to go.
#[derive(Clone, Default)]
pub struct Hand {
    typed: Rc<RefCell<Vec<String>>>,
    removed: Rc<RefCell<Vec<PathBuf>>>,
    /// How often Docker's page was to come.
    docker: Rc<Cell<usize>>,
}

impl Hands for Hand {
    fn type_in_new_tab(
        &self,
        line: String,
        _: &mut Workspace,
        _: &mut Window,
        _: &mut Context<Workspace>,
    ) {
        self.typed.borrow_mut().push(line);
    }

    fn clean_docker(&self, _: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>) {
        self.docker.set(self.docker.get() + 1);
    }

    fn remove_worktree(
        &self,
        worktree: PathBuf,
        _: &mut Workspace,
        _: &mut Window,
        _: &mut Context<Workspace>,
    ) -> Task<bool> {
        std::fs::remove_dir_all(&worktree).unwrap();
        self.removed.borrow_mut().push(worktree);
        Task::ready(true)
    }
}

/// What a test says goes on.
#[derive(Clone, Default)]
struct Told(Arc<Mutex<(Vec<String>, Vec<Container>)>>);

impl Around for Told {
    fn inside(&self, _: &[&Path], _: Duration) -> Option<Vec<String>> {
        Some(self.0.lock().unwrap().0.clone())
    }

    fn containers(&self, _: &Docker) -> Result<Vec<Container>, String> {
        Ok(self.0.lock().unwrap().1.clone())
    }

    fn sizes(&self, docker: &Docker) -> Option<caches::Docker> {
        assert!(docker.is_on);
        Some(caches::Docker { images: 3_000_000_000, volumes: 7_000_000, ..Default::default() })
    }

    fn terraforms(&self) -> Option<Vec<Terraform>> {
        Some(Vec::new())
    }
}

struct Scripted {
    reads: Reads,
    hand: Hand,
    tabs: (Tabs, Option<PathBuf>),
    page: RefCell<Option<Entity<DiskPage>>>,
}

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut gpui::App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Result<Entity<TerminalPane>, String> {
        TerminalPane::scripted(TerminalSettings::default(), window, cx).map_err(|it| it.to_string())
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &gpui::App) -> Runs {
        Box::new(|| false)
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let disk =
            Disk::new(self.reads.clone(), self.hand.clone(), |_: &_| Wishes::default(), window, cx);
        disk.0.update(cx, |it, _| it.made_up = Some(self.tabs.clone()));
        self.page.replace(Some(disk.0.clone()));
        vec![Rc::new(disk)]
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut gpui::App) {}
}

/// A file in npm's cache, which on Windows is where `LOCALAPPDATA` says.
fn in_npms(home: &Home) -> PathBuf {
    let local = home.platform.environment().get("LOCALAPPDATA").map(PathBuf::from);
    let cache = local.map_or_else(|| home.path(".npm"), |it| it.join("npm-cache"));
    cache.join("_cacache").join("one")
}

struct Desk<'a> {
    stage: Stage<'a>,
    window: WindowHandle<Workspace>,
    hand: Hand,
    #[cfg(target_os = "macos")]
    told: Told,
}

/// The page over a window's tabs, with `shop` in front.
fn desk(cx: &mut TestAppContext) -> Desk<'_> {
    desk_where(Arc::new(|_| false), cx)
}

fn desk_where(is_production: Production, cx: &mut TestAppContext) -> Desk<'_> {
    let home = Home::new();
    let npm = in_npms(&home);
    std::fs::create_dir_all(npm.parent().unwrap()).unwrap();
    std::fs::write(npm, [3; 400_000]).unwrap();
    home.write(".gradle/caches/one", &[3; 700_000]);
    let tabs = Tabs { all: vec![home.tab("web", "code/shop", "main")], is_waiting: false };
    let tabs = (tabs, Some(home.path("code/shop")));
    cx.executor().allow_parking();
    let (hand, told) = (Hand::default(), Told::default());
    let mut reads = cx.update(|cx| home.reads(cx));
    reads.production = is_production;
    reads.around = Arc::new(told.clone());
    let host = Rc::new(Scripted { reads, hand: hand.clone(), tabs, page: RefCell::default() });
    let made = host.clone();
    let window = cx.open_window(size(px(1_300.0), px(800.0)), |window, cx| {
        Workspace::new(made, TerminalSettings::default(), true, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.update(|window, cx| {
        overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[&DISK], cx);
        window.activate_window();
    });
    let page = host.page.borrow().clone().unwrap();
    let mut stage = Stage { page, home, cx };
    stage.press(if cfg!(target_os = "macos") { "alt-cmd-v" } else { "ctrl-shift-x v" });
    stage.until_read();
    Desk {
        stage,
        window,
        hand,
        #[cfg(target_os = "macos")]
        told,
    }
}

impl Desk<'_> {
    fn asked(&mut self) -> Option<Confirmation> {
        let cx = &mut *self.stage.cx;
        self.window.update(cx, |it, _, cx| it.confirmation(cx).cloned()).unwrap()
    }

    fn rest(&mut self) {
        self.stage.until(|it| !it.read(|it| it.is_acting));
    }

    fn folders(&mut self) {
        self.stage.press("3");
        self.stage.until(|it| !it.names().is_empty());
    }

    fn tools(&mut self) {
        self.stage.press("2");
        let is_there = |it: &mut Stage<'_>| it.names().iter().any(|it| it == "npm cache");
        self.stage.until(|it| is_there(it) && it.read(|it| !it.reads.meter.is_measuring()));
    }
}

/// Off the Mac a folder isn't asked about and stays.
#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn it_says_that_folders_stay_here(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.folders();
    it.stage.choose("target");
    it.stage.press("backspace");
    assert!(it.stage.said().is_some_and(|it| it.contains("folders stay")));
    assert!(it.asked().is_none() && it.hand.typed.borrow().is_empty());
    assert!(it.stage.home.path("code/shop/target/debug/shop").exists());
}

#[gpui::test]
fn a_worktree_goes_by_the_apps_own_removal(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.stage.choose("main");
    it.stage.press("backspace");
    let said = it.stage.said().unwrap();
    assert!(said.contains("main checkout"), "{said}");
    assert!(it.hand.removed.borrow().is_empty());
    // One without a tab is the app's to ask about, and gone from the list then.
    it.stage.choose("fix/prices");
    it.stage.press("backspace");
    it.stage.until(|it| it.names() == ["- shop", "  main"]);
    assert_eq!(*it.hand.removed.borrow(), [it.stage.home.real("code").join("prices")]);
    it.rest();
    let said = it.stage.said().unwrap();
    assert!(said.contains("“fix/prices” is removed"), "{said}");
}

/// What Docker's own takes is its engine's to say and its page's to clean, everywhere.
#[gpui::test]
fn dockers_rows_lead_to_its_page(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.stage.press("2");
    it.stage.until(|it| it.names().iter().any(|it| it == "Docker images"));
    let size = |it: &mut Stage<'_>, id: &str| {
        it.read(|it| {
            let rows = it.reads.meter.list();
            rows.rows().iter().find(|it| it.cache.id == id).and_then(|it| it.size)
        })
    };
    it.stage.until(|it| size(it, "docker-images").is_some());
    assert_eq!(size(&mut it.stage, "docker-images"), Some(3_000_000_000));
    assert_eq!(size(&mut it.stage, "docker-volumes"), Some(7_000_000));
    it.stage.choose("Docker images");
    it.stage.press("c");
    it.stage.cx.run_until_parked();
    assert_eq!(it.hand.docker.get(), 1);
    assert!(it.asked().is_none() && it.hand.typed.borrow().is_empty());
}

/// It is said once, in the window in front, and leads to what could go.
#[gpui::test]
fn a_disk_that_is_almost_full_leads_here(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let window = it.window;
    let reads = it.stage.read(|it| it.reads.clone());
    let page = |it: &mut Desk<'_>| {
        window.update(it.stage.cx, |it, _, _| it.shown_page().map(|it| it.about().id)).unwrap()
    };
    let show = if cfg!(target_os = "macos") { "alt-cmd-v" } else { "ctrl-shift-x v" };
    it.stage.press(show);
    assert_eq!(page(&mut it), None);
    let low = |line, says| Low { line, says };
    let after = |it: &mut Desk<'_>, low| {
        it.stage.cx.update(|_, cx| reads.looks_after_the_disks(low, cx));
        it.stage.cx.run_until_parked();
    };
    after(&mut it, low(Some(10.0), true));
    assert!(it.stage.cx.update(|_, cx| reads.is_looked_after(cx)));
    let press = |it: &mut Stage<'_>| {
        window.update(it.cx, |it, window, cx| it.open_corner(window, cx)).unwrap();
        it.cx.run_until_parked();
        window.update(it.cx, |it, _, _| it.shown_page().is_some()).unwrap()
    };
    assert!(!press(&mut it.stage), "there is room");
    let full = |available| {
        let mut volumes = reads.guard.volumes();
        volumes[0].space.available = available;
        assert!(reads.guard.make_up(volumes));
    };
    full(8_000_000_000);
    it.stage.until(|_| {
        reads.home().is_some_and(|(home, low)| low && home.space.available == 8_000_000_000)
    });
    it.stage.until(press);
    assert_eq!(page(&mut it), Some("disk"));
    assert_eq!(it.stage.read(|it| it.section), Section::Tools);
    // Off, nobody looks any more.
    it.stage.press(show);
    after(&mut it, low(None, true));
    assert!(!it.stage.cx.update(|_, cx| reads.is_looked_after(cx)));
    assert_eq!(reads.home(), None);
}

/// A command that failed for want of room says so on its tab and in its pane, until there
/// is room again. One that failed for another reason isn't the disk's.
#[gpui::test]
fn a_command_that_the_full_disk_failed_is_marked(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let window = it.window;
    let reads = it.stage.read(|it| it.reads.clone());
    let low = |line| Low { line, says: false };
    it.stage.cx.update(|_, cx| reads.looks_after_the_disks(low(Some(10.0)), cx));
    let news: Rc<RefCell<Vec<TabId>>> = Rc::default();
    // Two tabs, of which the first isn't looked at.
    let new = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
        let tab = it.new_tab(window, cx);
        (tab, it.terminals().find(|it| it.0 == tab).unwrap().1.clone())
    };
    let (tab, terminal) = window.update(it.stage.cx, new).unwrap();
    window.update(it.stage.cx, new).unwrap();
    let told = news.clone();
    let told = move |tab, _: &mut gpui::App| told.borrow_mut().push(tab);
    it.stage.cx.update(|_, cx| reads.minds_failures(&terminal, "pane-a".into(), told, cx));
    let ends = |it: &mut Stage<'_>, says: &str, exit: i32| {
        let line = format!("\x1b]133;A\x07$ \x1b]133;C\x07{says}\r\n\x1b]133;D;{exit}\x07");
        terminal.update_in(it.cx, |it, window, cx| it.feed(line.as_bytes(), window, cx));
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(5));
            it.cx.run_until_parked();
        }
    };
    let mark = |it: &mut Stage<'_>| {
        let of = |it: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| {
            it.attention(tab).and_then(|it| it.words().map(str::to_owned))
        };
        window.update(it.cx, of).unwrap()
    };
    let word = || reads.full_word(terminal.entity_id()).map(|it| it.word.to_string());
    ends(&mut it.stage, "error: a test failed", 1);
    ends(&mut it.stage, "No space left on device", 0);
    assert_eq!((word(), mark(&mut it.stage)), (None, None));
    assert_eq!(reads.full().said_of(["pane-a"]), None);
    let room = |available| {
        let mut volumes = reads.guard.volumes();
        volumes[0].space.available = available;
        assert!(reads.guard.make_up(volumes));
    };
    room(180_000_000);
    ends(&mut it.stage, "error: a test failed", 1);
    assert_eq!(word().as_deref(), Some("disk full — 180 MB"));
    assert_eq!(mark(&mut it.stage).as_deref(), Some("disk full — 180 MB available"));
    let said = reads.full().said_of(["pane-b", "pane-a"]);
    assert_eq!(said.as_deref(), Some("disk full — 180 MB available"));
    room(5_000_000_000);
    it.stage.cx.run_until_parked();
    assert!(word().is_some(), "it is low still");
    room(60_000_000_000);
    it.stage.until(|_| word().is_none());
    it.stage.until(|it| mark(it).is_none());
    // A quota: there is room, and its screen says there is none.
    ends(&mut it.stage, "write: Disk quota exceeded", 1);
    assert_eq!(word().as_deref(), Some("disk full — 60 GB"));
    it.stage.cx.update(|_, cx| reads.show_what_could_go(&terminal, cx));
    it.stage.cx.run_until_parked();
    assert_eq!(it.stage.read(|it| it.section), Section::Tools);
    // Disk is turned off.
    it.stage.cx.update(|_, cx| reads.looks_after_the_disks(low(None), cx));
    it.stage.until(|it| word().is_none() && mark(it).is_none());
    ends(&mut it.stage, "No space left on device", 1);
    assert_eq!(word(), None);
}

#[gpui::test]
fn a_link_opens_the_checkout_from_the_inside(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.stage.press(if cfg!(target_os = "macos") { "alt-cmd-v" } else { "ctrl-shift-x v" });
    let shop = it.stage.home.real("code/shop");
    let link = Link::Checkout(shop);
    it.stage.cx.update(|window, cx| crate::show(link, window, cx));
    it.stage.until(|it| it.names().iter().any(|it| it == "target"));
    assert_eq!(it.stage.read(|it| it.section), Section::Folders);
    // With its classes, though nobody knew yet which checkouts there are.
    let checkout = it.stage.read(|it| it.opened_folder().unwrap().reading.how.checkout.clone());
    assert!(checkout.is_some());
}

mod going {
    use gpui::Modifiers;

    use super::*;

    impl Desk<'_> {
        pub fn question(&mut self) -> Confirmation {
            let window = self.window;
            self.stage.until(|it| {
                window.update(it.cx, |it, _, cx| it.confirmation(cx).is_some()).unwrap()
            });
            self.asked().unwrap()
        }

        pub fn answer(&mut self, answer: &'static str) {
            let cx = &mut *self.stage.cx;
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            let at = cx.debug_bounds(answer).unwrap_or_else(|| panic!("no {answer}")).center();
            cx.simulate_click(at, Modifiers::none());
            cx.run_until_parked();
        }

        #[cfg(target_os = "macos")]
        pub fn told(&mut self) -> (String, String) {
            self.stage.until(|it| it.cx.has_pending_prompt());
            self.stage.cx.pending_prompt().unwrap()
        }

        pub fn has(&self, path: &str) -> bool {
            self.stage.home.path(path).exists()
        }

        /// The names in the test's own trash.
        pub fn trash(&self) -> Vec<String> {
            let home = self.stage.home.platform.folders().path(Folder::Home);
            let all = std::fs::read_dir(home.parent().unwrap().join("trash"));
            let names = all.into_iter().flatten().map(|it| it.unwrap().file_name());
            let mut names: Vec<String> =
                names.map(|it| it.to_string_lossy().into_owned()).collect();
            names.sort();
            names
        }
    }

    #[gpui::test]
    fn a_tools_command_is_typed_and_its_folder_moved(cx: &mut TestAppContext) {
        let mut it = desk(cx);
        it.tools();
        it.stage.choose("npm cache");
        it.stage.press("c");
        let asked = it.question();
        assert!(asked.lines.iter().any(|it| it == "npm cache clean --force"), "{asked:?}");
        it.answer("say yes");
        it.rest();
        assert_eq!(*it.hand.typed.borrow(), ["npm cache clean --force"]);
        assert!(in_npms(&it.stage.home).exists() && it.trash().is_empty());
        it.stage.choose("Gradle caches");
        it.stage.press("c");
        assert!(it.question().title.contains("Gradle caches"));
        it.answer("say yes");
        it.rest();
        assert!(!it.has(".gradle/caches") && it.trash().len() == 1);
        assert!(it.stage.said().unwrap().starts_with("Gradle caches: 1 item moved"));
    }

    #[gpui::test]
    fn several_tools_are_asked_about_once(cx: &mut TestAppContext) {
        let mut it = desk(cx);
        it.tools();
        it.stage.choose("npm cache");
        it.stage.page.update(it.stage.cx, |it, cx| {
            it.part_mut().listing.chosen.toggle(At::Tool("gradle".into()));
            cx.notify();
        });
        it.stage.press("c");
        it.question();
        it.answer("say yes");
        it.rest();
        assert_eq!(it.hand.typed.borrow().len(), 1);
        assert!(!it.has(".gradle/caches") && it.trash().len() == 1);
    }
}

/// What a scan listed goes on a Mac alone.
#[cfg(target_os = "macos")]
mod folders_going {
    use super::*;

    const TARGET: &str = "code/shop/target/debug/shop";

    #[gpui::test]
    fn a_folder_goes_once_it_was_said_yes_to(cx: &mut TestAppContext) {
        let mut it = desk(cx);
        it.folders();
        it.stage.choose("target");
        it.stage.press("backspace");
        let asked = it.question();
        assert!(asked.title.contains("target"), "{}", asked.title);
        assert!(asked.is_destructive);
        it.answer("say no");
        it.rest();
        assert!(it.has(TARGET) && it.trash().is_empty(), "a no is a no");
        // Return is no yes to it.
        it.stage.press("backspace");
        it.question();
        it.stage.press("enter");
        it.rest();
        assert!(it.has(TARGET) && it.trash().is_empty());
        it.stage.press("backspace");
        it.question();
        it.answer("say yes");
        it.rest();
        assert!(!it.has("code/shop/target") && it.has("code/shop/src/main.rs"));
        assert_eq!(it.trash().len(), 1);
        let said = it.stage.said().unwrap();
        assert!(said.starts_with("“target” moved to the Trash — 2.4 MB"), "{said}");
        it.stage.until(|it| !it.names().contains(&"target".to_owned()));
    }

    #[gpui::test]
    fn what_begins_to_run_before_the_yes_keeps_it(cx: &mut TestAppContext) {
        let mut it = desk(cx);
        it.folders();
        it.stage.choose("target");
        it.stage.press("backspace");
        it.question();
        it.told.0.lock().unwrap().0 = vec!["shop (pid 7)".into()];
        it.answer("say yes");
        let (title, why) = it.told();
        assert_eq!(title, "Not moved to the Trash");
        assert!(why.contains("shop (pid 7)"), "{why}");
        it.rest();
        assert!(it.has(TARGET) && it.trash().is_empty());
        // And at once, where it runs before the question.
        it.stage.cx.simulate_prompt_answer("OK");
        it.stage.press("backspace");
        let (_, why) = it.told();
        assert!(why.contains("shop (pid 7)") && it.asked().is_none(), "{why}");
    }

    #[gpui::test]
    fn a_container_that_mounts_it_keeps_it(cx: &mut TestAppContext) {
        let mut it = desk(cx);
        let mounts = vec![it.stage.home.real("code/shop/node_modules")];
        it.told.0.lock().unwrap().1 = vec![Container { name: "web-1".into(), mounts }];
        it.folders();
        it.stage.choose("node_modules");
        it.stage.press("backspace");
        let (_, why) = it.told();
        assert!(why.contains("web-1") && it.asked().is_none(), "{why}");
        assert!(it.has("code/shop/node_modules"));
    }

    #[gpui::test]
    fn sources_are_refused_unasked(cx: &mut TestAppContext) {
        let mut it = desk(cx);
        it.folders();
        it.stage.choose("src");
        it.stage.press("backspace");
        assert!(it.stage.said().is_some_and(|it| it.contains("src")));
        assert!(it.asked().is_none() && !it.stage.read(|it| it.is_acting));
    }

    #[gpui::test]
    fn what_is_ticked_goes_with_one_question(cx: &mut TestAppContext) {
        let mut it = desk(cx);
        it.folders();
        for name in ["target", "node_modules"] {
            it.stage.choose(name);
            it.stage.press("x");
        }
        it.stage.press("backspace");
        let asked = it.question();
        let lines = asked.lines.join("\n");
        assert!(lines.contains("target") && lines.contains("node_modules"), "{lines}");
        // Dependencies, where a tab is open.
        assert_eq!(asked.typed.as_deref(), Some("2 folders"));
        it.stage.cx.simulate_input("2 folders");
        it.answer("say yes");
        it.rest();
        assert!(!it.has("code/shop/target") && !it.has("code/shop/node_modules"));
        assert_eq!(it.trash().len(), 2);
        assert!(it.stage.said().unwrap().starts_with("2 folders moved to the Trash"));
        assert!(it.stage.read(|it| it.ticked.rows.is_empty()));
    }

    #[gpui::test]
    fn build_output_alone_is_deleted_for_good(cx: &mut TestAppContext) {
        let mut it = desk(cx);
        it.folders();
        let delete = |it: &mut Desk<'_>, name: &str| {
            it.stage.choose(name);
            let page = it.stage.page.clone();
            it.stage.cx.update(|window, cx| {
                page.update(cx, |it, cx| it.delete_chosen(window, cx));
            });
        };
        for name in ["node_modules", "src"] {
            delete(&mut it, name);
            assert!(it.stage.said().is_some(), "{name}");
            assert!(it.asked().is_none() && !it.stage.read(|it| it.is_acting), "{name}");
        }
        delete(&mut it, "target");
        let asked = it.question();
        assert_eq!(asked.title.as_ref(), "Delete “target” permanently?");
        assert_eq!(asked.typed.as_deref(), Some("target"));
        // Not before its name is there.
        it.answer("say yes");
        assert!(it.asked().is_some() && it.has(TARGET));
        // What begins to run keeps it.
        it.told.0.lock().unwrap().0 = vec!["shop (pid 7)".into()];
        it.stage.cx.simulate_input("target");
        it.answer("say yes");
        let (title, why) = it.told();
        assert!(title == "Not deleted" && why.contains("shop (pid 7)"), "{title}: {why}");
        it.stage.cx.simulate_prompt_answer("OK");
        it.rest();
        assert!(it.has(TARGET));
        it.told.0.lock().unwrap().0.clear();
        delete(&mut it, "target");
        it.question();
        it.stage.cx.simulate_input("target");
        it.answer("say yes");
        it.rest();
        assert!(!it.has("code/shop/target") && it.has("code/shop/src/main.rs"));
        assert!(it.trash().is_empty(), "it isn’t in the trash");
        let said = it.stage.said().unwrap();
        assert!(said.starts_with("“target” is deleted — about 2.4 MB freed"), "{said}");
    }

    /// One that is production, or may be, has its name typed.
    #[gpui::test]
    fn a_checkout_with_a_production_root_is_typed(cx: &mut TestAppContext) {
        let shop = |it: &Path| it.ends_with("shop");
        let mut it = desk_where(Arc::new(shop), cx);
        it.folders();
        it.stage.choose("target");
        it.stage.press("backspace");
        let typed = it.question().typed.expect("something is typed");
        it.answer("say yes");
        assert!(it.asked().is_some() && it.has(TARGET), "it is asked still");
        it.stage.cx.simulate_input(&typed);
        it.answer("say yes");
        it.rest();
        assert!(!it.has("code/shop/target"));
    }
}
