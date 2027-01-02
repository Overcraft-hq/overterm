//! What sites may use, kept (Swift's `BrowserSitePermissionStore` and
//! `BrowserSitePermissionsSettings`): every profile's decisions in one file
//! of the support folder — Swift's own format, this user's alone, written
//! whole off this thread —, the app's for every window. Changed only by the
//! person: their answer to a page's question, or Settings ▸ Browser's Site
//! Permissions, which lists each site's decisions to change or remove.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use gpui::{
    AnyView, App, AppContext as _, Context, Global, IntoElement, Render, SharedString, Window, div,
    prelude::*, px,
};
use overterm_browser::permissions::{Book, Decision, Kind};
use overterm_browser::profiles;
use overterm_platform::kept;
use overterm_window::ChromeTheme;

use crate::device::Profiles;

/// The file's largest: a person's decisions, not a database.
const MOST: u64 = 4 << 20;

const UNREAD: &str = "The file of your decisions couldn’t be read, so each site asks again, those you blocked too. It isn’t written over: an answer begins a new file beside it.";
const PARTLY: &str = "Some decisions in the file couldn’t be read, so those sites ask again. It isn’t written over: an answer begins a new file beside it.";

/// What the person decided, done to the book.
type Change = Box<dyn Fn(&mut Book)>;

/// The decisions, and the file they are kept in.
#[derive(Default)]
struct Kept {
    book: Book,
    file: Option<PathBuf>,
    /// What was decided while the file is read, in order. None: it was read.
    waiting: Option<Vec<Change>>,
    /// How often it was written.
    writes: u64,
    on_disk: Arc<Mutex<OnDisk>>,
    /// What the person should know of the file.
    note: Option<SharedString>,
    /// Why the last write failed.
    unkept: Option<SharedString>,
}

impl Global for Kept {}

/// The file as the writes find it, one after the other.
#[derive(Default)]
struct OnDisk {
    /// The newest that is in it.
    last: u64,
    /// It holds what couldn't be read: laid aside before it is written over.
    is_unread: bool,
}

impl OnDisk {
    fn write(&mut self, number: u64, file: &Path, text: &str) -> std::io::Result<()> {
        // A newer one overtook it.
        if number <= self.last {
            return Ok(());
        }
        if self.is_unread {
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
            match kept::set_aside(file, now.map_or(0, |it| it.as_secs())) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => self.is_unread = false,
            }
        }
        kept::write(file, text.as_bytes())?;
        self.last = number;
        Ok(())
    }
}

/// The file at `file` read, once for the app: its decisions hold from then on.
pub(crate) fn open(file: PathBuf, cx: &mut App) {
    if cx.try_global::<Kept>().is_some_and(|it| it.file.is_some()) {
        return;
    }
    let kept = Kept { file: Some(file.clone()), waiting: Some(Vec::new()), ..Default::default() };
    let on_disk = kept.on_disk.clone();
    cx.set_global(kept);
    let read = cx.background_spawn(async move {
        let text = kept::read(&file, MOST).map(|it| it.map(|it| String::from_utf8(it).ok()));
        let (book, note) = match text {
            Ok(None) => return (Book::default(), None),
            Ok(Some(text)) => match text.as_deref().and_then(Book::read) {
                Some((book, true)) => return (book, None),
                Some((book, false)) => (book, PARTLY),
                None => (Book::default(), UNREAD),
            },
            Err(_) => (Book::default(), UNREAD),
        };
        on_disk.lock().unwrap_or_else(PoisonError::into_inner).is_unread = true;
        (book, Some(note.into()))
    });
    cx.spawn(async move |cx| {
        let (book, note) = read.await;
        cx.update(|cx| {
            let kept = cx.default_global::<Kept>();
            let before = std::mem::replace(&mut kept.book, book);
            // What was decided before it was read stays decided.
            let waited = kept.waiting.take().unwrap_or_default();
            for change in &waited {
                change(&mut kept.book);
            }
            kept.note = note;
            let after = kept.book.clone();
            tell_pages(&before, &after, cx);
            if !waited.is_empty() {
                write(cx);
            }
        });
    })
    .detach();
}

/// As the app is before it opened a file.
#[cfg(test)]
pub(crate) fn start_again(cx: &mut App) {
    cx.set_global(Kept::default());
}

/// The decision for a site's use of `kind`, in `profile`.
pub(crate) fn decision(kind: Kind, site: &str, profile: &str, cx: &App) -> Decision {
    cx.try_global::<Kept>().map_or(Decision::Ask, |it| it.book.decision(kind, site, profile))
}

/// The book as it is now.
pub fn book(cx: &App) -> Book {
    cx.try_global::<Kept>().map(|it| it.book.clone()).unwrap_or_default()
}

/// What the person should know of the file.
pub(crate) fn note(cx: &App) -> Option<SharedString> {
    let kept = cx.try_global::<Kept>()?;
    kept.unkept.clone().or_else(|| kept.note.clone())
}

fn change(cx: &mut App, change: impl Fn(&mut Book) + 'static) {
    let kept = cx.default_global::<Kept>();
    let before = kept.book.clone();
    change(&mut kept.book);
    let after = kept.book.clone();
    // Written over now, those in the file would be lost.
    let is_read = match &mut kept.waiting {
        Some(waiting) => {
            waiting.push(Box::new(change));
            false
        }
        None => true,
    };
    tell_pages(&before, &after, cx);
    if is_read {
        write(cx);
    }
}

/// The book as it is now, off this thread.
fn write(cx: &mut App) {
    let kept = cx.default_global::<Kept>();
    let Some(file) = kept.file.clone() else { return };
    kept.writes += 1;
    let (number, text, on_disk) = (kept.writes, kept.book.to_json(), kept.on_disk.clone());
    let written = cx.background_spawn(async move {
        on_disk.lock().unwrap_or_else(PoisonError::into_inner).write(number, &file, &text)
    });
    cx.spawn(async move |cx| {
        let why = written.await.err();
        let said =
            |why| format!("The decisions couldn’t be kept and hold until you quit: {why}").into();
        cx.update_global::<Kept, _>(|it, _| it.unkept = why.map(said));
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
    let (site, profile) = (site.to_owned(), profile.to_owned());
    change(cx, move |book| book.set(decision, kind, &site, &profile));
}

/// A site's every decision forgotten, in one profile.
pub(crate) fn forget(site: &str, profile: &str, cx: &mut App) {
    let (site, profile) = (site.to_owned(), profile.to_owned());
    change(cx, move |book| book.forget(&site, &profile));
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
        if let Some(note) = note(cx) {
            all = all.child(
                div()
                    .debug_selector(|| "site permissions note".to_owned())
                    .text_size(px(11.0))
                    .text_color(theme.text2)
                    .child(note),
            );
        }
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
