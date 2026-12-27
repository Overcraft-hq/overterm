use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use jiff::{SignedDuration, Timestamp};
use overterm_platform::Folder;

use super::answers::ForAgents;
use super::*;
use crate::census::{Census, How, Reading};
use crate::checkout::{Checkout, Figures};
use crate::classify::Classes;
use crate::cleaner::Cleaner;
use crate::git::Git;
use crate::git::tests::Repository;
use crate::guard::Guard;
use crate::question::Question;
use crate::reclaim::Live;
use crate::rules::Class;
use crate::space::{Line, Space, Volume};
use crate::tree::Folder as Tree;
use crate::tree::tests::{folder, scan};

const MB: u64 = 1_000_000;
const GB: u64 = 1_000 * MB;

fn plain() -> ForAgents {
    let home = PathBuf::from("/home/ann");
    ForAgents { hide: Box::new(|text| text.replace("hunter2", "•••")), home }
}

fn volume(name: Option<&str>, available: u64, plain: u64) -> Volume {
    let space = Space { available, total: 494 * GB, plain: Some(plain) };
    Volume { id: 1, name: name.map(str::to_owned), space, patient: None }
}

#[test]
fn a_folder_is_named_from_the_checkout_on() {
    for (said, meant) in
        [("./web/", "web"), ("/web/.next", "web/.next"), (".", ""), ("web//a/./b", "web/a/b")]
    {
        assert_eq!(from_top(said).as_deref(), Some(meant), "{said}");
    }
    for said in ["../other", "web/../../etc", "web/..", "~/Library", "~"] {
        assert_eq!(from_top(said), None, "{said}");
    }
}

#[test]
fn a_call_is_read_and_what_it_says_checked() {
    let read = Request::read;
    assert_eq!(read("disk_free", &json!({})), Ok(Request::Read(About::Room)));
    assert_eq!(read("disk_worktrees", &Value::Null), Ok(Request::Read(About::Worktrees)));
    let checkout = |inside: &str, limit| {
        Ok(Request::Read(About::Checkout { inside: inside.to_owned(), limit }))
    };
    assert_eq!(read("disk_checkout", &json!({})), checkout("", 20));
    assert_eq!(read("disk_checkout", &json!({"path": "./web", "limit": 3})), checkout("web", 3));
    for (arguments, why) in [
        (json!({"path": "../elsewhere"}), "never .."),
        (json!({"path": 4}), "never .."),
        (json!({"limit": 500}), "from 1 to 100"),
        (json!({"limit": 0}), "from 1 to 100"),
        (json!({"limit": 2.5}), "from 1 to 100"),
    ] {
        assert!(read("disk_checkout", &arguments).unwrap_err().contains(why), "{arguments}");
    }
    let moved = json!({"paths": ["dist", "./dist/", "web/.next"]});
    assert_eq!(
        read("disk_trash", &moved),
        Ok(Request::Move(vec!["dist".to_owned(), "web/.next".to_owned()]))
    );
    let eleven = vec!["dist"; 11];
    for (arguments, why) in [
        (json!({}), "1 to 10 folders"),
        (json!({"paths": []}), "1 to 10 folders"),
        (json!({"paths": eleven}), "1 to 10 folders"),
        (json!({"paths": "dist"}), "1 to 10 folders"),
        (json!({"paths": ["."]}), "the checkout itself"),
        (json!({"paths": ["dist", "../x"]}), "never .."),
        (json!({"paths": ["a\u{202E}b"]}), "“a\\u{202E}b” has a control or direction character"),
        (json!({"paths": ["a\nb"]}), "“a\\u{A}b” has a control or direction character"),
    ] {
        assert!(read("disk_trash", &arguments).unwrap_err().contains(why), "{arguments}");
    }
    assert!(read("disk_clean", &json!({})).unwrap_err().starts_with("Unknown tool: disk_clean."));
}

#[test]
fn one_tool_asks_to_move_and_none_deletes() {
    let names = |may_move| -> Vec<String> {
        let list = list(may_move);
        list.iter().map(|tool| tool["name"].as_str().unwrap().to_owned()).collect()
    };
    let reading = ["disk_free", "disk_checkout", "disk_worktrees"];
    assert_eq!(names(false), reading);
    assert_eq!(names(true)[..3], reading);
    assert_eq!(names(true)[3..], ["disk_trash"]);
    for name in names(true) {
        assert!(Request::is_named(&name));
        assert!(Request::read(&name, &json!({"paths": ["dist"]})).is_ok(), "{name}");
    }
    assert!(instructions(true).contains("disk_trash asks the person"));
    assert!(!instructions(false).contains("disk_trash"));
}

