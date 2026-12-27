//! The Mac's half without its notification center, which no test asks for anything:
//! what is decided before it, and what a notice is made of.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use futures::channel::mpsc::{UnboundedReceiver, unbounded};

use super::*;
use crate::notice::Button;

/// What was done with the center, and what the person has it do.
#[derive(Default)]
struct Seen {
    /// `None`: nobody has asked him yet.
    may: Option<bool>,
    questions: Vec<Box<dyn Fn(bool) + Send>>,
    asked: usize,
    shown: Vec<String>,
    taken_back: Vec<String>,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Seen>>);

impl Fake {
    fn with<T>(&self, with: impl FnOnce(&mut Seen) -> T) -> T {
        with(&mut self.0.lock().unwrap())
    }

    /// The person answers the system's question.
    fn answers(&self, is_yes: bool) {
        let answered = self.with(|it| {
            it.may = Some(is_yes);
            it.questions.remove(0)
        });
        answered(is_yes);
    }

    fn shown(&self) -> Vec<String> {
        self.with(|it| std::mem::take(&mut it.shown))
    }
}

impl Shows for Fake {
    fn may(&self) -> May {
        self.with(|it| it.may.map_or(May::NotAsked, |may| if may { May::Yes } else { May::No }))
    }

    fn ask(&self, answered: impl Fn(bool) + Send + 'static) {
        self.with(|it| {
            it.asked += 1;
            it.questions.push(Box::new(answered));
        });
    }

    fn show(&mut self, notice: &Notice) {
        self.with(|it| it.shown.push(notice.id.to_string()));
    }

    fn take_back(&self, tags: &[String]) {
        self.with(|it| it.taken_back.extend_from_slice(tags));
    }
}

struct Place {
    mac: Mac,
    center: Fake,
    heard: UnboundedReceiver<Heard>,
}

impl Place {
    fn new(may: Option<bool>) -> Self {
        let center = Fake::default();
        center.with(|it| it.may = may);
        let (tell, heard) = unbounded();
        let own = center.clone();
        Self { mac: Mac::new(tell, move || own), center, heard }
    }

    fn does(&mut self, command: Command) {
        self.mac.commands.send(command).unwrap();
        let start = Instant::now();
        self.mac.finish(Duration::from_secs(20));
        assert!(start.elapsed() < Duration::from_secs(20));
    }

    fn shows(&mut self, number: u64, tag: &str) {
        self.does(Command::Show(Box::new(notice(number, tag))));
    }

    fn finished(&mut self) {
        self.does(Command::TakeBack(Vec::new()));
    }
}

fn notice(number: u64, tag: &str) -> Notice {
    Notice {
        id: NoticeId::new("today", number),
        tag: tag.into(),
        title: "web".into(),
        from: None,
        body: "swift build\nDo you want to proceed?".into(),
        buttons: vec![
            Button { press: Press::Choice(1), title: "1. Yes".into(), is_no: false },
            Button { press: Press::Choice(3), title: "3. No".into(), is_no: true },
            Button::open(),
        ],
        reply: None,
        sound: Sound::Standard,
        is_for_all: false,
    }
}

const REFUSED: Heard = Heard::Unable(Unable::Refused);

/// Nothing at the start: the question comes with the first notice, and by then he
/// knows what for.
#[test]
fn the_person_is_asked_with_the_first_notice() {
    let mut place = Place::new(None);
    place.does(Command::TakeBack(vec!["tab-9".into()]));
    assert_eq!(place.center.with(|it| it.asked), 0);
    place.shows(1, "tab-1");
    place.shows(2, "tab-2");
    // While he thinks: one is over, and one says something else.
    place.shows(3, "tab-3");
    place.does(Command::TakeBack(vec!["tab-2".into()]));
    place.shows(4, "tab-1");
    assert_eq!(place.center.with(|it| it.asked), 1, "once");
    assert_eq!(place.center.shown(), [""; 0]);
    place.center.answers(true);
    place.finished();
    assert_eq!(place.center.shown(), ["today/3", "today/4"], "what is still so");
    place.shows(5, "tab-1");
    assert_eq!(place.center.shown(), ["today/5"]);
    assert!(place.heard.try_recv().is_err());
}

#[test]
fn after_a_no_he_is_not_asked_again_and_the_window_says_so_once() {
    let mut place = Place::new(None);
    place.shows(1, "tab-1");
    place.center.answers(false);
    place.finished();
    assert_eq!(place.heard.try_recv(), Ok(REFUSED));
    place.shows(2, "tab-1");
    assert!(place.heard.try_recv().is_err(), "once");
    assert_eq!((place.center.shown().len(), place.center.with(|it| it.asked)), (0, 1));
    // He allowed it in the system's settings, and took it back there.
    place.center.with(|it| it.may = Some(true));
    place.shows(3, "tab-1");
    assert_eq!(place.center.shown(), ["today/3"]);
    place.center.with(|it| it.may = Some(false));
    place.shows(4, "tab-1");
    assert_eq!(place.heard.try_recv(), Ok(REFUSED));
    assert_eq!(place.center.with(|it| it.asked), 1);

    // One that said so in an earlier run.
    let mut place = Place::new(Some(false));
    place.shows(1, "tab-1");
    assert_eq!(place.heard.try_recv(), Ok(REFUSED));
    assert_eq!(place.center.with(|it| it.asked), 0);
}

