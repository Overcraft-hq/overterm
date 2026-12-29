//! A tab of a made-up computer.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Entity, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};
use overterm_activity::context::{Context, Pane, Tab, TabId, Title};
use overterm_activity::made::{Bullets, Computer, Program};
use overterm_activity::process::{Id, Os};
use overterm_activity::sampler::Sampler;
use overterm_activity::sockets::Protocol;
use overterm_usage::notices::Budget;
use overterm_window::{ChromeTheme, Tone};
use serde_json::json;

use super::*;
use crate::sessions::{Session, Used};

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

pub const HOME: &str = "/home/ann";

pub fn theme(dark: bool) -> ChromeTheme {
    let (ground, text) = (Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
    if dark { ChromeTheme::of(ground, text) } else { ChromeTheme::of(Tone::WHITE, ground) }
}

/// Overterm with a tab in two panes: a development server in one, and in the
/// other a shell that something was started from and left.
pub fn computer() -> (Computer, Context) {
    let computer = Computer::new(Os::Mac);
    computer.add(Program::new(1, 0, "init").root());
    computer.add(Program::new(1_000, 1, "Overterm"));
    let shell = |pid| Program::new(pid, 1_000, "zsh").memory(6 << 20);
    let one = computer.add(shell(1_100).on(3));
    let two = computer.add(shell(1_200).on(4));
    let folder = format!("{HOME}/work/shop");
    let npm = Program::new(1_101, 1_100, "npm").on(3).words("npm run dev --token s3cret");
    computer.add(npm.folder(&folder).memory(70 << 20));
    let server = Program::new(1_102, 1_101, "node").on(3).words("node vite.js --host 127.0.0.1");
    computer.add(server.folder(&folder).memory(310 << 20).listens("127.0.0.1", 5_173));
    let worker = Program::new(1_300, 1, "worker").tag("pane-b").memory(24 << 20);
    computer.add(worker.listens("0.0.0.0", 8_080));
    let mut context = Context::new(1_000);
    context.tabs.push(Tab::new(TabId(7), Title::masked("shop", &Bullets)));
    let pane = |tag: &str, root: Id| Pane {
        tag: tag.into(),
        tab: TabId(7),
        root: Some(root),
        terminal: None,
    };
    context.panes = vec![pane("pane-a", one), pane("pane-b", two)];
    (computer, context)
}

pub fn seen(dark: bool) -> Seen {
    Seen {
        title: "shop".into(),
        folder: Some("~/work/shop".into()),
        branch: Some("fix/prices".into()),
        ports: Some("42000–42009: PORT 42000, API_PORT 42001".into()),
        has_disk: true,
        forwards: vec!["127.0.0.1:8080 → svc/web:80 · Dev · shop · Forwarding to web-1".into()],
        panes: vec![("pane-a".into(), "npm".into()), ("pane-b".into(), "Shell".into())],
        home: Some(HOME.into()),
        theme: Some(theme(dark)),
        budget: Budget::new(None, Some(1.0)),
    }
}

/// A folder of the test's own in place of the person's: nothing of theirs is
/// read.
pub struct Home(tempfile::TempDir);

impl Home {
    pub fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    pub fn write(&self, path: &str, text: &str) {
        use std::io::Write as _;
        let path = self.0.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::OpenOptions::new().append(true).create(true).open(path);
        file.unwrap().write_all(text.as_bytes()).unwrap();
    }
}

pub fn logs(home: &Home) -> Logs {
    Logs::new(home.0.path().to_owned(), |_| None)
}

/// A reply of Claude's as its log has it.
pub fn reply(id: &str, output: u64) -> String {
    let usage = json!({"input_tokens": 100, "output_tokens": output,
        "cache_read_input_tokens": 250_000, "cache_creation_input_tokens": 12_000});
    let message = json!({"id": id, "model": "claude-opus-5-5", "usage": usage});
    let at = "2026-10-15T09:00:00Z";
    json!({"type": "assistant", "timestamp": at, "message": message}).to_string() + "\n"
}

/// The view, and what it reads.
fn open(
    cx: &mut TestAppContext,
) -> (Entity<TabInfo>, Entity<Readings>, Computer, &mut VisualTestContext) {
    let logs = logs(&Home::new());
    let (computer, context) = computer();
    open_with(computer, context, logs, cx)
}

fn open_with(
    computer: Computer,
    context: Context,
    logs: Logs,
    cx: &mut TestAppContext,
) -> (Entity<TabInfo>, Entity<Readings>, Computer, &mut VisualTestContext) {
    // A reading is a thread's, which a test's clock doesn't know.
    cx.executor().allow_parking();
    let readings = cx.update(|cx| Readings::made(cx, |wake| Sampler::made(&computer, wake)));
    readings.read_with(cx, |it, _| it.sampler().set_context(context));
    let reads = readings.clone();
    let (view, cx) =
        cx.add_window_view(|_, cx| TabInfo::new(TabId(7), &reads, logs, |_| seen(true), cx));
    (view, readings, computer, cx)
}

fn until(cx: &mut VisualTestContext, mut is_so: impl FnMut(&mut VisualTestContext) -> bool) {
    let begun = std::time::Instant::now();
    while !is_so(cx) {
        assert!(begun.elapsed().as_secs() < 20, "in vain");
        std::thread::sleep(std::time::Duration::from_millis(5));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn its_tab_is_read_while_it_is_there(cx: &mut TestAppContext) {
    let (view, readings, _computer, cx) = open(cx);
    let is_read = |cx: &mut VisualTestContext| view.read_with(cx, |it, _| it.runs().is_some());
    until(cx, |cx| is_read(cx));
    let said = view.read_with(cx, |it, _| {
        let runs = it.runs().unwrap();
        let names = runs.panes.iter().map(|it| it.lines.iter().map(|it| it.name.clone()).collect());
        let ports: Vec<u16> = runs.ports.iter().map(|it| it.port).collect();
        (names.collect::<Vec<Vec<String>>>(), ports)
    });
    assert_eq!(said.0, [vec!["zsh", "npm", "node"], vec!["zsh", "worker"]]);
    assert_eq!(said.1, [5_173, 8_080]);
    // Then closely: the folders come with one of the next.
    let folder = |cx: &mut VisualTestContext| {
        view.read_with(cx, |it, _| it.runs().unwrap().panes[0].lines[2].folder.clone())
    };
    until(cx, |cx| folder(cx).is_some());
    let says = view.read_with(cx, |it, _| {
        let line = &it.runs().unwrap().panes[0].lines[1];
        it.says(line, &seen(true))
    });
    assert!(says.starts_with("npm run dev --token ") && !says.contains("s3cret"), "{says}");
    assert!(says.contains("\n~/work/shop\nStarted ") && says.contains("Real memory"), "{says}");
    assert!(cx.debug_bounds("forwarded").is_some());
    // Gone, nobody reads any more.
    let number = |cx: &VisualTestContext| {
        readings.read_with(cx, |it, _| it.sampler().latest().unwrap().number)
    };
    let gone = view.downgrade();
    drop(view);
    cx.update(|window, _| window.remove_window());
    cx.cx.update(|_| {});
    assert!(gone.upgrade().is_none());
    let last = number(cx);
    std::thread::sleep(std::time::Duration::from_millis(2_300));
    assert!(number(cx) <= last + 1, "it is read on and on");
}

/// What was read for somebody else isn't taken for its tab's.
#[gpui::test]
fn anothers_reading_says_nothing_of_it(cx: &mut TestAppContext) {
    use overterm_activity::snapshot::{Demand, Level};
    let (view, readings, _computer, cx) = open(cx);
    until(cx, |cx| view.read_with(cx, |it, _| it.runs().is_some()));
    let told = Rc::new(RefCell::new(0));
    let hears = told.clone();
    let _hearing = cx.update(|_, cx| cx.observe(&readings, move |_, _| *hears.borrow_mut() += 1));
    // A question about the computer as a whole, between two of its own.
    let sampler = readings.read_with(cx, |it, _| it.sampler().clone());
    let meters = sampler.want(Demand::of(&[Level::Meters]), std::time::Duration::from_millis(250));
    until(cx, |_| *told.borrow() > 2);
    drop(meters);
    assert_eq!(view.read_with(cx, |it, _| it.runs().unwrap().panes.len()), 2);
}

/// Its buttons, by the keyboard: a port's address is copied.
#[gpui::test]
fn a_ports_address_is_copied(cx: &mut TestAppContext) {
    let (view, _readings, _computer, cx) = open(cx);
    until(cx, |cx| view.read_with(cx, |it, _| it.runs().is_some()));
    cx.update(|window, cx| {
        window.focus_next(cx);
        window.focus_next(cx);
    });
    cx.simulate_keystrokes("enter");
    // A button is pressed as the key is let go of.
    cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("enter").unwrap() });
    let copied = cx.read_from_clipboard().and_then(|it| it.text());
    assert_eq!(copied.as_deref(), Some("http://127.0.0.1:5173"));
}

/// From a tab, a process and a port to where there is more of each.
#[gpui::test]
fn it_leads_to_what_is_behind_it(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;
    let (view, readings, _computer, cx) = open(cx);
    let led: Rc<RefCell<Vec<Shown>>> = Rc::default();
    let writes = led.clone();
    let view = cx.update(|window, cx| {
        drop(view);
        let logs = logs(&Home::new());
        window.replace_root(cx, |_, cx| {
            let it = TabInfo::new(TabId(7), &readings, logs, |_| seen(true), cx);
            it.showing(move |shown, _, _| writes.borrow_mut().push(shown))
        })
    });
    until(cx, |cx| view.read_with(cx, |it, _| it.runs().is_some_and(|it| !it.ports.is_empty())));
    // Its checkout's, the tab's; a port's Open, Copy, Show and Free.
    for steps in [1, 1, 3, 1] {
        for _ in 0..steps {
            cx.update(|window, cx| window.focus_next(cx));
        }
        cx.simulate_keystrokes("enter");
        cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("enter").unwrap() });
    }
    let [shows, frees] = [Shown::Port, Shown::Free].map(|of| of(5_173, Protocol::Tcp));
    assert_eq!(*led.borrow(), [Shown::Disk, Shown::Tab, shows, frees]);
}

