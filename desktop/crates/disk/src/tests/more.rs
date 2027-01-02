//! Folders of the person's own choice, the treemap, Volume, Agents and What Grew.

use gpui::{Modifiers, TestAppContext, point, px};
use jiff::{SignedDuration, Timestamp};
use overterm_disk::grew::{Checkpoint, Sizes};
use overterm_disk::rules::Class;
use overterm_disk::snapshots::Snapshots;

use super::*;

fn folders(cx: &mut TestAppContext) -> Stage<'_> {
    let mut it = open(cx);
    it.until_read();
    it.press("3");
    it.until(|it| !it.names().is_empty());
    it
}

fn chosen(it: &mut Stage<'_>) -> Vec<String> {
    it.read(|it| it.chosen_rows().into_iter().map(name).map(|it| it.trim().to_owned()).collect())
}

#[gpui::test]
fn a_home_is_scanned_when_asked_and_not_again_by_itself(cx: &mut TestAppContext) {
    let mut it = folders(cx);
    it.home.write("Documents/secret", &[1; 2_000_000]);
    it.home.write("films/one", &[1; 3_000_000]);
    it.page.update(it.cx, |it, cx| it.scan_home(cx));
    it.until(|it| it.names().iter().any(|it| it == "films"));
    let names = it.names();
    // Only a Mac asks before somebody looks into those.
    let is_mac = cfg!(target_os = "macos");
    assert_eq!(names.iter().any(|it| it == "Documents"), !is_mac, "{names:?}");
    assert_eq!(names.iter().any(|it| it.starts_with("Not read: Documents")), is_mac);
    let classes = it.read(|it| it.opened_folder().unwrap().reading.how.checkout.clone());
    assert_eq!(classes, None);
    // Nothing of it is ticked, and there is no map of it.
    it.choose("films");
    for key in ["x", "m"] {
        it.press(key);
        assert!(it.said().is_some_and(|it| it.contains("checkout")), "{key}");
    }
    assert!(it.read(|it| it.ticked.rows.is_empty() && !it.map_is_shown()));
    // Hidden and back, it is what was read, and r reads it again.
    for is_shown in [false, true] {
        it.page.update(it.cx, |it, cx| it.set_shown(is_shown, cx));
        it.cx.run_until_parked();
    }
    assert!(wanted(&mut it).is_empty());
    it.until(|it| it.names().iter().any(|it| it == "films"));
    it.home.write("music/one", &[1; 3_500_000]);
    it.press("r");
    it.until(|it| it.names().iter().any(|it| it == "music"));
    assert_eq!(wanted(&mut it).len(), 1);
}

#[gpui::test]
fn a_folder_in_a_checkout_has_its_classes(cx: &mut TestAppContext) {
    let mut it = folders(cx);
    let target = it.home.path("code/shop/target");
    it.page.update(it.cx, |it, cx| it.scan_folder(target, cx));
    it.until(|it| it.names() == ["debug"]);
    let class = it.read(|it| match it.row(0) {
        Some(Row::Folder(it)) => it.row.class,
        _ => None,
    });
    assert_eq!(class, Some(Class::Build));
    let open = it.read(|it| it.open.clone().unwrap());
    assert_eq!(open.root, it.home.real("code/shop"));
}

#[gpui::test]
fn what_changed_is_told_against_the_scan_before(cx: &mut TestAppContext) {
    let mut it = folders(cx);
    assert!(it.read(|it| it.opened_folder().unwrap().compared.before.is_none()));
    it.page.update(it.cx, |it, cx| it.toggle_changes(cx));
    it.cx.run_until_parked();
    it.until(|it| it.names().is_empty());
    assert!(it.read(DiskPage::no_folders).starts_with("No earlier scan"));
    it.home.write("code/shop/target/release/shop", &vec![1; 110 << 20]);
    it.press("r");
    it.until(|it| it.names() == ["target/release — new"]);
    // ↩ goes there, among what is in it.
    it.choose("target/release — new");
    it.press("enter");
    it.until(|it| !it.read(|it| it.shows_changes));
    let shown = it.read(|it| it.open.clone().unwrap().shown);
    assert!(shown.ends_with("target/release"), "{shown:?}");
    let kept = it.read(|it| it.reads.kept.clone());
    let is_kept = |it: std::fs::DirEntry| it.file_name().to_string_lossy().starts_with("bigfiles-");
    assert!(std::fs::read_dir(kept).unwrap().flatten().any(is_kept), "a checkout’s are kept");
}

#[gpui::test]
fn the_treemap_is_a_picture_of_the_list(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.until_read();
    it.press("m");
    assert!(it.said().is_some_and(|it| it.contains("open one in Folders")));
    it.choose("main");
    it.press("m");
    it.until(|it| it.names().first().is_some_and(|it| it == "target"));
    assert!(it.read(DiskPage::map_is_shown));
    it.cx.update(|window, _| window.refresh());
    it.cx.run_until_parked();
    // Over all of it, the largest at the top left.
    let place = it.read(|it| it.map_at.get());
    assert!(place.size.width > px(500.0) && place.size.height > px(100.0), "{place:?}");
    it.cx.simulate_click(place.origin + point(px(10.0), px(10.0)), Modifiers::none());
    it.cx.run_until_parked();
    assert_eq!(chosen(&mut it), ["target"]);
    it.press("right");
    assert_eq!(chosen(&mut it), ["node_modules"]);
    it.press("left");
    assert_eq!(chosen(&mut it), ["target"]);
    it.press("enter");
    it.until(|it| it.names() == ["debug"]);
    assert!(it.read(DiskPage::map_is_shown), "each folder has its own");
    it.press("m");
    assert!(!it.read(DiskPage::map_is_shown));
}

