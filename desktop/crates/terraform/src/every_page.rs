//! The page of every open checkout's roots: whose plan is old, which apply goes on where, and
//! which checkouts share a state, in one list. It reads while it is on screen, once and when
//! it is asked to; what was run it looks at every few seconds.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    AnyView, App, Context, Entity, FocusHandle, Focusable as _, FontWeight, Hsla, KeyDownEvent,
    Pixels, Point, Render, Subscription, Task, WeakEntity, Window, div, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_resource_list::{Cell, Column, Listing, Lists, Look, filter_box, key, list, typed};
use overterm_terraform_run::session::Session;
use overterm_terraform_run::{Logged, Now, Old, Opened, Scope, Went, What};
use overterm_window::{
    About, ChromeTheme, Entry, Front, Icon, MenuItem, Panel, Stands, Workspace, button, color,
    status,
};

use crate::card::badge;
use crate::every::{Every, Key, OneRoot};
use crate::hands::Does;
use crate::jobs::Job;
use crate::known::Terraform;
use crate::page::ago;
use crate::panel::{Roots, RootsPanel};

pub static EVERY: About = About {
    id: "terraform-roots",
    name: "Terraform: Every Checkout’s Roots",
    icon: Icon::LIST,
    key: None,
    stands: Stands::Over,
    commands: &[],
};

/// How often it is looked at what was run, and whether a plan is still of what is there.
const OFTEN: Duration = Duration::from_secs(5);

/// The page as a window has it.
pub struct EveryRoot(pub(crate) Entity<EveryPage>);

impl EveryRoot {
    pub fn new(
        app: &Entity<Terraform>,
        roots: &Roots,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let (workspace, app, panel) = (cx.weak_entity(), app.clone(), roots.0.clone());
        Self(cx.new(|cx| EveryPage::new(app, panel, workspace, window, cx)))
    }
}

impl Panel for EveryRoot {
    fn about(&self) -> &'static About {
        &EVERY
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    /// The page is of all of them, whichever is in front.
    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            let selection = theme.accent.opacity(0.4);
            let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
            it.filter.update(cx, |it, _| it.colors = colors);
            cx.notify();
        });
    }
}

/// What the last run of a kind has to say of a root.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fact {
    pub words: String,
    /// Something for a person to look at.
    pub is_odd: bool,
    why: Option<String>,
    line: Logged,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Facts {
    pub plan: Option<Fact>,
    pub drift: Option<Fact>,
    pub apply: Option<Fact>,
}

impl Facts {
    /// Of the runs of this app, the last first. It reads the files that a plan is of.
    fn of(root: &OneRoot, runs: &[Logged], session: &Session) -> Self {
        let last = |is_one: &dyn Fn(&What) -> bool| {
            runs.iter().find(|it| it.place == root.place && is_one(&it.what))
        };
        let told = |line: &Logged| {
            let age = line.began.elapsed().unwrap_or_default();
            let (words, went) = match &line.end {
                None => return ("goes on…".to_owned(), None, age),
                Some((went, words)) => (words, Some(*went)),
            };
            (format!("{words} · {}", ago(age)), went, age)
        };
        let of_plan = |line: &Logged| {
            let (words, went, age) = told(line);
            let kept = match session.opened(line) {
                Some(Opened::Plan(run)) if went == Some(Went::Well) => Some(run),
                _ => None,
            };
            let aged = (age > Now::MOST_AGE).then_some(Old::Age(age));
            let old = kept.and_then(|run| session.old(&run).or(aged));
            Fact {
                is_odd: old.is_some() || went == Some(Went::Badly),
                words: if old.is_some() { format!("old · {words}") } else { words },
                why: old.map(|it| format!("Old: {it}.")),
                line: line.clone(),
            }
        };
        let plans = |it: &What| matches!(it, What::Plan(scope) if *scope != Scope::Drift);
        let apply = last(&|it| *it == What::Apply).filter(|it| it.end.is_none()).map(|line| {
            let age = line.began.elapsed().map(ago).unwrap_or_default();
            let words = format!("goes on · begun {age}");
            Fact { words, is_odd: true, why: None, line: line.clone() }
        });
        Self {
            plan: last(&plans).map(of_plan),
            drift: last(&|it| *it == What::Plan(Scope::Drift)).map(of_plan),
            apply,
        }
    }
}

