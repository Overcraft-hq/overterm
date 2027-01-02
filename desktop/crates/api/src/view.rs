//! The page drawn: its head, the tree, the requests open; a request's form;
//! and the page's keys.

use gpui::{
    AnyElement, ClickEvent, Context, Entity, Focusable as _, FontWeight, KeyDownEvent, Window, div,
    prelude::*, px,
};
use overterm_field::Field;
use overterm_resource_list::{self as resource_list, filter_box};
use overterm_window::{ChromeTheme, Icon, button, push};

use crate::form::{Kind, PATH, Tab};
use crate::page::{ApiPage, Seen, method_color};
use crate::request::{RequestView, Shown};
use crate::tree::Node;

impl ApiPage {
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A field in the page (the filter, a name) has its own keys.
        if !self.focus.is_focused(window) {
            return;
        }
        let keys = &event.keystroke;
        let chosen = self.chosen().cloned();
        if keys.modifiers == gpui::Modifiers::secondary_key(cx)
            && keys.key == "enter"
            && let Some(Node::Request(path)) = &chosen
        {
            // ⌘↩ is the tree's: the request opened and sent.
            let request = self.open(path, window, cx);
            request.update(cx, |it, cx| it.send(window, cx));
            cx.stop_propagation();
            return;
        }
        if !keys.modifiers.modified() {
            let done = match (keys.key.as_str(), chosen) {
                ("backspace" | "delete", Some(node)) if !matches!(node, Node::Collection(_)) => {
                    self.ask_delete(node, window, cx);
                    true
                }
                ("/", _) => {
                    window.focus(&self.filter.focus_handle(cx), cx);
                    true
                }
                ("r", _) => {
                    self.read(cx);
                    true
                }
                _ => false,
            };
            if done {
                cx.stop_propagation();
                return;
            }
        }
        if resource_list::key(self, event, window, cx) {
            cx.stop_propagation();
        }
    }

    /// The environment Send uses for the chosen line's collection, as a chip.
    fn environment_chip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let collection = self.collection()?.clone();
        let theme = self.theme;
        let words = crate::marks::chip_words(&self.hub, &collection, cx);
        let chip = push(words, false, &theme)
            .debug_selector(|| "environment".into())
            .h(px(22.0))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let entries = this.environment_entries(&collection, cx);
                let at = event.position();
                let _ = this.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
            }));
        Some(chip.into_any_element())
    }

    pub(crate) fn environment_entries(
        &self,
        collection: &overterm_api::collection::Collection,
        cx: &mut Context<Self>,
    ) -> Vec<overterm_window::Entry> {
        let now = self.hub.read(cx).environment(collection);
        let mut names: Vec<Option<String>> = vec![None];
        names.extend(collection.environments.iter().map(|it| Some(it.name.clone())));
        names
            .into_iter()
            .map(|name| {
                let label = name.clone().unwrap_or_else(|| "No Environment".into());
                let checked = name == now;
                let (hub, root) = (self.hub.clone(), collection.root.clone());
                overterm_window::Entry::Item(
                    overterm_window::MenuItem::new(label, move |_, cx| {
                        let name = name.clone();
                        hub.update(cx, |it, cx| it.pick(&root, name, cx));
                    })
                    .checked(checked),
                )
            })
            .chain(crate::marks::mark_entries(&self.hub, collection, cx))
            .collect()
    }

    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let title = div().font_weight(FontWeight::SEMIBOLD).text_size(px(13.0)).child("API Client");
        let reload = button("reload", Icon::REFRESH, px(22.0), "Reload", &theme)
            .on_click(cx.listener(|this, _, _, cx| this.read(cx)));
        let filter = filter_box(&self.filter, Icon::SEARCH, &theme).w(px(160.0));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(8.0))
            .child(title)
            .child(div().flex_1())
            .children(self.environment_chip(cx))
            .child(filter)
            .child(reload)
    }

    fn empty(&self, theme: &ChromeTheme, cx: &mut Context<Self>) -> AnyElement {
        let is_on = self.hub.read(cx).wishes.is_on;
        let words = match (&self.seen, is_on) {
            (_, false) => "The API client is off in Settings ▸ API Client.",
            (Seen::NoCheckout, _) => "The tab in front is in no checkout.",
            (Seen::Reading, _) => "Reading the checkout…",
            (Seen::Nothing, _) => "",
            (Seen::Read, _) => "No Bruno collection in this checkout (a bruno.json).",
        };
        let found = (self.seen == Seen::Read && is_on && !self.found.is_empty()).then(|| {
            let rows = self.found.iter().enumerate().map(|(at, source)| {
                let source = source.clone();
                push(source.title(), false, theme)
                    .debug_selector(move || format!("import found {at}"))
                    .on_click(cx.listener(move |this, _, _, cx| this.import_found(&source, cx)))
            });
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(div().text_color(theme.text2).child("Found here, to import:"))
                .children(rows)
        });
        let offers = (self.seen == Seen::Read && is_on && self.top.is_some()).then(|| {
            div()
                .flex()
                .gap(px(8.0))
                .child(
                    push("New Collection…", true, theme)
                        .debug_selector(|| "new collection".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.ask_name(crate::manage::Naming::Collection, window, cx)
                        })),
                )
                .child(
                    push("Import…", false, theme).debug_selector(|| "import".into()).on_click(
                        cx.listener(|this, _, window, cx| this.choose_import(window, cx)),
                    ),
                )
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .items_center()
            .justify_center()
            .px(px(16.0))
            .text_color(theme.text2)
            .child(words)
            .children(found)
            .children(offers)
            .into_any_element()
    }

    /// A tab a request, the shown one marked; × closes one.
    fn request_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let run = self.run.as_ref().map(|(run, _)| {
            let title = format!("Run: {}", run.read(cx).title);
            div()
                .id("run tab")
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .when(self.shows_run, |it| it.bg(theme.row_selected))
                .child(title)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.shows_run = true;
                    this.shows_mcp = false;
                    cx.notify();
                }))
        });
        let mcp = self.shows_mcp.then(|| {
            let name = self.hub.read(cx).mcp.picked().map(|it| it.name.clone()).unwrap_or_default();
            div()
                .id("mcp tab")
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .bg(theme.row_selected)
                .child(format!("MCP: {name}"))
        });
        let tabs = self.requests.iter().enumerate().map(|(at, request)| {
            let request = request.read(cx);
            let unsaved = if request.is_unsaved(cx) { " •" } else { "" };
            let name = format!("{}{unsaved}", request.name());
            let is_shown = self.request == Some(at) && !self.shows_run;
            let close = button(("close request", at), Icon::CLOSE, px(16.0), "Close", &theme)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.close_request(at, window, cx)),
                );
            div()
                .id(("request tab", at))
                .flex()
                .items_center()
                .gap(px(4.0))
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .when(is_shown, |it| it.bg(theme.row_selected))
                .child(name)
                .child(close)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.request = Some(at);
                    this.shows_run = false;
                    this.shows_mcp = false;
                    if let Some(request) = this.requests.get(at) {
                        let focus = request.read(cx).focus.clone();
                        window.focus(&focus, cx);
                    }
                    cx.notify();
                }))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(5.0))
            .border_b_1()
            .border_color(theme.border)
            .overflow_hidden()
            .children(run)
            .children(mcp)
            .children(tabs)
    }

    /// The name being typed, over the tree's foot.
    fn naming_line(&self) -> Option<AnyElement> {
        let (naming, field, _) = self.naming.as_ref()?;
        let theme = self.theme;
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .px(px(12.0))
                .py(px(6.0))
                .border_t_1()
                .border_color(theme.border)
                .child(div().flex_none().text_color(theme.text3).child(naming.title()))
                .child(boxed(field, &theme).flex_1().min_w_0())
                .into_any_element(),
        )
    }
}

