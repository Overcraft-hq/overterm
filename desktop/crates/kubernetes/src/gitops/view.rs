//! The section drawn: what is said over the rows, the chips that pick some of them, and
//! the rows.

use std::cmp::Ordering;

use gpui::accesskit::Role as Spoken;
use gpui::{
    AnyElement, Context, Div, FocusHandle, FontWeight, Hsla, Pixels, Point, Render, SharedString,
    Stateful, Window, div, prelude::*, px,
};
use overterm_kube::change::NOT_COUNTED;
use overterm_kube_gitops::above::no_revision;
use overterm_kube_gitops::filter::Part;
use overterm_kube_gitops::groups::By;
use overterm_kube_gitops::hover;
use overterm_kube_gitops::ladder::State;
use overterm_kube_gitops::section::{Of, Row, chips};
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::time;
use overterm_resource_list::{Cell, Listing, Lists, Look, chosen_names, list};
use overterm_window::{ChromeTheme, Entry, Icon, MenuItem, button, color, icon, push, status, tip};
use serde::{Deserialize, Serialize};

use super::{Event, GitOps, Line, Name};
use crate::keys::NO_WRITES;

/// The columns, by names that somebody's file has: none is renamed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Column {
    Name,
    State,
    Kind,
    Into,
    Why,
    Revision,
    Source,
    Age,
}

const SINCE: &str = "Since the state began, read from the object";

pub fn columns() -> Vec<overterm_resource_list::Column<Column>> {
    use overterm_resource_list::Column as New;
    vec![
        New::new(Column::Name, "Name", 220.0).least(140.0),
        New::new(Column::State, "State", 104.0),
        New::new(Column::Kind, "Kind", 58.0),
        New::new(Column::Into, "Into", 90.0).help(
            "→ a destination field; a namespace it manages; ⇢ another cluster, said, never \
             followed",
        ),
        New::new(Column::Why, "Why", 320.0),
        New::new(Column::Revision, "Revision", 150.0).help(
            "Argo CD: live → target while OutOfSync; Flux: what is applied; a source: its \
             artifact",
        ),
        New::new(Column::Source, "Source", 220.0),
        New::new(Column::Age, "Age", 56.0).help(SINCE),
    ]
}

pub(super) fn order(column: Column, a: &Row, b: &Row) -> Ordering {
    match column {
        Column::Name => (a.of.name(), a.of.namespace()).cmp(&(b.of.name(), b.of.namespace())),
        Column::State => a.state.cmp(&b.state),
        Column::Kind => a.of.kind().cmp(b.of.kind()),
        Column::Into => a.into.cmp(&b.into),
        Column::Why => a.why.cmp(&b.why),
        Column::Revision => a.revision.cmp(&b.revision),
        Column::Source => a.source.cmp(&b.source),
        // As ages are read: what began last is the youngest.
        Column::Age => b.since.cmp(&a.since),
    }
}

/// Said beside the word, never alone.
pub fn sign(state: State) -> &'static str {
    match state {
        State::Failed | State::Blocked => "●",
        State::Stuck | State::Progressing => "◐",
        State::Drift => "◇",
        State::Paused => "‖",
        State::Ready => "✓",
        State::Unknown => "?",
    }
}

pub fn ink(state: State, theme: &ChromeTheme) -> Hsla {
    match state {
        State::Failed | State::Blocked => color(status::FAILED),
        State::Stuck | State::Drift | State::Progressing => theme.orange_text,
        State::Ready => theme.green_text,
        State::Paused => theme.text3,
        State::Unknown => theme.text2,
    }
}

/// `flux-system/shop`.
fn named(of: &Of) -> String {
    let space = of.namespace().map(|it| format!("{it}/")).unwrap_or_default();
    format!("{space}{}", of.name())
}

fn by_title(by: By) -> &'static str {
    match by {
        By::Tool => "Tool",
        By::Source => "Source",
        By::Owner => "Owner",
        By::Destination => "Destination",
        By::Installation => "Installation",
    }
}

