//! What the person is told of the tabs while he looks elsewhere: the windows' news
//! handed to `overterm-notify`, its orders carried out, and a press on a notice
//! followed.
//!
//! The windows are looked at after each change of any of them, all at once, so that a
//! tab that moves from one to another is neither gone nor new. What the agent in a tab
//! asks, and his answer to it from the notice, is [`asking`]'s.

mod asking;

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, Subscription, Task, Window,
    WindowHandle,
};
use overterm_agents::card::Agent;
use overterm_agents::question::Asks;
use overterm_layout::{Mark, TabId};
use overterm_notify::{
    Badge, Desktop, Heard, Identity, InWindow, News, NoticeId, Notices, Order, Page, Place,
    Settings, Unable, desktop, nobody,
};
use overterm_platform::Platform;
use overterm_window::{Corner, CornerId, Workspace, go_to_tab, wanted, windows};

use self::asking::Asked;
use crate::APP;
use crate::settings::Changed;

/// How long the last notices may take to go as the app quits.
const GOODBYE: Duration = Duration::from_millis(100);

const APP_AS_KNOWN: Identity = Identity { id: APP.id, name: APP.name };

/// Where something was told.
enum Shown {
    Notice(NoticeId),
    InWindow,
    /// Nobody was to be told, or it stands there already.
    Nothing,
}

/// One for the app.
pub struct Told {
    notices: Notices,
    desktop: Box<dyn Desktop>,
    settings: Settings,
    /// So many tabs need the person.
    count: usize,
    /// None in an isolated run, which leaves the Dock and the taskbar alone.
    badge: Option<Badge>,
    /// Each tab's mark, when it was last looked at.
    marks: HashMap<TabId, Mark>,
    /// The agents that wait, each with what he was told of it.
    asked: HashMap<TabId, Asked>,
    /// An island is all that a window shows.
    is_focused: bool,
    /// The windows are looked at once this update is over.
    is_due: bool,
    /// Nobody saw a notice, for a reason that he should know, and he wasn't here.
    unable: Option<Unable>,
    /// The tab that the corner of a window speaks of, and what was said there.
    corner: Option<(TabId, CornerId, WindowHandle<Workspace>)>,
    _setting: Subscription,
    _hearing: Task<()>,
}

impl Told {
    pub fn new(
        platform: &Platform,
        settings: &Entity<crate::settings::Settings>,
        cx: &mut App,
    ) -> Entity<Self> {
        let (tell, heard) = unbounded();
        let is_isolated = platform.is_isolated();
        let desktop = if is_isolated { nobody() } else { desktop(APP_AS_KNOWN, tell, cx) };
        Self::with(desktop, heard, !is_isolated, settings, cx)
    }

    fn with(
        desktop: Box<dyn Desktop>,
        mut heard: UnboundedReceiver<Heard>,
        has_badge: bool,
        settings: &Entity<crate::settings::Settings>,
        cx: &mut App,
    ) -> Entity<Self> {
        // What no other run of the app is called.
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let run = format!("{}-{}", now.as_nanos(), std::process::id());
        cx.new(|cx| Self {
            notices: Notices::new(run),
            desktop,
            settings: Settings::read(|key| settings.read(cx).value(key)),
            count: 0,
            badge: has_badge.then(Badge::default),
            marks: HashMap::new(),
            asked: HashMap::new(),
            is_focused: false,
            is_due: false,
            unable: None,
            corner: None,
            _setting: cx.subscribe(settings, |this: &mut Self, settings, _: &Changed, cx| {
                this.settings = Settings::read(|key| settings.read(cx).value(key));
                this.changed(cx);
            }),
            _hearing: cx.spawn(async move |this, cx| {
                while let Some(heard) = heard.next().await {
                    let hears = |this: &mut Self, cx: &mut Context<Self>| this.hears(heard, cx);
                    if this.update(cx, hears).is_err() {
                        return;
                    }
                }
            }),
        })
    }

