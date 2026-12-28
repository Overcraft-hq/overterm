//! The detail's Inspect tab (`y`): the container's JSON as the engine wrote
//! it, its env's secrets taken out, folded by its structure and searched
//! (`overterm_docker::inspect`). Read when the tab opens on a container, and
//! again each time it opens.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, ListHorizontalSizingBehavior,
    ScrollStrategy, SharedString, Task, UniformListScrollHandle, Window, div, prelude::*, px,
    uniform_list,
};
use overterm_docker::inspect::{self, Line, Outline};
use overterm_field::{Field, FieldEvent};
use overterm_window::{ChromeTheme, Entry, Icon, MenuItem, push, tip};

use crate::page::DockerPage;

/// What the tab has read, and how it is looked at.
pub struct Inspect {
    /// Whose JSON it is.
    pub of: Option<String>,
    /// The engine's text, masked; or why it couldn't be read.
    pub read: Option<Result<Rc<Outline>, String>>,
    /// The openers folded, by the text's line.
    pub folded: BTreeSet<usize>,
    pub find: Entity<Field>,
    /// The match ↩ last went to, among the matches.
    pub current: usize,
    scroll: UniformListScrollHandle,
    task: Option<Task<()>>,
}

impl Inspect {
    pub fn new(cx: &mut Context<DockerPage>) -> Self {
        Self {
            of: None,
            read: None,
            folded: BTreeSet::new(),
            find: cx.new(|cx| Field::new("Find in Inspect", cx)),
            current: 0,
            scroll: UniformListScrollHandle::new(),
            task: None,
        }
    }

    pub fn outline(&self) -> Option<&Outline> {
        self.read.as_ref()?.as_ref().ok().map(Rc::as_ref)
    }

    /// The lines as shown now.
    pub fn visible(&self, cx: &gpui::App) -> Vec<Line> {
        let query = self.find.read(cx).text().to_owned();
        self.outline().map(|it| it.visible(&self.folded, &query)).unwrap_or_default()
    }

    fn target(&self, cx: &gpui::App) -> Option<usize> {
        let query = self.find.read(cx).text();
        let matches = self.outline()?.matches(query);
        matches.get(self.current.min(matches.len().checked_sub(1)?)).copied()
    }

    /// The line a fold opens or closes at, by the text's line.
    pub fn toggle(&mut self, source: usize) {
        if self.outline().is_none_or(|it| !it.blocks.contains_key(&source)) {
            return;
        }
        if !self.folded.remove(&source) {
            self.folded.insert(source);
        }
    }

    /// Every level past `depth` folded; `None` unfolds all.
    pub fn fold(&mut self, depth: Option<usize>) {
        self.folded = self.outline().map(|it| it.folds(depth)).unwrap_or_default();
    }

    /// ↩: the next match, round again after the last; shown.
    pub fn next(&mut self, cx: &gpui::App) {
        let query = self.find.read(cx).text().to_owned();
        let Some(outline) = self.outline() else { return };
        let count = outline.matches(&query).len();
        if count == 0 {
            return;
        }
        self.current = (self.current.min(count - 1) + 1) % count;
        self.show_target(cx);
    }

    fn show_target(&self, cx: &gpui::App) {
        let Some(target) = self.target(cx) else { return };
        let shown = self.visible(cx);
        if let Some(at) = shown.iter().position(|it| it.source == target) {
            self.scroll.scroll_to_item(at, ScrollStrategy::Center);
        }
    }
}

impl DockerPage {
    /// The opened container's JSON read again, off the interface's thread.
    pub fn read_inspect(&mut self, cx: &mut Context<Self>) {
        let Some(container) = self.opened_container(cx) else { return };
        let Some(engine) = self.hub.read(cx).engine() else {
            self.inspect.read = Some(Err("The engine isn't reached.".into()));
            return;
        };
        if self.inspect.of.as_deref() != Some(container.id.as_str()) {
            self.inspect.folded.clear();
            self.inspect.current = 0;
            self.inspect.read = None;
        }
        self.inspect.of = Some(container.id.clone());
        let id = container.id.clone();
        let read = cx.background_spawn(async move {
            let text = futures::executor::block_on(engine.container_json(&id));
            text.map(|it| Outline::new(&inspect::redacted(&it))).map_err(|it| it.message)
        });
        let id = container.id;
        self.inspect.task = Some(cx.spawn(async move |page, cx| {
            let read = read.await;
            let _ = page.update(cx, |page, cx| {
                if page.inspect.of.as_deref() == Some(id.as_str()) {
                    page.inspect.read = Some(read.map(Rc::new));
                    cx.notify();
                }
            });
        }));
    }

