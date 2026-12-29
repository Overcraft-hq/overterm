//! `kubectl explain` under the YAML that is edited: what the cluster says of the field that
//! the caret is in, and of those that it holds; and the marks at fields it doesn't know.

use gpui::{AnyElement, App, Context as Cx, Entity, Task, div, prelude::*, px};
use overterm_editor::{EditorPane, Found};
use overterm_kube::Context;
use overterm_kube_detail::docs::{Doc, Looked, Named, fields};
use overterm_window::{push, tip};

use crate::docs::{self, Docs, Wants};
use crate::editing::Edit;
use crate::kubectl;
use crate::page::Page;

const NO_FIELD: &str = "The caret is in no field of an object that says its apiVersion and kind.";

pub struct Explained {
    pub kind: Named,
    /// With the steps into lists, as the text has them.
    pub path: Vec<String>,
    pub what: What,
    _reads: Option<Task<()>>,
}

pub enum What {
    Reads,
    Is(Box<Doc>),
    Not(String),
}

/// Marks in a text what the cluster of `context` doesn't know, by what was read of it already.
pub fn marks(
    pane: &Entity<EditorPane>,
    docs: &Entity<Docs>,
    context: &Context,
    cx: &mut App,
) -> Task<()> {
    let (pane, docs, context) = (pane.clone(), docs.clone(), context.clone());
    let (text, executor) = (pane.read(cx).text().clone(), cx.background_executor().clone());
    cx.spawn(async move |cx| {
        let of = text.clone();
        let kinds = executor.spawn(async move {
            let text = of.to_string();
            let kinds: Vec<_> =
                fields::parts(&text).iter().filter_map(fields::Part::named).collect();
            (text, kinds)
        });
        let (whole, kinds) = kinds.await;
        let known = |kind: Named, cx: &App| {
            let document = docs.read(cx).known(&context, &kind, cx)?;
            Some((kind, document))
        };
        let known: Vec<_> =
            cx.update(|cx| kinds.into_iter().filter_map(|it| known(it, cx)).collect());
        let source = docs::source(&context);
        let marks = executor.spawn(async move {
            fields::marks(&whole, &source, |kind| Some(&*known.iter().find(|it| it.0 == *kind)?.1))
        });
        let found = marks.await.into_iter().map(|it| Found {
            place: it.place,
            is_error: false,
            words: it.words,
            program: "kubernetes",
        });
        let found = found.collect();
        pane.update(cx, |it, cx| {
            if *it.text() == text {
                it.set_found(found, cx);
            }
        });
    })
}

impl Page {
    /// Marks what the cluster doesn't know, by what was read of it already.
    pub fn mark_edit(&mut self, cx: &mut Cx<Self>) {
        let docs = self.clusters.read(cx).docs.clone();
        let Some(edit) = &mut self.edit else { return };
        edit.marks = Some(marks(&edit.pane, &docs, &edit.context, cx));
    }

    /// Of the field at the caret.
    pub fn explain_here(&mut self, cx: &mut Cx<Self>) {
        let Some(edit) = &mut self.edit else { return };
        let pane = edit.pane.read(cx);
        let caret = pane.selections(cx).first().map_or(0, |it| it.end);
        let text = pane.text().to_string();
        match fields::at(&text, caret).or_else(|| Some((fields::first(&text)?, Vec::new()))) {
            Some((kind, path)) => self.explain(kind, path, cx),
            None => self.say(NO_FIELD, cx),
        }
    }

    pub fn explain(&mut self, kind: Named, path: Vec<String>, cx: &mut Cx<Self>) {
        let clusters = self.clusters.clone();
        let Some(edit) = &mut self.edit else { return };
        let context = edit.context.clone();
        let Some(reading) = docs::read(&clusters, &context, &kind, Wants::Presses, cx) else {
            return;
        };
        let (of, at) = (kind.clone(), path.clone());
        let reads = cx.spawn(async move |this, cx| {
            let what = match reading.await {
                Ok(document) => match document.look(&of, &at) {
                    Looked::Found(doc) => What::Is(doc),
                    looked => What::Not(why_not(&of, &at, &looked, &docs::source(&context))),
                },
                Err(why) => What::Not(why.to_string()),
            };
            let _ = this.update(cx, |this, cx| {
                let explained = this.edit.as_mut().and_then(|it| it.explained.as_mut());
                if let Some(it) = explained.filter(|it| it.kind == of && it.path == at) {
                    it.what = what;
                    cx.notify();
                }
            });
        });
        edit.explained = Some(Explained { kind, path, what: What::Reads, _reads: Some(reads) });
        cx.notify();
    }

    /// Of what holds the field that is explained.
    fn explain_above(&mut self, cx: &mut Cx<Self>) {
        let Some(it) = self.edit.as_ref().and_then(|it| it.explained.as_ref()) else { return };
        let (kind, mut path) = (it.kind.clone(), it.path.clone());
        path.pop();
        while path.last().is_some_and(|it| it == fields::ITEM) {
            path.pop();
        }
        self.explain(kind, path, cx);
    }