    /// A window opened.
    pub fn follow(
        this: &Entity<Self>,
        workspace: &Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let (told, is_active) = (this.clone(), this.clone());
        cx.observe_window_activation(window, move |_, _, cx| {
            is_active.update(cx, |this, cx| this.changed(cx));
        })
        .detach();
        let workspace = workspace.clone();
        told.update(cx, |_, cx| {
            cx.observe(&workspace, |this, _, cx| this.changed(cx)).detach();
            cx.observe_release(&workspace, |this, _, cx| this.changed(cx)).detach();
        });
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.is_due, true) {
            return;
        }
        // Not yet: the window that changed can't be read before it is done.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.look(cx));
        });
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.is_due = false;
        let open = windows(cx);
        let is_here = cx.active_window().is_some();
        let mut marks = HashMap::new();
        let mut is_focused = false;
        let (mut news, mut quiet) = (Vec::new(), Vec::new());
        for window in &open {
            let Ok(workspace) = window.read(cx) else { continue };
            let tabs = workspace.tabs();
            is_focused |= tabs.focused_group().is_some();
            for tab in tabs.iter() {
                let mark = tab.activity.mark();
                marks.insert(tab.id, mark);
                let before = self.marks.get(&tab.id).copied().unwrap_or_default();
                if tab.muted || mark == Mark::None || mark < before {
                    // What was told last isn't so any more.
                    quiet.push(tab.id);
                } else if mark > before {
                    // As `Activity::handle` has it: news is what a mark goes up for.
                    news.push(tab.id);
                }
            }
            // One that comes back says nothing new.
            for tab in tabs.closing().iter().map(|it| &it.tab) {
                marks.insert(tab.id, tab.activity.mark());
                quiet.push(tab.id);
            }
        }
        quiet.extend(self.marks.keys().filter(|it| !marks.contains_key(it)));
        // As the Dock's menu and the item in the menu bar have them.
        (self.marks, self.count) = (marks, wanted(cx).0.len());
        self.asked
            .retain(|tab, _| self.marks.get(tab) == Some(&Mark::Waiting) && !quiet.contains(tab));
        let orders = quiet.into_iter().flat_map(|tab| self.notices.quiet(tab)).collect();
        self.does(orders, cx);
        for tab in news {
            self.begins(tab, cx);
        }
        if std::mem::replace(&mut self.is_focused, is_focused) && !is_focused {
            let orders = self.notices.focus_ended(is_here, &self.settings);
            self.does(orders, cx);
        }
        if let Some(badge) = &mut self.badge {
            let count = if self.settings.badge { self.count } else { 0 };
            badge.say(count, open.into_iter().map(AnyWindowHandle::from).collect(), cx);
        }
        // The person looks at the tab that it speaks of, or it is gone.
        let mark = self.corner.as_ref().and_then(|it| self.marks.get(&it.0));
        let is_over = mark != Some(&Mark::Waiting);
        self.corner_goes(|_| is_over, cx);
        self.says_unable(cx);
    }

    /// Tells of a tab what it has to say by now, and what its agent asks where that
    /// was read.
    fn tell(&mut self, tab: TabId, agent: Option<(Agent, &Asks)>, cx: &mut Context<Self>) -> Shown {
        let front = cx.active_window();
        let open = windows(cx);
        let mut found = open.iter().filter_map(|window| {
            let workspace = window.read(cx).ok()?;
            Some((*window, workspace.tabs(), workspace.attention(tab)?))
        });
        let Some((window, tabs, attention)) = found.next() else { return Shown::Nothing };
        let Some(it) = tabs.get(tab) else { return Shown::Nothing };
        let focused = tabs.focused_group().map(|it| it.id);
        let place = Place {
            is_app_in_front: front.is_some(),
            // One that the person sees gets no mark.
            is_on_screen: false,
            is_muted: it.muted,
            is_closing: false,
            is_outside_focus: focused.is_some_and(|group| it.group() != Some(group)),
        };
        let group = it.group().and_then(|it| tabs.group(it)).map(|it| it.name.as_str());
        let news = News { agent, ..News::of(tab, it.title(), attention) }.in_group(group);
        let orders = self.notices.tell(&news, place, &self.settings);
        let shown = orders.iter().find_map(|it| match it {
            Order::Show(notice) => Some(Shown::Notice(notice.id.clone())),
            Order::InWindow(_) => Some(Shown::InWindow),
            Order::TakeBack(_) => None,
        });
        self.does(orders, cx);
        if matches!(shown, Some(Shown::Notice(_))) && self.badge.is_some() {
            // Once, as it asks: the Dock's picture jumps, or the button in the taskbar
            // flashes.
            let _ = window.update(cx, |_, window, _| window.request_attention());
        }
        shown.unwrap_or(Shown::Nothing)
    }

    /// Something more was said of a tab whose mark is what it was, so that no look at
    /// the windows finds it.
    pub fn more(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.tell(tab, None, cx);
    }

    /// Something of no one tab, wherever the person is.
    pub fn tells_all(&mut self, name: &str, title: &str, words: &str, cx: &mut Context<Self>) {
        let orders = self.notices.tell_all(name, title, words, &self.settings);
        self.does(orders, cx);
    }

    /// A page in the browser sends a notification its site is allowed to:
    /// shown unless the person is looking at it.
    pub fn tell_page(
        &mut self,
        notice: &overterm_browser::permissions::PageNotice,
        in_sight: bool,
        cx: &mut Context<Self>,
    ) {
        let is_app_in_front = cx.active_window().is_some();
        let place = Place { is_app_in_front, is_on_screen: in_sight, ..Place::default() };
        let page =
            Page { site: &notice.site, title: &notice.title, body: &notice.body, tag: &notice.tag };
        let orders = self.notices.tell_page(&page, place, &self.settings);
        self.does(orders, cx);
    }

    fn does(&mut self, orders: Vec<Order>, cx: &mut Context<Self>) {
        for order in orders {
            match order {
                Order::Show(notice) => self.desktop.show(*notice, cx),
                Order::TakeBack(tags) => self.desktop.take_back(tags, cx),
                Order::InWindow(said) => self.says(said, cx),
            }
        }
    }

    // In the window

    /// In the corner of the one in front, whichever window the tab is in: that is
    /// where the person looks.
    fn says(&mut self, said: InWindow, cx: &mut Context<Self>) {
        let Some(tab) = said.about.tab() else { return };
        let Some(front) = in_front(cx) else { return };
        let corner =
            Corner { title: said.title.into(), words: said.body.into(), open: Some("Open".into()) };
        let shown = front.update(cx, |workspace, window, cx| {
            let opened = move |_: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
                cx.defer(move |cx| go_to_tab(tab, cx));
            };
            workspace.show_corner(corner, opened, window, cx)
        });
        if let Ok(id) = shown {
            self.corner = Some((tab, id, front));
        }
    }

    /// What the corner says of a tab goes, where `is_over` says so of that.
    fn corner_goes(&mut self, is_over: impl FnOnce(TabId) -> bool, cx: &mut Context<Self>) {
        let over = self.corner.take_if(|(tab, ..)| is_over(*tab));
        if let Some((_, id, window)) = over {
            let _ = window.update(cx, |it, window, cx| it.hide_corner(id, window, cx));
        }
    }

    /// That no notice could be shown, once he is back.
    fn says_unable(&mut self, cx: &mut Context<Self>) {
        let Some(front) = in_front(cx) else { return };
        let Some(unable) = self.unable.take() else { return };
        let words = unable.words(APP_AS_KNOWN).into();
        let corner = Corner { title: unable.title().into(), words, open: None };
        let _ = front.update(cx, |workspace, window, cx| {
            workspace.show_corner(corner, |_, _, _| {}, window, cx);
        });
        self.corner = None;
    }

    // What comes back

    fn hears(&mut self, heard: Heard, cx: &mut Context<Self>) {
        match heard {
            Heard::Unable(unable) => {
                self.unable = Some(unable);
                self.changed(cx);
            }
            Heard::Pressed(id, press) => {
                if let Some(pressed) = self.notices.pressed(id, press) {
                    self.pressed(pressed, cx);
                }
            }
        }
    }

    /// The app ends, and nobody is there to follow a press.
    pub fn quits(&mut self, cx: &mut Context<Self>) {
        let orders = self.notices.quit();
        self.does(orders, cx);
        self.desktop.finish(GOODBYE);
    }
}

fn in_front(cx: &App) -> Option<WindowHandle<Workspace>> {
    cx.active_window()?.downcast()
}

// With shells in the tabs, which on Windows take their time.
#[cfg(all(test, unix))]
mod tests;