#[test]
fn the_room_with_the_line_and_what_the_tab_says() {
    let out = plain();
    let line = Some(Line { gigabytes: 10.0 });
    let full = volume(Some("Macintosh HD"), 180 * MB, 150 * MB);
    let answer = out.room(Some(&full), line, Some("disk full — 180 MB available"));
    let text = answer.text();
    assert!(text.starts_with("Macintosh HD: 180 MB available of 494 GB"), "{text}");
    assert!(text.contains("Under half the low-space line (10 GB)"), "{text}");
    assert!(text.contains("This tab: disk full — 180 MB available"), "{text}");
    assert!(text.ends_with("the Disk page offers it.") && !answer.is_error(), "{text}");
    let roomy = out.room(Some(&volume(None, 80 * GB, 80 * GB)), line, None);
    assert!(roomy.text().starts_with("80 GB available of 494 GB. Above the low-space line"));
    assert!(roomy.text().contains("no command here has failed"));
    assert!(out.room(None, line, None).text().contains("couldn’t be read just now"));
}

/// `own`: what isn't in its folders.
fn sized(name: &str, own: u64, folders: Vec<Tree>) -> Tree {
    let inside: u64 = folders.iter().map(|folder| folder.size).sum();
    folder(name, own + inside, folders)
}

fn reading(root: Tree, classes: &[(&str, Class)]) -> Reading {
    let by_path = classes.iter().map(|(path, class)| (PathBuf::from(path), *class)).collect();
    let classes = Classes { by_path, is_read: true, ..Classes::default() };
    Reading::new(scan("/w/shop", root), classes, How::checkout("/w/shop"), Default::default())
}

fn shop() -> Reading {
    let web = vec![
        sized(".next", 1_400 * MB, vec![]),
        sized("node_modules", 900 * MB, vec![sized("dist", 100 * MB, vec![])]),
    ];
    let folders = vec![
        sized("web", 0, web),
        sized("target", 6_100 * MB, vec![]),
        sized("node_modules", 3_900 * MB, vec![]),
        sized("assets", 70 * MB, vec![]),
        sized("inner", 0, vec![sized("target", 2 * GB, vec![])]),
    ];
    let classes = [
        ("/w/shop/web/.next", Class::Build),
        ("/w/shop/web/node_modules", Class::Dependencies),
        ("/w/shop/web/node_modules/dist", Class::Build),
        ("/w/shop/target", Class::Build),
        ("/w/shop/node_modules", Class::Dependencies),
        ("/w/shop/inner/target", Class::Build),
    ];
    reading(sized("shop", 0, folders), &classes)
}

fn known(paths: &[&str]) -> Vec<Checkout> {
    let one = |path: &&str| Checkout {
        path: path.into(),
        repository: "/w/shop".into(),
        ..Checkout::default()
    };
    paths.iter().map(one).collect()
}

#[test]
fn a_checkout_by_class_the_largest_first() {
    let out = plain();
    let known = known(&["/w/shop", "/w/shop/inner"]);
    let say = |inside: &str, limit| {
        let reading = shop();
        let answer =
            out.checkout(Path::new("/w/shop"), Some(&reading), &known, (inside, limit), false);
        answer.text().to_owned()
    };
    let text = say("", 20);
    assert!(text.starts_with("shop: 12.5 GB; what removing it all frees isn’t known"), "{text}");
    let line = |start: &str| text.lines().find(|line| line.starts_with(start));
    assert_eq!(
        line("Build output"),
        Some("Build output (a build makes it again): target/ 6.1 GB; web/.next/ 1.4 GB"),
        "without the other checkout’s, and what lies in dependencies goes with them"
    );
    assert!(line("Dependencies").unwrap().contains("node_modules/ 3.9 GB; web/node_modules/ 1 GB"));
    assert!(line("Other, not recognised").unwrap().ends_with("assets/ 70 MB"), "{text}");
    assert!(!text.contains("/w/"), "no path of the computer: {text}");
    let narrow = say("web", 1);
    assert!(narrow.contains("Only what is inside web/:"), "{narrow}");
    assert!(narrow.contains("web/.next/ 1.4 GB") && !narrow.contains("target/"), "{narrow}");
    assert!(!narrow.contains("web/node_modules/"), "the limit is for all classes: {narrow}");
    assert!(say("src", 5).contains("No build output, dependencies or caches"), "{}", say("src", 5));
    let one = say("", 1);
    assert!(one.contains("target/ 6.1 GB; and 1 more"), "{one}");
}

