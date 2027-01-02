//! The kind that is shown, as rows: what each cell says, and what can be done to a row.

use std::time::Duration;

use gpui::{App, Context, FocusHandle, FontWeight, Pixels, Point, Window, div, prelude::*, px};
use overterm_chart_view::cells;
use overterm_kube::change::{Act, Wish};
use overterm_kube_detail::follow::has_rollout;
use overterm_kube_detail::object::Place;
use overterm_kube_detail::tab::Tab;
use overterm_kube_gitops::section::Of;
use overterm_kube_rows::export::Format;
use overterm_kube_rows::health::Tone;
use overterm_kube_rows::label;
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::shown::{ColumnId, Layout, Shown, Used};
use overterm_kube_rows::view as rows;
use overterm_resource_list::{Cell, Column, Kept, Listing, Lists, Look, Sort};
use overterm_window::{ChromeTheme, Entry, MenuItem, Row, RowKind, color, status};

use crate::changing::ONE;
use crate::clusters::wall;
use crate::detail::From;
use crate::follows;
use crate::glance::strip_said;
use crate::keys;
use crate::leading::{Here, has_containers};
use crate::page::Page;
use crate::switcher::on_page;

/// A node's strip of the last quarter of an hour.
const CELLS: (f32, f32) = (75.0, 14.0);
const STRIP: &str = " — each bar is 15 s of the last 15 min, of what its pods may take, sampled \
    while it shows";

/// How wide a column is that nobody made wider or narrower.
fn width(column: &Shown, has_strips: bool) -> f32 {
    match column.id {
        ColumnId::Used(Used::Volume) => return 180.0,
        ColumnId::Used(_) if has_strips => return 190.0,
        _ => {}
    }
    match &*column.title.to_lowercase() {
        "namespace" => 140.0,
        "status" | "reason" | "type" => 150.0,
        "restarts" => 120.0,
        "message" | "images" | "selector" | "hosts" | "ports" => 260.0,
        "node" | "ip" | "cluster-ip" | "external-ip" => 160.0,
        _ if column.numeric => 80.0,
        _ => 130.0,
    }
}

/// The list's columns: the name first, which stays while the others go sideways.
/// `has_strips`: what is used has a strip of cells beside it.
pub fn columns(shown: &[Shown], name: ColumnId, has_strips: bool) -> Vec<Column<ColumnId>> {
    let named = shown.iter().filter(|it| it.id == name);
    let others = shown.iter().filter(|it| it.id != name);
    let made = named.chain(others).map(|it| {
        let is_name = it.id == name;
        let wide = if is_name { 320.0 } else { width(it, has_strips) };
        let made = Column::new(it.id, it.title.clone(), wide);
        let made = if it.help.is_empty() { made } else { made.help(it.help.clone()) };
        let made = if is_name { made.least(160.0) } else { made };
        if it.numeric { made.number() } else { made }
    });
    made.collect()
}

pub fn sort(sort: rows::Sort) -> Sort<ColumnId> {
    Sort { column: sort.column, is_descending: sort.descending }
}

/// What the person made of the columns, as the list has it.
pub fn kept(layout: &Layout) -> Kept<ColumnId> {
    let widths = layout.widths.iter();
    let hidden = layout.hidden.iter().filter_map(|id| Some((id.parse().ok()?, false)));
    Kept {
        widths: widths.filter_map(|(id, wide)| Some((id.parse().ok()?, *wide as f32))).collect(),
        shown: hidden.collect(),
    }
}

/// And as it is remembered.
pub fn remembered(kept: &Kept<ColumnId>, layout: &Layout) -> Layout {
    let hidden = kept.shown.iter().filter(|(_, is_shown)| !is_shown);
    Layout {
        widths: kept.widths.iter().map(|(id, wide)| (id.to_string(), f64::from(*wide))).collect(),
        hidden: hidden.map(|(id, _)| id.to_string()).collect(),
        ..layout.clone()
    }
}

/// Only what is wrong or waits has a colour in its words; the rest has a dot.
fn tones(tone: Tone, theme: &ChromeTheme) -> (gpui::Hsla, gpui::Hsla) {
    match tone {
        Tone::Good => (color(status::DONE), theme.text2),
        Tone::Failed => (color(status::FAILED), color(status::FAILED)),
        Tone::Waiting => (color(status::WAITING), theme.orange_text),
        Tone::Done => (theme.text3, theme.text2),
    }
}

impl Lists for Page {
    type Name = RowId;
    type Column = ColumnId;

    fn listing(&self) -> &Listing<RowId, ColumnId> {
        &self.listing
    }

    fn listing_mut(&mut self) -> &mut Listing<RowId, ColumnId> {
        &mut self.listing
    }

    fn theme(&self) -> &ChromeTheme {
        &self.theme
    }

    fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn count(&self) -> usize {
        self.view.len()
    }

    fn name(&self, at: usize) -> Option<RowId> {
        self.row(at, |row, _| row.id().to_owned())
    }

    fn place(&self, name: &RowId) -> Option<usize> {
        let rows = |follow: &mut overterm_kube_rows::follow::Follow| {
            self.view.place_of(follow.list().rows()?, name.as_ref())
        };
        self.follow()?.read(rows)
    }

    fn look(&self, at: usize, _: &Context<Self>) -> Look {
        let kind = self.offered().map_or("", |it| &it.served.name);
        let spoken = self.row(at, |row, now| label::said(row, kind, now)).unwrap_or_default();
        Look { spoken: spoken.into(), ..Look::default() }
    }

    fn cell(&self, at: usize, column: &ColumnId, cx: &Context<Self>) -> Cell {
        let theme = &self.theme;
        if let ColumnId::Used(used) = *column {
            let Some(id) = self.name(at) else { return Cell::words("") };
            let said = self.said_of(id.as_ref(), used, cx);
            let ink = match said.of {
                Some(of) if used.is_of_limits() && of >= 100.0 => color(status::FAILED),
                Some(of) if used.is_of_limits() && of >= 80.0 => theme.orange_text,
                Some(_) => theme.text2,
                None => theme.text3,
            };
            if said.of.is_some()
                && let Some(strip) = self.strip_of(id.as_ref(), used, cx)
            {
                let what = if used == Used::Cpu { "CPU" } else { "Memory" };
                let help = format!("{}{STRIP}", strip_said(id.as_ref().name, what, &strip));
                let bars = cells(strip.cells.into(), Some(1.0), theme);
                let words = div().min_w_0().truncate().text_color(ink).child(said.words);
                let drawn = div().flex().min_w_0().items_center().justify_end().gap(px(6.0));
                let bars = div().flex_none().child(bars.w(px(CELLS.0)).h(px(CELLS.1)));
                return Cell::drawn(drawn.child(bars).child(words)).help(help);
            }
            let cell = Cell::words(said.words).color(ink);
            return match said.why {
                Some(why) => cell.help(why),
                None => cell,
            };
        }
        let said = self.row(at, |row, now| {
            let columns = row.list().columns();
            let is_status = *column == ColumnId::Status || Some(*column) == columns.of_status();
            let is_name = *column == columns.of_name();
            let tone = row.tone().filter(|_| is_status);
            (row.text(*column, now).into_owned(), tone, is_name)
        });
        // Gone since the last look: the next one closes the gap.
        let Some((words, tone, is_name)) = said else { return Cell::words("") };
        if let Some(tone) = tone {
            let (dot, ink) = tones(tone, theme);
            let weight = if tone == Tone::Failed { FontWeight::MEDIUM } else { FontWeight::NORMAL };
            let drawn = div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(6.0))
                .child(div().flex_none().size(px(7.0)).rounded_full().bg(dot))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(weight)
                        .text_color(ink)
                        .child(words.clone()),
                );
            return Cell::drawn(drawn).help(words);
        }
        let ink = if is_name { theme.text } else { theme.text2 };
        // A long one is cut where its column ends.
        let help = (words.chars().count() > 16).then(|| words.clone());
        let cell = Cell::words(words).color(ink);
        match help {
            Some(help) => cell.help(help),
            None => cell,
        }
    }

    fn sorted(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let sort = self.listing.sort;
        let sort = sort.map(|it| rows::Sort { column: it.column, descending: it.is_descending });
        self.sort_by(sort, cx);
    }

    /// The detail follows one plain press, in the tab that shows.
    fn pressed(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(place) = self.name(at).and_then(|id| self.place_of_row(&id)) {
            self.open_place(place, From::List, cx);
        }
    }

    /// A pod's log is what it is opened for, and of the others there may be many.
    fn opened(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.name(at).and_then(|id| self.place_of_row(&id)) else { return };
        if place.is_pod() {
            self.tab = Tab::Logs;
        } else if self.tab == Tab::Logs {
            self.tab = Tab::Overview;
        }
        self.open_place(place, From::List, cx);
    }

    fn chose(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.follow_quick(cx);
    }

    fn peeked(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.open_quick(at, Duration::ZERO, cx);
    }

    fn arranged(&mut self, cx: &mut Context<Self>) {
        let layout = remembered(self.listing.columns.kept(), &self.layout);
        self.set_layout(layout, cx);
    }

    fn menu(&self, chosen: &[RowId], cx: &Context<Self>) -> Vec<Entry> {
        let this = cx.weak_entity();
        let copies = |label: &'static str, text: Option<String>, says: &'static str| {
            let (this, is_there) = (this.clone(), text.is_some());
            let item = MenuItem::new(label, move |_, cx| {
                let Some(text) = text.clone() else { return };
                let _ = this.update(cx, |it, cx| {
                    it.copy(text, cx);
                    it.say(says, cx);
                });
            });
            item.enabled(is_there)
        };
        let lines = |each: &dyn Fn(&RowId) -> String| {
            Some(chosen.iter().map(each).collect::<Vec<_>>().join("\n"))
        };
        let names = if chosen.len() == 1 { "Copy Name" } else { "Copy Names" };
        let mut entries: Vec<Entry> = vec![
            copies(names, lines(&|id| id.as_ref().name.to_owned()), "Copied.").into(),
            copies("Copy Namespace/Name", lines(&|id| id.as_ref().to_string()), "Copied.").into(),
            Entry::Line,
            copies("Copy as kubectl", self.as_kubectl(), "Copied as kubectl.")
                .key(Some("k".into()))
                .into(),
            copies("Copy List as kubectl", self.list_as_kubectl(), "Copied as kubectl.").into(),
        ];
        let rows = [("Copy Rows as TSV", Format::Tabs), ("Copy Rows as CSV", Format::Commas)];
        for (label, format) in rows {
            let (this, chosen) = (this.clone(), chosen.to_vec());
            let item = MenuItem::new(label, move |_, cx| {
                let _ = this.update(cx, |it, cx| {
                    let Some(text) = it.rows_as(format, &chosen, cx) else { return };
                    it.copy(text, cx);
                    it.say("Copied, with the titles of the columns.", cx);
                });
            });
            entries.push(item.into());
        }
        entries.push(Entry::Line);
        let page = this.clone();
        if chosen.len() == 1 {
            let compare = MenuItem::new("Compare with…", move |window, cx| {
                let _ = this.update(cx, |it, cx| {
                    it.press("C", window, cx);
                });
            });
            entries.push(compare.key(Some("C".into())).into());
            if let Some(place) = self.place_of_row(&chosen[0]) {
                let page = page.clone();
                let keeps = MenuItem::new("Snapshot into Today's Note…", move |_, cx| {
                    let place = place.clone();
                    let _ = page.update(cx, |it, cx| it.ask_for_snapshot(place, cx));
                });
                entries.push(keeps.into());
            }
            if let Some(place) = self.place_of_row(&chosen[0]).filter(|it| has_rollout(&it.kind)) {
                let (page, title) = (page.clone(), follows::title(self.is_followed(&place, cx)));
                let follow = MenuItem::new(title, move |_, cx| {
                    let _ = page.update(cx, |it, cx| it.toggle_follow(&place, cx));
                });
                entries.push(follow.into());
            }
            if let Some(place) = self.place_of_row(&chosen[0]) {
                entries.extend(self.snippet_entries(&place, cx));
            }
            entries.push(Entry::Line);
        }
        // What isn't there yet is there to be read, and why.
        let places: Vec<_> = chosen.iter().filter_map(|it| self.place_of_row(it)).collect();
        for what in Here::ALL.into_iter().filter(|_| places.first().is_some_and(has_containers)) {
            let (page, targets) = (page.clone(), places.clone());
            let why = self.why_not_here(&places, cx);
            let item = MenuItem::new(what.title(), move |window, cx| {
                let _ = page.update(cx, |it, cx| it.here(what, &targets, window, cx));
            });
            entries.push(item.enabled(why.is_none()).detail(why.map(Into::into)).into());
        }
        if places.first().is_some_and(has_containers) {
            entries.push(Entry::Line);
        }
        entries.extend(self.verbs_of(&self.kind, &places, cx));
        entries
    }

    fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = self.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
    }
}

