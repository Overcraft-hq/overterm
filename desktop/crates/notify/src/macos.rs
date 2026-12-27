//! Notices on macOS, through its notification center.
//!
//! The system ends a program that asks for the center from outside an app bundle, so
//! there it isn't asked. It is asked for nothing before the first notice, and for the
//! person's permission once: after a no the window says where he can change his mind.
//!
//! The center answers on queues of its own, and may take its time. All of it is spoken
//! to from one thread, and what it hears goes out through channels.
#![allow(unsafe_code, reason = "the notification center is spoken to in Objective-C")]

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use futures::channel::mpsc::UnboundedSender;
use gpui::App;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSError, NSSet, NSString, ns_string};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationAction, UNNotificationActionOptions, UNNotificationCategory,
    UNNotificationCategoryOptions, UNNotificationContent, UNNotificationDefaultActionIdentifier,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSettings, UNNotificationSound, UNTextInputNotificationAction,
    UNTextInputNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

use crate::notice::{Notice, NoticeId, Press};
use crate::settings::Sound;
use crate::system::{Desktop, Heard, Identity, Unable, name_of, nobody, press_of};

/// How long the center may take to say whether it may show anything. No person is
/// asked for that.
const ANSWER: Duration = Duration::from_secs(5);

/// The center keeps one set of buttons for the app, and a notice names those it has.
/// So many sets are kept: a session asks in a handful of shapes.
const SETS: usize = 24;

/// The field in which one replies.
const REPLY: &str = "reply";

pub(crate) fn desktop(_: Identity, heard: UnboundedSender<Heard>, _: &mut App) -> Box<dyn Desktop> {
    // Started from a terminal, as while it is built.
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return nobody();
    }
    let hears = heard.clone();
    Box::new(Mac::new(heard, move || Center::new(hears)))
}

enum Command {
    Show(Box<Notice>),
    TakeBack(Vec<String>),
    /// What the person said to the system's question.
    Answered(bool),
    Finish(mpsc::Sender<()>),
}

struct Mac {
    commands: mpsc::Sender<Command>,
}

impl Mac {
    /// The center is made on the thread that speaks to it, at the first command.
    fn new<S: Shows>(
        heard: UnboundedSender<Heard>,
        center: impl FnOnce() -> S + Send + 'static,
    ) -> Self {
        let (commands, asked) = mpsc::channel();
        let answers = commands.clone();
        let work = move || {
            if let Ok(first) = asked.recv() {
                let mut desk = Desk::new(center(), answers, heard);
                std::iter::once(first).chain(asked).for_each(|it| desk.does(it));
            }
        };
        // Without a thread there are no notices.
        let _ = std::thread::Builder::new().name("overterm-notices".into()).spawn(work);
        Self { commands }
    }
}

impl Desktop for Mac {
    fn show(&mut self, notice: Notice, _: &mut App) {
        let _ = self.commands.send(Command::Show(Box::new(notice)));
    }

    fn take_back(&mut self, tags: Vec<String>, _: &mut App) {
        let _ = self.commands.send(Command::TakeBack(tags));
    }

    fn finish(&mut self, within: Duration) {
        let (done, is_done) = mpsc::channel();
        let _ = self.commands.send(Command::Finish(done));
        let _ = is_done.recv_timeout(within);
    }
}

/// Whether the person lets us.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum May {
    /// Nobody has asked him yet.
    NotAsked,
    Yes,
    No,
}

/// What is wanted of the center. The tests have one of their own: theirs shows
/// nothing, and asks nobody.
trait Shows {
    /// As it is now: the person may have changed it in the system's settings.
    fn may(&self) -> May;
    /// Puts the system's question to him, and says what he answered when he has.
    fn ask(&self, answered: impl Fn(bool) + Send + 'static);
    fn show(&mut self, notice: &Notice);
    fn take_back(&self, tags: &[String]);
}

struct Desk<S> {
    center: S,
    answers: mpsc::Sender<Command>,
    heard: UnboundedSender<Heard>,
    /// What waits for the person's answer to the system's question.
    waiting: Vec<Notice>,
    has_asked: bool,
    /// The window was told that he said no.
    is_said: bool,
}

impl<S: Shows> Desk<S> {
    fn new(center: S, answers: mpsc::Sender<Command>, heard: UnboundedSender<Heard>) -> Self {
        Self { center, answers, heard, waiting: Vec::new(), has_asked: false, is_said: false }
    }