#[test]
fn what_isnt_whole_or_isnt_there_is_said() {
    let out = plain();
    let top = Path::new("/w/shop");
    let none = out.checkout(top, None, &[], ("", 20), true);
    assert!(none.text().contains("still being measured") && !none.is_error());
    let mut partial = shop();
    partial.scan.is_partial = true;
    partial.scan.at = Timestamp::now() - SignedDuration::from_secs(90);
    let text = out.checkout(top, Some(&partial), &[], ("", 20), true).text().to_owned();
    assert!(text.contains("the read stopped at its bound"), "{text}");
    assert!(text.contains("Read 9") && text.contains("Being measured again now."), "{text}");
}

#[test]
fn what_leaves_is_masked_and_short() {
    let out = plain();
    let folders = vec![sized("hunter2", GB, vec![])];
    let one = reading(sized("shop", 0, folders), &[("/w/shop/hunter2", Class::Build)]);
    let answer = out.checkout(Path::new("/w/shop"), Some(&one), &[], ("", 20), false);
    assert!(!answer.text().contains("hunter2") && answer.text().contains("•••/ 1 GB"));
    let long = out.refused(&"é".repeat(20_000));
    assert!(long.is_error());
    assert_eq!(long.text().chars().count(), 8_000 + "\n… cut at 8,000 characters.".chars().count());
    let why = "“x” is in /w/shop/target, not in /w/shop, of /home/ann/w";
    let said = out.without_paths(why, Path::new("/w/shop"));
    assert_eq!(said, "“x” is in target, not in ., of ~/w");
}

#[test]
fn worktrees_by_name_with_their_totals_alone() {
    let now: Timestamp = "2026-12-01T12:00:00Z".parse().unwrap();
    let figures = |size, frees, days: i64| {
        let changed = Some(now - SignedDuration::from_hours(24 * days));
        Some(Figures { size, frees, changed, ..Figures::default() })
    };
    let one = |path: &str, branch: &str| Checkout {
        path: path.into(),
        branch: Some(branch.to_owned()),
        ..Checkout::default()
    };
    let main = Checkout { is_main: true, tabs: vec!["a".into()], ..one("/w/shop", "main") };
    let fix = Checkout {
        merged: Some("merged into main".to_owned()),
        agent: Some("Claude".to_owned()),
        ..one("/w/fix", "feat/x")
    };
    let old = one("/w/old", "old");
    let rows = [
        (&main, figures(14_200 * MB, Some(9_800 * MB), 0)),
        (&fix, figures(3 * GB, None, 3)),
        (&old, None),
    ];
    let answer = plain().worktrees("shop", &rows, Path::new("/w/fix"), now);
    let lines: Vec<&str> = answer.text().lines().collect();
    assert_eq!(
        lines[..4],
        [
            "Worktrees of shop (3):",
            "main (main checkout): 14.2 GB, frees about 9.8 GB, used today, a tab is open in it",
            "feat/x (yours, made by Claude): 3 GB, used 3 d ago, merged (merged into main), no tab \
             open",
            "old: not measured yet, no tab open",
        ]
    );
    assert!(!answer.text().contains("/w/"));
}

/// The windows of a test.
struct Made {
    /// The agent's own, and another inside it.
    checkouts: Vec<Checkout>,
    has_a_tab: Arc<AtomicBool>,
    is_busy: Arc<AtomicBool>,
    marked: Marked,
}

/// Those that the person marked as production.
type Marked = Arc<Mutex<HashSet<PathBuf>>>;

impl Scene for Made {
    fn checkouts(&self) -> Vec<Checkout> {
        let mut checkouts = self.checkouts.clone();
        if self.has_a_tab.load(Ordering::Relaxed) {
            checkouts[0].tabs.push("agent".to_owned());
        }
        checkouts
    }

