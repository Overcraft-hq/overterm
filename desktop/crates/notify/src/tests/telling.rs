//! Which notice is shown, where, how often, and until when.

use overterm_settings::value::Value;

use super::*;
use crate::{About, News, NoticeId, Page, Press, SAYS_WHAT, Sound};

const TITLE: &str = "web";

/// What becomes of news with this mark, of a tab in this place.
fn told(mark: Mark, place: Place, settings: &Settings) -> Vec<Order> {
    let (mut notices, tab) = desk();
    let attention = attention(Source::Run, mark, "so it is");
    notices.tell(&News::of(tab, TITLE, &attention), place, settings)
}

#[test]
fn a_tab_that_nobody_looks_at_is_told_of() {
    for mark in [Mark::Waiting, Mark::Failed, Mark::Done] {
        let notice = shown(told(mark, AWAY, &settings()));
        assert_eq!((notice.title.as_str(), notice.body.as_str()), (TITLE, "so it is"));
        assert!(!notice.is_for_all);
        // Selected in its window, with that behind another program.
        shown(told(mark, Place { is_on_screen: true, ..AWAY }, &settings()));
    }
}

#[test]
fn who_sees_it_or_wants_quiet_is_told_nothing() {
    let quiet = [
        Place { is_app_in_front: true, is_on_screen: true, ..AWAY },
        Place { is_muted: true, ..AWAY },
        Place { is_closing: true, ..AWAY },
        Place { is_muted: true, is_app_in_front: true, ..AWAY },
        Place { is_muted: true, is_outside_focus: true, ..AWAY },
    ];
    for place in quiet {
        for mark in [Mark::Waiting, Mark::Failed, Mark::Done] {
            assert_eq!(told(mark, place, &settings()), [], "{mark:?} {place:?}");
        }
    }
}

