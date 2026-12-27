//! Notices on Linux: the desktop's own service, by the freedesktop specification
//! over the session's bus.
//!
//! What a service can differs from desktop to desktop, so it is asked: whether it has
//! buttons, a field for a reply (KDE's own addition), and whether it reads the text
//! as markup. Without a bus or a service there are no notices, and the window says
//! nothing of it: that is how the person has set his desktop up.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::future::{Either, select};
use futures::stream::{BoxStream, SelectAll, StreamExt as _, select_all};
use gpui::App;
use zbus::connection::Builder;
use zbus::{Message, Variant};

use crate::notice::{Notice, NoticeId, Press};
use crate::settings::Sound;
use crate::system::{Desktop, Heard, Identity, name_of, press_of};

/// How long the service may take for an answer.
const ANSWER: Duration = Duration::from_secs(5);

/// The specification's name for a press on the notice itself.
const DEFAULT: &str = "default";
/// KDE's for the field in which one replies.
const REPLY: &str = "inline-reply";
/// Why a notice went: the person put it away.
const DISMISSED: u32 = 2;

#[zbus::proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    #[allow(clippy::too_many_arguments, reason = "the specification's")]
    async fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Variant<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;

    async fn close_notification(&self, id: u32) -> zbus::Result<()>;
}

/// How the bus is reached: the session's, and never that one in a test.
type Reach = Box<dyn FnMut() -> Builder<'static> + Send>;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn desktop(
    app: Identity,
    heard: UnboundedSender<Heard>,
    _: &mut App,
) -> Box<dyn Desktop> {
    Box::new(Linux::new(app, heard, Box::new(Builder::session)))
}

enum Command {
    Show(Box<Notice>),
    TakeBack(Vec<String>),
    Finish(mpsc::Sender<()>),
}

struct Linux {
    commands: UnboundedSender<Command>,
}

impl Linux {
    fn new(app: Identity, heard: UnboundedSender<Heard>, reach: Reach) -> Self {
        let (commands, asked) = unbounded();
        let talk = move || zbus::block_on(talk(app, heard, reach, asked));
        // Without a thread there are no notices, as without a service.
        let _ = std::thread::Builder::new().name("overterm-notices".into()).spawn(talk);
        Self { commands }
    }

    fn ask(&self, command: Command) {
        let _ = self.commands.unbounded_send(command);
    }
}

impl Desktop for Linux {
    fn show(&mut self, notice: Notice, _: &mut App) {
        self.ask(Command::Show(Box::new(notice)));
    }

    fn take_back(&mut self, tags: Vec<String>, _: &mut App) {
        self.ask(Command::TakeBack(tags));
    }

    fn finish(&mut self, within: Duration) {
        let (done, is_done) = mpsc::channel();
        self.ask(Command::Finish(done));
        let _ = is_done.recv_timeout(within);
    }
}

/// All that is said to the service and heard of it, until the app has gone.
async fn talk(
    app: Identity,
    heard: UnboundedSender<Heard>,
    mut reach: Reach,
    mut asked: UnboundedReceiver<Command>,
) {
    let mut service: Option<Service> = None;
    let mut is_said = false;
    loop {
        let next = match &mut service {
            None => Either::Left(asked.next().await),
            Some(service) => match select(asked.next(), service.signals.next()).await {
                Either::Left((command, _)) => Either::Left(command),
                Either::Right((signal, _)) => Either::Right(signal),
            },
        };
        let command = match next {
            Either::Left(Some(command)) => command,
            Either::Left(None) => return,
            // The bus has gone, or the service, with all that stood there.
            Either::Right(None) => {
                service = None;
                continue;
            }
            Either::Right(Some(Signal::Is(owner)))
                if service.as_ref().is_some_and(|it| it.owner != owner) =>
            {
                service = None;
                continue;
            }
            Either::Right(Some(signal)) => {
                if let Some((id, press)) = service.as_mut().and_then(|it| it.hears(signal)) {
                    let _ = heard.unbounded_send(Heard::Pressed(id, press));
                }
                continue;
            }
        };
        let done = match (command, &mut service) {
            (Command::Finish(done), _) => {
                let _ = done.send(());
                Ok(())
            }
            (Command::TakeBack(tags), Some(service)) => {
                service.take_back(tags).await;
                Ok(())
            }
            // Nothing stands where nothing was shown.
            (Command::TakeBack(_), None) => Ok(()),
            (Command::Show(notice), Some(service)) => service.show(*notice).await,
            (Command::Show(notice), none) => match Service::connect(app, reach()).await {
                Ok(service) => none.insert(service).show(*notice).await,
                Err(error) => Err(error),
            },
        };
        if let Err(error) = done
            && !std::mem::replace(&mut is_said, true)
        {
            eprintln!("overterm: the desktop shows no notices: {error}");
        }
    }
}

/// What the service said it can.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Can {
    has_buttons: bool,
    takes_replies: bool,
    /// It reads the text as markup.
    reads_markup: bool,
}

impl Can {
    fn of(said: &[String]) -> Self {
        let can = |what: &str| said.iter().any(|it| it == what);
        let has_buttons = can("actions");
        let takes_replies = has_buttons && can(REPLY);
        Self { has_buttons, takes_replies, reads_markup: can("body-markup") }
    }
}

enum Signal {
    Pressed(u32, String),
    Replied(u32, String),
    Closed(u32, u32),
    /// The service has this name on the bus now, or has gone.
    Is(Option<String>),
}