    fn production(&self) -> HashSet<PathBuf> {
        self.marked.lock().unwrap().clone()
    }

    fn live(&self, _: &Path) -> Option<Live> {
        let mut live = Live::quiet(Timestamp::now());
        if self.is_busy.load(Ordering::Relaxed) {
            live.processes = Some(vec!["cargo (pid 4)".to_owned()]);
        }
        Some(live)
    }
}

struct Desk {
    shop: Repository,
    agents: Agents,
    has_a_tab: Arc<AtomicBool>,
    is_busy: Arc<AtomicBool>,
    marked: Marked,
}

impl Desk {
    fn new() -> Self {
        let shop = Repository::new(&["package.json", "src/app.ts"]);
        fs::write(shop.path().join(".gitignore"), "node_modules\ndist\n.next\n").unwrap();
        shop.commit();
        let of_two_megabytes = [
            "src/data.bin",
            "node_modules/pkg/index.js",
            "dist/app.js",
            ".next/x",
            "assets/blob.bin",
            "lib/dist/x",
            "trees/fix/dist/x",
        ];
        for file in of_two_megabytes {
            // Smaller folders aren't listed by name.
            shop.write(file);
            fs::write(shop.path().join(file), vec![7; 2_000_000]).unwrap();
        }
        shop.write("lib/.git/HEAD");
        shop.write("trees/fix/.git/HEAD");
        let home = shop.platform.folders().path(Folder::Home).to_owned();
        let top = shop.path().to_owned();
        let main = Checkout {
            path: top.clone(),
            repository: top.clone(),
            branch: Some("main".to_owned()),
            is_main: true,
            ..Checkout::default()
        };
        let other =
            Checkout { path: top.join("trees/fix"), repository: top, ..Checkout::default() };
        let (has_a_tab, is_busy): (Arc<AtomicBool>, Arc<AtomicBool>) = Default::default();
        let marked = Marked::default();
        let scene = Made {
            checkouts: vec![main, other],
            has_a_tab: has_a_tab.clone(),
            is_busy: is_busy.clone(),
            marked: marked.clone(),
        };
        let git: Arc<dyn Git> = Arc::new(shop.asked().clone());
        let census = Census::new(&home, Some(git.clone()), || {});
        let guard = Guard::new(&shop.platform, || {});
        let cleaner = Cleaner::switched_on(&shop.platform);
        let hide = |text: &str| text.to_owned();
        let agents = Agents::new((census, guard), Some(git), cleaner, scene, &home, hide);
        Self { shop, agents, has_a_tab, is_busy, marked }
    }

    fn caller(&self) -> Caller<'_> {
        Caller { pane: "p1", checkout: Some(self.shop.path()), note: None }
    }

    fn ask(&self, folders: &[&str]) -> Result<Asked, Answer> {
        let folders: Vec<String> = folders.iter().map(|one| (*one).to_owned()).collect();
        self.agents.ask_to_move(&folders, &self.caller(), true)
    }

    fn refusal(&self, folders: &[&str]) -> String {
        let Err(answer) = self.ask(folders) else { panic!("it asks about {folders:?}") };
        assert!(answer.is_error());
        let home = self.agents.out.home.to_string_lossy().into_owned();
        assert!(!answer.text().contains(&home), "{}", answer.text());
        answer.text().to_owned()
    }

    /// As if the last question were longer ago.
    fn later(&self) {
        self.agents.state().asked.clear();
    }

    fn is_there(&self, path: &str) -> bool {
        self.shop.path().join(path).exists()
    }
}

#[test]
fn an_agent_reads_its_own_checkout_and_its_worktrees() {
    let desk = Desk::new();
    let about = About::Checkout { inside: String::new(), limit: 20 };
    let answer = desk.agents.answer(&about, &desk.caller());
    let text = answer.text();
    assert!(text.contains("dist/") && text.contains("node_modules/"), "{text}");
    let home = desk.agents.out.home.to_string_lossy().into_owned();
    assert!(!text.contains(&home), "{text}");
    let answer = desk.agents.answer(&About::Worktrees, &desk.caller());
    assert!(answer.text().contains("main (main checkout, yours): "), "{}", answer.text());
    assert!(!answer.text().contains(&home), "{}", answer.text());
    let nowhere = Caller { checkout: None, ..desk.caller() };
    assert!(desk.agents.answer(&about, &nowhere).is_error());
    assert!(!desk.agents.answer(&About::Room, &nowhere).is_error());
    assert!(desk.agents.for_no_pane().is_error());
}