    fn does(&mut self, command: Command) {
        autoreleasepool(|_| match command {
            Command::Show(notice) => self.show(*notice),
            Command::TakeBack(tags) => {
                self.waiting.retain(|it| !tags.contains(&it.tag));
                self.center.take_back(&tags);
            }
            Command::Answered(true) => {
                for notice in std::mem::take(&mut self.waiting) {
                    self.center.show(&notice);
                }
            }
            Command::Answered(false) => {
                self.waiting.clear();
                // He may also have let the question pass, which is no no.
                if self.center.may() == May::No {
                    self.refused();
                }
            }
            Command::Finish(done) => {
                let _ = done.send(());
            }
        });
    }

    fn show(&mut self, notice: Notice) {
        match self.center.may() {
            May::Yes => {
                self.is_said = false;
                self.center.show(&notice);
            }
            May::No => self.refused(),
            May::NotAsked => {
                self.waiting.retain(|it| it.tag != notice.tag);
                self.waiting.push(notice);
                // He may leave the question standing. It isn't put twice.
                if !std::mem::replace(&mut self.has_asked, true) {
                    let answers = self.answers.clone();
                    self.center.ask(move |is_yes| {
                        let _ = answers.send(Command::Answered(is_yes));
                    });
                }
            }
        }
    }

    fn refused(&mut self) {
        if !std::mem::replace(&mut self.is_said, true) {
            let _ = self.heard.unbounded_send(Heard::Unable(Unable::Refused));
        }
    }
}

// The system's own

struct Center {
    center: Retained<UNUserNotificationCenter>,
    /// The center doesn't keep it.
    _delegate: Retained<Delegate>,
    sets: Vec<(String, Retained<UNNotificationCategory>)>,
}

impl Center {
    fn new(heard: UnboundedSender<Heard>) -> Self {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let delegate = Delegate::new(heard);
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        Self { center, _delegate: delegate, sets: Vec::new() }
    }

    fn set(&mut self, set: Retained<UNNotificationCategory>) {
        let name = set.identifier().to_string();
        if self.sets.iter().any(|(it, _)| *it == name) {
            return;
        }
        if self.sets.len() == SETS {
            self.sets.remove(0);
        }
        self.sets.push((name, set));
        let all: Vec<_> = self.sets.iter().map(|(_, it)| it.clone()).collect();
        self.center.setNotificationCategories(&NSSet::from_retained_slice(&all));
    }
}

impl Shows for Center {
    fn may(&self) -> May {
        let (tell, told) = mpsc::channel();
        // Called on a queue of the center's.
        let answered = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
            // SAFETY: the center hands over settings that live as long as this call.
            let status = unsafe { settings.as_ref() }.authorizationStatus();
            let _ = tell.send(match status {
                UNAuthorizationStatus::NotDetermined => May::NotAsked,
                UNAuthorizationStatus::Denied => May::No,
                _ => May::Yes,
            });
        });
        self.center.getNotificationSettingsWithCompletionHandler(&answered);
        // It never said. If it may not show the notice, it doesn't.
        told.recv_timeout(ANSWER).unwrap_or(May::Yes)
    }

    fn ask(&self, answered: impl Fn(bool) + Send + 'static) {
        let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
        // On a queue of the center's too.
        let answered =
            RcBlock::new(move |is_yes: Bool, _: *mut NSError| answered(is_yes.as_bool()));
        self.center.requestAuthorizationWithOptions_completionHandler(options, &answered);
    }

    fn show(&mut self, notice: &Notice) {
        let set = buttons(notice);
        let content = content(notice, set.as_deref());
        if let Some(set) = set {
            self.set(set);
        }
        // The same name takes the other's place.
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&notice.tag),
            &content,
            None,
        );
        self.center.addNotificationRequest_withCompletionHandler(&request, None);
    }

    fn take_back(&self, tags: &[String]) {
        let tags: Vec<_> = tags.iter().map(|it| NSString::from_str(it)).collect();
        let tags = NSArray::from_retained_slice(&tags);
        self.center.removePendingNotificationRequestsWithIdentifiers(&tags);
        self.center.removeDeliveredNotificationsWithIdentifiers(&tags);
    }
}

