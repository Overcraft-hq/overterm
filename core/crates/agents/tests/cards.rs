//! The list of all agents: who comes first, and what a card says.

use std::time::{Duration, Instant};

use overterm_agents::attention::{Attention, Event, Listening, Mark, Source};
use overterm_agents::card::{Agent, Card, Doing, summary};
use overterm_agents::question::Asks;
use overterm_agents::screen::Screen;
use overterm_usage::doing;

fn card(title: &str, agent: Option<Agent>) -> Card {
    Card { title: title.into(), agent, is_running: agent.is_some(), ..Card::default() }
}

#[test]
fn who_needs_the_person_comes_first() {
    let now = Instant::now();
    let marked = |title: &str, mark, ago| {
        let mut card = card(title, Some(Agent::Claude));
        let since = now - Duration::from_secs(ago);
        card.attention.tell(Source::Hook, mark, "words", false, since);
        card
    };
    let mut working = card("works", Some(Agent::Claude));
    working.attention.hear(Event::Working(None), Listening::new(false), now);
    let mut cards = [
        card("shell", None),
        card("at rest", Some(Agent::Pi)),
        marked("done", Mark::Done, 0),
        working,
        marked("failed", Mark::Failed, 0),
        marked("asked just now", Mark::Waiting, 5),
        marked("asked long ago", Mark::Waiting, 500),
        card("another shell", None),
    ];
    assert_eq!(
        summary(&cards),
        "2 waiting · 1 failed · 1 finished · 1 working · 6 agents · 8 tabs"
    );
    cards.sort_by_key(|it| it.place(now));
    let titles: Vec<&str> = cards.iter().map(|it| it.title.as_str()).collect();
    let expected = [
        "asked long ago",
        "asked just now",
        "failed",
        "works",
        "done",
        "at rest",
        "shell",
        "another shell",
    ];
    assert_eq!(titles, expected);
    assert_eq!(summary(&[card("one", Some(Agent::Pi))]), "1 agent · 1 tab");
}

#[test]
fn a_card_says_what_it_shows() {
    let screen = vec!["a".to_owned()];
    let of = |agent, screen: &[String]| Card { screen: screen.to_vec(), ..card("t", agent) }.note();
    assert_eq!(of(None, &screen), None, "a shell has no session");
    assert_eq!(
        of(Some(Agent::Codex), &screen).as_deref(),
        Some("Which Codex session is its own isn't known: the last lines on its screen")
    );
    assert_eq!(
        of(Some(Agent::Pi), &screen).as_deref(),
        Some("pi's session isn't read here: the last lines on its screen")
    );
    assert_eq!(
        of(Some(Agent::Gemini), &[]).as_deref(),
        Some("Gemini's session isn't read here, and its screen shows nothing yet")
    );
    let doing = Doing { request: Some("fix it".into()), ..Doing::default() };
    let read = Card { doing: Some(doing), ..card("t", Some(Agent::Codex)) };
    assert_eq!(read.note(), None);
}

#[test]
fn a_card_is_said_in_sentences() {
    let now = Instant::now();
    let mut attention = Attention::default();
    let since = now - Duration::from_secs(250);
    attention.tell(Source::Hook, Mark::Waiting, "Claude asks to run Bash: make", false, since);
    let screen = Screen::new("Do you want to proceed?\n❯ 1. Yes\n  2. No", 80);
    let Asks::Question(question) = screen.asks() else { panic!("a question") };
    let doing = Doing {
        title: Some("Fix the flaky login".into()),
        request: Some("make the **login** test\npass".into()),
        tool: Some(doing::Tool { words: "Bash: make test".into(), is_running: true }),
        ..Doing::default()
    };
    let waiting = Card {
        attention,
        folder: Some("/repo/shop/".into()),
        branch: Some("feat/login".into()),
        pull_request: Some(12),
        panes: 2,
        doing: Some(doing),
        question: Some(question),
        task: Some("Fix the login".into()),
        uses: Some("CPU 12%, memory 340 MB".into()),
        left_behind: 2,
        ..card("shop", Some(Agent::Claude))
    };
    assert_eq!(
        waiting.spoken(now),
        "shop, Claude, waiting for you. Task: Fix the login. Claude asks to run Bash: make. \
         waiting 4 min. It asks: Do you want to proceed?; answers Yes, No. \
         in shop on feat/login pull request 12 2 panes. Fix the flaky login. \
         You asked: make the login test pass. Now: Bash: make test. CPU 12%, memory 340 MB. \
         left 2 behind"
    );
    let ended = Card { is_running: false, ..card("shop", Some(Agent::Pi)) };
    assert_eq!(
        ended.spoken(now),
        "shop, pi, not running. pi's session isn't read here, and its screen shows nothing yet"
    );
    assert_eq!(card("build", None).spoken(now), "build, shell, idle");
    let mut busy = card("build", None);
    busy.attention.hear(Event::Working(None), Listening::new(true), now);
    assert_eq!(busy.spoken(now), "build, shell, a command is running");
}
