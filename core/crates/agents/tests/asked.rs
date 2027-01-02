//! A question answered: which key, and when none.

use overterm_agents::answer::{Next, Press, Reply};
use overterm_agents::question::{Asks, Question};
use overterm_agents::screen::Screen;
use proptest::prelude::*;

fn screen(text: &str) -> Screen {
    Screen::new(text, 80)
}

fn codex(command: &str, marked: usize) -> Screen {
    let labels = ["Yes, proceed (y)", "Yes, and don't ask again (p)", "No, and tell Codex (esc)"];
    let choice = |(at, label): (usize, &&str)| {
        format!("{} {}. {label}\n", if at + 1 == marked { '›' } else { ' ' }, at + 1)
    };
    let choices: String = labels.iter().enumerate().map(choice).collect();
    screen(&format!("Would you like to run the following command?\n\n  $ {command}\n\n{choices}"))
}

fn claude(command: &str) -> Screen {
    screen(&format!("Bash command\n\n  {command}\n\nDo you want to proceed?\n❯ 1. Yes\n  2. No\n"))
}

fn question(screen: &Screen) -> Question {
    match screen.asks() {
        Asks::Question(question) => question,
        other => panic!("{other:?} on {screen:?}"),
    }
}

fn press(question: &Question, number: u8, now: &Screen) -> Option<Press> {
    question.answer(number, now).map(|it| it.press())
}

#[test]
fn only_the_question_that_was_shown_is_answered() {
    let shown = question(&codex("make deploy", 1));
    assert_eq!(press(&shown, 3, &codex("make deploy", 1)), Some(Press::Digit(3)));
    for now in [codex("make destroy", 1), claude("make deploy"), screen("done\n$ "), screen("")] {
        assert_eq!(press(&shown, 3, &now), None, "{now:?}");
    }
    assert_eq!(press(&shown, 4, &codex("make deploy", 1)), None, "it isn't among them");
}

#[test]
fn the_mark_is_where_it_is_now() {
    let shown = question(&codex("make deploy", 1));
    // Somebody went down to the No: Return takes that, and not the Yes any more.
    let now = codex("make deploy", 3);
    assert_eq!(press(&shown, 3, &now), Some(Press::Return));
    assert_eq!(press(&shown, 1, &now), Some(Press::Digit(1)));
}

/// The screen may not have changed yet, and the key may have been enough.
#[test]
fn nothing_follows_a_key_that_answers() {
    let now = codex("make deploy", 1);
    let mut answer = question(&now).answer(1, &now).expect("a key");
    assert_eq!((answer.press(), answer.look(&now)), (Press::Return, Next::Done));

    let gemini = |marked: usize| {
        let mark = |at| if at == marked { '●' } else { ' ' };
        screen(&format!("Allow execution of [npm]?\n{} 1. Allow once\n{} 2. No", mark(1), mark(2)))
    };
    let mut answer = question(&gemini(1)).answer(2, &gemini(1)).expect("a key");
    assert_eq!((answer.press(), answer.look(&gemini(2))), (Press::Digit(2), Next::Done));
}

#[test]
fn what_stands_around_a_question_is_no_part_of_it() {
    // The last choice fills its row, and the hint is right under it.
    let text = "Do you want to proceed?\n❯ 1. Yes\n  2. No, and say what to do\n  Esc to cancel";
    let shown = question(&Screen::new(text, 28));
    assert_eq!(shown.choices[1].label, "No, and say what to do");

    // One that was answered, and what was told after it.
    let before =
        "Would you like to run the following command?\n\n  $ make lint\n\n✔ You approved it\n\n";
    let text = "Would you like to run the following command?\n\n  $ make\n\n› 1. Yes\n  2. No";
    assert_eq!(question(&screen(&format!("{before}{text}"))).about, ["$ make"]);

    // A line across the pane that the command draws itself.
    let rule = "─".repeat(80);
    let text = format!(
        "{rule}\nBash command\n\n  cat <<'END'\n  rm -rf build\n  {}\n\n  END\n\n\
         Do you want to proceed?\n❯ 1. Yes\n  2. No",
        "─".repeat(77)
    );
    assert!(!question(&screen(&text)).begins_above);
    assert_eq!(question(&screen(&text)).about, ["cat <<'END'", "rm -rf build", "", "END"]);

    // Without that line nobody knows how much of it stood above.
    let cut = question(&screen(text.split_once('\n').unwrap().1));
    assert_eq!((&cut.about[..], cut.begins_above), (&["END".to_owned()][..], true));

    // opencode's buttons, long after.
    let dialog = "△ Permission required\n$ make\nAllow once   Reject\n";
    assert_eq!(screen(dialog).asks().says(), Some("Permission required — $ make"));
    let after = screen(&(dialog.to_owned() + &"output\n".repeat(5)));
    assert_eq!(after.asks().says(), None);
}