/// The buttons of a notice that has more than its Open, which is a press on it. They
/// answer without bringing Overterm to the front, and not on a locked screen: who
/// stands before that one may be anybody.
fn buttons(notice: &Notice) -> Option<Retained<UNNotificationCategory>> {
    if notice.reply.is_none() && notice.buttons.iter().all(|it| it.press == Press::Open) {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    let mut actions = Vec::new();
    if let Some(words) = &notice.reply {
        words.hash(&mut hasher);
        let action = UNTextInputNotificationAction::actionWithIdentifier_title_options_textInputButtonTitle_textInputPlaceholder(
            &NSString::from_str(REPLY),
            ns_string!("Reply…"),
            UNNotificationActionOptions::AuthenticationRequired,
            ns_string!("Send"),
            &NSString::from_str(words),
        );
        actions.push(Retained::into_super(action));
    }
    for button in &notice.buttons {
        let Some(name) = name_of(&button.press) else { continue };
        let mut options = match button.press {
            Press::Open => UNNotificationActionOptions::Foreground,
            _ => UNNotificationActionOptions::AuthenticationRequired,
        };
        if button.is_no {
            options |= UNNotificationActionOptions::Destructive;
        }
        (&name, &button.title, button.is_no).hash(&mut hasher);
        actions.push(UNNotificationAction::actionWithIdentifier_title_options(
            &NSString::from_str(&name),
            &NSString::from_str(&button.title),
            options,
        ));
    }
    // The same buttons are the same set.
    let name = format!("overterm-{:016x}", hasher.finish());
    Some(UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
        &NSString::from_str(&name),
        &NSArray::from_retained_slice(&actions),
        &NSArray::new(),
        UNNotificationCategoryOptions::empty(),
    ))
}

/// Beside its words a notice carries which it is, and whether it is shown while
/// Overterm is in front.
fn content(
    notice: &Notice,
    set: Option<&UNNotificationCategory>,
) -> Retained<UNMutableNotificationContent> {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&notice.title));
    content.setBody(&NSString::from_str(&notice.body));
    if let Some(from) = &notice.from {
        content.setSubtitle(&NSString::from_str(from));
    }
    if let Some(set) = set {
        content.setCategoryIdentifier(&set.identifier());
    }
    let sound = match notice.sound {
        Sound::Standard => Some(UNNotificationSound::defaultSound()),
        Sound::Silent => None,
        Sound::Named(name) => {
            Some(UNNotificationSound::soundNamed(&NSString::from_str(&format!("{name}.aiff"))))
        }
    };
    content.setSound(sound.as_deref());
    let is_for_all = if notice.is_for_all { "yes" } else { "no" };
    let own = NSDictionary::from_retained_objects(
        &[ns_string!(ID), ns_string!(FOR_ALL)],
        &[NSString::from_str(&notice.id.to_string()), NSString::from_str(is_for_all)],
    );
    // SAFETY: strings by strings, which a property list may hold.
    unsafe { content.setUserInfo(own.cast_unchecked()) };
    content
}

const ID: &str = "notice";
const FOR_ALL: &str = "forAll";

/// What [`content`] had it carry.
fn carried(content: &UNNotificationContent, name: &str) -> Option<String> {
    let own = content.userInfo();
    let value = own.objectForKey(&NSString::from_str(name))?;
    value.downcast_ref::<NSString>().map(ToString::to_string)
}

/// The press that a response of the system's is.
fn press(name: &str, words: Option<String>) -> Option<Press> {
    // SAFETY: a constant of the framework's.
    if name == unsafe { UNNotificationDefaultActionIdentifier }.to_string() {
        return Some(Press::Open);
    }
    if name == REPLY { words.map(Press::Reply) } else { press_of(name) }
}

struct Ivars {
    heard: UnboundedSender<Heard>,
}

define_class!(
    // SAFETY: NSObject asks nothing of who comes from it, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[ivars = Ivars]
    struct Delegate;

    // SAFETY: nothing is asked for it.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the two methods have the types that the protocol gives them. Both are
    // called on any thread, and do nothing there but send.
    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn pressed(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &block2::DynBlock<dyn Fn()>,
        ) {
            let words = response.downcast_ref::<UNTextInputNotificationResponse>();
            let words = words.map(|it| it.userText().to_string());
            let press = press(&response.actionIdentifier().to_string(), words);
            let content = response.notification().request().content();
            let id = carried(&content, ID).as_deref().and_then(NoticeId::parse);
            if let (Some(id), Some(press)) = (id, press) {
                let _ = self.ivars().heard.unbounded_send(Heard::Pressed(id, press));
            }
            done.call(());
        }

        // Overterm is in front by now. Of a tab the window says it.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn is_due(
            &self,
            _: &UNUserNotificationCenter,
            notification: &UNNotification,
            shows: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            shows.call((in_front(&notification.request().content()),));
        }
    }
);

impl Delegate {
    fn new(heard: UnboundedSender<Heard>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { heard });
        // SAFETY: NSObject's own way to be made.
        unsafe { msg_send![super(this), init] }
    }
}

fn in_front(content: &UNNotificationContent) -> UNNotificationPresentationOptions {
    match carried(content, FOR_ALL).as_deref() {
        Some("yes") => {
            UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound
        }
        _ => UNNotificationPresentationOptions::empty(),
    }
}

#[cfg(test)]
mod tests;
