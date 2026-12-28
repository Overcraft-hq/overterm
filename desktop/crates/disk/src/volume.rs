//! Volume: how full the disk is that the home is on, each figure by where it comes
//! from. It has no rows, and changes nothing.

use gpui::accesskit::Role;
use gpui::{Context, FontWeight, div, prelude::*, px};
use overterm_disk::snapshots::Snapshots;
use overterm_disk::space::Volume;
use overterm_disk::system::Os;
use overterm_disk::{caches, text};
use overterm_resource_list as parts;

use crate::page::DiskPage;
use crate::rows::Section;

pub(crate) const NO_ROWS: &str = "Volume has no rows: its figures are read while it shows";

/// The system's own settings and program for it. `None`: there is none that every
/// computer of its kind has.
fn settings() -> Option<(&'static str, &'static str)> {
    match Os::HERE {
        Os::Mac => {
            Some(("Storage Settings…", "x-apple.systempreferences:com.apple.settings.Storage"))
        }
        Os::Windows => Some(("Storage Settings…", "ms-settings:storagesense")),
        Os::Linux => None,
    }
}

fn program() -> Option<(&'static str, &'static str)> {
    let place = "file:///System/Applications/Utilities/Disk%20Utility.app";
    (Os::HERE == Os::Mac).then_some(("Disk Utility", place))
}

/// What of the disk is listed here, and what of that isn't known.
struct Listed {
    size: u64,
    /// What wasn't read yet, or only in part. Empty: it is all in it.
    lacks: Vec<String>,
}

impl DiskPage {
    fn listed(&self) -> Listed {
        let counts = self.counts();
        let of = |path: &std::path::PathBuf| counts.get(path).map(|it| &it.figures);
        let checkouts = self.known.iter().filter_map(|it| of(&it.path));
        let size: u64 = checkouts.map(|it| it.size).sum();
        let mut lacks = Vec::new();
        let is_whole =
            |it: &&overterm_disk::checkout::Checkout| of(&it.path).is_some_and(|it| !it.is_partial);
        let left = self.known.len() - self.known.iter().filter(is_whole).count();
        if left > 0 {
            lacks.push(text::count(left as u64, "checkout", "checkouts"));
        }
        let tools = self.reads.meter.list();
        let is_whole = |it: &caches::Row| {
            it.is_whole()
                || matches!(it.cache.clean, caches::Clean::Docker | caches::Clean::Look(_))
        };
        if self.reads.meter.measured().is_none() || !tools.rows().iter().all(is_whole) {
            lacks.push("some tools".to_owned());
        }
        Listed { size: size + tools.listed(), lacks }
    }