/// How the page looks at them, by their names in what is remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Of {
    Checkout,
    Root,
    Mark,
    Workspace,
    State,
    Plan,
    Drift,
    Apply,
    Shares,
}

fn columns() -> Vec<Column<Of>> {
    vec![
        Column::new(Of::Root, "Root", 180.0).least(90.0),
        Column::new(Of::Checkout, "Checkout", 130.0).least(60.0),
        Column::new(Of::Mark, "Marked", 110.0)
            .least(60.0)
            .help("What you have marked as production, and nothing else"),
        Column::new(Of::Workspace, "Workspace", 90.0).least(50.0),
        Column::new(Of::Plan, "Last Plan", 190.0)
            .least(70.0)
            .help("The last one since Overterm was started, and whether it is old"),
        Column::new(Of::Apply, "Apply", 130.0).least(50.0).help("One that goes on now"),
        Column::new(Of::Drift, "Drift", 150.0).least(60.0).help("The last Check Drift"),
        Column::new(Of::Shares, "Shares Its State With", 160.0)
            .least(60.0)
            .help("Other open checkouts with a root on the same state: an apply in one is in all"),
        Column::new(Of::State, "State", 230.0).least(70.0),
    ]
}

pub(crate) struct EveryPage {
    panel: Entity<RootsPanel>,
    window: WeakEntity<Workspace>,
    app: Entity<Terraform>,
    pub every: Entity<Every>,
    theme: ChromeTheme,
    focus: FocusHandle,
    pub filter: Entity<Field>,
    pub listing: Listing<Key, Of>,
    /// Those that the filter lets through, in their order.
    pub rows: Vec<OneRoot>,
    pub facts: HashMap<Key, Facts>,
    is_shown: bool,
    looking: Option<Task<()>>,
    _hearing: [Subscription; 3],
}

impl EveryPage {
    fn new(
        app: Entity<Terraform>,
        panel: Entity<RootsPanel>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let every = cx.new(|_| Every::new(&app, &workspace));
        let filter = cx.new(|cx| Field::new("Filter", cx));
        let hearing = [
            cx.observe(&every, |this: &mut Self, _, cx| {
                this.settle(cx);
                this.look(cx);
            }),
            // Other marks say something else of each root.
            cx.observe(&app, |this, _, cx| this.read(cx)),
            here::subscribe(&filter, window, cx, |this, field, event, window, cx| match event {
                FieldEvent::Changed => this.settle(cx),
                FieldEvent::Copied(_) | FieldEvent::Pasted => {
                    let _ = this.window.update(cx, |it, cx| it.field_said(field, event, cx));
                }
                FieldEvent::Entered(_) => this.go_to_list(window, cx),
                FieldEvent::Escaped => {
                    this.filter.update(cx, |it, cx| it.set_text("", cx));
                    this.settle(cx);
                    this.go_to_list(window, cx);
                }
            }),
        ];
        Self {
            panel,
            window: workspace,
            app,
            every,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            filter,
            listing: Listing::new(columns()),
            rows: Vec::new(),
            facts: HashMap::new(),
            is_shown: false,
            looking: None,
            _hearing: hearing,
        }
    }

    fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        if shown {
            self.read(cx);
        } else {
            self.looking = None;
            self.every.update(cx, |it, _| it.stop());
        }
    }

    pub fn read(&mut self, cx: &mut Context<Self>) {
        if self.is_shown {
            self.every.update(cx, Every::read);
            cx.notify();
        }
    }

    /// Looks at what was run, and goes on doing so.
    fn look(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown {
            return;
        }
        self.looking = Some(cx.spawn(async move |this, cx| {
            loop {
                let asked = this.read_with(cx, |this, cx| {
                    (this.every.read(cx).roots.clone(), this.app.read(cx).shared.session.clone())
                });
                let Ok((roots, session)) = asked else { return };
                let looked = cx.background_executor().spawn(async move {
                    let runs = session.logged();
                    let of = |it: &OneRoot| (it.key(), Facts::of(it, &runs, &session));
                    roots.iter().map(of).collect::<HashMap<_, _>>()
                });
                let facts = looked.await;
                let told = this.update(cx, |this, cx| {
                    if this.facts != facts {
                        this.facts = facts;
                        this.settle(cx);
                    }
                });
                if told.is_err() {
                    return;
                }
                cx.background_executor().timer(OFTEN).await;
            }
        }));
    }

    fn go_to_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.listing.chosen.is_empty()
            && let Some(first) = self.rows.first()
        {
            self.listing.chosen.one(first.key());
        }
        cx.notify();
    }

    fn facts(&self, root: &OneRoot) -> Facts {
        self.facts.get(&root.key()).cloned().unwrap_or_default()
    }

    pub fn words(&self, root: &OneRoot, of: Of) -> String {
        let facts = self.facts(root);
        let said = |it: Option<Fact>| it.map(|it| it.words).unwrap_or_default();
        match of {
            Of::Checkout => root.checkout.clone(),
            Of::Root => root.name(),
            Of::Mark => root.badge.map(|it| it.to_string()).unwrap_or_default(),
            Of::Workspace => root.workspace(),
            Of::State => root.state.clone(),
            Of::Plan => said(facts.plan),
            Of::Drift => said(facts.drift),
            Of::Apply => said(facts.apply),
            Of::Shares => root.shares.join(", "),
        }
    }

    /// Filters them, and puts them in their order: without one of a column's, each checkout's
    /// together, as its panel has them.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let typed = self.filter.read(cx).text().to_owned();
        let all = &self.every.read(cx).roots;
        let mut rows: Vec<OneRoot> = all.iter().filter(|it| it.is_meant(&typed)).cloned().collect();
        if let Some(sort) = self.listing.sort {
            let is_odd = |it: &Option<Fact>| match it {
                Some(it) if it.is_odd => 0,
                Some(_) => 1,
                None => 2,
            };
            let rank = |it: &OneRoot| {
                let facts = self.facts(it);
                match sort.column {
                    Of::Plan => is_odd(&facts.plan),
                    Of::Drift => is_odd(&facts.drift),
                    Of::Apply => is_odd(&facts.apply),
                    Of::Mark => i32::from(it.badge.is_none()),
                    Of::Shares => i32::from(it.shares.is_empty()),
                    _ => 0,
                }
            };
            let by = |it: &OneRoot| (rank(it), self.words(it, sort.column).to_lowercase());
            rows.sort_by(|a, b| match by(a).cmp(&by(b)) {
                Ordering::Less if sort.is_descending => Ordering::Greater,
                Ordering::Greater if sort.is_descending => Ordering::Less,
                other => other,
            });
        }
        let keys: Vec<Key> = rows.iter().map(OneRoot::key).collect();
        self.rows = rows;
        self.listing.chosen.keep(|it| keys.contains(it));
        cx.notify();
    }

    pub fn does(&mut self, does: Does, at: &Key, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.rows.iter().find(|it| it.key() == *at).cloned() else { return };
        self.panel.update(cx, |it, cx| it.does(does, &root, window, cx));
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.filter.focus_handle(cx).is_focused(window) {
            if event.keystroke.key == "down" && !self.filter.read(cx).is_composing() {
                cx.stop_propagation();
                self.go_to_list(window, cx);
            }
            return;
        }
        if key(self, event, window, cx) {
            return;
        }
        let does = match typed(event) {
            Some("/") => {
                cx.stop_propagation();
                window.prevent_default();
                return window.focus(&self.filter.focus_handle(cx), cx);
            }
            Some("r") => {
                cx.stop_propagation();
                return self.read(cx);
            }
            Some("p") => Does::Plan(Scope::All),
            Some("d") => Does::Plan(Scope::Drift),
            Some("i") => Does::Run(Job::Init),
            Some("s") => Does::Run(Job::State),
            Some("t") => Does::Terminal,
            _ => return,
        };
        let Some(at) = self.listing.chosen.single().cloned() else { return };
        cx.stop_propagation();
        self.does(does, &at, window, cx);
    }

    /// What the page's head says of all of them.
    pub fn summary(&self, cx: &App) -> String {
        let every = self.every.read(cx);
        let count = |all: usize, one: &str| match all {
            1 => format!("1 {one}"),
            _ => format!("{all} {one}s"),
        };
        let mut parts = vec![count(every.checkouts, "checkout"), count(every.roots.len(), "root")];
        let marked = every.roots.iter().filter(|it| it.badge.is_some()).count();
        let of = |is_one: &dyn Fn(&Facts) -> bool| {
            every.roots.iter().filter(|it| self.facts.get(&it.key()).is_some_and(is_one)).count()
        };
        let going = of(&|it| it.apply.is_some());
        let old = of(&|it| it.plan.as_ref().is_some_and(|it| it.why.is_some()));
        let shared = every.roots.iter().filter(|it| !it.shares.is_empty()).count();
        parts.extend((marked > 0).then(|| format!("{marked} marked")));
        parts.extend(match going {
            0 => None,
            1 => Some("1 apply goes on".to_owned()),
            _ => Some(format!("{going} applies go on")),
        });
        parts.extend((old > 0).then(|| count(old, "old plan")));
        parts.extend((shared > 0).then(|| format!("{} on a shared state", count(shared, "root"))));
        parts.join(" · ")
    }

    /// What couldn't be read, once.
    fn notes(&self, cx: &App) -> Vec<String> {
        let every = self.every.read(cx);
        let mut notes = Vec::new();
        if every.was_read && self.app.read(cx).shared.judge.marked().is_none() {
            notes.push("What you have marked as production isn’t read".to_owned());
        }
        if every.left > 0 {
            notes.push(format!("{} more checkouts are open and aren’t read", every.left));
        }
        if !every.cut.is_empty() {
            notes.push(format!("Too many files to look at all: {}", every.cut.join(", ")));
        }
        if !every.unlisted.is_empty() {
            notes.push(format!("Can’t be listed: {}", every.unlisted.join(", ")));
        }
        notes
    }

    fn empty(&self, cx: &App) -> String {
        let every = self.every.read(cx);
        if !self.app.read(cx).is_on {
            "Terraform is off in Settings.".to_owned()
        } else if !every.was_read && every.roots.is_empty() {
            "Reading the open checkouts…".to_owned()
        } else if !every.roots.is_empty() {
            "No root matches the filter.".to_owned()
        } else if every.checkouts == 0 {
            "No tab is in a checkout: one in a repository shows its Terraform roots here.".into()
        } else {
            format!("No Terraform root in {}.", every.bare.join(", "))
        }
    }
}