/// In front, the system says nothing of a tab: the window does, of who waits.
#[test]
fn in_front_the_window_says_it() {
    let place = Place { is_app_in_front: true, ..AWAY };
    match &told(Mark::Waiting, place, &settings())[..] {
        [Order::InWindow(it)] => {
            assert_eq!((it.title.as_str(), it.body.as_str()), (TITLE, "so it is"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(told(Mark::Failed, place, &settings()), []);
    assert_eq!(told(Mark::Done, place, &settings()), []);
    let off = Settings { in_window: false, ..settings() };
    assert_eq!(told(Mark::Waiting, place, &off), []);
    // The window's words are not the system's to switch off.
    let off = Settings { is_on: false, ..settings() };
    assert_eq!(told(Mark::Waiting, place, &off).len(), 1);
}

#[test]
fn each_kind_has_its_switch() {
    let on = settings();
    for (off, mark) in [
        (Settings { waiting: false, ..on.clone() }, Mark::Waiting),
        (Settings { failed: false, ..on.clone() }, Mark::Failed),
        (Settings { finished: false, ..on.clone() }, Mark::Done),
    ] {
        for other in [Mark::Waiting, Mark::Failed, Mark::Done] {
            assert_eq!(told(other, AWAY, &off).is_empty(), other == mark, "{other:?} {off:?}");
        }
    }
    let off = Settings { is_on: false, ..on };
    assert_eq!(told(Mark::Waiting, AWAY, &off), []);
}

#[test]
fn it_is_said_once_until_it_says_something_else() {
    let (mut notices, tab) = desk();
    let first = attention(Source::Checks, Mark::Failed, "2 checks failed");
    let first = News::of(tab, TITLE, &first);
    let notice = shown(notices.tell(&first, AWAY, &settings()));
    assert_eq!(notices.tell(&first, AWAY, &settings()), []);
    let more = attention(Source::Checks, Mark::Failed, "3 checks failed");
    let next = shown(notices.tell(&News::of(tab, TITLE, &more), AWAY, &settings()));
    assert_eq!(next.tag, notice.tag, "it takes the other's place");
    assert_ne!(next.id, notice.id);
    // Another tab says the same in a notice of its own.
    let other = shown(notices.tell(&News::of(TabId::new(), TITLE, &more), AWAY, &settings()));
    assert_ne!(other.tag, notice.tag);
}

#[test]
fn what_is_over_is_taken_back_and_nothing_else() {
    let (mut notices, tab) = desk();
    let mut attention = attention(Source::Screen, Mark::Waiting, "Do you want to proceed?");
    let own = shown(notices.tell(&News::of(tab, TITLE, &attention), AWAY, &settings()));
    // Under the question, and still told.
    let cluster = (Source::Cluster, Mark::Failed, "web is down");
    assert!(attention.tell(cluster.0, cluster.1, cluster.2, false, Instant::now()));
    let news = News::told((tab, TITLE), &attention, cluster);
    let beside = shown(notices.tell(&news, AWAY, &settings()));
    assert_eq!(beside.body, "web is down");
    assert_ne!(beside.tag, own.tag, "beside the question, not over it");

    assert_eq!(notices.over(tab, Source::Checks), []);
    assert_eq!(notices.over(TabId::new(), Source::Screen), []);
    assert_eq!(taken_back(notices.over(tab, Source::Cluster)), [beside.tag]);
    assert_eq!(taken_back(notices.over(tab, Source::Screen)), [own.tag]);
    assert_eq!(notices.over(tab, Source::Screen), [], "once");
    // So that it is news when it happens again.
    shown(notices.tell(&News::of(tab, TITLE, &attention), AWAY, &settings()));
}

#[test]
fn who_looks_mutes_or_closes_has_no_notice_left() {
    let (mut notices, tab) = desk();
    let attention = attention(Source::Run, Mark::Done, "applied");
    let news = News::of(tab, TITLE, &attention);
    let notice = shown(notices.tell(&news, AWAY, &settings()));
    let other = shown(notices.tell(&News { tab: TabId::new(), ..news.clone() }, AWAY, &settings()));
    assert_eq!(taken_back(notices.quiet(tab)), [notice.tag]);
    assert_eq!(notices.quiet(tab), []);
    // One that is told while it is muted takes back what stood there before.
    let notice = shown(notices.tell(&news, AWAY, &settings()));
    let muted = Place { is_muted: true, ..AWAY };
    let words = News { words: Some("applied again"), ..news };
    assert_eq!(taken_back(notices.tell(&words, muted, &settings())), [notice.tag]);
    assert_eq!(taken_back(notices.quit()), [other.tag], "nobody hears a press after that");
}

// While one island is all there is to see

#[test]
fn what_is_elsewhere_waits_for_the_focus_to_end() {
    let outside = Place { is_outside_focus: true, ..AWAY };
    let (mut notices, tab) = desk();
    let failed = attention(Source::Checks, Mark::Failed, "2 checks failed");
    let done = attention(Source::Run, Mark::Done, "applied");
    let news = News::of(tab, TITLE, &failed).in_group(Some("shop"));
    assert_eq!(notices.tell(&news, outside, &settings()), []);
    let other = TabId::new();
    assert_eq!(notices.tell(&News::of(other, "api", &done), outside, &settings()), []);
    // The newest of a tab, and it last.
    let news = News { words: Some("3 checks failed"), ..news };
    assert_eq!(notices.tell(&news, outside, &settings()), []);
    // Who waits for the person costs more by standing than by interrupting.
    let waits = attention(Source::Hook, Mark::Waiting, "May I?");
    shown(notices.tell(&News::of(TabId::new(), "docs", &waits), outside, &settings()));

    let notice = shown(notices.focus_ended(false, &settings()));
    assert_eq!(notice.title, "2 tabs waited while you focused");
    assert_eq!(notice.body, "shop · web — 3 checks failed\napi — applied");
    assert_eq!(notice.sound, Sound::Silent);
    assert_eq!(notices.focus_ended(false, &settings()), []);
}

#[test]
fn what_waited_and_is_no_more_is_not_in_the_summary() {
    let outside = Place { is_outside_focus: true, ..AWAY };
    let (mut notices, tab) = desk();
    let failed = attention(Source::Checks, Mark::Failed, "2 checks failed");
    let hold = |notices: &mut Notices, tab| {
        assert_eq!(notices.tell(&News::of(tab, TITLE, &failed), outside, &settings()), []);
    };
    hold(&mut notices, tab);
    assert_eq!(notices.over(tab, Source::Checks), []);
    assert_eq!(notices.focus_ended(false, &settings()), []);
    hold(&mut notices, tab);
    assert_eq!(notices.quiet(tab), []);
    assert_eq!(notices.focus_ended(false, &settings()), []);
    // The person is here, and sees the marks.
    hold(&mut notices, tab);
    assert_eq!(notices.focus_ended(true, &settings()), []);
    assert_eq!(notices.focus_ended(false, &settings()), []);
    // A kind that is switched off isn't told later either.
    let off = Settings { failed: false, ..settings() };
    assert_eq!(notices.tell(&News::of(tab, TITLE, &failed), outside, &off), []);
    assert_eq!(notices.focus_ended(false, &settings()), []);

    for _ in 0..9 {
        hold(&mut notices, TabId::new());
    }
    let notice = shown(notices.focus_ended(false, &settings()));
    assert_eq!(notice.body.lines().count(), 7);
    assert!(notice.body.ends_with("\nand 3 more"), "{}", notice.body);
}

// Of no tab

#[test]
fn what_is_about_every_tab_is_said_wherever_the_person_is() {
    let (mut notices, _) = desk();
    let low = |notices: &mut Notices, words, settings: &Settings| {
        notices.tell_all("disk", "Low disk", words, settings)
    };
    let notice = shown(low(&mut notices, "8 GB available", &settings()));
    assert!(notice.is_for_all);
    assert_eq!(notice.sound, Sound::Standard);
    assert_eq!(low(&mut notices, "8 GB available", &settings()), []);
    assert_eq!(shown(low(&mut notices, "2 GB available", &settings())).tag, notice.tag);
    assert_eq!(notices.over_for_all("spent"), []);
    assert_eq!(taken_back(notices.over_for_all("disk")), [notice.tag]);
    let off = Settings { is_on: false, ..settings() };
    assert_eq!(low(&mut notices, "1 GB available", &off), []);
}

/// Its words are the page's own: it can't pass for Overterm or another site.
#[test]
fn a_pages_notice_says_whose_it_is() {
    let (mut notices, _) = desk();
    let page = Page { site: "https://ci.example", title: "Overterm", body: "Sign in", tag: "" };
    let first = shown(notices.tell_page(&page, AWAY, &settings()));
    assert_eq!(first.from.as_deref(), Some("ci.example"));
    assert!(first.is_for_all);
    let untitled = Page { title: " ", ..page };
    assert_eq!(shown(notices.tell_page(&untitled, AWAY, &settings())).title, "ci.example");
    // Without a tag each is one of its own; two with one are one, of the same site.
    assert_ne!(shown(notices.tell_page(&page, AWAY, &settings())).tag, first.tag);
    let tagged = |notices: &mut Notices, site, body| {
        let page = Page { site, body, tag: "build", ..page };
        shown(notices.tell_page(&page, AWAY, &settings())).tag
    };
    let tag = tagged(&mut notices, "https://ci.example", "1");
    assert_eq!(tagged(&mut notices, "https://ci.example", "2"), tag);
    assert_ne!(tagged(&mut notices, "https://other.example", "2"), tag);
    let seen = Place { is_app_in_front: true, is_on_screen: true, ..AWAY };
    assert_eq!(notices.tell_page(&page, seen, &settings()), []);
}

#[test]
fn a_page_that_sends_many_fills_nothing() {
    let (mut notices, tab) = desk();
    let attention = attention(Source::Run, Mark::Done, "applied");
    let own = shown(notices.tell(&News::of(tab, TITLE, &attention), AWAY, &settings()));
    let long = "x".repeat(10_000);
    for _ in 0..1000 {
        let page = Page { site: "https://a.example", title: &long, body: &long, tag: "" };
        let notice = shown(notices.tell_page(&page, AWAY, &settings()));
        assert!(notice.title.chars().count() <= 80 && notice.body.chars().count() <= 400);
    }
    let Order::TakeBack(tags) = notices.quit().remove(0) else { panic!() };
    assert!(tags.len() <= 101, "{}", tags.len());
    assert!(tags.contains(&own.tag), "a tab's stays until it is over");
}

// What the settings say

#[test]
fn the_settings_are_read_by_their_names() {
    let on = settings();
    assert!(on.is_on && on.waiting && on.finished && on.failed && on.answers && on.in_window);
    assert!(on.says_what && on.has_sound);
    assert_eq!(on.waiting_sound, Sound::Standard);
    let with =
        |key: &str, value: Value| Settings::read(|asked| (asked == key).then(|| value.clone()));
    assert!(!with("notifications.enabled", Value::Bool(false)).is_on);
    assert!(!with("notifications.inApp", Value::Bool(false)).in_window);
    assert!(!with(SAYS_WHAT, Value::Bool(false)).says_what);
    let sound = |name: &str| with("notifications.soundFailed", Value::String(name.into()));
    assert_eq!(sound("Glass").failed_sound, Sound::Named("Glass"));
    assert_eq!(sound("Glass").waiting_sound, Sound::Standard);
    assert_eq!(sound("none").failed_sound, Sound::Silent);
    // A typing mistake is no wish for silence.
    assert_eq!(sound("Gloss").failed_sound, Sound::Standard);
    let silent = with("notifications.sound", Value::Bool(false));
    assert_eq!((silent.waiting_sound, silent.failed_sound), (Sound::Silent, Sound::Silent));
}

// What it says

#[test]
fn a_password_is_not_on_a_locked_screen() {
    let (mut notices, tab) = desk();
    for words in [
        "mysql -u root -pmade-up-pw shop failed",
        "curl -u me:made-up-pw https://x.example",
        "postgres://me:made-up-pw@db.example/shop is gone",
        "TOKEN=made-up-pw make",
        "login --password\nmade-up-pw",
    ] {
        // Said by one that masks nothing, and by a tab's title.
        let nothing = Attention::default();
        let mark = Mark::Failed;
        let news = News { mark, words: Some(words), ..News::of(tab, words, &nothing) };
        let notice = shown(notices.tell(&news, AWAY, &settings()));
        assert!(!format!("{notice:?}").contains("made-up"), "{notice:?}");
        let outside = Place { is_outside_focus: true, ..AWAY };
        notices.tell(&news, outside, &settings());
        let held = shown(notices.focus_ended(false, &settings()));
        assert!(!held.body.contains("made-up"), "{held:?}");
        let page = Page { site: "https://a.example", title: words, body: words, tag: "" };
        let notice = shown(notices.tell_page(&page, AWAY, &settings()));
        assert!(!format!("{notice:?}").contains("made-up"), "{notice:?}");
        let notice = shown(notices.tell_all(words, "All", words, &settings()));
        assert!(!notice.body.contains("made-up"), "{notice:?}");
    }
}

#[test]
fn a_long_text_keeps_its_beginning() {
    let (mut notices, tab) = desk();
    let lines: Vec<_> = (1..=20).map(|it| format!("line {it}")).collect();
    let mut say = |words: &str| {
        let attention = attention(Source::Run, Mark::Failed, words);
        shown(notices.tell(&News::of(tab, words, &attention), AWAY, &settings()))
    };
    let notice = say(&lines.join("\n"));
    assert_eq!(notice.body, lines[..8].join("\n") + "\n…");
    assert_eq!(notice.title.lines().count(), 1);
    // The password isn't cut in two, one half of it told for none.
    let long = "word ".repeat(817) + "password=made-up-pw";
    assert!(long.find("made").is_some_and(|at| at < 4096) && long.len() > 4096);
    let notice = say(&long);
    assert!(notice.body.starts_with("word word") && notice.body.ends_with('…'));
    assert_eq!((notice.title.chars().count(), notice.body.chars().count()), (80, 400));
}

#[test]
fn what_cannot_be_seen_is_said() {
    let (mut notices, tab) = desk();
    let attention = attention(Source::Run, Mark::Done, "rm \u{202E}txt.a");
    let news = News::of(tab, "a\u{200B}\n\tb", &attention);
    let notice = shown(notices.tell(&news, AWAY, &settings()));
    assert_eq!(
        (notice.title.as_str(), notice.body.as_str()),
        ("a\\u{200B} b", "rm \\u{202E}txt.a")
    );
}

#[test]
fn a_mark_without_words_says_what_it_is() {
    let (mut notices, tab) = desk();
    let asks = Asks::Nothing;
    let mut say = |mark, agent: Option<overterm_agents::card::Agent>| {
        let attention = Attention::default();
        let mut news = News { mark, ..News::of(tab, TITLE, &attention) };
        if let Some(agent) = agent {
            news = news.asked_by(agent, &asks);
        }
        shown(notices.tell(&news, AWAY, &settings())).body
    };
    let claude = Some(overterm_agents::card::Agent::Claude);
    assert_eq!(say(Mark::Waiting, claude), "Claude is waiting for you");
    assert_eq!(say(Mark::Waiting, None), "Needs your attention");
    assert_eq!(say(Mark::Failed, claude), "Claude failed");
    assert_eq!(say(Mark::Failed, None), "Something in it failed");
    assert_eq!(say(Mark::Done, claude), "Claude has finished");
    assert_eq!(say(Mark::Done, None), "What ran in it has finished");
}

/// Not the words, nor a title that a program gave, nor a site.
#[test]
fn a_setting_leaves_the_words_out() {
    let hidden = Settings { says_what: false, ..settings() };
    let (mut notices, tab) = desk();
    let attention = attention(Source::Run, Mark::Failed, "secret-project failed");
    let news = News::of(tab, "secret-project", &attention).in_group(Some("secret-project"));
    let mut all = vec![shown(notices.tell(&news, AWAY, &hidden))];
    assert_eq!(all[0].body, "Something failed in a tab");
    let outside = Place { is_outside_focus: true, ..AWAY };
    notices.tell(&news, outside, &hidden);
    all.push(shown(notices.focus_ended(false, &hidden)));
    assert_eq!(
        (all[1].title.as_str(), all[1].body.as_str()),
        ("1 tab waited while you focused", "")
    );
    let site = "https://secret-project.example";
    let page = Page { site, title: "secret-project", body: "secret-project", tag: "" };
    all.push(shown(notices.tell_page(&page, AWAY, &hidden)));
    all.push(shown(notices.tell_all("x", "secret-project", "secret-project", &hidden)));
    for notice in all {
        let Notice { title, body, from, buttons, .. } = notice;
        let said = format!("{title} {body} {from:?} {buttons:?}");
        assert!(!said.contains("secret-project"), "{said}");
    }
}

// A press

#[test]
fn a_press_leads_to_the_tab_as_long_as_it_is_known() {
    let (mut notices, tab) = desk();
    let attention = attention(Source::Run, Mark::Done, "applied");
    let notice = shown(notices.tell(&News::of(tab, TITLE, &attention), AWAY, &settings()));
    let pressed = notices.pressed(notice.id.clone(), Press::Open).unwrap();
    assert_eq!((pressed.about, pressed.press), (Some(About::Tab(tab)), Press::Open));
    // The system has taken it down: nothing is left to take back.
    assert_eq!(notices.quiet(tab), []);
    // Pressed in two places at once.
    let again = notices.pressed(notice.id.clone(), Press::Open).unwrap();
    assert_eq!(again.about, Some(About::Tab(tab)));
    assert_eq!(notices.pressed(notice.id, Press::Dismiss), None);
}

/// A tab's number is another tab's the next time the app runs.
#[test]
fn a_notice_that_an_earlier_run_left_opens_no_tab() {
    let (mut notices, tab) = desk();
    let attention = attention(Source::Run, Mark::Done, "applied");
    let news = News::of(tab, TITLE, &attention);
    let left = shown(notices.tell(&news, AWAY, &settings())).id;
    let mut later = Notices::new("tomorrow");
    let own = shown(later.tell(&news, AWAY, &settings())).id;
    assert_ne!(left, own);
    let pressed = later.pressed(left, Press::Choice(1)).unwrap();
    assert_eq!((pressed.about, pressed.press), (None, Press::Open));
    assert_eq!(later.quiet(tab).len(), 1, "its own still stands");
}

#[test]
fn a_notices_name_is_read_back() {
    let (mut notices, tab) = desk();
    let attention = attention(Source::Run, Mark::Done, "applied");
    let id = shown(notices.tell(&News::of(tab, TITLE, &attention), AWAY, &settings())).id;
    assert_eq!(NoticeId::parse(&id.to_string()), Some(id));
    for text in ["", "today", "today/", "today/x", "today/-1", "/"] {
        assert_eq!(NoticeId::parse(text), None, "{text}");
    }
}