    pub(crate) fn volume_buttons(&self, cx: &Context<Self>) -> Vec<impl IntoElement + use<>> {
        let of = |(title, place): (&'static str, &'static str)| {
            let help = "Opens it, outside Overterm";
            parts::words(title, title, help, &self.theme).on_click(cx.listener(
                move |this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    cx.open_url(place);
                },
            ))
        };
        [settings(), program()].into_iter().flatten().map(of).collect()
    }

    pub(crate) fn figures(&self, volume: &Volume) -> Vec<(&'static str, String, String)> {
        let space = &volume.space;
        let is_mac = Os::HERE == Os::Mac;
        let available = match is_mac {
            true => {
                "what Finder says — macOS’s figure for what an app may use, purgeable space \
                 included"
            }
            false => "what the system lets you have",
        };
        let mut all = vec![
            ("Capacity", text::size(space.total), "the volume’s total".to_owned()),
            ("Available", text::size(space.available), available.to_owned()),
        ];
        if let Some(plain) = space.plain {
            let from = "free without anything the system would purge first";
            all.push(("Free now", text::size(plain), from.to_owned()));
        }
        if let Some(purgeable) = space.purgeable() {
            let from = "what the system frees itself when an app needs it: caches, local \
                        snapshots, copies of what is in the cloud";
            all.push(("Purgeable", format!("about {}", text::size(purgeable)), from.to_owned()));
        }
        let used = "the capacity less what is available".to_owned();
        all.push(("Used", text::size(space.used()), used));
        let Listed { size, lacks } = self.listed();
        let elsewhere = space.elsewhere(size);
        let rest = "used and not listed here: apps, photos, the system";
        if lacks.is_empty() {
            let from = "the checkouts and tools that this page measured".to_owned();
            all.push(("Listed here", text::size(size), from));
            all.push(("Elsewhere", text::size(elsewhere), rest.to_owned()));
        } else {
            let lacks = lacks.join(" and ");
            let from = format!("not all is read yet: {lacks} — Checkouts (1), Tools (2) read them");
            // Where nothing was read there is nothing to be more than.
            let of = |sign: &str, it: u64| match size {
                0 => "not known".to_owned(),
                _ => format!("{sign} {}", text::size(it)),
            };
            all.push(("Listed here", of("≥", size), from));
            all.push(("Elsewhere", of("≤", elsewhere), rest.to_owned()));
        }
        all
    }

    fn figure(
        &self,
        (name, value, from): (&'static str, String, String),
    ) -> impl IntoElement + use<> {
        let theme = &self.theme;
        div()
            .id(name)
            .role(Role::Group)
            .aria_label(format!("{name}: {value}, {from}"))
            .flex()
            .gap(px(8.0))
            .child(div().flex_none().w(px(110.0)).text_color(theme.text2).child(name))
            .child(div().flex_none().w(px(110.0)).text_color(theme.text).child(value))
            .child(div().flex_1().min_w_0().text_color(theme.text3).child(from))
    }

    pub(crate) fn volume_page(&self) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let page = div().id("volume page").flex_1().min_h_0().overflow_y_scroll().p(px(20.0));
        let page = page.flex().flex_col().gap(px(8.0));
        let heading = |words: String| {
            div().font_weight(FontWeight::SEMIBOLD).text_color(theme.text).child(words)
        };
        let volumes = self.reads.guard.volumes();
        let Some(volume) = volumes.first() else {
            return page.child(div().text_color(theme.text3).child("Reading…"));
        };
        let name = volume.name.as_deref().map_or("The disk of your home", |it| it).to_owned();
        let figures = self.figures(volume).into_iter().map(|it| self.figure(it));
        let mut page = page.child(heading(text::shown(&name))).children(figures);
        // Others that a checkout is on.
        for other in &volumes[1..] {
            page = page.child(div().text_color(theme.text2).child(other.said()));
        }
        let small = |words: String| {
            div().text_size(px(11.0)).text_color(theme.text2).child(words).into_any_element()
        };
        let snapshots = match &self.snapshots {
            Some(Snapshots::Absent) => return page,
            None => vec![small("Reading…".to_owned())],
            Some(Snapshots::Unread(why)) => vec![small((*why).to_owned())],
            Some(Snapshots::Listed(all)) if all.is_empty() => {
                vec![small("None on this volume.".to_owned())]
            }
            Some(Snapshots::Listed(all)) => {
                let count = format!(
                    "{} — Time Machine removes them itself when space is needed",
                    all.len()
                );
                let names = all.iter().take(MOST).map(|it| text::shown(&it.name));
                let more = all.len().checked_sub(MOST).filter(|it| *it > 0);
                let more = more.map(|it| format!("and {it} more"));
                [count].into_iter().chain(names).chain(more).map(small).collect()
            }
        };
        page.child(div().h(px(1.0)).w_full().my(px(4.0)).bg(theme.border))
            .child(heading("Local snapshots".to_owned()))
            .children(snapshots)
    }

    /// Asked of the system once each time that Volume comes on screen.
    pub(crate) fn read_snapshots(&mut self, cx: &mut Context<Self>) {
        let Some(read) = self.reads.snapshots.clone() else {
            self.snapshots = Some(Snapshots::Absent);
            return;
        };
        let read = cx.background_executor().spawn(async move { read() });
        self.reading_snapshots = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |it, cx| {
                it.snapshots = Some(read);
                if it.section == Section::Volume {
                    cx.notify();
                }
            });
        }));
    }
}

const MOST: usize = 20;
