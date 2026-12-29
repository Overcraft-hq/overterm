//! Ask an Agent about the process that is chosen, or about the list. The words are the
//! core's, masked there; whom they go to is said in the window's own sheet, and nothing is
//! typed from here.

use std::path::PathBuf;

use gpui::{Context, Window};
use overterm_activity::brief::{self, Shown, Told};
use overterm_activity::detail::Detail;
use overterm_activity::list::Item;
use overterm_activity::page::Section;
use overterm_activity::ports::PortKind;
use overterm_activity::text::ForAgents;
use overterm_agents::brief::{Brief, Part};
use overterm_info::Mask;

use crate::page::ActivityPage;

impl ActivityPage {
    /// The one that is asked about, if it is one alone and there.
    fn is_about_process(&self) -> bool {
        let process = self.closer.as_ref().and_then(|it| it.process.as_ref());
        process.is_some_and(|it| !it.row.is_ended)
    }

    pub(crate) fn asks_title(&self) -> &'static str {
        match self.is_about_process() {
            true => "Ask an Agent About This Process…",
            false => "Ask an Agent About This List…",
        }
    }

    pub(crate) fn ask_an_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let process = self.closer.as_ref().and_then(|it| it.process.as_ref());
        let brief = match process {
            Some(detail) if !detail.row.is_ended => Some(self.about_process(detail)),
            Some(_) => return self.refuse("It has ended.", cx),
            None => self.about_list(),
        };
        let Some(brief) = brief else { return self.refuse("Nothing is listed", cx) };
        self.with_window(window, cx, move |it, window, cx| it.ask_agent(brief, window, cx));
    }

    fn for_agents(&self) -> ForAgents<'_> {
        ForAgents { masker: &Mask, home: &self.reads.home }
    }

    /// The checkout whose agents may be told everything of it.
    fn whose_agents(&self, detail: &Detail) -> Option<PathBuf> {
        let context = &self.census()?.context;
        if let Some(tab) = detail.row.tab {
            return context.tabs.iter().find(|it| it.id == tab)?.checkout.clone().map(Into::into);
        }
        context.checkout_of(detail.folder().ok()?).map(Into::into)
    }

    pub(crate) fn about_process(&self, detail: &Detail) -> Brief {
        let told = brief::Brief::of(detail, self.for_agents());
        let folder = self.whose_agents(detail);
        let (inside, outside) = (told.inside, told.outside);
        // In no checkout every agent is one of elsewhere.
        let of = if folder.is_some() { inside } else { outside.clone() };
        let elsewhere = folder.is_some().then(|| {
            let parts = outside.parts.into_iter().map(|it| it.text);
            std::iter::once(outside.text).chain(parts).collect::<Vec<_>>().join("\n\n")
        });
        Brief { folder, elsewhere, ..made(told.subject, told.question, of) }
    }

    /// Of what is chosen, where that is more than one, else of all that is listed; `None`
    /// where that is nothing.
    pub(crate) fn about_list(&self) -> Option<Brief> {
        let (made_of, census) = (self.made()?, self.census()?);
        let page = &made_of.page;
        let chosen = self.chosen();
        let is_selection = chosen.len() > 1;
        // A filter leaves those in the tree that a match runs under.
        let dimmed = |id| {
            page.items.iter().any(|it| match it {
                Item::Process(line) => line.is_dimmed && line.row.id() == id,
                _ => false,
            })
        };
        let is_left = self.section == Section::LeftBehind;
        let rows = page.rows.iter().filter(|it| {
            let is_asked = if is_selection { chosen.contains(&it.id()) } else { !dimmed(it.id()) };
            is_asked && !it.is_ended && (!is_left || it.is_left_behind())
        });
        let rows: Vec<_> = rows.cloned().collect();
        let is_ports = self.section == Section::Listening;
        let has = |id| rows.iter().any(|it| it.id() == id);
        let ports = if is_ports { &page.ports } else { &page.listeners };
        let ports = ports.iter().filter(|it| {
            let is_asked = match is_ports {
                true => !is_selection || it.holder.is_some_and(|it| chosen.contains(&it)),
                false => it.holder.is_some_and(has),
            };
            it.kind == PortKind::Listener && is_asked
        });
        let ports: Vec<_> = ports.cloned().collect();
        if if is_ports { ports.is_empty() } else { rows.is_empty() } {
            return None;
        }
        let shown = Shown {
            section: self.section,
            filter: &self.part().filter,
            is_selection,
            rows: &rows,
            ports: &ports,
            left_behind: if is_left { 0 } else { page.summary.left_behind },
            now: census.snapshot.now.wall,
            calendar: &census.calendar,
        };
        let told = shown.brief(self.for_agents());
        Some(made(told.subject, told.question, told.inside))
    }
}

fn made(subject: String, question: String, told: Told) -> Brief {
    let parts = told.parts.into_iter().map(|it| Part::new(it.title, it.text)).collect();
    Brief { subject, question, text: told.text, parts, is_made: true, ..Brief::default() }
}