/// Two Claude Codes in one folder, each with its own conversation; a Codex; and
/// an agent whose logs nobody reads.
#[gpui::test]
fn what_each_agent_has_used(cx: &mut TestAppContext) {
    let (computer, mut context) = computer();
    let folder = format!("{HOME}/work/shop");
    let runs = |pid, parent, name: &str, on| {
        computer.add(Program::new(pid, parent, name).on(on).folder(&folder))
    };
    runs(1_103, 1_100, "claude", 3);
    runs(1_203, 1_200, "claude", 4);
    for (at, name) in ["codex", "opencode"].into_iter().enumerate() {
        let at = at as u32;
        let shell = Program::new(1_400 + at * 100, 1_000, "zsh").on(5 + u64::from(at));
        let root = computer.add(shell);
        runs(1_401 + at * 100, 1_400 + at * 100, name, 5 + u64::from(at));
        let tag = format!("pane-{name}").into();
        context.panes.push(Pane { tag, tab: TabId(7), root: Some(root), terminal: None });
    }
    let home = Home::new();
    let project = ".claude/projects/-home-ann-work-shop";
    home.write(&format!("{project}/a1.jsonl"), &(reply("a", 900) + &reply("b", 1_100)));
    home.write(&format!("{project}/b2.jsonl"), &reply("c", 50));
    for (pid, session) in [(1_103, "a1"), (1_203, "b2")] {
        let says = json!({"pid": pid, "sessionId": session}).to_string();
        home.write(&format!(".claude/sessions/{pid}.json"), &says);
    }
    let codex = [
        json!({"timestamp": "2026-10-15T09:00:00Z", "type": "session_meta",
            "payload": {"id": "one", "cwd": folder}}),
        json!({"timestamp": "2026-10-15T09:00:01Z", "type": "token_usage_record", "payload":
            {"response_id": "x", "model": "gpt-5.6", "usage":
                {"input_tokens": 70, "output_tokens": 7, "total_tokens": 77}}}),
    ];
    let codex: String = codex.iter().map(|it| format!("{it}\n")).collect();
    let rollout = "rollout-2026-10-15T09-00-00-one.jsonl";
    home.write(&format!(".codex/sessions/2026/10/15/{rollout}"), &codex);

    let (view, _readings, _computer, cx) = open_with(computer, context, logs(&home), cx);
    let said = |cx: &mut VisualTestContext| {
        let one = |it: &Session| match &it.used {
            Used::So { model, replies, sum } => {
                let model = model.as_deref().unwrap_or("nobody");
                format!("{} {model} {replies} {}", it.tag, sum.tokens().output)
            }
            other => format!("{} {other:?}", it.tag),
        };
        view.read_with(cx, |it, _| it.sessions().map(|it| it.iter().map(one).collect::<Vec<_>>()))
    };
    until(cx, |cx| said(cx).is_some_and(|it| it.len() == 4));
    let mut wanted = [
        "pane-a claude-opus-5-5 2 2000",
        "pane-b claude-opus-5-5 1 50",
        "pane-codex gpt-5.6 1 7",
        "pane-opencode Unread",
    ];
    assert_eq!(said(cx).unwrap(), wanted);
    // What it may cost stands where there is a price.
    let has = |cx: &mut VisualTestContext, name| cx.debug_bounds(name).is_some();
    assert!(has(cx, "budget pane-a") && !has(cx, "budget pane-opencode"));
    assert!(has(cx, "ports"), "what its worktree has reserved");
    // It goes on while this is open.
    home.write(&format!("{project}/b2.jsonl"), &reply("d", 500));
    wanted[1] = "pane-b claude-opus-5-5 2 550";
    until(cx, |cx| {
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        said(cx).unwrap() == wanted
    });
}

/// Which conversation is whose can't be said where one says nothing of it, and
/// another runs somewhere: no other's is shown.
#[gpui::test]
fn no_others_conversation_is_shown(cx: &mut TestAppContext) {
    for has_other in [false, true] {
        let (computer, context) = computer();
        let folder = format!("{HOME}/work/shop");
        computer.add(Program::new(1_103, 1_100, "claude").on(3).folder(&folder));
        if has_other {
            // In another app altogether.
            computer.add(Program::new(3_000, 1, "claude"));
        }
        let home = Home::new();
        home.write(".claude/projects/-home-ann-work-shop/a1.jsonl", &reply("a", 900));
        let (view, _readings, _computer, cx) = open_with(computer, context, logs(&home), cx);
        until(cx, |cx| view.read_with(cx, |it, _| it.sessions().is_some()));
        let is_known =
            view.read_with(cx, |it, _| matches!(it.sessions().unwrap()[0].used, Used::So { .. }));
        assert_eq!(is_known, !has_other);
    }
}