#[gpui::test]
fn volume_says_what_it_does_not_know(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.until_read();
    it.press("4");
    let figures = |it: &DiskPage| -> Vec<(String, String)> {
        let all = it.figures(&it.reads.guard.volumes()[0]).into_iter();
        all.map(|(name, value, _)| (name.to_owned(), value)).collect()
    };
    let of = |all: &[(String, String)], name: &str| -> String {
        all.iter().find(|it| it.0 == name).unwrap().1.clone()
    };
    let all = it.read(figures);
    assert_eq!(of(&all, "Available"), "210 GB");
    assert_eq!(of(&all, "Used"), "290 GB");
    // The tools weren’t measured.
    assert!(of(&all, "Listed here").starts_with('≥') && of(&all, "Elsewhere").starts_with('≤'));
    // Nobody asks the system for its snapshots in a test, and there is no row.
    assert!(it.read(|it| it.snapshots == Some(Snapshots::Absent)));
    for key in ["/", "S", "backspace"] {
        it.press(key);
        assert_eq!(it.said().as_deref(), Some(crate::volume::NO_ROWS), "{key}");
    }
}

#[gpui::test]
fn agents_keep_theirs(cx: &mut TestAppContext) {
    let home = Home::new();
    let shop = overterm_disk::agents::project_folder(&home.real("code/shop"));
    home.write(&format!(".claude/projects/{shop}/one.jsonl"), &[1; 300_000]);
    home.write(".codex/sessions/2026/12/01/one.jsonl", &[1; 200_000]);
    let tabs = Tabs { all: vec![home.tab("web", "code/shop", "main")], is_waiting: false };
    let mut it = open_with(home, tabs, Some("code/shop"), wishes(), cx);
    it.until_read();
    assert!(!it.read(|it| it.looks_at().1));
    it.press("5");
    it.until(|it| it.names().len() == 2 && !it.read(|it| it.reads.agents.is_measuring()));
    assert_eq!(it.names(), ["Claude Code · shop · main", "Codex · 2026-12"]);
    it.choose("Codex · 2026-12");
    for key in ["backspace", "c", "enter"] {
        it.press(key);
        assert!(it.said().is_some(), "{key}");
    }
    assert!(it.home.path(".codex/sessions/2026/12/01/one.jsonl").exists());
    it.press("1");
    assert!(!it.read(|it| it.looks_at().1));
}

#[gpui::test]
fn what_grew_is_told_since_a_checkpoint(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.until_read();
    let hour = SignedDuration::from_hours(1);
    let shop = it.home.real("code/shop");
    let (kept, folder) = it.read(|it| (it.reads.checkpoints.clone(), it.reads.kept.clone()));
    let then = |hours: i32, build: u64| Checkpoint {
        at: Timestamp::now() - hour * hours,
        checkouts: vec![Sizes {
            path: shop.clone(),
            name: "shop · main".into(),
            by_class: [(Class::Build, build)].into(),
            total: build,
        }],
        tools: None,
        agents: None,
        elsewhere: None,
    };
    for (hours, build) in [(50, 900_000_000), (30, 700_000_000)] {
        assert!(kept.take(then(hours, build), &folder, true));
    }
    it.press("6");
    it.until(|it| !it.names().is_empty());
    assert_eq!(it.names(), ["shop · main — Build output"]);
    let delta = |it: &DiskPage| match it.row(0) {
        Some(Row::Grew(line)) => line.delta().unwrap(),
        _ => 0,
    };
    let near = |delta: i64, to: i64| (delta - to).abs() < 1_000_000;
    let now = it.read(delta);
    assert!(near(now, -697_600_000), "{now}");
    it.press("<");
    it.until(|it| near(it.read(delta), -897_600_000));
    it.press("<");
    assert!(it.said().is_some_and(|it| it.contains("earliest")));
    assert_eq!(wanted(&mut it).len(), 2, "all of the checkouts");
    assert!(it.read(|it| it.looks_at().0 && it.looks_at().1));
    it.choose("shop · main — Build output");
    it.press("enter");
    it.until(|it| chosen(it) == ["main"]);
    assert_eq!(section(&mut it), Section::Checkouts);
}

#[gpui::test]
fn a_checkpoint_is_of_what_was_read(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.until_read();
    let (kept, folder) = it.read(|it| (it.reads.checkpoints.clone(), it.reads.kept.clone()));
    it.page.update(it.cx, |it, cx| it.set_shown(false, cx));
    it.until(|_| kept.list(&folder, true).list().len() == 1);
    let all = kept.list(&folder, true);
    let names: Vec<&str> = all.list()[0].checkouts.iter().map(|it| &*it.name).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(all.list()[0].tools.is_none(), "nobody measured them");
    assert!(folder.join("checkpoints.json").exists());
}

#[gpui::test]
fn without_the_wish_nothing_is_kept(cx: &mut TestAppContext) {
    let home = Home::new();
    let tabs = Tabs { all: vec![home.tab("web", "code/shop", "main")], is_waiting: false };
    let wishes = Rc::new(|_: &_| Wishes { history: false, ..Wishes::default() });
    let mut it = open_with(home, tabs, Some("code/shop"), wishes, cx);
    it.until_read();
    let (kept, folder) = it.read(|it| (it.reads.checkpoints.clone(), it.reads.kept.clone()));
    let file = folder.join("checkpoints.json");
    it.page.update(it.cx, |it, cx| it.set_shown(false, cx));
    it.until(|_| kept.list(&folder, false).list().len() == 1);
    assert!(!file.exists());
}
