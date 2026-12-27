//! What waits for the person, how each is answered, and in which order.

use std::time::{Duration, Instant};

use overterm_agents::attention::{Attention, Event, Listening, Mark, Source};
use overterm_agents::card::Agent;
use overterm_agents::inbox::{Answer, Card, Inbox, Key, Offer, Tab};
use overterm_agents::screen::Screen;

const EDIT: &str = "Edit file  src/bank.ts\n 41 +   verify(body)\n\n\
    Do you want to make this edit?\n❯ 1. Yes\n  2. Yes, and don't ask again this session\n  3. No";

fn bell(attention: &mut Attention, now: Instant) {
    attention.hear(Event::Bell, Listening::new(false), now);
}

/// A tab's words, one after another, a second apart.
fn told(words: &[(Source, Mark, &str)]) -> Attention {
    let mut attention = Attention::default();
    let start = Instant::now();
    for (at, (from, mark, words)) in words.iter().enumerate() {
        attention.tell(*from, *mark, words, false, start + Duration::from_secs(at as u64));
    }
    attention
}

fn card(attention: &Attention, agent: Option<Agent>, screen: &str) -> Option<Card<u8>> {
    let screen = || Some(Screen::new(screen, 80));
    let tab =
        Tab { id: 1, title: "shop", attention, agent, screen: &screen, tool: Some("Bash: make") };
    let mut inbox = Inbox::default();
    inbox.update([&tab]);
    inbox.cards().first().cloned()
}

fn waiting() -> Attention {
    let mut attention = Attention::default();
    bell(&mut attention, Instant::now());
    attention
}

#[test]
fn a_question_is_answered_with_its_choices() {
    let shown = card(&waiting(), Some(Agent::Claude), EDIT).unwrap();
    assert_eq!(shown.headline, "shop wants to make this edit");
    assert!(matches!(&shown.answer, Answer::Question(it) if it.choices.len() == 3));
    assert_eq!(shown.tool.as_deref(), Some("Bash: make"));
    let keys = [Key::Answer, Key::Always, Key::Deny].map(|it| shown.choice(it));
    assert_eq!(keys, [Some(1), Some(2), Some(3)]);
    assert_eq!(shown.offers, []);
    // The marked one has its button already.
    let moved = EDIT.replace("❯ 1", "  1").replace("  3. No", "❯ 3. No");
    let moved = card(&waiting(), None, &moved).unwrap();
    let keys = [Key::Answer, Key::Always, Key::Deny].map(|it| moved.choice(it));
    assert_eq!(keys, [Some(3), Some(2), None]);
}

#[test]
fn words_go_to_an_agent_that_takes_them() {
    let of = |agent, screen: &str| card(&waiting(), agent, screen).unwrap().answer;
    let prose = "What should the file be called?\n\n> ";
    assert_eq!(of(Some(Agent::Pi), prose), Answer::Words(Agent::Pi));
    // In a shell they would be a command.
    assert_eq!(of(None, prose), Answer::InPane);
    // A dialog drops them, and Return takes what it has marked.
    for screen in [
        "△ Permission required\n  $ make\n  Allow once   Allow always   Reject",
        "Which one?\n❯ 1. Postgres\n     It is there already\n  2. SQLite\n     A file",
        "  Enter a value: ",
    ] {
        assert_eq!(of(Some(Agent::Opencode), screen), Answer::InPane, "{screen}");
    }
    let asks = Attention::default();
    assert!(card(&asks, Some(Agent::Pi), prose).is_none(), "it isn't asked for anything");
    let done = told(&[(Source::Run, Mark::Done, "plan is done")]);
    assert_eq!(card(&done, Some(Agent::Claude), EDIT).unwrap().answer, Answer::None);
}

#[test]
fn what_terraform_waits_for_is_answered_in_its_pane() {
    let screen = "Bash command\n\n  terraform apply\n\nDo you want to proceed?\n❯ 1. Yes\n  2. No";
    let read = card(&waiting(), Some(Agent::Claude), screen).unwrap();
    assert_eq!(read.answer, Answer::InPane, "nobody but the screen has said it yet");
    let mut said = told(&[(Source::Terraform, Mark::Waiting, "asks to run terraform apply")]);
    for _ in 0..2 {
        let shown = card(&said, Some(Agent::Claude), EDIT).unwrap();
        assert_eq!(shown.answer, Answer::InPane, "in another of its panes");
        assert_eq!(shown.headline, "shop asks to run terraform apply");
        assert_eq!((shown.mark, &shown.tool), (Mark::Waiting, &None));
        assert_eq!([Key::Answer, Key::Always, Key::Deny].map(|it| shown.choice(it)), [None; 3]);
        // He looked, and left it there.
        said.look();
    }
}

#[test]
fn a_tools_write_has_its_own_answer() {
    let mut asked = told(&[(Source::Tool, Mark::Waiting, "scale api to 0")]);
    bell(&mut asked, Instant::now());
    let shown = card(&asked, Some(Agent::Claude), EDIT).unwrap();
    assert_eq!((shown.answer, shown.headline.as_str()), (Answer::Tool, "shop — scale api to 0"));
    asked.look();
    let shown = card(&asked, Some(Agent::Claude), EDIT).unwrap();
    assert_eq!((shown.answer, shown.mark), (Answer::Tool, Mark::Waiting), "he looked at the tab");
    assert!(shown.since.is_some());
    asked.over(Source::Tool);
    assert!(card(&asked, Some(Agent::Claude), EDIT).is_none());
}