impl Page {
    /// What may be done to these of one kind, each greyed with why where it isn't.
    pub fn verbs_of(&self, kind: &str, places: &[Place], cx: &Context<Self>) -> Vec<Entry> {
        let page = cx.weak_entity();
        let verb = |(label, sign): (&'static str, &'static str)| {
            let why = self.why_not_by(sign, places, cx);
            let label = match keys::act(sign, places.first().map(|it| &it.kind)) {
                Some(Act::Delete) if places.len() > 1 => format!("Delete {}…", places.len()),
                Some(Act::Restart) if places.len() > 1 => format!("Restart {}…", places.len()),
                _ => label.to_owned(),
            };
            let (page, targets) = (page.clone(), places.to_vec());
            // To these rows, whatever is open beside them.
            let item = MenuItem::new(label, move |window, cx| {
                let _ = page.update(cx, |it, cx| it.does_to(sign, targets.clone(), window, cx));
            });
            // The key is the open object's, if there is one.
            let is_it = keys::is_the_pages(sign) || self.target(cx).is_ok_and(|it| it == places);
            let item = item
                .enabled(why.is_none())
                .key(keys::is_a_key(sign).then(|| sign.into()))
                .key_if(is_it);
            <Entry as std::convert::From<_>>::from(item.detail(why.map(Into::into)))
        };
        keys::verbs(kind).map(verb).collect()
    }

