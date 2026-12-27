use std::fs::{File, OpenOptions};
use std::io::Write;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;

static NEVER: AtomicBool = AtomicBool::new(false);
const ID: &str = "0199a1b2-0000-7000-8000-00000000000";

/// A home of made-up logs. Each is written a minute after the one before it.
struct Home {
    folder: TempDir,
    minute: u64,
}

impl Home {
    fn new() -> Self {
        Self { folder: tempfile::tempdir().unwrap(), minute: 0 }
    }

    fn write(&mut self, path: &str, lines: &[Value]) {
        let path = self.folder.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = OpenOptions::new().create(true).append(true).open(path).unwrap();
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
        self.touch(&file);
    }

    fn touch(&mut self, file: &File) {
        self.minute += 1;
        let at = Duration::from_secs(1_798_000_000 + self.minute * 60);
        file.set_modified(SystemTime::UNIX_EPOCH + at).unwrap();
    }

    /// One of Claude Code's that was started in `folder`.
    fn claude(&mut self, id: usize, folder: &str, request: &str) {
        self.write(&log_in(".claude", folder, id), &[asked(folder, request)]);
    }

    fn codex(&mut self, id: usize, folder: &str, lines: &[Value]) {
        let meta = json!({"id": format!("{ID}{id}"), "cwd": folder});
        let first =
            json!({"timestamp": "2026-12-27T10:00:00Z", "type": "session_meta", "payload": meta});
        self.write(&rollout("sessions/2026/12/27", id), &[&[first], lines].concat());
    }

    fn conversations(&self) -> Conversations {
        Conversations::new(Places::find(self.folder.path(), |_| None))
    }

    /// What is listed of `folders`, by its words.
    fn words(&self, folders: &[&str]) -> Vec<String> {
        let found = list(&mut self.conversations(), folders, 60);
        assert!(!found.has_more && !found.is_cancelled);
        found.conversations.iter().map(words).collect()
    }
}

fn log_in(home: &str, folder: &str, id: usize) -> String {
    let project: String =
        folder.chars().map(|it| if it.is_ascii_alphanumeric() { it } else { '-' }).collect();
    format!("{home}/projects/{project}/{ID}{id}.jsonl")
}

fn rollout(folder: &str, id: usize) -> String {
    format!(".codex/{folder}/rollout-2026-12-27T10-00-00-{ID}{id}.jsonl")
}

fn asked(folder: &str, request: &str) -> Value {
    json!({"type": "user", "cwd": folder, "message": {"role": "user", "content": request}})
}

fn asked_codex(request: &str) -> Value {
    json!({"type": "event_msg", "payload": {"type": "user_message", "message": request}})
}

fn list(conversations: &mut Conversations, folders: &[&str], most: usize) -> Found {
    let folders: Vec<String> = folders.iter().map(|&it| it.to_owned()).collect();
    conversations.list(&folders, most, &NEVER)
}

fn words(it: &Conversation) -> String {
    let title = it.title.as_deref().map(|title| format!("{title}: ")).unwrap_or_default();
    title + it.request.as_deref().unwrap_or("?")
}

#[test]
fn those_of_a_folder_and_below_it_the_newest_first() {
    let mut home = Home::new();
    home.claude(1, "/src/shop", "one");
    home.codex(2, "/src/shop/api", &[asked_codex("two")]);
    home.claude(3, "/src/shop/web", "three");
    // Beside it, though its project's name begins the same.
    home.claude(4, "/src/shop-old", "four");
    home.codex(5, "/src/shopping", &[asked_codex("five")]);
    home.claude(6, "/src/blog", "six");
    assert_eq!(home.words(&["/src/shop"]), ["three", "two", "one"]);
    assert_eq!(home.words(&["/src/shop/", "/src/blog"]), ["six", "three", "two", "one"]);
    assert_eq!(home.words(&["/src/shop/web"]), ["three"]);
    assert_eq!(home.words(&["/"]).len(), 6);
    assert!(home.words(&["/src/none"]).is_empty());
    assert!(home.words(&[]).is_empty());

    let found = list(&mut home.conversations(), &["/src/shop"], 60).conversations;
    let codex = &found[1];
    assert_eq!((codex.agent, codex.id.as_str()), (Agent::Codex, format!("{ID}2").as_str()));
    assert_eq!(codex.folder, "/src/shop/api");
    assert_eq!(codex.updated.as_second(), 1_798_000_120);
    assert_eq!(codex.log, home.folder.path().join(rollout("sessions/2026/12/27", 2)));
    assert_eq!((found[2].agent, found[2].id.as_str()), (Agent::Claude, &*format!("{ID}1")));
}