impl Lists for EveryPage {
    type Name = Key;
    type Column = Of;

    fn listing(&self) -> &Listing<Key, Of> {
        &self.listing
    }

    fn listing_mut(&mut self) -> &mut Listing<Key, Of> {
        &mut self.listing
    }

    fn theme(&self) -> &ChromeTheme {
        &self.theme
    }

    fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn count(&self) -> usize {
        self.rows.len()
    }

    fn name(&self, at: usize) -> Option<Key> {
        self.rows.get(at).map(OneRoot::key)
    }

    fn place(&self, name: &Key) -> Option<usize> {
        self.rows.iter().position(|it| it.key() == *name)
    }

    fn look(&self, at: usize, _: &Context<Self>) -> Look {
        let root = &self.rows[at];
        let said = |(of, before): (Of, &str)| {
            Some(self.words(root, of)).filter(|it| !it.is_empty()).map(|it| format!("{before}{it}"))
        };
        let all = [
            (Of::Root, ""),
            (Of::Checkout, "in "),
            (Of::Mark, ""),
            (Of::Workspace, "workspace "),
            (Of::Plan, "last plan "),
            (Of::Apply, "an apply "),
            (Of::Drift, "drift "),
            (Of::Shares, "shares its state with "),
            (Of::State, ""),
        ];
        let spoken = all.into_iter().filter_map(said).collect::<Vec<_>>().join(", ");
        Look { spoken: spoken.into(), ..Look::default() }
    }

