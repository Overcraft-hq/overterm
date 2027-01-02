//! Terminals that went to a cluster, after the app was quit and opened again: with made-up
//! kubeconfigs, and nobody who asks a cluster anything.

use std::fs;
use std::path::Path;

use overterm_layout::{SavedPin, Session};
use overterm_platform::Platform;
use overterm_window::commands::NewClaudeTab;
use tempfile::TempDir;

use super::again::{opened, opened_with, quits, runs};
use super::starting::{LATE, Rig, SLOW, zsh};
use super::*;
use crate::APP;

const CONFIG: &str = "contexts:
- {name: dev, context: {cluster: shop, user: jane}}
- {name: live, context: {cluster: shop, user: jane}}
current-context: live
clusters:
- {name: shop, cluster: {server: 'https://shop.acme.example'}}
users:
- {name: jane, user: {token: ghp_fake}}
";

/// His kubeconfig, and which context he marked.
fn writes(root: &TempDir, config: &str) {
    let platform = Platform::isolated_in(APP, root.path()).unwrap();
    let kube = platform.folders().path(Folder::Home).join(".kube");
    fs::create_dir_all(&kube).unwrap();
    fs::write(kube.join("config"), config).unwrap();
    let settings = platform.folders().make(Folder::Settings).unwrap();
    let marks = r#"{ "kubernetes.contexts": { "live": { "class": "production" } } }"#;
    fs::write(settings.join("settings.json"), marks).unwrap();
}

/// A terminal that goes to `context`, with an agent in it or without, and the app is quit.
fn left(root: &TempDir, context: &str, with_agent: bool, cx: &mut TestAppContext) -> Session {
    let rig = opened(root, cx);
    if with_agent {
        rig.does(NewClaudeTab, cx);
        rig.words("claude", cx);
        runs(&rig, cx);
    }
    // As the Swift app has it: names alone.
    let pin = SavedPin {
        context: context.into(),
        cluster: "shop".into(),
        user: "jane".into(),
        namespace: Some("till".into()),
        display_name: context.into(),
        ..SavedPin::default()
    };
    let front = rig.front(cx);
    rig.editing.clusters.update(cx, |it, cx| it.pins(&front, pin, cx));
    quits(&rig, cx)
}

fn pin(session: &Session) -> SavedPin {
    session.tabs.last().unwrap().kube_context.clone().expect("it is kept")
}

fn word(rig: &Rig, cx: &mut TestAppContext) -> Word {
    let front = rig.front(cx).entity_id();
    rig.editing.clusters.read_with(cx, |it, _| it.word_of(front)).expect("it is said")
}

fn settles(rig: &Rig, cx: &mut TestAppContext) {
    until(cx, "it was told", |cx| !word(rig, cx).word.ends_with("not yet"));
}

/// What its shell has.
fn kubeconfig(rig: &Rig, cx: &mut TestAppContext) -> String {
    let file = rig.home.join("told");
    rig.ready(cx);
    rig.front(cx).update(cx, |it, cx| {
        it.paste_text("printf %s \"$KUBECONFIG\" > ~/making; mv ~/making ~/told", cx);
        it.press(ghostty_vt::Key::Enter, ghostty_vt::Modifiers::NONE, cx);
    });
    until(cx, "it says", |_| file.exists());
    let told = fs::read_to_string(&file).unwrap();
    fs::remove_file(file).unwrap();
    told
}

/// His shell's files set one, too.
fn sets_its_own(rig: &Rig) {
    for name in [".zshrc", ".profile"] {
        let file = rig.home.join(name);
        if let Ok(text) = fs::read_to_string(&file) {
            fs::write(file, format!("{text}export KUBECONFIG=/theirs\n")).unwrap();
        }
    }
}

