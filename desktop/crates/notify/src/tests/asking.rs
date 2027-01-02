//! An agent answered from its notice: what is offered, and what a press hands on.

use overterm_agents::card::Agent;

use super::*;
use crate::{About, Button, News, Press};

const BASH: &str = "\
Bash command
  rm -rf build && swift build

Do you want to proceed?
❯ 1. Yes
  2. Yes, and don't ask again for swift build commands in /tmp/x
  3. No, and tell Claude what to do differently (esc)
";

/// The notice of an agent that waits with this on its screen.
fn notice_of(screen: &str) -> Notice {
    asked(&asks(screen), &settings(), Source::Screen)
}

fn asked(asks: &Asks, settings: &Settings, from: Source) -> Notice {
    let (mut notices, tab) = desk();
    let attention = attention(from, Mark::Waiting, "Claude needs your permission");
    let news = News::of(tab, "web", &attention).asked_by(Agent::Claude, asks);
    shown(notices.tell(&news, AWAY, settings))
}

fn presses(notice: &Notice) -> Vec<Press> {
    notice.buttons.iter().map(|it| it.press.clone()).collect()
}

const OPEN: [Press; 1] = [Press::Open];

#[test]
fn the_agents_own_choices_are_the_buttons() {
    let notice = notice_of(
        "Bash command\n\n  swift build\n\nDo you want to proceed?\n❯ 1. Yes\n  2. No, and tell it what (esc)\n",
    );
    assert_eq!(notice.body, "swift build\nDo you want to proceed?");
    let button = |press, title: &str, is_no| Button { press, title: title.into(), is_no };
    assert_eq!(
        notice.buttons,
        [
            button(Press::Choice(1), "1. Yes", false),
            button(Press::Choice(2), "2. No, and tell it what (esc)", true),
            button(Press::Open, "Open", false),
        ]
    );
    assert_eq!(notice.reply, None);
}

/// Who allows more than this once looks at the pane for it, however short it is said.
#[test]
fn only_a_yes_to_this_once_is_a_button() {
    let notice = notice_of(BASH);
    assert_eq!(presses(&notice), [Press::Choice(1), Press::Choice(3), Press::Open]);
    let no = &notice.buttons[1];
    assert!(no.is_no && no.title.ends_with('…') && no.title.chars().count() == 48, "{no:?}");
    for (choices, offered) in [
        ("❯ 1. Yes\n  2. Yes, and don't ask again\n  3. No\n", &[1, 3][..]),
        ("❯ 1. Yes, for the session\n  2. No\n", &[2]),
        ("❯ 1. Postgres\n  2. SQLite\n", &[]),
        ("❯ 1. With tests\n  2. No tests\n", &[]),
    ] {
        let notice = notice_of(&format!("Bash command\n\n  make\n\nHow?\n{choices}"));
        let offered = offered.iter().map(|it| Press::Choice(*it)).chain(OPEN);
        assert_eq!(presses(&notice), offered.collect::<Vec<_>>(), "{choices}");
    }
}

/// The end of a long command says nothing of its beginning.
#[test]
fn what_is_not_in_the_notice_is_not_allowed_from_it() {
    let choices = "Do you want to proceed?\n❯ 1. Yes\n  2. No\n";
    let of = |command: &str| notice_of(&format!("Bash command\n\n{command}\n{choices}"));
    let many = "  step one\n".repeat(12);
    let long = format!("  {}\n", ["word"; 14].join(" ")).repeat(7);
    for command in [many, long] {
        let notice = of(&command);
        assert_eq!(presses(&notice), [Press::Choice(2), Press::Open], "{notice:?}");
        assert!(notice.body.starts_with('…') && notice.body.ends_with("proceed?"), "{notice:?}");
        assert!(notice.body.chars().count() <= 400);
    }
    // All of it is there, and a system cuts it: three rows are left for a command.
    for (command, is_seen) in [
        ("  one\n  two\n  three\n", true),
        ("  one\n  two\n  three\n  four\n", false),
        (&format!("  make {}\n", "a".repeat(115)), true),
        (&format!("  make {}\n", "a".repeat(116)), false),
        (&format!("  make {}\n", "ü".repeat(60)), false),
    ] {
        let notice = of(command);
        assert!(!notice.body.contains('…'), "{notice:?}");
        assert_eq!(presses(&notice).contains(&Press::Choice(1)), is_seen, "{notice:?}");
        assert!(presses(&notice).contains(&Press::Choice(2)), "{notice:?}");
    }
    // Nor is what was masked in it, or may stand above the screen.
    let notice = of("  mysql -pmade-up-pw\n");
    assert_eq!(notice.body, "mysql -p••••••\nDo you want to proceed?");
    assert_eq!(presses(&notice), [Press::Choice(2), Press::Open]);
}