/// The system's question goes away by itself after a while.
#[test]
fn a_question_that_he_lets_pass_is_no_no() {
    let mut place = Place::new(None);
    place.shows(1, "tab-1");
    let answered = place.center.with(|it| it.questions.remove(0));
    answered(false);
    place.finished();
    assert!(place.heard.try_recv().is_err());
    place.shows(2, "tab-1");
    assert_eq!(place.center.with(|it| it.asked), 1, "nor is it put again today");
}

#[test]
fn what_is_over_is_taken_from_the_center() {
    let mut place = Place::new(Some(true));
    place.shows(1, "tab-1");
    place.does(Command::TakeBack(vec!["tab-1".into(), "tab-2".into()]));
    assert_eq!(place.center.with(|it| it.taken_back.clone()), ["tab-1", "tab-2"]);
}

// What a notice is made of

#[test]
fn the_buttons_are_the_notices_and_answer_no_stranger() {
    let set = buttons(&notice(1, "tab-1")).unwrap();
    let actions: Vec<_> = set.actions().to_vec();
    let names: Vec<_> = actions.iter().map(|it| it.identifier().to_string()).collect();
    assert_eq!(names, ["choice-1", "choice-3", "open"]);
    let titles: Vec<_> = actions.iter().map(|it| it.title().to_string()).collect();
    assert_eq!(titles, ["1. Yes", "3. No", "Open"]);
    type Options = UNNotificationActionOptions;
    let options: Vec<_> = actions.iter().map(|it| it.options()).collect();
    let locked = Options::AuthenticationRequired;
    assert_eq!(options, [locked, locked | Options::Destructive, Options::Foreground]);

    let reply = Notice {
        reply: Some("Reply to Claude".into()),
        buttons: vec![Button::open()],
        ..notice(2, "tab-1")
    };
    let set = buttons(&reply).unwrap();
    let first = set.actions().objectAtIndex(0);
    assert_eq!(first.options(), locked);
    let field = first.downcast_ref::<UNTextInputNotificationAction>().unwrap();
    assert_eq!(field.textInputPlaceholder().to_string(), "Reply to Claude");
}

#[test]
fn the_same_buttons_are_one_set_and_none_is_none() {
    let name = |notice: &Notice| buttons(notice).map(|it| it.identifier().to_string());
    let one = notice(1, "tab-1");
    assert_eq!(name(&one), name(&Notice { title: "api".into(), ..notice(2, "tab-2") }));
    let mut other = notice(1, "tab-1");
    other.buttons[0].title = "1. Yes, proceed".into();
    assert_ne!(name(&one), name(&other));
    let plain = Notice { buttons: vec![Button::open()], ..one };
    assert_eq!(name(&plain), None, "a press on the notice opens it");
}

#[test]
fn a_notice_carries_its_words_and_which_it_is() {
    let page = Notice {
        from: Some("ci.example".into()),
        is_for_all: true,
        sound: Sound::Silent,
        ..notice(7, "page-1")
    };
    let made = content(&page, None);
    assert_eq!(made.title().to_string(), "web");
    assert_eq!(made.subtitle().to_string(), "ci.example");
    assert_eq!(made.body().to_string(), "swift build\nDo you want to proceed?");
    assert!(made.sound().is_none());
    assert_eq!(carried(&made, ID).as_deref().and_then(NoticeId::parse), Some(page.id));
    assert_eq!(carried(&made, "other"), None);
    assert!(in_front(&made).contains(UNNotificationPresentationOptions::Banner));
    // Of a tab the window says it.
    let made = content(&notice(8, "tab-1"), None);
    assert_eq!(in_front(&made), UNNotificationPresentationOptions::empty());
    assert!(made.sound().is_some());
    let one_of_another = UNMutableNotificationContent::new();
    assert_eq!(carried(&one_of_another, ID), None);
    assert_eq!(in_front(&one_of_another), UNNotificationPresentationOptions::empty());
}

#[test]
fn a_response_is_the_press_it_stands_for() {
    // SAFETY: a constant of the framework's.
    let default = unsafe { UNNotificationDefaultActionIdentifier }.to_string();
    assert_eq!(press(&default, None), Some(Press::Open));
    assert_eq!(press("open", None), Some(Press::Open));
    assert_eq!(press("choice-3", None), Some(Press::Choice(3)));
    assert_eq!(press("reply", Some("go on".into())), Some(Press::Reply("go on".into())));
    assert_eq!(press("reply", None), None);
    assert_eq!(press("com.apple.UNNotificationDismissActionIdentifier", None), None);
}

/// A test isn't in an app bundle, and neither is an app that a terminal started: the
/// center would end either.
#[test]
fn outside_a_bundle_the_center_is_left_alone() {
    assert!(NSBundle::mainBundle().bundleIdentifier().is_none());
}