    pub(crate) fn inspect_find_said(
        &mut self,
        _: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => {
                self.inspect.current = 0;
                self.inspect.show_target(cx);
                cx.notify();
            }
            FieldEvent::Entered(_) => {
                self.inspect.next(cx);
                cx.notify();
            }
            FieldEvent::Escaped => {
                let find = self.inspect.find.clone();
                if find.read(cx).text().is_empty() {
                    window.focus(&self.focus, cx);
                } else {
                    find.update(cx, |it, cx| it.set_text("", cx));
                }
                cx.notify();
            }
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                let find = self.inspect.find.clone();
                let _ = self.window.update(cx, |it, cx| it.field_said(&find, event, cx));
            }
        }
    }

    fn fold_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let entry = |label: &'static str, depth: Option<usize>| {
            let page = cx.weak_entity();
            MenuItem::new(label, move |_, cx| {
                let _ = page.update(cx, |it, cx| {
                    it.inspect.fold(depth);
                    cx.notify();
                });
            })
            .into()
        };
        vec![
            entry("Top-Level Keys Only", Some(1)),
            entry("Two Levels", Some(2)),
            entry("Unfold All", None),
        ]
    }

    /// The tab as drawn: the find field, Fold and Copy over the lines.
    pub fn inspect_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let query = self.inspect.find.read(cx).text().to_owned();
        let outline = self.inspect.outline().cloned();
        let matches = outline.as_ref().map(|it| it.matches(&query)).unwrap_or_default();
        let count = (!query.is_empty()).then(|| {
            let words = match matches.len() {
                0 => "none".to_owned(),
                all => format!("{} of {all}", self.inspect.current.min(all - 1) + 1),
            };
            div().flex_none().text_color(theme.text3).child(words)
        });
        let fold = push("Fold", false, &theme)
            .h(px(22.0))
            .tooltip(tip(
                "Fold the JSON by its levels — or double-click an object's first line",
                &theme,
            ))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                let entries = this.fold_entries(cx);
                let at = event.position();
                let _ = this.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
            }));
        let copy =
            push("Copy", false, &theme).h(px(22.0)).on_click(cx.listener(|this, _, _, cx| {
                let text = this.inspect.outline().map(|it| it.lines.join("\n"));
                if let Some(text) = text {
                    let _ = this.window.update(cx, |it, cx| it.copy(text, cx));
                    this.refuse("Copied.", cx);
                }
            }));
        let tools = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .child(
                overterm_resource_list::filter_box(&self.inspect.find, Icon::SEARCH, &theme)
                    .debug_selector(|| "docker.inspect.find".into())
                    .flex_1(),
            )
            .children(count)
            .children(outline.is_some().then_some(fold))
            .children(outline.is_some().then_some(copy));
        let body = match &self.inspect.read {
            None => div().p(px(12.0)).text_color(theme.text3).child("Reading…").into_any_element(),
            Some(Err(why)) => div()
                .p(px(12.0))
                .text_color(overterm_window::color(overterm_window::status::FAILED))
                .child(format!("Inspect couldn't be read: {why}"))
                .into_any_element(),
            Some(Ok(outline)) => {
                let shown = Rc::new(outline.visible(&self.inspect.folded, &query));
                let target = self.inspect.target(cx);
                let widest = shown.iter().enumerate().max_by_key(|it| it.1.text.len());
                let widest = widest.map_or(0, |it| it.0);
                let page = cx.weak_entity();
                let (query, count) = (Rc::new(query), shown.len());
                uniform_list("docker inspect", count, move |range, _, _| {
                    range
                        .map(|at| {
                            let line = &shown[at];
                            let (source, page) = (line.source, page.clone());
                            let is_match = Outline::holds(&line.text, &query);
                            div()
                                .id(at)
                                .on_click(move |event: &ClickEvent, _, cx| {
                                    if event.click_count() == 2 {
                                        let _ = page.update(cx, |it, cx| {
                                            it.inspect.toggle(source);
                                            cx.notify();
                                        });
                                    }
                                })
                                .child(drawn(line, is_match, Some(source) == target, &theme))
                        })
                        .collect()
                })
                .with_width_from_item(Some(widest))
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .track_scroll(&self.inspect.scroll)
                .size_full()
                .into_any_element()
            }
        };
        div()
            .id("inspect tab")
            .debug_selector(|| "docker.inspect".into())
            .flex()
            .flex_col()
            .size_full()
            .child(tools)
            .child(div().flex_1().min_h_0().py(px(4.0)).child(body))
            .into_any_element()
    }
}

/// A shown line: its key in the text's color and its value dimmer, a fold's
/// hidden count after it, a match marked — the one ↩ went to more so.
fn drawn(line: &Line, is_match: bool, is_current: bool, theme: &ChromeTheme) -> gpui::Div {
    let (key, rest) = split_key(&line.text);
    let mark = match (is_match, is_current) {
        (true, true) => Some(theme.accent.opacity(0.45)),
        (true, false) => Some(theme.accent.opacity(0.18)),
        _ => None,
    };
    let hidden: Option<SharedString> = line.hidden.map(|it| format!("  {it} lines").into());
    div()
        .flex()
        .h(px(17.0))
        .px(px(12.0))
        .font_family(overterm_fonts::TEXT)
        .text_size(px(11.5))
        .line_height(px(17.0))
        .whitespace_nowrap()
        .when_some(mark, |it, mark| it.bg(mark))
        .child(div().text_color(theme.text).font_weight(FontWeight::NORMAL).child(key))
        .child(div().text_color(theme.text2).child(rest))
        .children(hidden.map(|it| div().text_color(theme.text3).child(it)))
}

/// `  "Config" : {` → `  "Config"` and ` : {`: the key, where the line has one.
fn split_key(text: &str) -> (String, String) {
    let body = text.trim_start_matches(' ');
    let pad = text.len() - body.len();
    if let Some(rest) = body.strip_prefix('"')
        && let Some(end) = rest.find('"')
        && end > 0
        && rest[end + 1..].starts_with(" :")
    {
        let cut = pad + end + 2;
        return (text[..cut].to_owned(), text[cut..].to_owned());
    }
    (String::new(), text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::split_key;

    #[test]
    fn a_line_is_its_key_and_the_rest() {
        let split = |it: &str| split_key(it);
        assert_eq!(split("  \"Config\" : {"), ("  \"Config\"".into(), " : {".into()));
        assert_eq!(split("    \"A=1\""), (String::new(), "    \"A=1\"".into()));
        assert_eq!(split("  }"), (String::new(), "  }".into()));
        assert_eq!(split("\"\" : 1"), (String::new(), "\"\" : 1".into()));
    }
}