#[test]
fn two_commands_that_are_shown_alike_are_not_the_same() {
    let (one, other) = (codex("mysql -pmade-up-pw", 1), codex("mysql -pmade-up-too", 1));
    let shown = question(&one);
    assert_eq!(shown.about, question(&other).about);
    assert_eq!(press(&shown, 1, &one), Some(Press::Return));
    assert_eq!(press(&shown, 1, &other), None);
}

#[test]
fn what_terraform_is_asked_to_write_is_not_answered_from_here() {
    for (command, write) in [
        ("terraform apply plan.out", Some("terraform apply")),
        (
            "cd envs/prod && AWS_PROFILE=acme aws-vault exec acme -- tofu destroy",
            Some("tofu destroy"),
        ),
        ("terraform \\\n    apply -auto-approve", Some("terraform apply")),
        // A row ended in the middle of the word.
        ("terraform -chdir=envs/prod a\n  pply", Some("terraform apply")),
        ("set -e\n  make\n  terraform state rm aws_s3_bucket.logs", Some("terraform state rm")),
        ("terraform plan", None),
        ("terraform state list", None),
        ("grep -r 'terraform apply' docs", None),
        ("make apply", None),
    ] {
        for now in [codex(command, 1), claude(command)] {
            let shown = question(&now);
            assert_eq!(shown.terraform.as_deref(), write, "{command}");
            assert_eq!(press(&shown, 1, &now).is_none(), write.is_some(), "{command}");
        }
    }
}

/// Nobody allows what he wasn't shown.
#[test]
fn a_yes_needs_all_of_it_shown() {
    let command: Vec<String> = (0..20).map(|it| format!("echo {it}")).collect();
    let long = question(&codex(&command.join("\n    "), 1));
    let lines = long.about.len();
    assert!(lines >= 20, "{lines}");
    // Yes, always and no, by how much of it was in sight.
    let may = |question: &Question, shown| [1, 2, 3].map(|it| question.may_take(it, shown));
    assert_eq!(may(&long, 0), [false, false, true]);
    assert_eq!(may(&long, lines - 1), [false, false, true]);
    assert_eq!(may(&long, lines), [true, true, true]);
    assert_eq!([0, 4].map(|it| long.may_take(it, lines)), [false; 2], "it isn't among them");
    // More may stand above the screen.
    let mut above = long.clone();
    above.begins_above = true;
    assert_eq!(may(&above, usize::MAX), [false, false, true]);
    let terraform = question(&codex("terraform apply", 1));
    assert!(terraform.terraform.is_some());
    assert_eq!(may(&terraform, usize::MAX), [false; 3], "in its pane alone");
}

/// For who has only a notice of it: the one yes that goes no further, and the one no
/// that can be nothing else.
#[test]
fn the_yes_and_the_no_that_are_certain() {
    let of = |choices: &[&str]| {
        let line = |(at, it): (usize, &&str)| {
            format!("{} {}. {it}\n", if at == 0 { '❯' } else { ' ' }, at + 1)
        };
        let choices: String = choices.iter().enumerate().map(line).collect();
        let question = question(&screen(&format!("Do you want to proceed?\n{choices}")));
        let number = |it: Option<&overterm_agents::question::Choice>| it.map(|it| it.number);
        (number(question.allow_once()), number(question.certain_no()))
    };
    for (choices, expected) in [
        (&["Yes", "No"][..], (Some(1), Some(2))),
        (
            &["Yes, proceed (y)", "Yes, and don't ask again (p)", "No, and tell Codex (esc)"],
            (Some(1), Some(3)),
        ),
        (
            &["Allow once", "Allow for this session", "No, suggest changes (esc)"],
            (Some(1), Some(3)),
        ),
        (&["Yes, allow all edits during this session", "Yes", "No (esc)"], (Some(2), Some(3))),
        // A plan of Claude Code's: each yes says how it goes on.
        (
            &["Yes, and auto-accept edits", "Yes, and manually approve edits", "No, keep planning"],
            (None, Some(3)),
        ),
        // More than this once, whatever is in the brackets.
        (&["Yes (for all files)", "No"], (None, Some(2))),
        (&["Yes", "Yes, proceed", "No"], (None, Some(3))),
        // No no among them, or none that is certain.
        (&["Yes", "Later"], (None, None)),
        (&["With tests", "No tests"], (None, None)),
        (&["Yes", "No, go on without it", "No, stop"], (None, None)),
    ] {
        assert_eq!(of(choices), expected, "{choices:?}");
    }
}

#[test]
fn what_is_shown_in_other_words_is_said_to_be() {
    for (command, is_masked) in [
        ("make deploy", false),
        ("mysql -pmade-up-pw", true),
        ("rm \u{202e}txt.a", true),
        ("echo 'grüße'", false),
    ] {
        for now in [codex(command, 1), claude(command)] {
            assert_eq!(question(&now).is_masked, is_masked, "{command}");
        }
    }
}

