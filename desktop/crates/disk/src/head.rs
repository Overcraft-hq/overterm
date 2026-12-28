//! Over the list: what is shown of it and how it is arranged. Under it: what is
//! to be said of it now. In its place: why it is empty.

use std::path::PathBuf;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, ClickEvent, Context, FontWeight, SharedString, Window, div, prelude::*, px,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_disk::checkouts::Grouping;
use overterm_disk::history::THRESHOLD;
use overterm_disk::space::Level;
use overterm_disk::system::Os;
use overterm_disk::{agents, grew, kept, text};
use overterm_resource_list as parts;
use overterm_resource_list::filter_box;
use overterm_window::{Entry, Icon, MenuItem, button, icon, tip};

use crate::doing::computer_word;
use crate::keys::Does;
use crate::making::Row;
use crate::page::{DiskPage, Scope, whole_computer};
use crate::rows::Section;

/// The widest scope, on its button.
pub(crate) fn computer() -> &'static str {
    match Os::HERE {
        Os::Mac => "Mac",
        _ => "Computer",
    }
}

impl DiskPage {
    pub(crate) fn head(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let is_checkouts = self.section == Section::Checkouts;
        let keys = button("keys button", Icon::KEYS, px(24.0), "Keys  ?", theme).on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.shows_keys = true;
                cx.notify();
            }),
        );
        let title = div().flex_none().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD);
        // The first to give way in a narrow window.
        let sums = self.sums().map(|it| div().truncate().text_color(theme.text2).child(it));
        let measures = matches!(self.section, Section::Tools | Section::Agents);
        let again = measures.then(|| {
            let help = match self.section {
                Section::Agents => "The agents’ folders measured again",
                _ => "Every cache’s size read again, four at a time",
            };
            parts::words("measure", "Measure Again", help, theme).on_click(cx.listener(
                |this, _: &ClickEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.said = None;
                    this.part_mut().listing.chosen.clear();
                    this.measure_again(cx);
                    cx.notify();
                },
            ))
        });
        let help = "name:api is:idle is:running class:build >1gb -word a|b\nEvery word: ?";
        div()
            .flex_none()
            .h(px(56.0))
            .pl(px(20.0))
            .pr(px(12.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(title.child(self.section.title()))
            .child(div().flex_1().min_w_0().pl(px(4.0)).children(sums))
            .children(is_checkouts.then(|| self.scope_menu(cx)))
            .children(is_checkouts.then(|| self.grouping_menu(cx)))
            .children(again)
            .children((self.section == Section::Folders).then(|| self.folder_toggles(cx)))
            .children((self.section == Section::Grew).then(|| self.since_menu(cx)))
            .children(
                (self.section == Section::Volume)
                    .then(|| self.volume_buttons(cx))
                    .into_iter()
                    .flatten(),
            )
            .children((self.section != Section::Volume).then(|| {
                filter_box(&self.filter, Icon::SEARCH, theme)
                    .id("filter")
                    .flex_shrink(1.0)
                    .min_w(px(90.0))
                    .w(px(200.0))
                    .tooltip(tip(help, theme))
            }))
            .child(keys)
    }

    /// What the list comes to.
    fn sums(&self) -> Option<String> {
        let made = self.made()?;
        match self.section {
            Section::Checkouts => {
                let count = text::count(made.count as u64, "checkout", "checkouts");
                (made.count > 0).then_some(count)
            }
            Section::Tools => self.reads.meter.list().could_go(),
            Section::Grew => self.grown().map(|it| it.summary.clone()),
            Section::Folders | Section::Volume | Section::Agents => None,
        }
    }

    /// What else Folders can show of the folder.
    fn folder_toggles(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let one = |title: &'static str, is_on: bool, help: &str| {
            let it = parts::words(title, title, help.to_owned(), theme);
            it.aria_toggled(is_on.into())
                .when(is_on, |it| it.bg(theme.row_selected).text_color(theme.text))
        };
        let help = format!(
            "The folders that grew or shrank by {} or more since an earlier scan, a day old or \
             more where there is one",
            text::size(THRESHOLD)
        );
        let changes = one("Changes", self.shows_changes, &help).on_click(cx.listener(
            |this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.toggle_changes(cx);
            },
        ));
        let help = "The folder as tiles by size, coloured by class  m";
        let map = one("Treemap", self.shows_map, help).on_click(cx.listener(
            |this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.said = None;
                this.toggle_map(cx);
            },
        ));
        div().flex().flex_none().gap(px(6.0)).child(changes).child(map)
    }

    pub(crate) fn scope_title(&self) -> String {
        let name = |path: &PathBuf| {
            let it = self.known.iter().find(|it| it.path == *path);
            it.map_or_else(|| text::name(path), |it| it.name())
        };
        match &self.scope {
            Scope::Computer => computer().to_owned(),
            Scope::Checkout(path) => format!("Checkout: {}", name(path)),
            Scope::Tab => match self.front() {
                Some(path) => format!("Tab: {}", name(path)),
                None => "Tab: not in a checkout".to_owned(),
            },
        }
    }

    fn scope_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let open = cx.listener(|this, event: &ClickEvent, window, cx| {
            window.focus(&this.focus, cx);
            let page = cx.entity().downgrade();
            let to = |title: String, scope: Scope| {
                let (page, is_it) = (page.clone(), scope == this.scope);
                let does = move |_: &mut Window, cx: &mut App| {
                    let _ = page.update(cx, |it, cx| it.set_scope(scope.clone(), cx));
                };
                Entry::from(MenuItem::new(title, does).checked(is_it))
            };
            let mut entries = vec![to(computer().to_owned(), Scope::Computer)];
            let pinned = match &this.scope {
                Scope::Checkout(path) => Some(path),
                _ => this.front(),
            };
            if let Some(path) = pinned {
                let known = this.known.iter().find(|it| it.path == *path);
                let name = known.map_or_else(|| text::name(path), |it| it.name());
                entries.push(to(format!("Checkout: {name}"), Scope::Checkout(path.clone())));
            }
            entries.push(to("The Tab in Front".to_owned(), Scope::Tab));
            let at = event.position();
            this.with_window(window, cx, move |it, window, cx| {
                it.open_menu(entries, at, window, cx);
            });
        });
        let help = "Every checkout, the selected tab’s checkout, or the tab — [ narrower, ] wider";
        let title: SharedString = self.scope_title().into();
        div()
            .flex_shrink(1.0)
            .min_w(px(60.0))
            .max_w(px(240.0))
            .overflow_hidden()
            .child(parts::choice("scope", title, help, &self.theme).on_click(open))
    }

    fn grouping_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let words = self.grouping_shown().title();
        let open = cx.listener(|this, event: &ClickEvent, window, cx| {
            window.focus(&this.focus, cx);
            let page = cx.entity().downgrade();
            let is_one = this.scope != Scope::Computer;
            let entry = |grouping: Grouping| {
                let page = page.clone();
                let does = move |_: &mut Window, cx: &mut App| {
                    let _ = page.update(cx, |it, cx| it.set_grouping(grouping, cx));
                };
                let item = MenuItem::new(grouping.title(), does).enabled(!is_one);
                item.checked(grouping == this.grouping_shown()).into()
            };
            let entries: Vec<Entry> = Grouping::ALL.into_iter().map(entry).collect();
            let at = event.position();
            this.with_window(window, cx, move |it, window, cx| {
                it.open_menu(entries, at, window, cx);
            });
        });
        let help = "Group by repository, class or tab group — G steps to the next";
        parts::choice("grouping", words, help, &self.theme).on_click(open)
    }

    /// The disk is almost full, and what could go.
    pub(crate) fn banner(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let theme = &self.theme;
        let (volume, level) = self.reads.guard.low().filter(|_| self.is_shown)?;
        let low = if level == Level::Critical { "Critically low disk" } else { "Low disk" };
        let available = text::size(volume.space.available);
        let line = text::size((self.wished.low * 1e9) as u64);
        let list = self.reads.meter.list();
        let go = list
            .suggestions()
            .into_iter()
            .filter_map(|it| Some(format!("{} {}", it.cache.name, it.could_go_text()?)));
        let go = go.collect::<Vec<_>>().join(", ");
        let rest = if go.is_empty() {
            "Checkouts and Folders show what takes space.".to_owned()
        } else {
            format!("Could go: {go} — each asked first.")
        };
        let words = format!("{low}: {available} available, under {line}. {rest}");
        let show = (self.section != Section::Tools).then(|| {
            let help = "The caches and what cleans them  2";
            parts::words("show tools", "Show Tools", help, theme).on_click(cx.listener(
                |this, _: &ClickEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.does(Does::Show(Section::Tools), window, cx);
                },
            ))
        });
        Some(
            div()
                .id("low")
                .role(Role::Status)
                .aria_label(words.clone())
                .flex_none()
                .min_h(px(32.0))
                .px(px(20.0))
                .py(px(5.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .bg(theme.orange_text.opacity(0.12))
                .text_size(px(11.0))
                .child(icon(Icon::DISK, px(13.0), theme.orange_text))
                .child(div().flex_1().min_w_0().child(words))
                .children(show),
        )
    }

    pub(crate) fn empty(&self) -> AnyElement {
        let filter = self.part().filter.trim();
        let words = if !self.wished.is_on {
            "Disk is off: Settings ▸ Disk.".to_owned()
        } else if self.made().is_none() {
            "Reading…".to_owned()
        } else if !filter.is_empty() {
            format!("Nothing matches “{filter}”.")
        } else {
            match self.section {
                Section::Checkouts if self.scope == Scope::Tab => {
                    format!("This tab isn’t in a checkout: ] goes back to {}.", whole_computer())
                }
                Section::Checkouts if self.scope != Scope::Computer => {
                    format!("This checkout is gone: ] goes back to {}.", whole_computer())
                }
                Section::Checkouts if self.tabs.is_waiting => "Reading…".to_owned(),
                Section::Checkouts => "No checkouts are open — Disk lists the checkouts of your \
                                       tabs and their worktrees."
                    .to_owned(),
                Section::Folders => self.no_folders(),
                Section::Volume => String::new(),
                Section::Agents if self.reads.agents.is_measuring() => "Reading…".to_owned(),
                Section::Agents => agents::NONE.to_owned(),
                Section::Grew => match self.grown() {
                    Some(it) => format!("{}.", it.summary),
                    None => grew::NONE.to_owned(),
                },
                Section::Tools if self.reads.meter.is_measuring() => "Reading…".to_owned(),
                Section::Tools => {
                    format!("No cache Overterm knows is on this {}.", computer_word())
                }
            }
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .text_color(self.theme.text3)
            .child(div().max_w(px(480.0)).text_center().child(words))
            .into_any_element()
    }

    /// What there is to say of the list now; none, and it has the room.
    pub(crate) fn status(&self) -> Option<impl IntoElement + use<>> {
        let theme = &self.theme;
        let mut said: Vec<AnyElement> = Vec::new();
        let sentence = |id: &'static str, words: String| {
            let it = div().id(id).role(Role::Status).aria_label(words.clone());
            it.min_w_0().flex_shrink(1.0).child(words)
        };
        if let Some(why) = self.says() {
            said.push(sentence("said", why.clone()).text_color(theme.text).into_any_element());
        }
        if let Some(ticked) = self.about_ticked() {
            said.push(sentence("ticked", ticked).text_color(theme.text2).into_any_element());
        }
        if let Some(about) = self.about_reading() {
            said.push(sentence("read", about).text_color(theme.text3).into_any_element());
        }
        (!said.is_empty()).then(|| {
            div()
                .id("status")
                .min_h(px(26.0))
                .px(px(12.0))
                .py(px(4.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .overflow_hidden()
                .text_size(px(11.0))
                .children(said)
        })
    }

    /// How old what is shown is.
    fn about_reading(&self) -> Option<String> {
        let made = self.made()?;
        let now = Timestamp::now();
        if self.section == Section::Folders {
            let seen = self.reads.census.progress(&self.open.as_ref()?.root);
            let Some(seen) = seen else { return self.about_folder() };
            let files = text::count(seen.files, "file", "files");
            return Some(format!("Reading: {files}, {} so far", text::size(seen.size)));
        }
        if self.section == Section::Agents {
            if self.reads.agents.is_measuring() {
                return Some("Measuring…".to_owned());
            }
            return Some(format!("Measured {}.", kept::age(self.reads.agents.measured()?, now)));
        }
        if self.section == Section::Grew {
            let is_going = self.reads.meter.is_measuring()
                || self.reads.agents.is_measuring()
                || self.reads.census.is_running();
            return Some(match is_going {
                true => "Reading: what isn’t read yet has no line.".to_owned(),
                false => crate::grown::summary_help(),
            });
        }
        if self.section == Section::Volume {
            return None;
        }
        if self.section == Section::Tools {
            if self.reads.meter.is_measuring() {
                return Some("Measuring…".to_owned());
            }
            let at = self.reads.meter.measured()?;
            let docker = "Docker’s own isn’t listed: Overterm has no Docker page here yet.";
            return Some(format!("Measured {}. {docker}", kept::age(at, now)));
        }
        let rows = || {
            made.rows.iter().filter_map(|it| match it {
                Row::Checkout(row) if row.checkout.is_some() => Some(&**row),
                _ => None,
            })
        };
        let reading = rows().filter(|it| it.is_reading).count();
        let day =
            |at: Timestamp| at.to_zoned_datetime(TimeZone::system()).strftime("%-d %b").to_string();
        let note = kept::note(rows().filter_map(|it| it.figures.as_ref()), day);
        let reading = (reading > 0).then(|| {
            let of = text::count(reading as u64, "checkout", "checkouts");
            let seen =
                rows().find_map(|it| self.reads.census.progress(&it.checkout.as_ref()?.path));
            match seen {
                Some(seen) => format!(
                    "Reading {of}: {}, {} so far",
                    text::count(seen.files, "file", "files"),
                    text::size(seen.size)
                ),
                None => format!("Reading {of}"),
            }
        });
        let oldest = || {
            let of = |it: &&overterm_disk::checkouts::Row| {
                it.figures.as_ref().is_some_and(|it| it.kept.is_none())
            };
            let paths = rows().filter(of).filter_map(|it| it.checkout.as_ref());
            let at = paths.filter_map(|it| Some(made.counts.get(&it.path)?.at())).min()?;
            Some(format!("Read {} or later", kept::age(at, now)))
        };
        let all: Vec<String> = [note, reading].into_iter().flatten().collect();
        if all.is_empty() { oldest() } else { Some(all.join(" · ")) }
    }
}