struct Service {
    app: Identity,
    /// Who it is on the bus. Another knows nothing of our notices.
    owner: Option<String>,
    proxy: NotificationsProxy<'static>,
    can: Can,
    signals: SelectAll<BoxStream<'static, Signal>>,
    /// What stands there by its tag: the service's number for it, and which it is.
    standing: HashMap<String, (u32, NoticeId)>,
}

impl Service {
    async fn connect(app: Identity, bus: Builder<'static>) -> zbus::Result<Self> {
        let bus = bus.method_timeout(ANSWER).build().await?;
        let proxy = NotificationsProxy::new(&bus).await?;
        let signals = signals(&proxy, bus.is_bus()).await?;
        // This starts one, where the bus knows how.
        let answer = proxy.inner().call_method("GetCapabilities", &()).await?;
        let can = Can::of(&answer.body().deserialize::<Vec<String>>()?);
        let owner = answer.header().sender().map(ToString::to_string);
        Ok(Self { app, owner, proxy, can, signals, standing: HashMap::new() })
    }

    async fn show(&mut self, notice: Notice) -> zbus::Result<()> {
        let body = self.body(&notice);
        let actions = self.actions(&notice);
        let actions: Vec<&str> = actions.iter().map(String::as_str).collect();
        let is_silent = notice.sound == Sound::Silent;
        let mut hints = HashMap::from([
            ("desktop-entry", Variant::new(self.app.id)),
            ("suppress-sound", Variant::new(is_silent)),
        ]);
        if !is_silent {
            hints.insert("sound-name", Variant::new("message-new-instant"));
        }
        if let Some(words) = notice.reply.as_deref().filter(|_| self.can.takes_replies) {
            hints.insert("x-kde-reply-placeholder-text", Variant::new(words));
        }
        let before = self.standing.get(&notice.tag).map_or(0, |(id, _)| *id);
        let (name, title) = (self.app.name, &notice.title);
        // It stays for as long as the desktop has them stay.
        let id = self.proxy.notify(name, before, "", title, &body, &actions, hints, -1).await?;
        self.standing.insert(notice.tag, (id, notice.id));
        Ok(())
    }

    /// The text, as this service takes it. It has no place for whose a page's notice
    /// is, so that is the first line.
    fn body(&self, notice: &Notice) -> String {
        let body = match &notice.from {
            Some(from) => format!("{from}\n{}", notice.body),
            None => notice.body.clone(),
        };
        if self.can.reads_markup { escaped(&body) } else { body }
    }

    /// Names and words by turns. Open is the press on the notice itself: many a
    /// desktop has room for three buttons and no more.
    fn actions(&self, notice: &Notice) -> Vec<String> {
        if !self.can.has_buttons {
            return Vec::new();
        }
        let mut actions = vec![DEFAULT.into(), "Open".into()];
        for button in notice.buttons.iter().filter(|it| it.press != Press::Open) {
            actions.extend(
                name_of(&button.press).map(|it| [it, button.title.clone()]).into_iter().flatten(),
            );
        }
        if self.can.takes_replies && notice.reply.is_some() {
            actions.extend([REPLY.into(), "Reply".into()]);
        }
        actions
    }

    async fn take_back(&mut self, tags: Vec<String>) {
        for (id, _) in tags.iter().filter_map(|it| self.standing.remove(it)).collect::<Vec<_>>() {
            // Of one that has gone by itself some say it is an error.
            let _ = self.proxy.close_notification(id).await;
        }
    }

    /// Every program's presses are heard here. Ours are those on a number that
    /// stands.
    fn hears(&mut self, signal: Signal) -> Option<(NoticeId, Press)> {
        let (id, press) = match signal {
            Signal::Pressed(id, name) if name == DEFAULT => (id, Press::Open),
            Signal::Pressed(id, name) => (id, press_of(&name)?),
            Signal::Replied(id, text) => (id, Press::Reply(text)),
            Signal::Closed(id, reason) => {
                let tag = self.standing.iter().find(|it| it.1.0 == id)?.0.clone();
                let (_, notice) = self.standing.remove(&tag)?;
                return (reason == DISMISSED).then_some((notice, Press::Dismiss));
            }
            Signal::Is(_) => return None,
        };
        let (_, notice) = self.standing.values().find(|it| it.0 == id)?;
        Some((notice.clone(), press))
    }
}

/// What the service says by itself, from before the first notice: no press is missed.
/// All of it is one stream, in its order: a press is followed by the notice's end.
async fn signals(
    proxy: &NotificationsProxy<'static>,
    is_bus: bool,
) -> zbus::Result<SelectAll<BoxStream<'static, Signal>>> {
    let said = proxy.inner().receive_all_signals().await?;
    let mut all = vec![said.filter_map(async |it| read(&it)).boxed()];
    if is_bus {
        let is = proxy.inner().receive_owner_changed().await?;
        all.push(is.map(|it| Signal::Is(it.map(|it| it.to_string()))).boxed());
    }
    Ok(select_all(all))
}

fn read(said: &Message) -> Option<Signal> {
    let (header, body) = (said.header(), said.body());
    match header.member()?.as_str() {
        "ActionInvoked" => body.deserialize().ok().map(|(id, name)| Signal::Pressed(id, name)),
        "NotificationReplied" => {
            body.deserialize().ok().map(|(id, text)| Signal::Replied(id, text))
        }
        "NotificationClosed" => body.deserialize().ok().map(|(id, why)| Signal::Closed(id, why)),
        _ => None,
    }
}

/// `text`, so that who reads markup in it shows it as it is.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests;