#[test]
fn what_may_begin_above_the_screen_is_not_allowed() {
    let screen = "rm -rf build\n\nDo you want to proceed?\n❯ 1. Yes\n  2. No\n";
    let asks = Screen::new(screen, 80).asks();
    assert!(matches!(&asks, Asks::Question(it) if it.begins_above), "{asks:?}");
    let notice = asked(&asks, &settings(), Source::Hook);
    assert_eq!(presses(&notice), [Press::Choice(2), Press::Open]);
}

#[test]
fn a_question_with_many_answers_is_answered_in_its_pane() {
    let choices = "❯ 1. One\n  2. Two\n  3. Three\n  4. Four\n  5. No\n";
    let notice = notice_of(&format!("Which one?\n{choices}"));
    assert_eq!(presses(&notice), OPEN);
    assert_eq!(notice.body, "Which one?");
}

#[test]
fn a_write_of_terraforms_is_never_allowed_from_a_notice() {
    let screen =
        "Bash command\n\n  terraform apply\n\nDo you want to proceed?\n❯ 1. Yes\n  2. No\n";
    let asks = asks(screen);
    assert!(matches!(&asks, Asks::Question(it) if it.terraform.is_some()), "{asks:?}");
    assert_eq!(presses(&asked(&asks, &settings(), Source::Screen)), OPEN);
}

/// A choice typed into a shell would run, and what waits elsewhere is answered there.
#[test]
fn nothing_is_offered_where_no_agent_waits_for_it() {
    let asks = asks(BASH);
    let (mut notices, tab) = desk();
    let mut tell = |news: News<'_>| shown(notices.tell(&news, AWAY, &settings()));
    let waits = attention(Source::Screen, Mark::Waiting, "May I?");
    let notice = tell(News::of(tab, "web", &waits));
    assert_eq!((presses(&notice), notice.reply), (OPEN.to_vec(), None), "no agent was seen");
    let failed = attention(Source::Run, Mark::Failed, "it broke");
    let notice = tell(News::of(tab, "web", &failed).asked_by(Agent::Claude, &asks));
    assert_eq!(presses(&notice), OPEN, "it waits for nothing");
    let failed = News { mark: Mark::Failed, ..News::of(tab, "api", &waits) };
    let notice = tell(failed.asked_by(Agent::Claude, &asks));
    assert_eq!(presses(&notice), OPEN, "nor does it here");
    for from in [Source::Tool, Source::Terraform, Source::Clipboard, Source::Cluster] {
        for asks in [&asks, &Asks::Nothing] {
            let notice = asked(asks, &settings(), from);
            assert_eq!((presses(&notice), notice.reply), (OPEN.to_vec(), None), "{from:?}");
        }
    }
    for from in [Source::Hook, Source::Screen] {
        assert_eq!(presses(&asked(&asks, &settings(), from)).len(), 3, "{from:?}");
    }
}

#[test]
fn words_are_taken_where_the_agent_takes_words() {
    let notice = asked(&Asks::Nothing, &settings(), Source::Hook);
    assert_eq!(notice.reply.as_deref(), Some("Reply to Claude"));
    assert_eq!(presses(&notice), OPEN);
    let permission = Asks::Permission("Permission required: edit a.rs".into());
    for asks in [Asks::Unclear, permission.clone(), asks(BASH)] {
        assert_eq!(asked(&asks, &settings(), Source::Hook).reply, None, "{asks:?}");
    }
    let notice = asked(&permission, &settings(), Source::Hook);
    assert_eq!(
        (notice.body.as_str(), presses(&notice)),
        ("Permission required: edit a.rs", OPEN.to_vec())
    );
}

#[test]
fn the_settings_take_the_answers_away() {
    let off = Settings { answers: false, ..settings() };
    let notice = asked(&asks(BASH), &off, Source::Hook);
    assert_eq!(presses(&notice), OPEN);
    assert!(notice.body.ends_with("Do you want to proceed?"));
    assert_eq!(asked(&Asks::Nothing, &off, Source::Hook).reply, None);
    // Nobody allows what isn't said.
    let hidden = Settings { says_what: false, ..settings() };
    for asks in [asks(BASH), Asks::Nothing] {
        let notice = asked(&asks, &hidden, Source::Hook);
        assert_eq!((presses(&notice), &notice.reply), (OPEN.to_vec(), &None));
        assert_eq!(
            (notice.title.as_str(), notice.body.as_str()),
            ("Overterm", "An agent waits for you")
        );
    }
}