impl Render for ApiPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let empty = self.empty(&theme, cx);
        let list = resource_list::list(self, "api", Some(empty), window, cx);
        let said = self.said.clone().map(|it| {
            div()
                .flex_none()
                .px(px(12.0))
                .py(px(4.0))
                .text_size(px(11.0))
                .text_color(theme.text3)
                .child(it)
        });
        let tree = div()
            .id("api page")
            .track_focus(&self.focus)
            .key_context("ApiClient")
            .on_key_down(cx.listener(Self::key))
            .h_full()
            .flex()
            .flex_col()
            .child(self.head(cx))
            .child(div().flex_none().h(px(1.0)).w_full().bg(theme.border))
            .child(div().flex_1().min_h_0().child(list))
            .children(self.mock_strip(cx))
            .child(self.mcp_section(cx))
            .children(self.naming_line())
            .children(said);
        let shown: Option<gpui::AnyView> = match (&self.run, self.shows_run, &self.mcp_view) {
            (_, false, Some(mcp)) if self.shows_mcp => Some(mcp.clone().into()),
            (Some((run, _)), true, _) => Some(run.clone().into()),
            _ => self.request.and_then(|at| self.requests.get(at)).cloned().map(Into::into),
        };
        let body =
            div().size_full().flex().bg(theme.term).text_color(theme.text).text_size(px(12.0));
        match shown {
            None => body.child(tree.flex_1()),
            Some(request) => body
                .child(tree.w(px(320.0)).flex_none())
                .child(div().w(px(1.0)).h_full().flex_none().bg(theme.border))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(self.request_tabs(cx))
                        .child(div().flex_1().min_h_0().child(request)),
                ),
        }
    }
}

