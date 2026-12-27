//! Notices on Windows, through GPUI's.
//!
//! Windows shows a notice only of a program that it knows by a name, which a key in
//! the registry gives it. GPUI writes that key where it is missing; this app writes
//! nothing there. Its installer does, and takes the key away again (docs/rust.md, The
//! notices). Without the key GPUI is asked for nothing, and the window says once why.
//!
//! GPUI's notices have no sound of ours and no field for a reply.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use futures::channel::mpsc::UnboundedSender;
use gpui::{App, SystemNotification, SystemNotificationAction, SystemNotificationResponse};

use crate::notice::{Notice, NoticeId, Press};
use crate::system::{Desktop, Heard, Identity, Unable, name_of, press_of};

/// Which notice stands under each tag.
type Standing = Rc<RefCell<HashMap<String, NoticeId>>>;

#[cfg(windows)]
pub(crate) fn desktop(
    app: Identity,
    heard: UnboundedSender<Heard>,
    cx: &mut App,
) -> Box<dyn Desktop> {
    Box::new(Toasts::new(app, registry::knows(app.id), heard, cx))
}

struct Toasts {
    /// The registry has our name.
    is_known: bool,
    standing: Standing,
    heard: UnboundedSender<Heard>,
    is_said: bool,
}

impl Toasts {
    fn new(app: Identity, is_known: bool, heard: UnboundedSender<Heard>, cx: &App) -> Self {
        let standing = Standing::default();
        if is_known {
            cx.set_app_identity(app.id, app.name);
            let (standing, heard) = (standing.clone(), heard.clone());
            cx.on_system_notification_response(move |response, _| {
                if let Some((id, press)) = hears(&response, &standing.borrow()) {
                    let _ = heard.unbounded_send(Heard::Pressed(id, press));
                }
            });
        }
        Self { is_known, standing, heard, is_said: false }
    }
}

impl Desktop for Toasts {
    fn show(&mut self, notice: Notice, cx: &mut App) {
        if self.is_known {
            let made = made(&notice);
            self.standing.borrow_mut().insert(notice.tag, notice.id);
            cx.show_system_notification(made);
        } else if !std::mem::replace(&mut self.is_said, true) {
            let _ = self.heard.unbounded_send(Heard::Unable(Unable::NotInstalled));
        }
    }

    fn take_back(&mut self, tags: Vec<String>, cx: &mut App) {
        for tag in tags {
            if self.standing.borrow_mut().remove(&tag).is_some() {
                cx.dismiss_system_notification(&tag).detach();
            }
        }
    }

    /// GPUI takes them down in a task of the interface's thread, which runs no more of
    /// them by then: what stands may stay in Windows' list.
    fn finish(&mut self, _: Duration) {}
}

/// Open is the press on the notice itself. Each other button says which notice it is
/// of: a press may still be on its way when the next one takes the place.
fn made(notice: &Notice) -> SystemNotification {
    let body = match &notice.from {
        Some(from) => format!("{from}\n{}", notice.body),
        None => notice.body.clone(),
    };
    let buttons = notice.buttons.iter().filter(|it| it.press != Press::Open);
    let actions = buttons.filter_map(|it| {
        let id = format!("{} {}", notice.id, name_of(&it.press)?).into();
        Some(SystemNotificationAction { id, label: it.title.clone().into() })
    });
    SystemNotification {
        tag: notice.tag.clone().into(),
        title: notice.title.clone().into(),
        body: body.into(),
        actions: actions.collect(),
    }
}

fn hears(
    response: &SystemNotificationResponse,
    standing: &HashMap<String, NoticeId>,
) -> Option<(NoticeId, Press)> {
    let Some(action) = &response.action_id else {
        return standing.get(response.tag.as_ref()).map(|it| (it.clone(), Press::Open));
    };
    let (id, name) = action.rsplit_once(' ')?;
    Some((NoticeId::parse(id)?, press_of(name)?))
}

#[cfg(windows)]
mod registry;

#[cfg(test)]
mod tests {
    use futures::channel::mpsc::unbounded;
    use gpui::{SharedString, TestAppContext};

    use super::*;
    use crate::notice::Button;
    use crate::settings::Sound;

    const APP: Identity = Identity { id: "io.github.example.app", name: "Example" };

    fn notice(number: u64) -> Notice {
        Notice {
            id: NoticeId::new("today 10:15", number),
            tag: "tab-1".into(),
            title: "web".into(),
            from: Some("ci.example".into()),
            body: "a < b".into(),
            buttons: vec![
                Button { press: Press::Choice(2), title: "2. No".into(), is_no: true },
                Button::open(),
            ],
            reply: None,
            sound: Sound::Standard,
            is_for_all: false,
        }
    }

    #[gpui::test]
    fn a_notice_goes_to_gpui_and_its_press_comes_back(cx: &mut TestAppContext) {
        let (tell, mut heard) = unbounded();
        let mut toasts = cx.update(|cx| Toasts::new(APP, true, tell, cx));
        cx.update(|cx| toasts.show(notice(1), cx));
        let first = cx.shown_system_notifications().remove(0);
        assert_eq!((first.title.as_ref(), first.body.as_ref()), ("web", "ci.example\na < b"));
        assert_eq!(first.actions.len(), 1, "a press on the notice opens it");
        assert_eq!(first.actions[0].label.as_ref(), "2. No");
        cx.update(|cx| toasts.show(notice(2), cx));

        let mut press = |action_id: Option<SharedString>| {
            let tag = first.tag.clone();
            cx.simulate_system_notification_response(SystemNotificationResponse { tag, action_id });
            heard.try_recv().ok()
        };
        // The older one was pressed a moment before the newer took its place.
        let choice = press(Some(first.actions[0].id.clone()));
        assert_eq!(choice, Some(Heard::Pressed(notice(1).id, Press::Choice(2))));
        assert_eq!(press(None), Some(Heard::Pressed(notice(2).id, Press::Open)));
        for strange in ["", "open", "x/1 reboot", "choice-1"] {
            assert_eq!(press(Some(strange.into())), None, "{strange}");
        }

        cx.update(|cx| toasts.take_back(vec!["tab-1".into(), "tab-2".into()], cx));
        assert_eq!(cx.dismissed_system_notifications(), ["tab-1"]);
    }

    /// GPUI would write the key. It isn't even told who we are.
    #[gpui::test]
    fn without_the_installers_key_gpui_is_asked_for_nothing(cx: &mut TestAppContext) {
        let (tell, mut heard) = unbounded();
        let mut toasts = cx.update(|cx| Toasts::new(APP, false, tell, cx));
        cx.update(|cx| {
            toasts.show(notice(1), cx);
            toasts.show(notice(2), cx);
            toasts.take_back(vec!["tab-1".into()], cx);
        });
        assert_eq!(cx.app_identity(), None);
        assert!(cx.shown_system_notifications().is_empty());
        assert!(cx.dismissed_system_notifications().is_empty());
        assert_eq!(heard.try_recv().ok(), Some(Heard::Unable(Unable::NotInstalled)));
        assert!(heard.try_recv().is_err(), "said once");
    }
}
