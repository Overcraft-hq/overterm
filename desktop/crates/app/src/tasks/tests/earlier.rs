//! An earlier conversation gone on with, in the app: where it was, with its own name, and
//! once.

use std::rc::Rc;

use overterm_agents::conversations::Listed;
use overterm_agents_view::Lists;

use super::*;
use crate::earlier::Earlier;

const ID: &str = "0199a1b2-0000-7000-8000-000000000001";

fn listed(folder: &Path) -> Listed {
    Listed {
        agent: Agent::Claude,
        id: ID.into(),
        folder: folder.to_string_lossy().into_owned(),
        title: Some("A total for the cart".into()),
        request: None,
        updated: Timestamp::now(),
        log: None,
    }
}

impl Rig {
    fn goes_on(&self, earlier: &Rc<Earlier>, it: &Listed, new: bool, cx: &mut TestAppContext) {
        let (earlier, it) = (earlier.clone(), it.clone());
        cx.update_window(self.window.into(), |_, window, cx| earlier.goes_on(it, new, window, cx))
            .unwrap();
    }

    fn tabs(&self, cx: &mut TestAppContext) -> usize {
        self.reads(cx, |it| it.tabs().iter().count())
    }
}

#[gpui::test]
fn one_goes_on_where_it_was(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let worktree = rig.beside("cart");
    let (earlier, it) = (Rc::new(Earlier::new(rig.editing.clone())), listed(&worktree));
    rig.goes_on(&earlier, &it, false, cx);
    // Pressed twice: two of them would write to one log.
    rig.goes_on(&earlier, &it, false, cx);
    until(cx, "its tab", |cx| rig.tabs(cx) == 2);
    // On Windows this agent is a function of its shell: no program that could be seen.
    if cfg!(unix) {
        rig.goes_on(&earlier, &it, false, cx);
    }
    until(cx, "the agent runs", |_| rig.has("claude.where"));
    if cfg!(unix) {
        rig.goes_on(&earlier, &it, false, cx);
        cx.run_until_parked();
    }
    assert_same(rig.says("claude.where").trim(), &worktree);
    assert_eq!(rig.tabs(cx), 2);
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    let typed = pane.read_with(cx, |it, _| it.text()).replace(['\n', '\r'], "");
    assert!(typed.contains("--resume") && typed.contains(ID), "{typed}");
}

/// Its agent finds it nowhere else: nothing is started in some other folder.
#[gpui::test]
fn one_whose_folder_is_gone_says_so(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let it = listed(&rig.home.join("shop-gone"));
    let earlier = Rc::new(Earlier::new(rig.editing.clone()));
    rig.goes_on(&earlier, &it, false, cx);
    until(cx, "it says so", |cx| rig.reads(cx, |it| it.corner_words().is_some()));
    let words = rig.reads(cx, |it| it.corner_words().unwrap());
    assert!(words.contains("shop-gone") && words.contains("Claude"), "{words}");
    assert_eq!(rig.tabs(cx), 1);
}

/// Those of every worktree of the repository, by the repository's name; and the folder
/// alone where there is none.
#[gpui::test]
fn they_are_looked_for_in_every_worktree(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let worktree = rig.beside("cart");
    let own = worktree.canonicalize().unwrap_or(worktree);
    // As Claude Code names it, which knows nothing of the `\\?\` that Windows puts before a
    // real path: its logs are found by that.
    let own = own.to_string_lossy();
    let own = own.strip_prefix(r"\\?\").unwrap_or(&own);
    let project = own.replace(|it: char| !it.is_ascii_alphanumeric(), "-");
    let log = rig.home.join(".claude/projects").join(project);
    std::fs::create_dir_all(&log).unwrap();
    let line = serde_json::json!({"type": "user", "cwd": own, "sessionId": ID,
        "timestamp": "2026-12-28T09:00:00.000Z",
        "message": {"role": "user", "content": "add the total"}});
    std::fs::write(log.join(format!("{ID}.jsonl")), format!("{line}\n")).unwrap();
    let earlier = Earlier::new(rig.editing.clone());
    for (folder, name, count) in [(&rig.shop, "shop", 1), (&rig.home.join("bin"), "bin", 0)] {
        let read = cx.update(|cx| earlier.read(folder.clone(), 60, Default::default(), cx));
        let read = Rc::new(std::cell::RefCell::new((None, Some(read))));
        let taken = read.clone();
        cx.spawn(async move |_| {
            let task = taken.borrow_mut().1.take().unwrap();
            let done = task.await;
            taken.borrow_mut().0 = Some(done);
        })
        .detach();
        until(cx, "it is read", |_| read.borrow().0.is_some());
        let read = read.borrow_mut().0.take().unwrap();
        assert_eq!(read.name, name);
        assert_eq!(read.listing.conversations.len(), count, "{:?}", read.places);
        assert_eq!(read.tabs, vec![None; count]);
    }
}

/// One that was begun behind its program's sandbox isn't gone on with in front of it.
#[gpui::test]
fn one_of_an_isolated_task_stays_isolated(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let worktree = rig.begun("cart");
    assert_eq!(crate::earlier::way(&rig.editing.began, &worktree), None);
    let mut task = rig.editing.began.all().remove(0);
    task.is_isolated = true;
    rig.editing.began.files(|it| it.tasks.begin(task)).unwrap();
    std::fs::create_dir_all(worktree.join("api")).unwrap();
    let way = crate::earlier::way(&rig.editing.began, &worktree.join("api"));
    assert_eq!(way.as_deref(), Some("sandbox"));
    assert_eq!(crate::earlier::way(&rig.editing.began, &rig.shop), None);

    // Nor is a plain new tab beside it, of an agent that can be held.
    use overterm_activity::agent::Agent;
    let mut is_held = |agent, folder: &std::path::Path| {
        let host = rig.editing.clone();
        let folder = Some(folder.to_owned());
        let pane = rig.window.update(cx, |_, window, cx| {
            overterm_window::Host::new_agent(&host, agent, false, folder, window, cx)
        });
        let pane = pane.unwrap().unwrap();
        rig.editing.agents.read_with(cx, |it, _| it.is_to_be_isolated(&pane))
    };
    assert!(is_held(Agent::Claude, &worktree.join("api")));
    assert!(is_held(Agent::Codex, &worktree));
    assert!(!is_held(Agent::Pi, &worktree), "it has no sandbox");
    assert!(!is_held(Agent::Claude, &rig.shop));
}