#[test]
fn a_page_says_whether_there_are_older_ones() {
    let mut home = Home::new();
    (1..=5).for_each(|id| home.claude(id, "/src/shop", &id.to_string()));
    // Nothing was asked in it: it isn't one more.
    home.write(&log_in(".claude", "/src/shop", 6), &[json!({"type": "mode", "cwd": "/src/shop"})]);
    let mut conversations = home.conversations();
    let page = |conversations: &mut Conversations, most| {
        let found = list(conversations, &["/src/shop"], most);
        (found.conversations.iter().map(words).collect::<Vec<_>>().join(" "), found.has_more)
    };
    assert_eq!(page(&mut conversations, 2), ("5 4".to_owned(), true));
    assert_eq!(page(&mut conversations, 4), ("5 4 3 2".to_owned(), true));
    assert_eq!(page(&mut conversations, 5), ("5 4 3 2 1".to_owned(), false));
    let cancelled = AtomicBool::new(true);
    assert!(conversations.list(&["/src/shop".to_owned()], 5, &cancelled).is_cancelled);
}

#[test]
fn it_is_picked_up_where_it_was_started() {
    let mut home = Home::new();
    let log = log_in(".claude", "/src/shop", 1);
    // The agent went elsewhere, and its log says each time where it is.
    let lines = [
        json!({"type": "mode", "mode": "plan"}),
        asked("/src/shop", "one"),
        asked("/src/other/deep", "two"),
    ];
    home.write(&log, &lines);
    let found = list(&mut home.conversations(), &["/src/shop"], 60).conversations;
    assert_eq!((found[0].folder.as_str(), words(&found[0]).as_str()), ("/src/shop", "two"));
    assert!(home.words(&["/src/other"]).is_empty());
}

#[test]
fn only_what_the_person_can_go_on_with() {
    let mut home = Home::new();
    let folder = "/src/shop";
    home.claude(1, folder, "here");
    // An agent's own, one set aside, and what lies beside them.
    let project = log_in(".claude", folder, 1).replace(&format!("{ID}1.jsonl"), "");
    for name in [
        "agent-a1b2.jsonl".to_owned(),
        format!("{ID}2.orphaned-3.jsonl"),
        format!("{ID}2.jsonl.superseded-3"),
        format!("{ID}2/subagents/agent-c3.jsonl"),
        "notes.txt".to_owned(),
    ] {
        home.write(&format!("{project}{name}"), &[asked(folder, "not here")]);
    }
    let own = asked(folder, "/model");
    home.write(&log_in(".claude", folder, 3), &[json!({"type": "summary"}), own.clone()][..1]);
    // Codex: one that an agent started, one that was put away, one with no word.
    let meta = json!({"id": format!("{ID}4"), "session_id": format!("{ID}5"), "cwd": folder});
    let first = json!({"type": "session_meta", "payload": meta});
    home.write(&rollout("sessions/2026/12/27", 4), &[first, asked_codex("not here")]);
    let first = json!({"type": "session_meta", "payload": {"id": format!("{ID}6"), "cwd": folder}});
    home.write(&rollout("archived_sessions", 6), &[first, asked_codex("not here")]);
    home.codex(7, folder, &[]);
    assert_eq!(home.words(&[folder]), ["here"]);
}

#[test]
fn one_that_is_in_two_places_is_listed_once() {
    let mut home = Home::new();
    home.claude(1, "/src/shop", "before");
    home.write(&log_in(".claude-work", "/src/shop", 1), &[asked("/src/shop", "since")]);
    assert_eq!(home.words(&["/src/shop"]), ["since"]);
}

#[test]
fn its_name_is_the_one_that_the_person_gave_it() {
    let mut home = Home::new();
    let folder = "/src/shop";
    let ai = json!({"type": "ai-title", "aiTitle": "Fix the login"});
    let own = json!({"type": "custom-title", "customTitle": "login"});
    home.write(&log_in(".claude", folder, 1), &[asked(folder, "one"), own, ai.clone()]);
    home.write(&log_in(".claude", folder, 2), &[ai, asked(folder, "two")]);
    home.codex(3, folder, &[asked_codex("three")]);
    let index = ".codex/session_index.jsonl";
    let named = |name: &str| json!({"id": format!("{ID}3"), "thread_name": name});
    home.write(index, &[named("old"), named("checkout"), json!({"id": 5}), json!([])]);
    let expected = ["checkout: three", "Fix the login: two", "login: one"];
    assert_eq!(home.words(&[folder]), expected);

    let mut conversations = home.conversations();
    list(&mut conversations, &[folder], 60);
    home.write(index, &[named("payment\u{202e}")]);
    let found = list(&mut conversations, &[folder], 60).conversations;
    assert_eq!(found[0].title.as_deref(), Some("payment"));
}

