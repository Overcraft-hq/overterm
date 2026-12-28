//! The filters with a name, beside the filter's box: Overterm's own and the
//! person's, which are in one file for the app.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{App, ClickEvent, Context, Task, Window, prelude::*, px};
use jiff::ZonedDateTime;
use overterm_activity::page::Section;
use overterm_activity::saved::{Saved, SavedFilters};
use overterm_platform::{Folder, Platform};
use overterm_window::{Entry, Icon, MenuItem, button};

use crate::page::ActivityPage;
use crate::typed::{Asked, Taken, Typed};

/// In a folder of its own beside the one that the app people have now writes.
const FILE: &str = "activity-filters.json";

/// How many changes were made to it, and the file once it was read.
type Filed = Mutex<(u64, Option<SavedFilters>)>;

/// It notifies whoever observes it of another list.
pub(crate) struct Filters {
    path: PathBuf,
    file: Arc<Filed>,
    /// As the file was after so many changes. Until it is read, Overterm's own.
    all: (u64, Vec<Saved>),
}

impl Filters {
    pub fn open(platform: &Platform, cx: &mut Context<Self>) -> Self {
        Self::over(platform.folders().path(Folder::Support).join(FILE), cx)
    }

    pub fn over(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let this = Self { path, file: Arc::default(), all: (0, Saved::built_in().into()) };
        this.does(|_, _| (), cx).detach();
        this
    }

    pub fn all(&self) -> &[Saved] {
        &self.all.1
    }

    /// Does this to the file, away from the interface.
    fn does<R: Send + 'static>(
        &self,
        does: impl FnOnce(&mut SavedFilters, &ZonedDateTime) -> R + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<R> {
        let (file, path) = (self.file.clone(), self.path.clone());
        let done = cx.background_executor().spawn(async move {
            let now = ZonedDateTime::now();
            let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
            let (count, filters) = &mut *file;
            let filters = filters.get_or_insert_with(|| SavedFilters::open(path, &now));
            let done = does(filters, &now);
            *count += 1;
            (done, (*count, filters.all()))
        });
        cx.spawn(async move |this, cx| {
            let (done, all) = done.await;
            let _ = this.update(cx, |this, cx| {
                // The later one may have been heard first.
                if all.0 > this.all.0 {
                    this.all = all;
                    cx.notify();
                }
            });
            done
        })
    }

    /// Under a name that is there already it takes that one's place.
    pub fn save(
        &self,
        name: String,
        section: Section,
        filter: String,
        cx: &mut Context<Self>,
    ) -> Task<Taken> {
        if name.trim().is_empty() {
            return Task::ready(Err("It needs a name.".to_owned()));
        }
        let saves = move |file: &mut SavedFilters, now: &ZonedDateTime| match file
            .save(&name, section, &filter, now)
        {
            Ok(Some(_)) => Ok(()),
            Ok(None) => {
                let name = name.trim();
                Err(format!("“{name}” is one of Overterm’s own: give it another name."))
            }
            Err(error) => Err(format!("It couldn’t be saved: {error}")),
        };
        self.does(saves, cx)
    }

    fn remove(&self, id: String, cx: &mut Context<Self>) -> Task<Taken> {
        let removes = move |file: &mut SavedFilters, _: &ZonedDateTime| {
            file.remove(&id).map_err(|error| format!("It couldn’t be removed: {error}"))
        };
        self.does(removes, cx)
    }
}

impl ActivityPage {
    pub(crate) fn filters_button(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let open = cx.listener(|this, event: &ClickEvent, window, cx| {
            window.focus(&this.focus, cx);
            let (entries, at) = (this.filters_menu(cx), event.position());
            this.with_window(window, cx, move |it, window, cx| {
                it.open_menu(entries, at, window, cx);
            });
        });
        let help = "Saved filters, Overterm’s and yours";
        button("saved filters", Icon::BOOKMARK, px(24.0), help, &self.theme)
            .debug_selector(|| "saved filters".into())
            .on_click(open)
    }

    pub(crate) fn filters_menu(&self, cx: &Context<Self>) -> Vec<Entry> {
        let page = cx.entity().downgrade();
        let filter = self.part().filter.trim().to_owned();
        let (naming, none) = (page.clone(), filter.is_empty());
        let save =
            MenuItem::new("Save This Filter…", move |window: &mut Window, cx: &mut App| {
                let _ = naming.update(cx, |it, cx| it.name_filter(window, cx));
            });
        let save = save.refused(none.then(|| "The list isn’t filtered now".into()));
        let mut entries = vec![save.into(), Entry::Line];
        let filters = self.reads.filters.read(cx);
        entries.extend(filters.all().iter().map(|saved| {
            let (page, it) = (page.clone(), saved.clone());
            let title = format!("{} — {}", saved.name, saved.said());
            let is_shown = saved.section == self.section && saved.filter == filter;
            let shows = move |_: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |page, cx| {
                    page.go(it.section, cx);
                    page.set_filter(&it.filter, cx);
                });
            };
            MenuItem::new(title, shows).checked(is_shown).into()
        }));
        let own = filters.all().iter().filter(|it| !it.is_built_in());
        let own = own.map(|saved| {
            let (page, id) = (page.clone(), saved.id.clone());
            let removes = move |_: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |page, cx| page.remove_filter(id.clone(), cx));
            };
            Entry::from(MenuItem::new(saved.name.clone(), removes))
        });
        let own: Vec<_> = own.collect();
        if !own.is_empty() {
            entries.extend([Entry::Line, MenuItem::open("Remove", own).into()]);
        }
        entries
    }

    fn name_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (section, filter) = (self.section, self.part().filter.trim().to_owned());
        let about = format!(
            "“{filter}” in {}, kept by that name: the bookmark beside the filter has it from then \
             on.",
            section.title()
        );
        let asked = Asked {
            title: "Save This Filter",
            about: about.into(),
            hint: "Name",
            text: filter.clone(),
            does: "Save",
        };
        let (filters, theme) = (self.reads.filters.clone(), self.theme);
        self.with_window(window, cx, move |it, window, cx| {
            let takes = move |name: String, cx: &mut App| {
                filters.update(cx, |it, cx| it.save(name, section, filter.clone(), cx))
            };
            Typed::lay(asked, theme, takes, it, window, cx);
        });
    }

    pub(crate) fn remove_filter(&mut self, id: String, cx: &mut Context<Self>) {
        let removed = self.reads.filters.update(cx, |it, cx| it.remove(id, cx));
        cx.spawn(async move |this, cx| {
            if let Err(why) = removed.await {
                let _ = this.update(cx, |this, cx| this.refuse(why, cx));
            }
        })
        .detach();
    }
}