    /// The same of a row of the GitOps section.
    pub fn verbs_of_gitops(&self, of: &Of, cx: &Context<Self>) -> Vec<Entry> {
        let Some(place) = self.place_of_gitops(of) else { return Vec::new() };
        let verbs = self.verbs_of(&place.kind.to_string(), &[place], cx);
        [Entry::Line].into_iter().chain(verbs).collect()
    }

    /// What may be done to what is open or selected, for the list of everything.
    pub fn verbs_at_hand(&self, cx: &App) -> Vec<Row> {
        let places = if self.is_shown { self.target(cx).unwrap_or_default() } else { Vec::new() };
        let Some(first) = places.first() else { return Vec::new() };
        let detail = match &places[..] {
            [one] => format!("{} {}", one.title, one.name),
            all => format!("{} {}", all.len(), first.kind.resource),
        };
        let kind = first.kind.to_string();
        let verbs = keys::verbs(&kind);
        let verbs = verbs.filter(|it| self.why_not_by(it.1, &places, cx).is_none());
        let row = |(label, sign): (&'static str, &'static str)| {
            let places = places.clone();
            let does = move |window: &mut Window, cx: &mut App| {
                let places = places.clone();
                on_page(window, cx, move |page, window, cx| page.does_to(sign, places, window, cx));
            };
            let id = format!("kubernetes.verb.{label}");
            Row::new(RowKind::Command, id, label, does).detail(detail.clone())
        };
        verbs.map(row).collect()
    }

    /// Why a key isn't for those objects, as far as it is known without asking.
    pub fn why_not_by(&self, sign: &str, places: &[Place], cx: &App) -> Option<String> {
        if keys::tabbed(sign, places.first().map(|it| &it.kind)).is_some() {
            return self.why_not_run(places);
        }
        if let Some(act) = keys::act(sign, places.first().map(|it| &it.kind)) {
            return self.why_not(act, places, cx);
        }
        if let Some(inside) = keys::inside(sign) {
            return self.why_not_inside(inside, places, cx);
        }
        if sign == "d" {
            return self.why_no_database(places, cx);
        }
        match keys::forward(sign) {
            Some(_) => self.why_not_forward(places, cx),
            None => (places.len() != 1).then(|| ONE.into()),
        }
    }

    /// What a key does, to those objects whatever is open or selected.
    pub fn does_to(
        &mut self,
        sign: &'static str,
        places: Vec<Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(what) = keys::tabbed(sign, places.first().map(|it| &it.kind)) {
            return self.runs_of(what, places, window, cx);
        }
        if let Some(act) = keys::act(sign, places.first().map(|it| &it.kind)) {
            return match act {
                Act::Steer(steer) => self.wants_of(Wish::Steer(steer), places, window, cx),
                Act::Restart => self.wants_of(Wish::Restart, places, window, cx),
                Act::Scale => self.open_scale_of(places, window, cx),
                Act::Resize => self.open_resize_of(places, Vec::new(), window, cx),
                Act::Pause => self.wants_of(Wish::Pause, places, window, cx),
                Act::Cordon => self.wants_of(Wish::Cordon, places, window, cx),
                Act::Trigger => self.wants_of(Wish::Trigger, places, window, cx),
                Act::Delete => self.wants_of(Wish::Delete, places, window, cx),
                Act::Apply => self.edit_these(places, cx),
                Act::Create => {}
            };
        }
        if let Some(inside) = keys::inside(sign) {
            return self.enter_these(inside, places, window, cx);
        }
        if sign == "d" {
            return self.connects(places, window, cx);
        }
        if let ("o", [one]) = (sign, &places[..]) {
            return self.open_ingress(one.clone(), window, cx);
        }
        if let ("h", [one]) = (sign, &places[..]) {
            // The menu's row, whatever else is open.
            if self.opened_detail().is_none_or(|it| it.place != *one) {
                self.open_place(one.clone(), From::List, cx);
            }
            return self.show_tab(Tab::History, cx);
        }
        match keys::forward(sign) {
            Some(is_quick) => self.forward_these(places, is_quick, window, cx),
            None => drop(self.press(sign, window, cx)),
        }
    }

    /// The row at a place, read while its list is locked: for a moment.
    pub fn row<R>(
        &self,
        at: usize,
        read: impl FnOnce(overterm_kube_rows::rows::Listed, i64) -> R,
    ) -> Option<R> {
        let view = &self.view;
        self.follow()?.read(|follow| {
            let row = view.row(follow.list().rows()?, at)?;
            Some(read(row, wall()))
        })
    }
}