    fn cell(&self, at: usize, column: &Of, _: &Context<Self>) -> Cell {
        let (root, theme) = (&self.rows[at], &self.theme);
        if let (Of::Mark, Some(marked)) = (column, root.badge) {
            return Cell::drawn(badge(marked, theme));
        }
        let words = self.words(root, *column);
        let facts = self.facts(root);
        let fact = match column {
            Of::Plan => facts.plan,
            Of::Drift => facts.drift,
            Of::Apply => facts.apply,
            _ => None,
        };
        let ink: Hsla = match (&fact, column) {
            (Some(it), _) if matches!(it.line.end, Some((Went::Badly, _))) => color(status::FAILED),
            (Some(it), _) if it.is_odd => theme.orange_text,
            (_, Of::Root) => theme.text,
            _ => theme.text2,
        };
        let help = match (fact.and_then(|it| it.why), column) {
            (Some(why), _) => format!("{words}\n{why}"),
            (_, Of::Checkout) => root.top.to_string_lossy().into_owned(),
            (_, Of::Shares) if !words.is_empty() => {
                format!("{words}\nAn apply in one changes what the others are of.")
            }
            _ => words.clone(),
        };
        Cell::words(words).color(ink).help(help)
    }

    fn sorted(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
    }

    fn opened(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = self.name(at) {
            self.does(Does::Show, &at, window, cx);
        }
    }

    fn menu(&self, chosen: &[Key], cx: &Context<Self>) -> Vec<Entry> {
        let [one] = chosen else { return Vec::new() };
        let Some(root) = self.rows.iter().find(|it| it.key() == *one) else { return Vec::new() };
        let item = |label: &'static str, letter: &'static str, does: Does| {
            let (this, at) = (cx.weak_entity(), one.clone());
            let item = MenuItem::new(label, move |window, cx| {
                let does = does.clone();
                let _ = this.update(cx, |this, cx| this.does(does, &at, window, cx));
            });
            let letter = (!letter.is_empty()).then(|| letter.to_owned());
            Entry::Item(item.key(letter))
        };
        let facts = self.facts(root);
        let last = |label, fact: Option<Fact>| {
            fact.map(|it| item(label, "", Does::Open(Box::new(it.line))))
        };
        let shown = [
            last("Show the Apply", facts.apply),
            last("Show the Last Plan", facts.plan),
            last("Show the Last Drift Check", facts.drift),
        ];
        let mut entries = vec![
            item("Show in Its Panel", "↩", Does::Show),
            Entry::Line,
            item("Plan", "P", Does::Plan(Scope::All)),
            item("Check Drift", "D", Does::Plan(Scope::Drift)),
            item("Init…", "I", Does::Run(Job::Init)),
            item("State", "S", Does::Run(Job::State)),
            item("Terminal", "T", Does::Terminal),
        ];
        let shown: Vec<_> = shown.into_iter().flatten().collect();
        if !shown.is_empty() {
            entries.push(Entry::Line);
            entries.extend(shown);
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
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
    }
}

impl Render for EveryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let empty = div().p(px(12.0)).text_size(px(12.0)).text_color(theme.text3);
        let empty = empty.child(self.empty(cx)).into_any_element();
        let small = || div().text_size(px(11.5));
        let has_any = !self.every.read(cx).roots.is_empty();
        let title = div().flex_none().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD);
        let refresh = button("read all again", Icon::REFRESH, px(22.0), "Read Again", &theme)
            .on_click(cx.listener(|this, _, _, cx| this.read(cx)));
        let summary = has_any.then(|| self.summary(cx));
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .child(title.child("Terraform"))
            .child(
                small()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.text2)
                    .child(summary.unwrap_or_else(|| "every open checkout’s roots".to_owned())),
            )
            .child(filter_box(&self.filter, Icon::SEARCH, &theme).flex_none().w(px(200.0)))
            .child(refresh);
        let notes = self.notes(cx).into_iter();
        let notes: Vec<_> =
            notes.map(|it| small().flex_none().text_color(theme.orange_text).child(it)).collect();
        let rows = list(self, "every root", Some(empty), window, cx);
        div()
            .id("every checkout's roots")
            .debug_selector(|| "every root".into())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(14.0))
            .bg(theme.term)
            .text_color(theme.text)
            .child(head)
            .children(notes)
            .child(div().flex().flex_col().flex_1().min_h_0().child(rows))
    }
}
