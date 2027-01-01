//! What a page's site may use, beyond the question itself (Swift's
//! `BrowserWebNotifications` and the site menu of
//! `BrowserViewController+SiteMenu`): a notification a page posts reaches
//! the app's notifier only while its site is allowed and no agent drives
//! it — checked here at every post, whatever its script says —, and is
//! recorded instead where nothing may be shown (a test, an isolated run);
//! the location reaches a page only where the system's may; a decision
//! changed tells the site's open pages at once; the site menu under the
//! toolbar says and changes the page in sight's site's decisions.

use gpui::{AnyElement, App, Context, SharedString, div, prelude::*, px};
use overterm_browser::permissions::{self, Decision, Kind, PageNotice};
use overterm_browser::url::Url;
use overterm_window::Icon;

use crate::column::{Column, now};

/// The recorded notifications kept: the latest.
const RECORDED: usize = 50;

impl Column {
    /// Whether a request the site's decision or the person allowed reaches the
    /// engine as a grant: the location only where the system shares it, said
    /// in the page's console where it doesn't.
    pub(crate) fn may_grant(&mut self, id: u64, asked: &overterm_webview::Permission) -> bool {
        if !asked.kinds.contains(&Kind::Location) || self.system.shares_location {
            return true;
        }
        let words = format!(
            "{} asked for the location — refused: this run never shares the computer’s location.",
            asked.site
        );
        if let Some(shown) = self.views.get_mut(&id) {
            shown.console.log("warning", &words, false, now());
        }
        false
    }

    /// A page posts a notification: shown through the app's notifier only
    /// while its site is allowed in its profile and no agent drives it.
    pub(crate) fn notified(
        &mut self,
        id: u64,
        asked: u64,
        notice: PageNotice,
        cx: &mut Context<Self>,
    ) {
        let profile = self.profile_of(id);
        let allowed = crate::permissions::decision(Kind::Notifications, &notice.site, &profile, cx)
            == Decision::Allow;
        let shows = allowed && !self.driven(id);
        if let Some(view) = self.views.get(&id).and_then(|it| it.view.clone()) {
            view.answer_permission(asked, shows);
        }
        if !shows {
            return;
        }
        let in_sight =
            self.is_shown && self.pages().and_then(|it| it.active()).map(|it| it.id) == Some(id);
        match self.system.notices.clone() {
            Some(notices) => notices(&notice, in_sight, cx),
            None => {
                self.recorded.push(notice);
                let over = self.recorded.len().saturating_sub(RECORDED);
                self.recorded.drain(..over);
                cx.notify();
            }
        }
    }

    /// The notifications' decision for `site` in `profile` changed: each of
    /// its open pages told, so `Notification.permission` says it at once.
    pub(crate) fn tell_notifications(&self, site: &str, profile: &str, decision: Decision) {
        for pages in self.tabs_pages() {
            for page in pages.list() {
                let is_it = page.profile == profile
                    && permissions::site_of(Url::parse(&page.address).as_ref()).as_deref()
                        == Some(site);
                if let Some(view) = self.views.get(&page.id).and_then(|it| it.view.as_ref())
                    && is_it
                {
                    view.tell_notifications(decision);
                }
            }
        }
    }

    /// The page in sight's site and profile, where it has one to decide for.
    pub(crate) fn site_here(&self) -> Option<(String, String)> {
        let page = self.pages()?.active()?;
        let site = permissions::site_of(Url::parse(&page.address).as_ref())?;
        Some((site, page.profile.clone()))
    }

    /// The site menu's lines: each kind's decision for the page in sight's site.
    pub(crate) fn site_decisions(&self, cx: &App) -> Vec<(Kind, Decision)> {
        let Some((site, profile)) = self.site_here() else { return Vec::new() };
        Kind::ALL
            .into_iter()
            .map(|kind| (kind, crate::permissions::decision(kind, &site, &profile, cx)))
            .collect()
    }

    /// A decision for the page in sight's site, from its menu: kept as the
    /// person's own.
    pub(crate) fn decide_here(&mut self, kind: Kind, decision: Decision, cx: &mut Context<Self>) {
        let Some((site, profile)) = self.site_here() else { return };
        if !kind.decisions().contains(&decision) {
            return;
        }
        crate::permissions::set(decision, kind, &site, &profile, cx);
        cx.notify();
    }

    /// The toolbar's button for the site menu, where the page has a site.
    pub(crate) fn site_button(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (site, _) = self.site_here()?;
        let theme = &self.theme;
        let says = format!("Site Permissions — what {site} may use");
        let button = overterm_window::button("site", Icon::GLOBE, px(24.0), says, theme)
            .debug_selector(|| "browser site".to_owned())
            .when(self.site_menu, |it| it.bg(theme.row_hovered))
            .on_click(cx.listener(|this, _, _, cx| {
                this.site_menu = !this.site_menu;
                cx.notify();
            }));
        Some(button.into_any_element())
    }

    /// Under the toolbar while its button is pressed: each kind's decision
    /// for the site, pressed to change.
    pub(crate) fn site_strip(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.site_menu {
            return None;
        }
        let (site, _) = self.site_here()?;
        let theme = self.theme;
        let mut strip = div()
            .id("site menu")
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(3.0))
            .px(px(10.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .child(div().text_color(theme.text2).child(format!("{site} may use")));
        for (kind, now) in self.site_decisions(cx) {
            let mut line = div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(div().w(px(110.0)).text_color(theme.text2).child(kind.title()));
            for decision in kind.decisions().iter().copied() {
                let on = decision == now;
                let id = SharedString::from(format!("site {} {}", kind.name(), decision.name()));
                line = line.child(
                    div()
                        .id(id)
                        .px(px(8.0))
                        .py(px(1.0))
                        .rounded(px(5.0))
                        .when(on, |it| it.bg(theme.tab).border_1().border_color(theme.tab_edge))
                        .when(!on, |it| it.text_color(theme.text2))
                        .hover(|it| it.bg(theme.row_hovered))
                        .child(decision.title())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.decide_here(kind, decision, cx);
                        })),
                );
            }
            strip = strip.child(line);
        }
        let words = if self.system.shares_location {
            "Screen sharing is asked every time. Agents never grant a permission."
        } else {
            "Screen sharing is asked every time; this run never shares the location. Agents never grant a permission."
        };
        strip = strip.child(div().pt(px(2.0)).text_color(theme.text3).child(words));
        Some(strip.into_any_element())
    }
}