#[test]
fn a_reply_waits_for_its_words() {
    let before = screen("What should it be called?\n\n> ");
    let there = screen("What should it be called?\n\n> bank-webhooks");
    let mut reply = Reply::new("bank-webhooks", &before).expect("words");
    assert_eq!(reply.look(&before), Next::Look);
    assert_eq!(reply.look(&there), Next::Return);

    // A dialog opened in the meantime: it would take the Return.
    let asked = screen("> bank-webhooks\nDo you want to proceed?\n❯ 1. Yes\n  2. No");
    let mut reply = Reply::new("bank-webhooks", &before).expect("words");
    assert_eq!(reply.look(&asked), Next::Done);

    // They never came.
    let mut reply = Reply::new("bank-webhooks", &before).expect("words");
    let looks = (0..).take_while(|_| reply.look(&before) == Next::Look).count();
    assert_eq!(looks, 14);
}

#[test]
fn no_words_for_a_dialog() {
    assert!(Reply::new("no", &claude("make")).is_none());
    assert!(Reply::new("no", &screen("△ Permission required\n  Allow once   Reject")).is_none());
    assert!(Reply::new(" \n", &screen("> ")).is_none());
}

/// Rows as an agent draws them, in any order and with anything between them.
fn rows() -> impl Strategy<Value = Vec<String>> {
    let drawn = [
        "",
        "Do you want to go?",
        "Would you like to run the following command?",
        "$ make",
        "❯ 1. Yes",
        "› 1. Yes",
        "│ ● 1. Yes │",
        "  1. Yes",
        "  2. No",
        "❯ 2. No",
        "  2. Yes, and so",
        "     on",
        "  3. No",
        "› 3. No",
        "Esc to cancel",
        "────────────",
        "output",
    ];
    let drawn = prop::sample::select(drawn.to_vec()).prop_map(str::to_owned);
    let other = "([❯›●>*│ ]{0,3}[1-3][.)] )?[a-zNo?，保 e\u{301}\u{202e}]{0,12}[?│]?\r?";
    prop::collection::vec(prop_oneof![9 => drawn, 1 => other], 0..9)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    /// Whatever is on a screen, a question is a whole one: its choices are numbered
    /// from 1, one of them is marked, and it asks.
    #[test]
    fn a_question_is_whole(rows in rows(), columns in 0..60_usize) {
        if let Asks::Question(question) = Screen::new(&rows.join("\n"), columns).asks() {
            let numbers: Vec<u8> = question.choices.iter().map(|it| it.number).collect();
            let expected: Vec<u8> = (1..=numbers.len() as u8).collect();
            prop_assert_eq!(numbers, expected);
            prop_assert!(question.choices.len() > 1);
            prop_assert_eq!(question.choices.iter().filter(|it| it.is_marked).count(), 1);
            prop_assert!(question.text.ends_with('?'));
        }
    }
}

/// As Claude Code's looks, with that choice marked.
fn list(marked: u8) -> Screen {
    let mark = |it| if it == marked { '❯' } else { ' ' };
    let text = format!(
        "{}\n Bash command\n\n   make test\n\n Do you want to proceed?\n {} 1. Yes\n {} 2. Yes, and \
         don't ask again\n {} 3. No, tell Claude what to do instead\n\n Esc to cancel",
        "─".repeat(80),
        mark(1),
        mark(2),
        mark(3)
    );
    Screen::new(&text, 80)
}

#[test]
fn a_mark_that_moves_late_is_waited_for_and_not_for_ever() {
    let Asks::Question(question) = list(1).asks() else { panic!("it asks") };
    let mut answer = question.answer(3, &list(1)).unwrap();
    let looks = [1, 1, 3, 3].map(|marked| answer.look(&list(marked)));
    assert_eq!(looks, [Next::Look, Next::Look, Next::Look, Next::Return]);
    // One that never moves is left as it is.
    let mut answer = question.answer(3, &list(1)).unwrap();
    assert_eq!((0..).take_while(|_| answer.look(&list(1)) == Next::Look).count(), 4);
    // Somebody else moved it, or it is gone: no Return.
    for other in [list(2), Screen::new("working", 80)] {
        let mut answer = question.answer(3, &list(1)).unwrap();
        assert_eq!((answer.look(&list(1)), answer.look(&other)), (Next::Look, Next::Done));
        assert_eq!(question.answer(3, &list(1)).unwrap().look(&other), Next::Done);
    }
    let mut answer = question.answer(3, &list(1)).unwrap();
    assert_eq!((answer.look(&list(3)), answer.look(&list(1))), (Next::Look, Next::Done));
}