#[test]
fn what_may_not_go_is_never_asked_about() {
    let desk = Desk::new();
    for (folder, why) in [
        ("src", "Git tracks files in “src”"),
        ("nowhere", "“nowhere” isn’t a folder Disk listed"),
        ("assets", "No rule recognises “assets”"),
        ("node_modules/pkg", "is part of a folder a rule recognises"),
        ("lib/dist", "is inside “lib”, a git repository"),
        ("trees/fix/dist", "is not in your own checkout"),
    ] {
        let said = desk.refusal(&[folder]);
        assert!(said.contains(why), "{folder}: {said}");
        assert!(said.starts_with("Nothing was moved") && said.contains("Not moved:"), "{said}");
    }
    desk.has_a_tab.store(true, Ordering::Relaxed);
    let typed = desk.refusal(&["node_modules"]);
    assert!(typed.contains("asks the person to type a name before “node_modules” goes"), "{typed}");
    desk.is_busy.store(true, Ordering::Relaxed);
    let busy = desk.refusal(&["dist"]);
    assert!(busy.contains("cargo (pid 4)"), "{busy}");
    assert!(desk.agents.state().asked.is_empty(), "the person was asked nothing");
}

#[test]
fn what_is_marked_as_production_is_so_by_every_path() {
    let desk = Desk::new();
    desk.marked.lock().unwrap().insert(desk.shop.other_path());
    let typed = desk.refusal(&["dist"]);
    assert!(typed.contains("asks the person to type a name before “dist” goes"), "{typed}");
}

#[test]
fn the_person_is_asked_once_and_only_what_passes_moves() {
    let desk = Desk::new();
    let asked = desk.ask(&["dist", "src", ".next"]).ok().unwrap();
    let Question { title, detail, typed, .. } = asked.question();
    assert_eq!(
        *title,
        format!("Let the agent move folders of its checkout to the {}?", Os::HERE.trash())
    );
    assert!(
        detail.contains("• dist/ — Build output") && detail.contains("• .next/ — "),
        "{detail}"
    );
    assert!(!detail.contains("src/") && typed.is_none(), "{detail}");
    assert!(detail.contains("nothing is freed until it is emptied"), "{detail}");
    // The person said no.
    drop(asked);
    assert!(desk.is_there("dist/app.js"));
    let soon = desk.refusal(&["dist"]);
    assert!(soon.contains("less than a minute ago"), "{soon}");
    desk.later();
    let answer = desk.agents.go(desk.ask(&["dist", "src"]).ok().unwrap());
    let text = answer.text();
    assert!(!answer.is_error() && text.starts_with("Moved to the "), "{text}");
    assert!(text.contains("• dist/ — ") && text.contains("Git tracks files in “src”"), "{text}");
    assert!(!desk.is_there("dist") && desk.is_there("src/app.ts") && desk.is_there(".next/x"));
    desk.later();
    let again = desk.refusal(&["dist"]);
    assert!(again.contains("isn’t a folder Disk listed"), "the reading is without it: {again}");
}

#[test]
fn what_came_up_after_the_question_counts() {
    let desk = Desk::new();
    let asked = desk.ask(&["node_modules"]).ok().unwrap();
    assert!(asked.question().detail.contains("only with the network"));
    desk.has_a_tab.store(true, Ordering::Relaxed);
    let answer = desk.agents.go(asked);
    assert!(answer.is_error() && answer.text().contains("type a name"), "{}", answer.text());
    assert!(desk.is_there("node_modules/pkg/index.js"));
}

#[test]
fn a_pane_whose_folder_changed_while_it_moved_asks_no_more() {
    let desk = Desk::new();
    desk.agents.state().barred.insert("p1".to_owned());
    assert!(desk.refusal(&["dist"]).contains("takes no more of these from this pane"));
    let other = Caller { pane: "p2", ..desk.caller() };
    assert!(desk.agents.ask_to_move(&["dist".to_owned()], &other, false).is_ok());
}
