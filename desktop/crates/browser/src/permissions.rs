//! What sites may use, kept (Swift's `BrowserSitePermissionStore` and
//! `BrowserSitePermissionsSettings`): every profile's decisions in one file
//! of the support folder — Swift's own format, this user's alone, written
//! whole off this thread —, the app's for every window. Changed only by the
//! person: their answer to a page's question, or Settings ▸ Browser's Site
//! Permissions, which lists each site's decisions to change or remove.

use std::path::PathBuf;

use gpui::{
    AnyView, App, AppContext as _, Context, Global, IntoElement, Render, SharedString, Window, div,
    prelude::*, px,
};
use overterm_browser::permissions::{Book, Decision, Kind};
use overterm_browser::profiles;
use overterm_window::ChromeTheme;

use crate::device::Profiles;

/// The file's largest: a person's decisions, not a database.
const MOST: u64 = 4 << 20;

/// The decisions, and the file they are kept in.
#[derive(Default)]
struct Kept {
    book: Book,
    file: Option<PathBuf>,
}

impl Global for Kept {}

/// The file at `file` read, once for the app: its decisions hold from then on.
pub(crate) fn open(file: PathBuf, cx: &mut App) {
    if cx.try_global::<Kept>().is_some_and(|it| it.file.is_some()) {
        return;
    }
    cx.set_global(Kept { book: Book::default(), file: Some(file.clone()) });
    let read = cx.background_spawn(async move {
        let bytes = overterm_platform::kept::read(&file, MOST).ok().flatten()?;
        Book::from_json(&String::from_utf8_lossy(&bytes))
    });
    cx.spawn(async move |cx| {
        if let Some(book) = read.await {
            cx.update_global::<Kept, _>(|kept, _| {
                // What was decided before it was read stays decided.
                let mut read = book;
                for (profile, entries) in kept.book.all() {
                    for it in entries {
                        read.set(it.decision, it.kind, &it.site, profile);
                    }
                }
                kept.book = read;
            });
        }
    })
    .detach();
}

/// The decision for a site's use of `kind`, in `profile`.
pub(crate) fn decision(kind: Kind, site: &str, profile: &str, cx: &App) -> Decision {
    cx.try_global::<Kept>().map_or(Decision::Ask, |it| it.book.decision(kind, site, profile))
}

/// The book as it is now.
pub fn book(cx: &App) -> Book {
    cx.try_global::<Kept>().map(|it| it.book.clone()).unwrap_or_default()
}

fn change(cx: &mut App, change: impl FnOnce(&mut Book)) {
    let kept = cx.default_global::<Kept>();
    let before = kept.book.clone();
    change(&mut kept.book);
    let after = kept.book.clone();
    tell_pages(&before, &after, cx);
    let kept = cx.default_global::<Kept>();
    let Some(file) = kept.file.clone() else { return };
    let text = kept.book.to_json();
    cx.background_spawn(async move {
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = overterm_platform::kept::write(&file, text.as_bytes());
    })
    .detach();
}

/// Each open page of a site whose notifications' decision changed is told.
fn tell_pages(before: &Book, after: &Book, cx: &mut App) {
    let mut changed = Vec::new();
    for (profile, entries) in before.all().chain(after.all()) {
        for entry in entries.iter().filter(|it| it.kind == Kind::Notifications) {
            let now = after.decision(Kind::Notifications, &entry.site, profile);
            let was = before.decision(Kind::Notifications, &entry.site, profile);
            let it = (entry.site.clone(), profile.clone(), now);
            if now != was && !changed.contains(&it) {
                changed.push(it);
            }
        }
    }
    if changed.is_empty() {
        return;
    }
    // After this update: the column whose question it answers is being updated.
    cx.defer(move |cx| {
        let columns = cx.try_global::<crate::Columns>().map(|it| it.0.clone());
        for column in columns.unwrap_or_default().iter().filter_map(gpui::WeakEntity::upgrade) {
            let column = column.read(cx);
            for (site, profile, decision) in &changed {
                column.tell_notifications(site, profile, *decision);
            }
        }
    });
}