impl GitOps {
    fn state(&self, state: State, word: &str) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .text_color(ink(state, &self.theme))
            .font_weight(FontWeight::MEDIUM)
            .child(div().text_size(px(10.0)).child(sign(state)))
            .child(div().truncate().child(word.to_owned()))
    }

    fn note(&self, words: impl Into<SharedString>) -> Div {
        div()
            .flex()
            .items_start()
            .gap(px(6.0))
            .text_size(px(11.5))
            .text_color(self.theme.text2)
            .child(div().flex_none().text_color(self.theme.text3).child("ⓘ"))
            .child(div().flex_1().min_w_0().child(words.into()))
    }

    fn above(&self, cx: &mut Context<Self>) -> Div {
        let (theme, words) = (&self.theme, &self.made.words);
        let refresh = button("gitops again", Icon::REFRESH, px(22.0), "Read it all again", theme)
            .debug_selector(|| "gitops again".into())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Refresh)));
        let header = div().flex_1().min_w_0().truncate().text_size(px(11.5));
        let header = header.text_color(theme.text3).child(words.header.clone());
        let limits = words.limits.clone().map(|it| {
            div()
                .id("limits")
                .text_size(px(11.5))
                .text_color(theme.text3)
                .tooltip(tip(words.limits_hover.clone(), theme))
                .child(it)
        });
        let banner = words.banner.clone().map(|it| {
            let ink = color(status::WAITING);
            div()
                .debug_selector(|| "gitops banner".into())
                .flex()
                .items_start()
                .gap(px(8.0))
                .p(px(8.0))
                .rounded(px(8.0))
                .bg(ink.opacity(0.12))
                .border_1()
                .border_color(ink.opacity(0.4))
                .child(div().flex_none().text_color(theme.orange_text).child("▲"))
                .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(it))
        });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .px(px(16.0))
            .pb(px(8.0))
            .child(div().flex().items_center().gap(px(8.0)).child(header).child(refresh))
            .children(words.lead.clone().map(|it| div().text_size(px(12.5)).child(it)))
            .children(limits)
            .children(words.notes.iter().map(|it| self.note(it.clone())))
            .children(banner)
            .child(self.chips(cx))
    }

    fn pill(&self, id: SharedString, words: String, ink: Hsla, is_on: bool) -> Stateful<Div> {
        let selector = id.to_string();
        div()
            .id(id)
            .debug_selector(move || selector)
            .role(Spoken::Button)
            .aria_selected(is_on)
            .aria_label(words.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .h(px(20.0))
            .px(px(8.0))
            .rounded_full()
            .border_1()
            .border_color(if is_on { ink } else { ink.opacity(0.0) })
            .bg(ink.opacity(0.14))
            .cursor_pointer()
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink)
            .when(is_on, |it| it.child(icon(Icon::CHECK, px(9.0), ink)))
            .child(words)
    }

    fn chips(&self, cx: &mut Context<Self>) -> Div {
        let (theme, section, view) = (&self.theme, &self.made.section, &self.view);
        let states = chips(&section.rows).into_iter().map(|chip| {
            let (state, is_on) = (chip.state, view.state == Some(chip.state));
            let help = match is_on {
                true => "Show every state again".into(),
                false => format!("Only {state}"),
            };
            let id = format!("gitops {state}").to_lowercase();
            self.pill(id.into(), chip.to_string(), ink(state, theme), is_on)
                .tooltip(tip(help, theme))
                .on_click(cx.listener(move |this, _, _, cx| this.press_state(state, cx)))
        });
        let states: Vec<_> = states.collect();
        let part = |id: &'static str, words: String, part: Part, help: &'static str| {
            self.pill(id.into(), words, theme.text2, view.part == part)
                .tooltip(tip(help, theme))
                .on_click(cx.listener(move |this, _, _, cx| this.press_part(part, cx)))
        };
        let unplaced = section.unplaced.len();
        let unplaced = (unplaced > 0 && !self.scope.is_all()).then(|| {
            part(
                "gitops unplaced",
                format!("{unplaced} not placed"),
                Part::Unplaced,
                "Only their rows were read: with no spec or status nobody can tell whether they \
                 are in these namespaces",
            )
        });
        let beside = self.made.words.beside.clone().map(|it| {
            part(
                "gitops beside",
                it,
                Part::Beside,
                "Argo CD's apps read from the marks on their objects whose Application isn't \
                 among those read here",
            )
        });
        let tool = view.tool.map(|tool| {
            self.pill("gitops tool".into(), format!("{tool} only"), theme.text2, true)
                .tooltip(tip("Show both again", theme))
                .on_click(cx.listener(|this, _, _, cx| this.show_tool(None, cx)))
        });
        let refusal = view.filter.refusal().map(|it| {
            let words = div().min_w_0().truncate().text_size(px(11.0));
            words.text_color(color(status::FAILED)).child(it)
        });
        let has_ready = section.rows.iter().any(|it| it.state == State::Ready);
        let hides = view.hides_ready(section);
        let ready = has_ready.then(|| {
            self.pill("gitops hides ready".into(), "Hide Ready".into(), theme.text2, hides)
                .tooltip(tip("Hidden by itself where there are more than 50 rows", theme))
                .on_click(cx.listener(move |this, _, _, cx| this.hide_ready(!hides, cx)))
        });
        let group = match self.by {
            None => "Group".to_owned(),
            Some(by) => format!("Group: {}", by_title(by)),
        };
        let group = self
            .pill("gitops group".into(), group, theme.text2, false)
            .child(icon(Icon::DOWN, px(8.0), theme.text3))
            .tooltip(tip("By tool, source, owner or destination  G", theme))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                let entries = this.groupings(cx);
                this.menu_at(entries, event.position(), window, cx);
            }));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .children(states)
            .children(unplaced)
            .children(beside)
            .children(tool)
            .children(refusal)
            .child(div().flex_1())
            .child(group)
            .children(ready)
    }

    fn groupings(&self, cx: &mut Context<Self>) -> Vec<Entry> {
        let this = cx.weak_entity();
        let offered = By::offered(self.has_installations()).iter().copied().map(Some);
        let all = [None].into_iter().chain(offered).map(|by| {
            let this = this.clone();
            let item = MenuItem::new(by.map_or("Not Grouped", by_title), move |_, cx| {
                let _ = this.update(cx, |it, cx| it.group(by, cx));
            });
            item.checked(self.by == by).into()
        });
        all.collect()
    }

    /// Why there are no rows, and what to do about it.
    fn empty(&self, cx: &mut Context<Self>) -> AnyElement {
        let (theme, made) = (&self.theme, &self.made);
        let line = |words: String| {
            let line = div().max_w(px(560.0)).text_center().text_color(theme.text2);
            line.child(words)
        };
        let scope = |id: &'static str, words: String, scope: Scope| {
            push(words, false, theme)
                .debug_selector(move || id.into())
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::Scope(scope.clone()))))
        };
        let (section, view) = (&made.section, &self.view);
        let all = || div().size_full().flex().flex_col().items_center().justify_center();
        let all = || all().gap(px(10.0)).p(px(24.0));
        if !section.rows.is_empty() || view.part != Part::Rows {
            let words = match view.filter.is_empty() {
                true if view.state.is_none() && view.part == Part::Rows => {
                    "All of them are Ready, and hidden.".into()
                }
                true => "Nothing in this state.".into(),
                false => "Nothing matches the filter.".into(),
            };
            return all().child(line(words)).into_any_element();
        }
        let has_flux = made.words.header.contains("Flux");
        let mut drawn = all();
        if let Some(nothing) = &made.words.nothing {
            drawn = drawn.child(line(nothing.clone()));
            if !made.is_reading && !self.scope.is_all() {
                let words = "Show All Namespaces".into();
                drawn = drawn.child(scope("gitops everywhere", words, Scope::all()));
            }
            if !has_flux {
                return drawn.into_any_element();
            }
        } else if made.is_reading || made.marks.is_none() {
            let words = "Reading Argo CD's and Flux's objects…".into();
            return drawn.child(line(words)).into_any_element();
        }
        let (nothing, elsewhere) = section.nothing(&self.scope);
        drawn = drawn.child(line(nothing));
        if let Some(name) = elsewhere {
            let with = Scope::of(self.scope.names().chain([name]));
            drawn = drawn.child(scope("gitops elsewhere", format!("Show {name}"), with));
        }
        drawn.into_any_element()
    }

    fn row(&self, at: usize) -> Option<&Row> {
        match self.lines.get(at)? {
            Line::Row(at) => self.made.row(*at),
            Line::Group { .. } => None,
        }
    }
}

