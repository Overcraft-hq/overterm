//! What is asked before a terminal, a window or the app is closed.

use std::time::Duration;

use overterm_terraform::closing::{
    Button, Closing, InPane, Ours, has_ended, inits_go, plans_go, question,
};
use overterm_terraform::command;

fn pane(line: &str, place: &str) -> InPane {
    let command = command::command(line).unwrap();
    InPane { command, root: Some("envs/prod".to_owned()), place: place.to_owned() }
}

fn ours(root: &str, minutes: u64, outlives_the_app: bool) -> Ours {
    Ours { root: root.to_owned(), age: Duration::from_secs(minutes * 60), outlives_the_app }
}

#[test]
fn a_terraform_that_writes_isnt_closed_in_silence() {
    for (line, name) in [
        ("terraform apply -auto-approve", "terraform apply"),
        ("tofu destroy", "tofu destroy"),
        ("terraform state rm a.b", "terraform state rm"),
        ("terraform import a.b c", "terraform import"),
    ] {
        let words = question(Closing::Pane, &[pane(line, "this pane")], &[], &[]).unwrap();
        assert_eq!(words.title, format!("{name} is running in envs/prod (this pane)."));
        assert_eq!(words.buttons, [Button::Interrupt, Button::CloseAnyway, Button::Cancel]);
    }
    for line in ["terraform plan", "terraform fmt", "terraform output"] {
        assert_eq!(question(Closing::App, &[pane(line, "this pane")], &[], &[]), None, "{line}");
    }
}

#[test]
fn several_are_counted() {
    let panes = [
        pane("terraform plan", "one"),
        pane("terraform apply", "two"),
        pane("terraform destroy", "three"),
        pane("terraform apply", "four"),
    ];
    let words = question(Closing::Window, &panes, &[], &[]).unwrap();
    assert_eq!(
        words.title,
        "terraform apply is running in envs/prod (two), and 2 more terraforms."
    );
    assert!(words.detail.starts_with("Closing the window kills it at once"));
    let mut nowhere = pane("terraform apply", "two");
    nowhere.root = None;
    let words = question(Closing::Tab, &[nowhere], &[], &[]).unwrap();
    assert_eq!(words.title, "terraform apply is running in two.");
}

#[test]
fn an_apply_is_asked_about_when_the_app_quits_alone() {
    let applies = [ours("envs/dev", 12, true)];
    for closing in [Closing::Pane, Closing::Tab, Closing::Window] {
        assert_eq!(question(closing, &[], &applies, &applies), None);
    }
    let words = question(Closing::App, &[], &applies, &[]).unwrap();
    assert_eq!(words.title, "An apply has been running in envs/dev for 12 min.");
    assert!(words.detail.starts_with("It goes on without Overterm, which finds it again"));
    assert_eq!(words.buttons, [Button::CloseAnyway, Button::Cancel]);
    assert_eq!(Button::CloseAnyway.word(Closing::App), "Quit Anyway");
}

#[test]
fn one_that_ends_with_the_app_is_said_first() {
    let applies = [ours("envs/dev", 12, true), ours("envs/prod", 0, false)];
    let words = question(Closing::App, &[], &applies, &[]).unwrap();
    assert_eq!(words.title, "An apply has been running in envs/prod for 0 s, and 1 more apply.");
    assert!(words.detail.starts_with("Here it ends with Overterm"), "{}", words.detail);
}

#[test]
fn everything_is_one_question() {
    let words = question(
        Closing::App,
        &[pane("terraform apply", "acme")],
        &[ours("envs/dev", 61, true)],
        &[ours("envs/test", 1, true)],
    )
    .unwrap();
    assert_eq!(words.title, "terraform apply is running in envs/prod (acme).");
    let parts: Vec<&str> = words.detail.split("\n\n").collect();
    assert!(parts[0].starts_with("Quitting kills it at once"));
    assert!(parts[1].starts_with("An apply has been running in envs/dev for 1 h 1 min. It goes"));
    assert!(parts[2].starts_with("A test that makes real things has been running in envs/test"));
    assert_eq!(parts.len(), 3);
    assert_eq!(words.buttons, [Button::Interrupt, Button::CloseAnyway, Button::Cancel]);
}

#[test]
fn what_was_interrupted_says_when_it_has_ended() {
    let one = [pane("terraform apply", "acme")];
    assert_eq!(one[0].is_ending(), "terraform apply was interrupted and is ending");
    let words = has_ended(Closing::App, &one).unwrap();
    assert_eq!(words.title, "terraform apply has ended in envs/prod (acme).");
    assert!(words.detail.ends_with("Quit now?"));
    assert_eq!(words.buttons, [Button::CloseNow, Button::Cancel]);
    assert_eq!(has_ended(Closing::App, &[]), None);
}

#[test]
fn a_plan_on_its_way_is_said_to_go() {
    let roots = |all: &[&str]| all.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
    assert_eq!(plans_go(&[]), None);
    let one = plans_go(&roots(&["envs/dev"])).unwrap();
    assert_eq!(one, "A plan of envs/dev is on its way, and is lost with Overterm.");
    let two = plans_go(&roots(&["envs/dev", "net"])).unwrap();
    assert!(two.starts_with("Plans are on their way, of envs/dev, and 1 more root,"), "{two}");

    assert_eq!(inits_go(&[]), None);
    let one = inits_go(&roots(&["envs/dev"])).unwrap();
    assert!(one.contains("of envs/dev is on its way") && one.contains("half made"), "{one}");
    let two = inits_go(&roots(&["envs/dev", "net"])).unwrap();
    assert!(two.starts_with("Inits are on their way, of envs/dev, and 1 more root,"), "{two}");
}
