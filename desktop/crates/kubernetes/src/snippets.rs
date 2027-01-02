//! The person's saved commands that are about an object of a cluster (`${pod}`, `${name}` …),
//! from the menu of a row: filled from it and run in a new tab that is pinned to its context
//! and namespace. On production it is asked each time, the line shown.

use gpui::{App, Context as Cx, Window};
use overterm_command_line::typed::Shell;
use overterm_kube::Context;
use overterm_kube_detail::log::{Role, containers, default_container};
use overterm_kube_detail::object::Place;
use overterm_kube_detail::snippet::{self, Filled};
use overterm_snippets::Snippet;
use overterm_window::{Confirmation, Entry, MenuItem};

use crate::changing::in_context;
use crate::kubectl;
use crate::page::{Over, Page, Prompt};
use crate::panel::Does;
use crate::picker::{Choice, Picker};

const QUOTED: &str = "The command has a name in quotes of its own, and what it stands for here would end them. \
     Take the quotes away: each is quoted as it is filled in.";

/// A command that is being filled in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fills {
    /// The snippet's name.
    pub name: String,
    context: Context,
    namespace: Option<String>,
    line: Filled,
    /// Its own `{{names}}`, asked one after the other, and what was typed for the first.
    wants: Vec<String>,
    typed: Vec<(String, String)>,
}

impl Fills {
    /// Which value is typed next.
    pub fn wanted(&self) -> &str {
        self.wants.get(self.typed.len()).map_or("", |it| it)
    }

    pub fn takes(&mut self, value: String) {
        self.typed.push((self.wanted().to_owned(), value));
    }

    /// With what the person typed, as they typed it.
    fn done(&self) -> Filled {
        let command = Snippet::new("", "", &*self.line.command).filled(&self.typed);
        Filled { command, values: self.line.values.clone() }
    }
}

impl Page {
    /// The one namespace that shows.
    pub fn namespace_alone(&self) -> Option<String> {
        let mut names = self.looks.as_ref()?.scope.names();
        names.next().filter(|_| names.next().is_none()).map(ToOwned::to_owned)
    }

    /// Those that can be filled from it.
    pub fn snippets_for(&self, place: &Place, cx: &App) -> Vec<Snippet> {
        let shown = self.namespace_alone();
        let all = self.snippets.read(cx).snippets().iter();
        all.filter(|it| snippet::is_for(&it.command, place, shown.as_deref())).cloned().collect()
    }

    pub fn snippet_entries(&self, place: &Place, cx: &Cx<Self>) -> Vec<Entry> {
        let all = self.snippets_for(place, cx).into_iter();
        all.map(|it| {
            let (page, place) = (cx.weak_entity(), place.clone());
            let label = format!("Snippet: {}", it.name);
            let item = MenuItem::new(label, move |window, cx| {
                let _ = page.update(cx, |page, cx| page.run_snippet(&it, &place, window, cx));
            });
            item.into()
        })
        .collect()
    }

    pub fn run_snippet(
        &mut self,
        snippet: &Snippet,
        place: &Place,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let Some(looks) = &self.looks else { return };
        let context = looks.context.clone();
        let served = self.served(place).zip(looks.discovery.as_ref());
        let kind = served.map_or_else(
            || place.kind.resource.to_string(),
            |(served, discovery)| kubectl::resource(served, discovery),
        );
        let shown = self.namespace_alone();
        let command = &snippet.command;
        let line = Filled::new(command, &context.name, kind, place, shown.as_deref());
        let namespace = snippet::namespace(place, shown.as_deref())
            .or_else(|| context.opens_in().map(ToOwned::to_owned));
        let name = snippet.name.clone();
        let wants = snippet.placeholders();
        let fills = Fills { name, context, namespace, line, wants, typed: Vec::new() };
        if fills.line.missing() != Some("container") {
            return self.fills(fills, window, cx);
        }
        // Read for the names alone of its containers.
        self.with_object(place.clone(), window, cx, move |this, _, object, window, cx| {
            let first = default_container(&object);
            let all = containers(&object).into_iter().filter(|it| it.role == Role::Container);
            let mut names: Vec<_> = all.map(|it| it.name).collect();
            names.sort_by_key(|it| Some(it) != first.as_ref());
            if names.len() < 2 {
                return match names.pop() {
                    Some(name) => this.fills_container(fills, name, window, cx),
                    None => this.say("It has no container.", cx),
                };
            }
            let (field, _hears) = this.asks("Which container?", window, cx);
            let choice = |name: &String| Choice::Fills(Box::new(fills.clone()), name.clone());
            let picker = Picker::names(&names, choice);
            this.over = Some(Over::Picker { picker, field, _hears });
            cx.notify();
        });
    }

    pub fn fills_container(
        &mut self,
        mut fills: Fills,
        name: String,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        fills.line.values.push(("container", name));
        self.fills(fills, window, cx);
    }

    /// What it still wants is asked; then it goes, on production by the person's yes.
    pub fn fills(&mut self, fills: Fills, window: &mut Window, cx: &mut Cx<Self>) {
        if let Some(missing) = fills.line.missing() {
            let why = format!("“{}” wants ${{{missing}}}, which isn't known here.", fills.name);
            return self.say(why, cx);
        }
        if fills.typed.len() < fills.wants.len() {
            let (field, _hears) = self.asks("Value", window, cx);
            let asks = Prompt::Snippet(Box::new(fills));
            self.over = Some(Over::Asks { asks, field, why: None, _hears });
            return cx.notify();
        }
        let line = fills.done();
        let Some(shown) = line.line(|it| Shell::Posix.word(it)) else {
            return self.say(QUOTED, cx);
        };
        let Fills { name, context, namespace, .. } = fills;
        let does = (None, Does::Line(line));
        if !context.is_as_production() {
            return self.open_terminal(context, namespace, Some(does), window, cx);
        }
        let at = namespace.as_ref().map_or("no namespace".into(), |it| format!("namespace {it}"));
        let asks = Confirmation {
            title: format!("Run “{name}” on production?").into(),
            lines: vec![
                shown.into(),
                "It runs at once in a new tab: your own command, with your own credentials and \
                 rights. Nothing Overterm checks reaches into a terminal."
                    .into(),
            ],
            button: format!("Run in {}", context.title()).into(),
            ..in_context(&context, &at)
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
            if yes {
                let _ = page.update(cx, |it, cx| {
                    it.open_terminal(context, namespace, Some(does), window, cx);
                });
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }
}