/// A field in a box.
fn boxed(field: &Entity<Field>, theme: &ChromeTheme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .h(px(24.0))
        .px(px(6.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(theme.menu_edge)
        .bg(theme.term)
        .child(div().flex_1().min_w_0().child(field.clone()))
}

impl RequestView {
    /// The address's field, boxed. ⌘↩ in it is the view's — Send, Connect or
    /// Invoke —, taken before the field takes it as Return.
    fn url_box(&self, cx: &mut Context<Self>) -> gpui::Div {
        boxed(&self.url, &self.theme).flex_1().min_w_0().capture_key_down(cx.listener(
            |this, event: &gpui::KeyDownEvent, window, cx| {
                let keys = &event.keystroke;
                if keys.key == "enter" && keys.modifiers == gpui::Modifiers::secondary_key(cx) {
                    cx.stop_propagation();
                    this.send(window, cx);
                }
            },
        ))
    }

    /// Method, URL, the environment, and the text's switch.
    fn address_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let method = self.file.method();
        let method_button = div()
            .id("method")
            .debug_selector(|| "method".into())
            .flex_none()
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(method_color(&method, &theme))
            .hover(|it| it.bg(theme.row_hovered))
            .child(method)
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                let entries = this.method_entries(cx);
                this.open_menu(entries, event, window, cx);
            }));
        let environment = self.collection.clone().map(|collection| {
            let words = crate::marks::chip_words(&self.hub, &collection, cx);
            push(words, false, &theme)
                .debug_selector(|| "request environment".into())
                .h(px(22.0))
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    let entries = this.environment_entries(cx);
                    this.open_menu(entries, event, window, cx);
                }))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(6.0))
            .when(self.is_grpc(), |it| {
                it.child(self.grpc_label())
                    .child(self.url_box(cx))
                    .child(self.grpc_method_button(cx))
            })
            .when(self.kind == Kind::Request && !self.is_websocket() && !self.is_grpc(), |it| {
                it.child(method_button).child(self.url_box(cx))
            })
            .when(self.is_websocket(), |it| {
                it.child(self.websocket_label()).child(self.url_box(cx))
            })
            .when(self.kind != Kind::Request, |it| {
                it.child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(self.name()))
            })
            .children(environment)
            .children(self.send_button(cx))
            .child(self.source_switch(cx))
            .child(button("request more", Icon::MORE, px(22.0), "More", &theme).on_click(
                cx.listener(|this, event: &ClickEvent, window, cx| {
                    let entries = this.more_entries(cx);
                    this.open_menu(entries, event, window, cx);
                }),
            ))
    }

    /// Send, or Stop while it goes.
    fn send_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.kind != Kind::Request {
            return None;
        }
        if self.is_websocket() {
            return Some(self.connect_button(cx));
        }
        if self.is_grpc() {
            return Some(self.invoke_button(cx));
        }
        let theme = self.theme;
        let button = if self.is_sending(cx) {
            push("Stop", false, &theme)
                .debug_selector(|| "stop".into())
                .h(px(22.0))
                .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
        } else {
            push("Send", true, &theme)
                .debug_selector(|| "send".into())
                .h(px(22.0))
                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
        };
        Some(button.into_any_element())
    }

    /// What the URL and headers use that nothing defines, under the address;
    /// else what the last thing done said.
    fn undefined_line(&self) -> Option<AnyElement> {
        let words = if self.undefined.is_empty() {
            self.said.clone()?
        } else {
            let names: Vec<String> =
                self.undefined.iter().map(|it| format!("{{{{{it}}}}}")).collect();
            format!("Not defined: {}", names.join(", "))
        };
        Some(
            div()
                .flex_none()
                .px(px(12.0))
                .pb(px(4.0))
                .text_size(px(11.0))
                .text_color(self.theme.orange_text)
                .debug_selector(|| "undefined".into())
                .child(words)
                .into_any_element(),
        )
    }

    fn source_switch(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let words = if self.shows_source { "Form" } else { "Text" };
        push(words, false, &theme)
            .debug_selector(|| "source".into())
            .h(px(22.0))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_source(window, cx)))
    }

    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let tabs = Tab::of(self.kind, &self.file).into_iter().map(|tab| {
            let count = tab.count(&self.file);
            let words =
                if count > 0 { format!("{} {count}", tab.title()) } else { tab.title().to_owned() };
            div()
                .id(tab.title())
                .debug_selector(move || format!("tab {}", tab.title()))
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .when(self.tab == tab, |it| it.bg(theme.row_selected))
                .when(self.tab != tab, |it| it.text_color(theme.text2))
                .child(words)
                .on_click(cx.listener(move |this, _, window, cx| this.show_tab(tab, window, cx)))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.0))
            .px(px(8.0))
            .py(px(4.0))
            .border_b_1()
            .border_color(theme.border)
            .overflow_hidden()
            .children(tabs)
    }

    /// What picks the tab's mode, where it has one: the body's, the auth's.
    fn mode_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let (words, is_body) = match self.tab {
            Tab::Body => (self.file.body_mode().title(), true),
            Tab::Auth => (crate::form::auth_mode(&self.file, self.kind).title(), false),
            _ => return None,
        };
        let picker = push(words, false, &theme)
            .debug_selector(|| "mode".into())
            .h(px(22.0))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let entries = if is_body { this.body_entries(cx) } else { this.auth_entries(cx) };
                this.open_menu(entries, event, window, cx);
            }));
        let offer = (!is_body).then(|| self.secret_offer(cx)).flatten().map(|offer| {
            let line = div()
                .debug_selector(|| "secret offer".into())
                .text_size(px(11.0))
                .text_color(theme.orange_text);
            match offer.environment {
                Some(environment) => div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(line.child("Written into the .bru file as it is, and committed with it."))
                    .child(
                        push(format!("Move to a Secret of “{environment}”"), false, &theme)
                            .debug_selector(|| "move to secret".into())
                            .h(px(20.0))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.move_to_secret(window, cx)),
                            ),
                    ),
                None => div().child(line.child(
                    "Written into the .bru file as it is. Pick an environment to keep it in the secret store instead.",
                )),
            }
        });
        Some(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(4.0))
                .px(px(10.0))
                .py(px(6.0))
                .child(div().flex().child(picker))
                .children(offer)
                .into_any_element(),
        )
    }

    fn rows(
        &self,
        at: usize,
        block: &str,
        rows: &[crate::request::Row],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let is_path = block == PATH;
        let lines = rows.iter().enumerate().map(|(row_at, row)| {
            let tick = div()
                .id(("tick", at * 1000 + row_at))
                .flex_none()
                .w(px(16.0))
                .h(px(16.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(theme.menu_edge)
                .when(row.enabled, |it| it.bg(theme.accent))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.toggle_row(at, row_at, window, cx)),
                );
            let key: AnyElement = if is_path {
                div()
                    .w(px(180.0))
                    .flex_none()
                    .child(row.key.read(cx).text().to_owned())
                    .into_any_element()
            } else {
                boxed(&row.key, &theme).w(px(180.0)).flex_none().into_any_element()
            };
            let secret =
                (self.kind == Kind::Environment && block == crate::form::VARS).then(|| {
                    let name = row.key.read(cx).text().to_owned();
                    push("Secret", false, &theme)
                        .debug_selector(move || format!("make secret {row_at}"))
                        .h(px(20.0))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.make_secret(&name, window, cx)
                        }))
                });
            let remove =
                button(("remove row", at * 1000 + row_at), Icon::CLOSE, px(18.0), "Remove", &theme)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.remove_row(at, row_at, window, cx)
                    }));
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .when(!is_path, |it| it.child(tick))
                .child(key)
                .child(boxed(&row.value, &theme).flex_1().min_w_0())
                .children(secret)
                .when(!is_path, |it| it.child(remove))
        });
        let add = (!is_path).then(|| {
            push("Add", false, &theme)
                .debug_selector(move || format!("add row {at}"))
                .h(px(22.0))
                .w(px(60.0))
                .on_click(cx.listener(move |this, _, window, cx| this.add_row(at, window, cx)))
        });
        div().flex().flex_col().gap(px(4.0)).children(lines).children(add).into_any_element()
    }

    /// An environment's secrets: names, "in the keychain", and the way back.
    fn secrets(&self, names: &[String], cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let lines = names.iter().enumerate().map(|(at, name)| {
            let plain = name.clone();
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().w(px(180.0)).flex_none().child(name.clone()))
                .child(div().flex_1().text_color(theme.text3).child("•••• in the keychain"))
                .child(
                    push("Not Secret", false, &theme)
                        .debug_selector(move || format!("make plain {at}"))
                        .h(px(20.0))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.make_plain(&plain, window, cx)
                        })),
                )
        });
        let none = names.is_empty().then(|| div().text_color(theme.text3).child("None."));
        div().flex().flex_col().gap(px(4.0)).children(lines).children(none).into_any_element()
    }

    fn parts(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let can_send = self.is_grpc() && self.grpc_can_send(cx);
        let parts: Vec<AnyElement> = self
            .shown
            .iter()
            .enumerate()
            .map(|(at, shown)| {
                let title = match shown {
                    Shown::Secrets { .. } => crate::form::Part::Secrets.title(),
                    _ => crate::form::Part::Pairs(shown.block().to_owned()).title(),
                };
                let header = (!title.is_empty())
                    .then(|| div().text_size(px(11.0)).text_color(theme.text3).child(title));
                // An open stream's message: sent with its own Send.
                let sends = crate::form::grpc_message_index(shown.block())
                    .filter(|_| can_send)
                    .map(|index| {
                        let name = self.file.grpc_messages().get(index).map(|it| it.name.clone());
                        div()
                            .flex()
                            .items_center()
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(div().flex_1().child(name.unwrap_or_default()))
                            .child(
                                push("Send", false, &theme)
                                    .debug_selector(move || format!("grpc send {index}"))
                                    .h(px(20.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send_grpc_message(index, cx)
                                    })),
                            )
                    });
                let body = match shown {
                    Shown::Secrets { names } => self.secrets(names, cx),
                    Shown::Rows { block, rows } => {
                        if *block == PATH && rows.is_empty() {
                            return div().into_any_element();
                        }
                        self.rows(at, block, rows, cx)
                    }
                    Shown::Text { editor, .. } => div()
                        .flex_1()
                        .min_h(px(120.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(theme.border)
                        .overflow_hidden()
                        .child(editor.clone())
                        .into_any_element(),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .when(matches!(shown, Shown::Text { .. }), |it| it.flex_1().min_h_0())
                    .children(header)
                    .children(sends)
                    .child(body)
                    .into_any_element()
            })
            .collect();
        if self.tab == Tab::Schema {
            return self.schema_part(cx);
        }
        if self.tab == Tab::Settings {
            return self.settings_part(cx);
        }
        let none = parts.is_empty().then(|| {
            let words = match self.tab {
                Tab::Body => "This request sends no body.",
                Tab::Auth => "No auth of its own.",
                _ => "",
            };
            div().text_color(theme.text3).child(words)
        });
        div()
            .id("parts")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .px(px(10.0))
            .py(px(8.0))
            .overflow_y_scroll()
            .children(parts)
            .children(none)
            .into_any_element()
    }
}

impl RequestView {
    /// The Settings tab (Swift's `settings`): Bruno's own keys in the file's
    /// settings block — encode the URL, the timeout, redirects — and the
    /// host's certificate, let through for this collection or checked.
    fn settings_part(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let wishes = self.hub.read(cx).wishes;
        let note = |words: String| div().text_size(px(11.0)).text_color(theme.text3).child(words);
        let label = |words: &str| div().w(px(110.0)).flex_none().child(words.to_owned());
        let tick = |on: bool| if on { "☑" } else { "☐" };
        let encodes = self.file.encodes_url();
        let encode = push(format!("{} Encode the URL", tick(encodes)), false, &theme)
            .debug_selector(|| "encode url".into())
            .h(px(22.0))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.edit(|file| file.set_encodes_url(!encodes), window, cx);
            }));
        let redirects = match self.file.follows_redirects() {
            None if wishes.follow_redirects => "App's — follow",
            None => "App's — don't follow",
            Some(true) => "Follow",
            Some(false) => "Don't follow",
        };
        let redirects = push(redirects, false, &theme)
            .debug_selector(|| "redirects".into())
            .h(px(22.0))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                let entries = this.redirect_entries(cx);
                this.open_menu(entries, event, window, cx);
            }));
        let host = self.secure_host(cx).filter(|_| self.collection.is_some());
        let certificate = match host {
            Some(host) => {
                let root = self.collection.as_ref().map(|it| it.root.clone()).unwrap_or_default();
                let excepted = self.hub.read(cx).tls().is_relaxed(&host, &root);
                let words = format!(
                    "{} Don't check {host}'s TLS certificate in this collection",
                    tick(excepted)
                );
                let said = if wishes.verify_tls {
                    "For a server with a self-signed certificate. Kept on this machine, not in the collection; every other host is checked."
                } else {
                    "Settings ▸ API Client checks no certificate at all now."
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div().flex().child(
                            push(words, false, &theme)
                                .debug_selector(|| "tls exception".into())
                                .h(px(22.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_host_excepted(!excepted, cx)
                                })),
                        ),
                    )
                    .child(note(said.into()))
            }
            None => div().child(note(
                "TLS certificates are checked as Settings ▸ API Client says; an HTTPS host can be let through here, for this collection."
                    .into(),
            )),
        };
        div()
            .id("settings")
            .debug_selector(|| "settings".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(10.0))
            .overflow_y_scroll()
            .child(div().flex().child(encode))
            .child(note(
                "Spaces and characters a URL can't hold are percent-encoded before it is sent."
                    .into(),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(label("Timeout"))
                    .child(boxed(&self.timeout, &theme).w(px(140.0)))
                    .child(div().text_color(theme.text3).child("ms")),
            )
            .child(div().flex().items_center().gap(px(8.0)).child(label("Redirects")).child(redirects))
            .child(note(
                "Kept in the file's settings block, as Bruno keeps them; empty, the app's from Settings ▸ API Client."
                    .into(),
            ))
            .child(div().h(px(1.0)).bg(theme.border))
            .child(certificate)
            .into_any_element()
    }

    pub(crate) fn redirect_entries(&self, cx: &Context<Self>) -> Vec<overterm_window::Entry> {
        let wishes = self.hub.read(cx).wishes;
        let now = self.file.follows_redirects();
        let app =
            if wishes.follow_redirects { "App's — follow" } else { "App's — don't follow" };
        [(app, None), ("Follow", Some(true)), ("Don't follow", Some(false))]
            .into_iter()
            .map(|(title, follows)| {
                let view = cx.weak_entity();
                overterm_window::Entry::Item(
                    overterm_window::MenuItem::new(title, move |window, cx| {
                        let _ = view.update(cx, |it, cx| {
                            it.edit(|file| file.set_follows_redirects(follows), window, cx);
                        });
                    })
                    .checked(now == follows),
                )
            })
            .collect()
    }

    /// The schema, or what stands in for it, and Refresh.
    fn schema_part(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let refresh = push("Refresh", false, &theme)
            .debug_selector(|| "refresh schema".into())
            .h(px(22.0))
            .w(px(80.0))
            .on_click(cx.listener(|this, _, _, cx| this.read_schema(true, cx)));
        let body = match &self.schema {
            Some(editor) => div()
                .flex_1()
                .min_h_0()
                .rounded(px(5.0))
                .border_1()
                .border_color(theme.border)
                .overflow_hidden()
                .child(editor.clone())
                .into_any_element(),
            None => div().text_color(theme.text3).child(self.schema_words(cx).0).into_any_element(),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(8.0))
            .child(refresh)
            .child(body)
            .into_any_element()
    }
}

impl Render for RequestView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let root = div()
            .id("request")
            .track_focus(&self.focus)
            .key_context("OvertermEditor")
            .size_full()
            .flex()
            .flex_col();
        let root = self.actions(root, cx);
        if let Some(problem) = self.problem.clone() {
            return root.child(div().p(px(12.0)).text_color(theme.orange_text).child(problem));
        }
        if !self.is_read(cx) {
            return root.child(div().p(px(12.0)).text_color(theme.text3).child("Reading…"));
        }
        let root = root.child(self.address_bar(cx)).children(self.undefined_line());
        let response = if self.is_websocket() {
            Some(self.transcript_half(cx))
        } else if self.is_grpc() {
            self.grpc_half(cx)
        } else {
            self.response_half(cx)
        };
        if self.shows_source {
            return root
                .child(div().flex_1().min_h_0().child(self.editor.clone()))
                .children(response);
        }
        let mode = if self.tab == Tab::Message && self.is_grpc() {
            Some(self.grpc_bar(cx))
        } else if self.tab == Tab::Message {
            Some(self.message_bar(cx))
        } else {
            self.mode_bar(cx)
        };
        root.child(self.tabs(cx)).children(mode).child(self.parts(cx)).children(response)
    }
}
