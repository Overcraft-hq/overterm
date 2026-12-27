//! What the person is told of the tabs while he looks elsewhere: the windows' news
//! handed to `overterm-notify`, its orders carried out, and a press on a notice
//! followed.
//!
//! The windows are looked at after each change of any of them, all at once, so that a
//! tab that moves from one to another is neither gone nor new. What a tab's mark says
//! is a program's word so far. An agent's question, with its answers on the notice,
//! comes with `overterm_agents::attention`.

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, Subscription, Task, Window,
    WindowHandle,
};
use overterm_layout::{Mark, TabId};
use overterm_notify::{
    About, Badge, Desktop, Heard, Identity, InWindow, News, Notices, Order, Place, Pressed,
    Settings, Unable, desktop, nobody,
};
use overterm_platform::Platform;
use overterm_window::{Corner, CornerId, Workspace, go_to_tab, wanted, windows};

use crate::APP;
use crate::settings::Changed;

/// How long the last notices may take to go as the app quits.
const GOODBYE: Duration = Duration::from_millis(100);

const APP_AS_KNOWN: Identity = Identity { id: APP.id, name: APP.name };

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
        let front = cx.active_window();
        let mut orders = Vec::new();
        let mut marks = HashMap::new();
        let mut is_focused = false;
        let mut asking = Vec::new();
        for window in &open {
            let Ok(workspace) = window.read(cx) else { continue };
            let tabs = workspace.tabs();
            let focused = tabs.focused_group().map(|it| it.id);
            is_focused |= focused.is_some();
            for tab in tabs.iter() {
                let mark = tab.activity.mark();
                marks.insert(tab.id, mark);
                let before = self.marks.get(&tab.id).copied().unwrap_or_default();
                if tab.muted || mark == Mark::None {
                    orders.extend(self.notices.quiet(tab.id));
                    continue;
                }
                // As `Activity::handle` has it: news is what a mark goes up for.
                if mark <= before {
                    continue;
                }
                let place = Place {
                    is_app_in_front: front.is_some(),
                    // One that the person sees gets no mark.
                    is_on_screen: false,
                    is_muted: tab.muted,
                    is_closing: false,
                    is_outside_focus: focused.is_some_and(|it| tab.group() != Some(it)),
                };
                let group = tab.group().and_then(|it| tabs.group(it));
                let news = News::by_terminal(tab.id, tab.title(), &tab.activity)
                    .in_group(group.map(|it| it.name.as_str()));
                let told = self.notices.tell(&news, place, &self.settings);
                if told.iter().any(|it| matches!(it, Order::Show(_))) {
                    asking.push(*window);
                }
                orders.extend(told);
            }
            // One that comes back says nothing new.
            for tab in tabs.closing().iter().map(|it| &it.tab) {
                marks.insert(tab.id, tab.activity.mark());
                orders.extend(self.notices.quiet(tab.id));
            }
        }
        for gone in self.marks.keys().filter(|it| !marks.contains_key(it)) {
            orders.extend(self.notices.quiet(*gone));
        }
        // As the Dock's menu and the item in the menu bar have them.
        (self.marks, self.count) = (marks, wanted(cx).0.len());
        if std::mem::replace(&mut self.is_focused, is_focused) && !is_focused {
            orders.extend(self.notices.focus_ended(front.is_some(), &self.settings));
        }
        self.does(orders, cx);
        if let Some(badge) = &mut self.badge {
            // Once, as each of them asks: the Dock's picture jumps, or the button in
            // the taskbar flashes.
            for window in asking {
                let _ = window.update(cx, |_, window, _| window.request_attention());
            }
            let count = if self.settings.badge { self.count } else { 0 };
            badge.say(count, open.into_iter().map(AnyWindowHandle::from).collect(), cx);
        }
        self.corner_is_over(cx);
        self.says_unable(cx);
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

    /// The person looks at the tab that the corner speaks of, or it is gone.
    fn corner_is_over(&mut self, cx: &mut Context<Self>) {
        let waits = |tab: &TabId| self.marks.get(tab).is_some_and(|it| *it == Mark::Waiting);
        let over = self.corner.take_if(|(tab, ..)| !waits(tab));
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
                    cx.defer(move |cx| follow_press(&pressed, cx));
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

/// To what the notice was about. That an agent is to be given a choice can't be yet:
/// no notice offers one before the windows know what an agent asks.
fn follow_press(pressed: &Pressed, cx: &mut App) {
    match pressed.about.as_ref().and_then(About::tab) {
        Some(tab) => go_to_tab(tab, cx),
        None => cx.activate(true),
    }
}

// With shells in the tabs, which on Windows take their time.
#[cfg(all(test, unix))]
mod tests;