#[test]
fn what_was_asked_long_ago_is_found() {
    let mut home = Home::new();
    let folder = "/src/shop";
    let answer = |kb: usize| {
        let content = json!([{"type": "tool_result", "content": "x".repeat(kb << 10)}]);
        json!({"type": "user", "cwd": folder, "message": {"role": "user", "content": content}})
    };
    // Swift reads only the last 128 KB, and the conversation wasn't there.
    let lines = [asked(folder, "make it fast"), answer(1000), answer(1000)];
    home.write(&log_in(".claude", folder, 1), &lines);
    // Longer than anybody looks: what it began with.
    let mut lines = vec![asked(folder, "/clear"), asked(folder, "start here"), answer(10)];
    lines.extend((0..5).map(|_| answer(2000)));
    home.write(&log_in(".claude", folder, 2), &lines);
    let nothing: Vec<Value> = (0..5).map(|_| answer(2000)).collect();
    home.write(&log_in(".claude", folder, 3), &nothing);
    assert_eq!(home.words(&[folder]), ["?", "start here", "make it fast"]);
}

#[test]
fn only_what_is_new_is_read_again() {
    let mut home = Home::new();
    let folder = "/src/shop";
    (1..=3).for_each(|id| home.claude(id, folder, "one"));
    let mut conversations = home.conversations();
    list(&mut conversations, &[folder], 60);
    let before = conversations.bytes();
    assert!(before > 0);
    list(&mut conversations, &[folder], 60);
    assert_eq!(conversations.bytes(), before);
    let line = asked(folder, "two");
    home.write(&log_in(".claude", folder, 2), std::slice::from_ref(&line));
    let found = list(&mut conversations, &[folder], 60).conversations;
    assert_eq!(found.iter().map(words).collect::<Vec<_>>(), ["two", "one", "one"]);
    assert_eq!(conversations.bytes(), before + line.to_string().len() as u64 + 1);
    // One that is gone is gone.
    fs::remove_file(home.folder.path().join(log_in(".claude", folder, 2))).unwrap();
    assert_eq!(list(&mut conversations, &[folder], 60).conversations.len(), 2);
}

#[test]
fn a_project_is_called_after_its_folder() {
    for (folder, name) in [
        ("/src/shop", "-src-shop"),
        ("/src/Shop.next/", "-src-shop-next"),
        (r"C:\Src\web", "c--src-web"),
        (r"\\?\C:\Src\web", "c--src-web"),
        ("/", ""),
        // One for each unit of UTF-16.
        ("/ş/🐢", "-----"),
    ] {
        assert_eq!(project(folder), name, "{folder}");
    }
    for (name, folder, may_be) in [
        ("-src-shop", "-src-shop", true),
        ("-Src-Shop-api", "-src-shop", true),
        ("-src-shopping", "-src-shop", false),
        ("-src", "-src-shop", false),
        ("-src-shop", "", true),
    ] {
        assert_eq!(may_be_in(name, folder), may_be, "{name} in {folder}");
    }
    // Cut, and with a number behind it.
    let long = format!("/src/{}", "a".repeat(300));
    let cut = &project(&long)[..];
    assert!(may_be_in(&format!("{cut}-1x2y3z"), cut));
    let mut home = Home::new();
    let log = format!(".claude/projects/{cut}-1x2y3z/{ID}1.jsonl");
    home.write(&log, &[asked(&format!("{long}/below"), "one")]);
    assert_eq!(home.words(&[&long]), ["one"]);
}

#[cfg(unix)]
#[test]
fn a_link_leads_to_where_the_agent_was() {
    let mut home = Home::new();
    let real = home.folder.path().canonicalize().unwrap().join("shop");
    let link = home.folder.path().join("link");
    fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    home.claude(1, real.to_str().unwrap(), "one");
    assert_eq!(home.words(&[link.to_str().unwrap()]), ["one"]);
}