/// Decided, and kept.
pub(crate) fn set(decision: Decision, kind: Kind, site: &str, profile: &str, cx: &mut App) {
    change(cx, |book| book.set(decision, kind, site, profile));
}

/// A site's every decision forgotten, in one profile.
pub(crate) fn forget(site: &str, profile: &str, cx: &mut App) {
    change(cx, |book| book.forget(site, profile));
}

/// Settings ▸ Browser's Site Permissions: each profile's decisions per site.
pub struct SitePermissions {
    theme: ChromeTheme,
    profiles: Option<Profiles>,
    _heard: gpui::Subscription,
}

impl SitePermissions {
    /// The list, drawn in `theme` and redrawn as the decisions change.
    pub fn view(profiles: Option<Profiles>, cx: &mut App) -> AnyView {
        cx.new(|cx| {
            let heard = cx.observe_global::<Kept>(|_, cx| cx.notify());
            Self { theme: ChromeTheme::default(), profiles, _heard: heard }
        })
        .into()
    }
}

impl Render for SitePermissions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(theme) = cx.try_global::<crate::Theme>() {
            self.theme = theme.0;
        }
        let theme = self.theme;
        let book = book(cx);
        let list = self
            .profiles
            .as_ref()
            .map_or_else(|| vec![profiles::Profile::default_profile()], |it| it(cx));
        let several = profiles::shows_profiles(&list);
        let pill = |id: SharedString, label: &'static str, on: bool| {
            div()
                .id(id)
                .px(px(8.0))
                .py(px(1.0))
                .rounded(px(5.0))
                .text_size(px(11.0))
                .when(on, |it| it.bg(theme.tab).border_1().border_color(theme.tab_edge))
                .when(!on, |it| it.text_color(theme.text2))
                .hover(|it| it.bg(theme.row_hovered))
                .child(label)
        };
        let mut all = div()
            .id("site permissions")
            .debug_selector(|| "browser site permissions".to_owned())
            .flex()
            .flex_col()
            .gap(px(6.0))
            .pt(px(16.0))
            .child(div().text_size(px(13.0)).text_color(theme.text2).child("Site Permissions"));
        let mut any = false;
        for profile in &list {
            let sites = book.sites(&profile.id);
            if sites.is_empty() {
                continue;
            }
            any = true;
            if several {
                all = all.child(
                    div()
                        .pt(px(6.0))
                        .text_size(px(11.0))
                        .text_color(theme.text3)
                        .child(profile.name.clone()),
                );
            }
            for (site, entries) in sites {
                let (gone_site, gone_profile) = (site.clone(), profile.id.clone());
                let mut row = div().flex().flex_col().gap(px(3.0)).py(px(4.0)).child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_size(px(12.0))
                                .child(site.clone()),
                        )
                        .child(
                            pill(format!("remove {}", site).into(), "Remove", false)
                                .on_click(move |_, _, cx| forget(&gone_site, &gone_profile, cx)),
                        ),
                );
                for entry in entries {
                    let mut line = div().flex().items_center().gap(px(4.0)).pl(px(16.0)).child(
                        div()
                            .w(px(120.0))
                            .text_size(px(11.0))
                            .text_color(theme.text2)
                            .child(entry.kind.title()),
                    );
                    for decision in entry.kind.decisions().iter().copied() {
                        let (site, profile, kind) = (site.clone(), profile.id.clone(), entry.kind);
                        let id =
                            format!("{} {} {} {}", profile, site, kind.name(), decision.name());
                        line = line.child(
                            pill(id.into(), decision.title(), entry.decision == decision)
                                .on_click(move |_, _, cx| set(decision, kind, &site, &profile, cx)),
                        );
                    }
                    row = row.child(line);
                }
                all = all.child(row);
            }
        }
        if !any {
            all = all.child(div().text_size(px(11.0)).text_color(theme.text3).child(
                "No site has a permission set. A page’s own question is kept here once answered.",
            ));
        }
        all.child(div().pt(px(4.0)).text_size(px(11.0)).text_color(theme.text3).child(
            "Agents never grant a permission: a page an agent is using is refused whatever is set here.",
        ))
    }
}
