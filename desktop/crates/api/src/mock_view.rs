//! The page's side of a mock server (Swift's `APIMockStrip`,
//! `APIMockLogView` and the panel's mock items): Start Mock Server on a
//! collection's menu — with an OpenAPI document picked, or not —, and while
//! the chosen collection's mock runs, a strip under the tree: where it
//! listens, what it answers from, Use Mock, its log, Stop.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, FontWeight, PathPromptOptions, Window, div,
    prelude::*, px,
};
use overterm_resource_list::Lists as _;
use overterm_window::{Entry, MenuItem, color, push, status};

use crate::page::ApiPage;

impl ApiPage {
    /// Starts the collection's mock; why it couldn't, under the tree.
    pub fn start_mock(&mut self, root: &Path, openapi: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(collection) = self.collections.iter().find(|it| it.root == root).cloned() else {
            return;
        };
        let starts = self.hub.update(cx, |it, cx| it.start_mock(&collection, openapi, cx));
        cx.spawn(async move |this, cx| {
            let said = starts.await.err();
            let _ = this.update(cx, |this, cx| {
                this.said = said;
                cx.notify();
            });
        })
        .detach();
    }

    /// Start Mock Server with an OpenAPI Document…: the document picked from
    /// the system's dialog.
    pub fn choose_mock_document(
        &mut self,
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Serve".into()),
        };
        let asks = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(chosen))) = asks.await else { return };
            let Some(path) = chosen.into_iter().next() else { return };
            let _ = this.update(cx, |it, cx| it.start_mock(&root, Some(path), cx));
        })
        .detach();
    }

    /// A collection's menu lines for its mock.
    pub(crate) fn mock_verbs(&self, root: &Path, cx: &Context<Self>) -> Vec<Entry> {
        let page = cx.weak_entity();
        let root = root.to_owned();
        if self.hub.read(cx).mock(&root).is_some() {
            return vec![Entry::Item(MenuItem::new("Stop Mock Server", move |_, cx| {
                let _ = page.update(cx, |it, cx| {
                    it.hub.update(cx, |hub, cx| hub.stop_mock(&root, cx));
                });
            }))];
        }
        let (other, root2) = (page.clone(), root.clone());
        vec![
            Entry::Item(MenuItem::new("Start Mock Server", move |_, cx| {
                let _ = page.update(cx, |it, cx| it.start_mock(&root, None, cx));
            })),
            Entry::Item(MenuItem::new(
                "Start Mock Server with an OpenAPI Document…",
                move |window, cx| {
                    let root = root2.clone();
                    let _ = other.update(cx, |it, cx| it.choose_mock_document(root, window, cx));
                },
            )),
        ]
    }

    /// Use Mock's menu: the variable pointed here in an environment, or as
    /// a runtime variable, this session only.
    fn use_entries(&self, root: &Path, cx: &Context<Self>) -> Vec<Entry> {
        let hub = self.hub.clone();
        let Some(mock) = hub.read(cx).mock(root) else { return Vec::new() };
        let variable = mock.variable.clone();
        let note = format!("Point {{{{{variable}}}}} here, this session only");
        let mut entries = vec![Entry::Item(MenuItem::new(note, |_, _| {}).enabled(false))];
        let environments = self
            .collections
            .iter()
            .find(|it| it.root == root)
            .map(|it| it.environments.iter().map(|it| it.name.clone()).collect::<Vec<_>>())
            .unwrap_or_default();
        let choices = environments.into_iter().map(Some).chain([None]);
        for environment in choices {
            let title = environment.clone().unwrap_or_else(|| "As a Runtime Variable".into());
            let (hub, root, variable) = (hub.clone(), root.to_owned(), variable.clone());
            entries.push(Entry::Item(MenuItem::new(title, move |_, cx| {
                let environment = environment.clone();
                hub.update(cx, |it, cx| it.use_mock(&root, &variable, environment, cx));
            })));
        }
        entries
    }

    /// The strip under the tree while the chosen collection's mock runs.
    pub(crate) fn mock_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let root = self.collection()?.root.clone();
        let hub = self.hub.read(cx);
        let mock = hub.mock(&root)?;
        let (title, summary, url) = (mock.title(), mock.summary(), mock.url());
        let using = mock.using.is_some();
        let log: Vec<_> = mock.log.iter().rev().cloned().collect();
        let count = log.len();
        let copy = push("Copy URL", false, &theme)
            .debug_selector(|| "mock copy".into())
            .h(px(20.0))
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))
            });
        let stopping = root.clone();
        let stop = push("Stop", false, &theme)
            .debug_selector(|| "mock stop".into())
            .h(px(20.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                let root = stopping.clone();
                this.hub.update(cx, |it, cx| it.stop_mock(&root, cx));
            }));
        let use_root = root.clone();
        let use_button = if using {
            push("Stop Using Mock", false, &theme)
                .debug_selector(|| "mock use".into())
                .h(px(20.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let root = use_root.clone();
                    this.hub.update(cx, |it, cx| it.stop_using_mock(&root, cx));
                }))
        } else {
            push("Use Mock", false, &theme)
                .debug_selector(|| "mock use".into())
                .h(px(20.0))
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    let entries = this.use_entries(&use_root, cx);
                    this.open_menu(entries, event.position(), window, cx);
                }))
        };
        let log_button = push(format!("Log ({count})"), self.mock_log, &theme)
            .debug_selector(|| "mock log".into())
            .h(px(20.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.mock_log = !this.mock_log;
                cx.notify();
            }));
        let clearing = root.clone();
        let log_list = self.mock_log.then(|| {
            let lines: Vec<AnyElement> = log
                .iter()
                .take(100)
                .map(|entry| {
                    let tone = if entry.status < 400 { status::DONE } else { status::FAILED };
                    let seconds =
                        entry.time.duration_since(UNIX_EPOCH).map(|it| it.as_secs()).unwrap_or(0);
                    let time = jiff::Timestamp::from_second(i64::try_from(seconds).unwrap_or(0))
                        .map(crate::response::time)
                        .unwrap_or_default();
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(color(tone))
                                        .child(entry.status.to_string()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(format!("{} {}", entry.method, entry.target)),
                                )
                                .child(div().text_color(theme.text3).child(time)),
                        )
                        .child(div().text_color(theme.text3).child(entry.why()))
                        .into_any_element()
                })
                .collect();
            let none = lines
                .is_empty()
                .then(|| div().text_color(theme.text3).child("Nothing has been sent to it yet."));
            div()
                .id("mock log list")
                .debug_selector(|| "mock log list".into())
                .flex()
                .flex_col()
                .gap(px(4.0))
                .max_h(px(180.0))
                .overflow_y_scroll()
                .children(none)
                .children(lines)
                .child(
                    div().flex().child(
                        push("Clear", false, &theme)
                            .debug_selector(|| "mock clear".into())
                            .h(px(20.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let root = clearing.clone();
                                this.hub.update(cx, |it, cx| it.clear_mock_log(&root, cx));
                            })),
                    ),
                )
        });
        Some(
            div()
                .debug_selector(|| "mock strip".into())
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(4.0))
                .px(px(12.0))
                .py(px(6.0))
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(11.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().size(px(7.0)).rounded(px(4.0)).bg(color(status::DONE)))
                        .child(
                            div()
                                .debug_selector(|| "mock title".into())
                                .flex_1()
                                .font_weight(FontWeight::MEDIUM)
                                .child(title),
                        )
                        .child(copy)
                        .child(stop),
                )
                .child(
                    div()
                        .debug_selector(|| "mock summary".into())
                        .text_color(theme.text3)
                        .child(summary),
                )
                .child(div().flex().gap(px(6.0)).child(use_button).child(log_button))
                .children(log_list)
                .into_any_element(),
        )
    }
}