    fn explain_command(&self) -> Option<String> {
        let edit = self.edit.as_ref()?;
        let it = edit.explained.as_ref()?;
        let kinds = self.looks.as_ref().and_then(|it| it.discovery.as_ref())?.kinds();
        let is_its = |of: &Named| {
            let served = kinds.iter().find(|it| {
                (&it.kind.group, &it.kind.version, &it.name) == (&of.group, &of.version, &of.kind)
            });
            served.map_or_else(|| of.kind.to_lowercase(), |it| it.kind.resource.clone())
        };
        let path: Vec<_> = it.path.iter().filter(|it| *it != fields::ITEM).cloned().collect();
        let (name, version) = (&edit.context.name, it.kind.api_version());
        Some(kubectl::explain(name, &is_its(&it.kind), &path, &version))
    }

    pub fn explained_drawn(&self, edit: &Edit, cx: &mut Cx<Self>) -> AnyElement {
        let theme = &self.theme;
        let row = || div().flex_none().flex().items_center().gap(px(6.0)).px(px(12.0)).py(px(4.0));
        let row = || row().border_t_1().border_color(theme.border).text_size(px(11.5));
        let explain = push("Explain", false, theme)
            .debug_selector(|| "explain".into())
            .tooltip(tip("What the cluster says of the field at the caret", theme))
            .on_click(cx.listener(|this, _, _, cx| this.explain_here(cx)));
        let Some(of) = &edit.explained else {
            return row().child(explain).into_any_element();
        };
        let up = (!of.path.is_empty()).then(|| {
            push("Up", false, theme)
                .debug_selector(|| "explain up".into())
                .on_click(cx.listener(|this, _, _, cx| this.explain_above(cx)))
        });
        let copy = push("Copy as kubectl", false, theme)
            .debug_selector(|| "explain as kubectl".into())
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(line) = this.explain_command() {
                    this.copy(line, cx);
                    this.say("Copied.", cx);
                }
            }));
        let close = push("Close", false, theme)
            .debug_selector(|| "explain no more".into())
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(edit) = &mut this.edit {
                    edit.explained = None;
                }
                cx.notify();
            }));
        let words = div().id("what is explained").min_h_0().overflow_y_scroll().px(px(12.0));
        let words = words.pb(px(8.0)).flex().flex_col().gap(px(4.0)).text_size(px(11.5));
        let words = match &of.what {
            What::Reads => words.child("Reading what the cluster says…"),
            What::Not(why) => words.child(why.clone()),
            What::Is(doc) => words.children(self.doc_drawn(doc, &of.path, cx)),
        };
        div()
            .flex_none()
            .max_h(px(280.0))
            .flex()
            .flex_col()
            .child(row().flex_wrap().child(explain).children(up).child(copy).child(close))
            .child(words)
            .into_any_element()
    }

    fn doc_drawn(&self, doc: &Doc, path: &[String], cx: &mut Cx<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let dim = || div().text_color(theme.text2);
        let required = if doc.field.is_required { ", required" } else { "" };
        let mut all = vec![
            div().child(doc.title()).into_any_element(),
            dim()
                .child(format!("{} · {}{required}", doc.kind.api_version(), doc.field.of))
                .into_any_element(),
        ];
        let about = match &*doc.field.about {
            "" => "The cluster says nothing about it.",
            about => about,
        };
        all.push(div().child(about.to_owned()).into_any_element());
        if !doc.choices.is_empty() {
            let choices = format!("One of: {}", doc.choices.join(", "));
            all.push(dim().child(choices).into_any_element());
        }
        for (at, field) in doc.fields.iter().enumerate() {
            let required = if field.is_required { ", required" } else { "" };
            let (kind, name) = (doc.kind.clone(), field.name.clone());
            let mut path = path.to_vec();
            path.push(field.name.clone());
            let line = div()
                .id(("a field", at))
                .debug_selector(|| format!("field {name}"))
                .role(gpui::Role::Button)
                .aria_label(field.name.clone())
                .cursor_pointer()
                .hover(|it| it.bg(theme.row_hovered))
                .child(format!("{}  {}{required}", field.name, field.of))
                .child(dim().truncate().child(field.short()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.explain(kind.clone(), path.clone(), cx);
                }));
            all.push(line.into_any_element());
        }
        all
    }
}

fn why_not(kind: &Named, path: &[String], looked: &Looked, source: &str) -> String {
    match looked {
        Looked::Unknown { at, holder } => {
            let name = path.get(*at).map_or("", String::as_str);
            format!("Unknown field “{name}”: {holder} has none in {source}.")
        }
        Looked::NoKind => format!("{source} serves no {} at {}.", kind.kind, kind.api_version()),
        Looked::Open | Looked::Found(_) => {
            format!("{source} says nothing of what stands there: anything is taken.")
        }
    }
}