impl Lists for GitOps {
    type Name = Name;
    type Column = Column;

    fn listing(&self) -> &Listing<Name, Column> {
        &self.listing
    }

    fn listing_mut(&mut self) -> &mut Listing<Name, Column> {
        &mut self.listing
    }

    fn theme(&self) -> &ChromeTheme {
        &self.theme
    }

    fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn count(&self) -> usize {
        self.lines.len()
    }

    fn name(&self, at: usize) -> Option<Name> {
        Some(match self.lines.get(at)? {
            Line::Group { heading, .. } => Name::Group(heading.clone()),
            Line::Row(at) => Name::Row(self.made.row(*at)?.of.clone()),
        })
    }

    fn place(&self, name: &Name) -> Option<usize> {
        match name {
            Name::Group(name) => self
                .lines
                .iter()
                .position(|it| matches!(it, Line::Group { heading, .. } if heading == name)),
            Name::Row(of) => {
                let place = self.made.place(of)?;
                self.lines.iter().position(|it| matches!(it, Line::Row(at) if *at == place))
            }
        }
    }

    fn look(&self, at: usize, _: &Context<Self>) -> Look {
        let theme = &self.theme;
        match self.lines.get(at) {
            Some(Line::Group { title, said, head, is_open, .. }) => {
                let across = div()
                    .size_full()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(title.clone()),
                    )
                    .children(head.map(|it| self.state(it, &it.to_string()).text_size(px(11.0))))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.5))
                            .text_color(theme.text3)
                            .child(said.clone()),
                    );
                Look {
                    is_open: Some(*is_open),
                    spoken: format!("{title}, {said}").into(),
                    across: Some(across.into_any_element()),
                    ..Look::default()
                }
            }
            Some(Line::Row(_)) => {
                let spoken = self.row(at).map(|it| {
                    format!("{} {}, {}, {}", it.of.kind(), named(&it.of), it.word, it.why)
                });
                let depth = usize::from(self.by.is_some());
                Look { depth, spoken: spoken.unwrap_or_default().into(), ..Look::default() }
            }
            None => Look::default(),
        }
    }

    fn cell(&self, at: usize, column: &Column, _: &Context<Self>) -> Cell {
        let theme = &self.theme;
        let Some(row) = self.row(at) else { return Cell::words("") };
        let words = |words: &str| Cell::words(words.to_owned()).color(theme.text2);
        let helped =
            |it: &str| if it.is_empty() { words(it) } else { words(it).help(it.to_owned()) };
        let hover = || self.made.hovers.get(&row.of).cloned().unwrap_or_default();
        match column {
            Column::Name => {
                let name = named(&row.of);
                Cell::words(name.clone()).color(theme.text).help(name)
            }
            Column::State => Cell::drawn(self.state(row.state, &row.word)).help(hover()),
            Column::Kind => words(row.of.kind()),
            Column::Into => helped(&row.into),
            Column::Why => {
                let ink = if row.is_read { theme.text } else { theme.text3 };
                let tags = row.tags.iter().map(|it| {
                    div()
                        .flex_none()
                        .px(px(5.0))
                        .rounded_full()
                        .bg(theme.row_hovered)
                        .text_size(px(10.5))
                        .text_color(theme.text3)
                        .child(it.clone())
                });
                let why = div().flex().min_w_0().items_center().gap(px(6.0)).text_color(ink);
                let why = why.child(div().min_w_0().truncate().child(row.why.clone()));
                Cell::drawn(why.children(tags)).help(hover())
            }
            Column::Revision => match (row.of.app(), &self.made.marks) {
                (Some(_), Some(marks)) => {
                    words(&row.revision).help(no_revision(marks, row.is_probable))
                }
                _ => helped(&row.revision),
            },
            Column::Source if row.of.app().is_some() => {
                words(&row.source).help(hover::of_images(&row.images))
            }
            Column::Source => helped(&row.source),
            Column::Age => {
                let since = row.since.map(|it| time::said((self.made.now - it).max(0) / 1_000));
                Cell::words(since.unwrap_or_default()).color(theme.text3)
            }
        }
    }

    fn sorted(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.keep_arranged(cx);
        self.changed(cx);
    }

    fn arranged(&mut self, cx: &mut Context<Self>) {
        self.keep_arranged(cx);
    }

    fn pressed(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(Name::Row(of)) = self.name(at) {
            cx.emit(Event::Open(of));
        }
    }

    fn opened(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        match self.lines.get(at) {
            Some(Line::Group { is_open, .. }) => self.folded(at, !is_open, cx),
            Some(Line::Row(_)) => {
                if let Some(Name::Row(of)) = self.name(at) {
                    cx.emit(Event::Open(of));
                }
            }
            None => {}
        }
    }

    fn folded(&mut self, at: usize, is_open: bool, cx: &mut Context<Self>) {
        let Some(Line::Group { heading, .. }) = self.lines.get(at) else { return };
        if is_open {
            self.folded.remove(heading);
        } else {
            self.folded.insert(heading.clone());
        }
        self.changed(cx);
    }

    fn menu(&self, _: &[Name], cx: &Context<Self>) -> Vec<Entry> {
        let this = cx.weak_entity();
        let rows = chosen_names(self).into_iter().filter_map(|it| match it {
            Name::Row(of) => Some(of),
            Name::Group(_) => None,
        });
        let rows: Vec<Of> = rows.collect();
        if rows.is_empty() {
            return Vec::new();
        }
        let copies = |label: &'static str, text: Option<String>| {
            let (this, is_there) = (this.clone(), text.is_some());
            let item = MenuItem::new(label, move |_, cx| {
                let Some(text) = text.clone() else { return };
                let _ = this.update(cx, |_, cx| cx.emit(Event::Copy(text, "Copied.")));
            });
            item.enabled(is_there)
        };
        let names = rows.iter().map(named).collect::<Vec<_>>().join("\n");
        let mut entries: Vec<Entry> = Vec::new();
        if let [of] = &rows[..] {
            let (this, of) = (this.clone(), of.clone());
            let open = MenuItem::new("Open", move |_, cx| {
                let _ = this.update(cx, |_, cx| cx.emit(Event::Open(of.clone())));
            });
            entries.extend([open.key(Some("↩".into())).into(), Entry::Line]);
        }
        let title = if rows.len() == 1 { "Copy Name" } else { "Copy Names" };
        entries.push(copies(title, Some(names)).into());
        let command = copies("Copy as argocd or flux", self.as_commands());
        entries.push(command.key(Some("k".into())).into());
        // What isn't there yet is there to be read, and why.
        if rows.iter().any(|it| it.object().is_some()) {
            entries.push(Entry::Line);
            let not = [
                ("Sync or Reconcile…", "s", NO_WRITES),
                ("Pause or Resume…", "p", NO_WRITES),
                ("Delete…", "⌫", NOT_COUNTED),
            ];
            entries.extend(not.map(|(label, sign, why)| {
                let item = MenuItem::new(label, |_, _| {}).key(Some(sign.into()));
                Entry::from(item.enabled(false).detail(Some(why.into())))
            }));
        }
        entries
    }

    fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_at(entries, at, window, cx);
    }
}

impl Render for GitOps {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.lines.is_empty().then(|| self.empty(cx));
        let above = self.above(cx);
        let rows = list(self, "gitops", empty, window, cx);
        div()
            .debug_selector(|| "gitops".into())
            .size_full()
            .flex()
            .flex_col()
            .child(above)
            .child(div().flex_1().min_h_0().child(rows))
    }
}