#[test]
fn in_the_window_it_says_what_is_asked_and_who_asks() {
    let (mut notices, tab) = desk();
    let attention = attention(Source::Hook, Mark::Waiting, "Claude needs your permission");
    let asks = asks(BASH);
    let news = News::of(tab, "web", &attention).asked_by(Agent::Claude, &asks);
    let place = Place { is_app_in_front: true, ..AWAY };
    let [Order::InWindow(said)] = &notices.tell(&news, place, &settings())[..] else { panic!() };
    assert_eq!(
        (said.title.as_str(), said.body.as_str()),
        ("web — Claude", "Do you want to proceed?")
    );
}

// A press

#[test]
fn a_choice_counts_once_and_only_where_it_was_offered() {
    let (mut notices, tab) = desk();
    let attention = attention(Source::Screen, Mark::Waiting, "Do you want to proceed?");
    let asks = asks(BASH);
    let news = News::of(tab, "web", &attention).asked_by(Agent::Claude, &asks);
    let told = |notices: &mut Notices| shown(notices.tell(&news, AWAY, &settings())).id;
    let press = |notices: &mut Notices, id: &crate::NoticeId, press| {
        let pressed = notices.pressed(id.clone(), press).unwrap();
        assert_eq!((&pressed.about, &pressed.notice), (&Some(About::Tab(tab)), id));
        // Who answered nothing is told so.
        assert_eq!(pressed.is_late, pressed.press == Press::Open);
        pressed.press
    };
    let id = told(&mut notices);
    assert_eq!(press(&mut notices, &id, Press::Choice(3)), Press::Choice(3));
    assert_eq!(press(&mut notices, &id, Press::Choice(3)), Press::Open, "once");
    // One that was left out, one that never was, and words that nobody asked for.
    for wrong in [Press::Choice(2), Press::Choice(9), Press::Reply("yes".into())] {
        let id = told(&mut notices);
        assert_eq!(press(&mut notices, &id, wrong), Press::Open);
    }
    // The agent asks something else by now, or nothing.
    let id = told(&mut notices);
    let other = super::asks("Delete all of it?\n❯ 1. Yes\n  2. No\n");
    let next = News { agent: Some((Agent::Claude, &other)), ..news.clone() };
    let newer = shown(notices.tell(&next, AWAY, &settings())).id;
    assert_eq!(press(&mut notices, &id, Press::Choice(1)), Press::Open);
    assert_eq!(press(&mut notices, &newer, Press::Choice(1)), Press::Choice(1), "it still stood");
    let id = told(&mut notices);
    assert_eq!(taken_back(notices.over(tab, Source::Screen)).len(), 1);
    assert_eq!(press(&mut notices, &id, Press::Choice(1)), Press::Open);
    let id = told(&mut notices);
    assert_eq!(taken_back(notices.answered(tab)).len(), 1);
    assert_eq!(press(&mut notices, &id, Press::Choice(3)), Press::Open);
}

/// What failed beside the question fails on.
#[test]
fn an_answer_takes_back_its_own_notice_alone() {
    let (mut notices, tab) = desk();
    let mut attention = attention(Source::Screen, Mark::Waiting, "Do you want to proceed?");
    let own = shown(notices.tell(&News::of(tab, "web", &attention), AWAY, &settings()));
    let cluster = (Source::Cluster, Mark::Failed, "web is down");
    assert!(attention.tell(cluster.0, cluster.1, cluster.2, false, Instant::now()));
    shown(notices.tell(&News::told((tab, "web"), &attention, cluster), AWAY, &settings()));
    assert_eq!(taken_back(notices.answered(tab)), [own.tag]);
    assert_eq!(notices.answered(tab), []);
}

#[test]
fn a_reply_is_handed_on_if_it_says_something() {
    let (mut notices, tab) = desk();
    let attention = attention(Source::Hook, Mark::Waiting, "What next?");
    let news = News::of(tab, "web", &attention).asked_by(Agent::Claude, &Asks::Nothing);
    for (words, is_one) in [("run the tests", true), ("", false), (" \n", false)] {
        let id = shown(notices.tell(&news, AWAY, &settings())).id;
        let reply = Press::Reply(words.into());
        let pressed = notices.pressed(id.clone(), reply.clone()).unwrap();
        assert_eq!(pressed.press, if is_one { reply.clone() } else { Press::Open }, "{words:?}");
        assert!(!pressed.is_late, "{words:?}");
        // Once: these came too late, if they are any.
        assert_eq!(notices.pressed(id, reply).unwrap().is_late, is_one, "{words:?}");
    }
}