#[test]
fn what_failed_is_let_go_of_unless_it_goes_by_itself() {
    use Offer::{AskWhy, Checks, Disk, Dismiss, LeftBehind};
    let failed = Mark::Failed;
    for (words, offers) in [
        (vec![(Source::Container, failed, "api exited (1)")], vec![Dismiss]),
        (vec![(Source::Run, Mark::Done, "plan is done")], vec![Dismiss]),
        (vec![(Source::Disk, failed, "the disk is full")], vec![Disk, Dismiss]),
        (vec![(Source::LeftBehind, Mark::Done, "left node :3001 running")], vec![LeftBehind]),
        (vec![(Source::Cluster, failed, "api: CrashLoopBackOff")], vec![AskWhy]),
        (vec![(Source::Checks, failed, "checks failed")], vec![Checks]),
        // Under a newer failure they are still there.
        (
            vec![(Source::Checks, failed, "checks failed"), (Source::Container, failed, "exited")],
            vec![Checks],
        ),
        (vec![(Source::Hook, Mark::Waiting, "asks")], vec![]),
    ] {
        assert_eq!(card(&told(&words), None, "").unwrap().offers, offers, "{words:?}");
    }
}

#[test]
fn failed_checks_stay_until_they_are_green() {
    let mut red = told(&[(Source::Checks, Mark::Failed, "checks failed on #12")]);
    red.look();
    assert!(!red.needs_you());
    let shown = card(&red, None, "").unwrap();
    assert_eq!(
        (shown.mark, shown.headline.as_str()),
        (Mark::Failed, "shop — checks failed on #12")
    );
    // They failed while he was in the tab, where nothing says so.
    let mut there = Attention::default();
    assert!(!there.tell(Source::Checks, Mark::Failed, "checks failed", true, Instant::now()));
    assert!(!there.needs_you());
    assert_eq!(card(&there, None, "").unwrap().offers, [Offer::Checks]);
    // Another word is said over it, with what can be done of both.
    there.tell(Source::Hook, Mark::Waiting, "asks", false, Instant::now());
    let shown = card(&there, Some(Agent::Claude), "> ").unwrap();
    assert_eq!((shown.mark, shown.words.as_deref()), (Mark::Waiting, Some("asks")));
    there.over(Source::Hook);
    there.over(Source::Checks);
    assert!(card(&there, None, "").is_none());
}

#[test]
fn who_waits_longest_comes_first_and_the_keys_stay_on_their_card() {
    let now = Instant::now();
    let at = |from, mark, seconds| {
        let mut attention = Attention::default();
        attention.tell(from, mark, "words", false, now + Duration::from_secs(seconds));
        attention
    };
    let all = [
        at(Source::Run, Mark::Done, 0),
        at(Source::Container, Mark::Failed, 0),
        at(Source::Hook, Mark::Waiting, 9),
        Attention::default(),
        at(Source::Hook, Mark::Waiting, 5),
        at(Source::Run, Mark::Done, 0),
    ];
    let update = |inbox: &mut Inbox<usize>, all: &[Attention]| {
        let tab = |(id, attention)| Tab {
            id,
            title: "tab",
            attention,
            agent: None,
            screen: &|| None,
            tool: None,
        };
        let tabs: Vec<Tab<usize>> = all.iter().enumerate().map(tab).collect();
        inbox.update(&tabs)
    };
    let mut inbox = Inbox::default();
    assert!(update(&mut inbox, &all));
    let ids: Vec<usize> = inbox.cards().iter().map(|it| it.id).collect();
    assert_eq!(ids, [4, 2, 1, 0, 5]);
    assert!(!update(&mut inbox, &all), "nothing is new");
    assert_eq!(inbox.counts().words(), "2 waiting · 1 failed · 2 finished");
    assert_eq!(inbox.finished().collect::<Vec<_>>(), [1, 0, 5]);
    assert_eq!(inbox.highlighted().map(|it| it.id), Some(4));
    assert!(inbox.others_wait(4) && inbox.others_wait(2));
    inbox.go(-1);
    assert_eq!(inbox.highlighted().map(|it| it.id), Some(5));
    inbox.go(2);
    assert_eq!(inbox.highlighted().map(|it| it.id), Some(2));
    update(&mut inbox, &all[..3]);
    assert_eq!(inbox.cards()[0].id, 2);
    update(&mut inbox, &all);
    assert_eq!((inbox.cards()[0].id, inbox.highlighted().map(|it| it.id)), (4, Some(2)));
    // The first one was answered: the keys are where they were.
    let answered = [Attention::default(), Attention::default(), all[2].clone()];
    assert!(update(&mut inbox, &answered));
    assert_eq!(inbox.highlighted().map(|it| it.id), Some(2));
    assert!(!inbox.others_wait(2));
    assert!(update(&mut inbox, &[]));
    assert!(inbox.highlighted().is_none());
    inbox.go(1);
    assert_eq!(inbox.counts().words(), "Nothing waiting");
}

#[test]
fn a_screen_is_read_only_where_the_tab_waits() {
    let reads = std::cell::Cell::new(0);
    let screen = || {
        reads.set(reads.get() + 1);
        None
    };
    for (attention, count) in [
        (Attention::default(), 0),
        (told(&[(Source::Container, Mark::Failed, "exited")]), 0),
        (told(&[(Source::Tool, Mark::Waiting, "scale api")]), 0),
        (waiting(), 1),
    ] {
        reads.set(0);
        let tab = Tab {
            id: 1,
            title: "t",
            attention: &attention,
            agent: None,
            screen: &screen,
            tool: None,
        };
        Inbox::default().update([&tab]);
        assert_eq!(reads.get(), count, "{attention:?}");
    }
}