#[gpui::test]
fn a_terminal_goes_where_it_went(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    writes(&root, CONFIG);
    left(&root, "dev", false, cx);
    let rig = opened(&root, cx);
    sets_its_own(&rig);
    let first = word(&rig, cx);
    assert_eq!((&*first.word, first.is), ("dev · not yet", WordIs::Quiet));
    settles(&rig, cx);
    assert_eq!(word(&rig, cx).word, "dev");
    let told = kubeconfig(&rig, cx);
    let files: Vec<_> = std::env::split_paths(&told).collect();
    assert_eq!(files.len(), 2, "{told}");
    let own = fs::read_to_string(&files[0]).unwrap();
    assert!(own.contains(r#""current-context": "dev""#) && own.contains("till"), "{own}");
    assert!(!own.contains("ghp_fake") && !own.contains("acme"), "{own}");
    assert!(files[1].ends_with(Path::new(".kube/config")), "{told}");
    let kept = pin(&quits(&rig, cx));
    assert_eq!(kept.way.as_ref().map(String::len), Some(64), "and where it leads is known now");
    let session = serde_json::to_string(&kept).unwrap();
    assert!(!session.contains("ghp_fake") && !session.contains("acme"), "{session}");
}

#[gpui::test]
fn it_goes_nowhere_where_its_name_leads_elsewhere(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    writes(&root, CONFIG);
    left(&root, "dev", false, cx);
    let rig = opened(&root, cx);
    settles(&rig, cx);
    let kept = pin(&quits(&rig, cx));
    let gone = CONFIG.replace("name: dev", "name: dev-2");
    for (now, says) in [
        (CONFIG.replace("shop.acme", "other.acme"), "another cluster or user"),
        (CONFIG.replace("jane", "john"), "another cluster or user"),
        (gone, "No kubeconfig names that context any more"),
    ] {
        writes(&root, &now);
        let rig = opened(&root, cx);
        sets_its_own(&rig);
        settles(&rig, cx);
        let lost = word(&rig, cx);
        assert_eq!((&*lost.word, lost.is), ("dev — pin lost", WordIs::Warns));
        assert!(lost.says.contains(says), "{}", lost.says);
        assert!(lost.says.contains("reaches no cluster"), "{}", lost.says);
        assert_eq!(kubeconfig(&rig, cx), "/dev/null", "and never to the current context");
        assert_eq!(pin(&quits(&rig, cx)), kept, "it is tried again the next time");
    }
    writes(&root, CONFIG);
    let rig = opened(&root, cx);
    settles(&rig, cx);
    assert_eq!(word(&rig, cx).word, "dev");
}

#[gpui::test]
fn an_agent_goes_on_once_its_terminal_goes_there(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    writes(&root, CONFIG);
    left(&root, "dev", true, cx);
    let rig = opened(&root, cx);
    let agent = rig.home.join("bin/claude");
    let text = fs::read_to_string(&agent).unwrap();
    let writes = "#!/bin/bash\nprintf %s \"$KUBECONFIG\" > ~/claude.kube\n";
    fs::write(agent, text.replacen("#!/bin/bash\n", writes, 1)).unwrap();
    let words = rig.words("claude", cx);
    assert_eq!(words[0], "--resume");
    let had = fs::read_to_string(rig.home.join("claude.kube")).unwrap();
    assert!(had.contains("Kubernetes/Contexts"), "{had}");
    assert_eq!(word(&rig, cx).word, "dev");
}

#[gpui::test]
fn nothing_is_started_by_itself_on_production(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    writes(&root, CONFIG);
    left(&root, "live", true, cx);
    let rig = opened(&root, cx);
    until(cx, "the agent waits", |cx| {
        rig.bar(cx).first().is_some_and(|it| it.is == WordIs::Pressed)
    });
    let said = word(&rig, cx);
    assert_eq!((&*said.word, said.is), ("live · PRODUCTION", WordIs::Warns));
    let waits = rig.bar(cx).remove(0);
    assert_eq!(waits.word, "Claude Code waits for you");
    assert!(waits.says.contains("live, which is production"), "{}", waits.says);
    assert!(kubeconfig(&rig, cx).contains("Kubernetes/Contexts"), "only the pin is back");
    assert!(!rig.home.join("claude.words").exists());
    // It is still to go on the next time.
    let session = quits(&rig, cx);
    assert!(session.tabs.last().unwrap().pane_agents.is_some());
    let rig = opened(&root, cx);
    until(cx, "the agent waits", |cx| {
        rig.bar(cx).first().is_some_and(|it| it.is == WordIs::Pressed)
    });
    let front = rig.front(cx);
    rig.editing.agents.update(cx, |it, cx| it.word_pressed(&front, cx));
    assert_eq!(rig.words("claude", cx)[0], "--resume");
}

#[gpui::test]
fn what_the_person_types_first_stays_theirs(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    writes(&root, CONFIG);
    left(&root, "dev", false, cx);
    // They are first: a shell that waits already is told at once.
    let rig = opened_with(&root, SLOW, cx);
    let front = rig.front(cx);
    front.update(cx, |it, cx| it.paste_text("touch ~/mine", cx));
    fs::write(rig.home.join("go"), "").unwrap();
    until(cx, "a prompt", |cx| front.read_with(cx, |it, _| it.marks_prompts()));
    let begun = Instant::now();
    until(cx, "a while", |_| begun.elapsed() > Duration::from_secs(1));
    assert_eq!(word(&rig, cx).word, "dev · not yet", "a line of theirs stands there");
    rig.inside(cx).simulate_keystrokes("enter");
    settles(&rig, cx);
    assert_eq!(word(&rig, cx).word, "dev");
    // A slow shell has the two lines behind each other, and theirs first.
    until(cx, "theirs is run", |_| rig.home.join("mine").exists());
    assert!(kubeconfig(&rig, cx).contains("Kubernetes/Contexts"));
}

/// Its prompt is there and empty, and what was typed before comes behind it a while later.
#[gpui::test]
fn what_the_person_types_before_the_prompt_stays_theirs(cx: &mut TestAppContext) {
    if !zsh().ends_with("zsh") {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    writes(&root, CONFIG);
    left(&root, "dev", false, cx);
    let rig = opened_with(&root, &format!("{LATE}{SLOW}"), cx);
    let front = rig.front(cx);
    front.update(cx, |it, cx| it.paste_text("touch ~/mine", cx));
    fs::write(rig.home.join("go"), "").unwrap();
    until(cx, "an empty prompt", |cx| front.read_with(cx, |it, _| it.is_free()));
    let begun = Instant::now();
    until(cx, "a while", |_| begun.elapsed() > Duration::from_secs(2));
    assert_eq!(word(&rig, cx).word, "dev · not yet", "a line of theirs is on its way");
    assert_eq!(front.read_with(cx, |it, _| it.written()), b"touch ~/mine", "and nothing with it");
    fs::write(rig.home.join("on"), "").unwrap();
    until(cx, "theirs is there", |cx| front.read_with(cx, |it, _| it.text().contains("mine")));
    assert_eq!(word(&rig, cx).word, "dev · not yet", "and stands there");
    rig.inside(cx).simulate_keystrokes("enter");
    settles(&rig, cx);
    until(cx, "theirs is run", |_| rig.home.join("mine").exists());
    assert!(kubeconfig(&rig, cx).contains("Kubernetes/Contexts"));
}
