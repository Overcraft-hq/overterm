//! A request's answer (Swift's `APIResponseView`): its status, where it went,
//! its body as text in a read-only editor (JSON indented), its headers, its
//! tests; the responses of the session, newest first, one shown again or
//! compared with the newest.

use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, FontWeight, Window, div, prelude::*, px,
};
use overterm_api::response::{format, format_duration, format_size, status_text};
use overterm_api_script::history::{self, Entry as Sent};
use overterm_editor::{EditorPane, Look, Options};
use overterm_window::{ChromeTheme, Entry, MenuItem, color, push, status};

use crate::hub::Ask;
use crate::request::RequestView;

/// The response's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseTab {
    Body,
    Headers,
    Tests,
}

/// What the response's text shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Showing {
    /// The last result.
    Latest,
    /// A response of the session, by its place newest first.
    Earlier(usize),
    /// What changed from that one to the newest.
    Difference(usize),
}

/// A response's time, as a menu says it: the computer's own clock.
pub fn time(at: jiff::Timestamp) -> String {
    at.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%H:%M:%S").to_string()
}

impl RequestView {
    /// The request as the editor holds it, saved or not.
    pub fn ask(&self) -> Ask {
        Ask {
            path: self.path.clone(),
            file: self.file.clone(),
            collection: self.collection.clone(),
        }
    }

    /// Sends the request; one that may change something, to a production
    /// environment, is asked first with the environment's name typed (Swift's
    /// `sendQuestion`).
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.kind != crate::form::Kind::Request {
            return;
        }
        let ask = self.ask();
        let method = self.file.method();
        let production = ask.collection.as_ref().and_then(|it| {
            let name = self.hub.read(cx).production(it)?;
            Some((name, it.name.clone()))
        });
        let Some((environment, collection)) = production.filter(|_| !crate::marks::reads(&method))
        else {
            return self.send_now(ask, cx);
        };
        let request = self.name();
        let asks = overterm_window::Confirmation {
            title: format!("Send {method} “{request}” to production?").into(),
            scope: Some(crate::marks::scope(&environment, &collection).into()),
            is_grave: true,
            lines: vec![
                format!(
                    "“{environment}” is a production environment. Type “{environment}” to send it."
                )
                .into(),
            ],
            typed: Some(environment.into()),
            button: "Send".into(),
            is_destructive: true,
            ..overterm_window::Confirmation::default()
        };
        let view = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
            if yes {
                let _ = view.update(cx, |it, cx| it.send_now(ask, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    fn send_now(&mut self, ask: Ask, cx: &mut Context<Self>) {
        self.showing = Showing::Latest;
        self.hub.update(cx, |it, cx| it.send(ask, cx));
    }

    /// The request as curl would send it, filled in now (Swift's `copyCurl`),
    /// or why not.
    pub fn curl(&self, cx: &gpui::App) -> Result<String, String> {
        let setup = self.hub.read(cx).setup(&self.ask());
        let context = crate::send::context(&setup);
        let plan = overterm_api::plan::make(&self.file, &context, &setup.boundary);
        plan.map(|it| it.curl()).map_err(|it| format!("Nothing copied: {it}"))
    }

    pub fn copy_curl(&mut self, cx: &mut Context<Self>) {
        match self.curl(cx) {
            Ok(line) => {
                let _ = self.window.update(cx, |it, cx| it.copy(line, cx));
                self.said = Some("Copied as cURL.".into());
            }
            Err(why) => self.said = Some(why),
        }
        cx.notify();
    }

    /// The JSON body indented, or the JSON's error said and the body left.
    pub fn prettify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.file.body_mode();
        let Some(block) = mode.block().filter(|_| mode == overterm_api::request::BodyMode::Json)
        else {
            self.said = Some("Only a JSON body is prettified.".into());
            return cx.notify();
        };
        let body = self.file.text_block(&block).unwrap_or_default().to_owned();
        if overterm_api::import::parse_json_fragment(&body).is_none() {
            self.said = Some("The body isn't JSON as it is: nothing changed.".into());
            return cx.notify();
        }
        let pretty = overterm_api::response::indent_json(&body);
        self.said = None;
        self.edit(|file| file.set_text(&block, Some(&pretty)), window, cx);
    }

    pub fn more_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let view = cx.weak_entity();
        let (one, two) = (view.clone(), view);
        vec![
            Entry::Item(MenuItem::new("Copy as cURL", move |_, cx| {
                let _ = one.update(cx, |it, cx| it.copy_curl(cx));
            })),
            Entry::Item(MenuItem::new("Prettify Body", move |window, cx| {
                let _ = two.update(cx, |it, cx| it.prettify(window, cx));
            })),
        ]
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        let root = self.collection.as_ref().map(|it| it.root.clone());
        self.hub.update(cx, |it, _| it.stop(&self.path, root.as_deref()));
    }

    pub fn is_sending(&self, cx: &gpui::App) -> bool {
        self.hub.read(cx).is_sending(&self.path)
    }

    pub fn sent(&self, cx: &gpui::App) -> Vec<Sent> {
        self.hub.read(cx).history.get(&self.path).cloned().unwrap_or_default()
    }

    /// The names the URL and headers use that nothing defines now.
    pub fn undefined_now(&self, cx: &gpui::App) -> Vec<String> {
        if self.kind != crate::form::Kind::Request {
            return Vec::new();
        }
        let setup = self.hub.read(cx).setup(&self.ask());
        overterm_api::plan::unresolved(&self.file, &crate::send::context(&setup))
    }

    /// The response's text and its language, as it is to show now.
    pub fn response_text(&self, cx: &gpui::App) -> Option<(String, Option<&'static str>)> {
        let hub = self.hub.read(cx);
        let list = hub.history.get(&self.path);
        match self.showing {
            Showing::Latest => {
                let result = hub.results.get(&self.path)?;
                match &result.response {
                    Some(response) => {
                        let (shown, _, is_json) = format(&response.body);
                        Some((shown, is_json.then_some("json")))
                    }
                    None => Some((result.error.clone().unwrap_or_default(), None)),
                }
            }
            Showing::Earlier(at) => {
                let sent = list?.get(at)?;
                let text = sent.error.clone().filter(|_| sent.status.is_none());
                Some((text.unwrap_or_else(|| sent.body.clone()), Some("json")))
            }
            Showing::Difference(at) => {
                let list = list?;
                let (older, newer) = (list.get(at)?, list.first()?);
                let unified = history::difference(older, newer, time);
                let text = if unified.text.is_empty() {
                    "The same as the newest.".to_owned()
                } else {
                    unified.text
                };
                Some((text, Some("diff")))
            }
        }
    }

    /// The Schema tab's words: the schema as text, or what stands in for it.
    pub fn schema_words(&self, cx: &gpui::App) -> (String, bool) {
        use crate::graphql::Known;
        match self.hub.read(cx).schema(&self.ask()) {
            Err(_) => ("Set the URL, then Refresh.".into(), false),
            Ok((_, None)) => ("Set the URL, then Refresh.".into(), false),
            Ok((_, Some(Known::Reading))) => ("Reading the schema…".into(), false),
            Ok((_, Some(Known::Failed(why)))) => {
                (format!("Couldn't read the schema: {why}"), false)
            }
            Ok((_, Some(Known::Read(schema)))) => (crate::graphql::text(&schema), true),
        }
    }

    /// The schema read, where the Schema tab shows and it wasn't yet.
    pub fn read_schema(&mut self, again: bool, cx: &mut Context<Self>) {
        let ask = self.ask();
        self.hub.update(cx, |it, cx| it.read_schema(&ask, again, cx));
    }

    fn show_schema(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab != crate::form::Tab::Schema {
            return;
        }
        let (text, is_schema) = self.schema_words(cx);
        if !is_schema {
            self.schema = None;
            return;
        }
        match &self.schema {
            Some(editor) => {
                if *editor.read(cx).text() != *text.as_str() {
                    editor.update(cx, |it, cx| it.set_text(text, window, cx));
                }
            }
            None => {
                let options = Options {
                    name: "Schema".into(),
                    language: overterm_syntax::Language::named("graphql"),
                    read_only: true,
                    breadcrumb: false,
                    ..Options::default()
                };
                let editor =
                    cx.new(|cx| EditorPane::with_text(text, options, Look::default(), window, cx));
                self.schema = Some(editor);
            }
        }
    }

    /// The response's editor, made or given its text again.
    pub(crate) fn show_response(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.undefined = self.undefined_now(cx);
        self.show_schema(window, cx);
        let Some((text, language)) = self.response_text(cx) else {
            self.response = None;
            return cx.notify();
        };
        let language = language.and_then(overterm_syntax::Language::named);
        match &self.response {
            Some(editor) => {
                let same = *editor.read(cx).text() == *text.as_str();
                editor.update(cx, |it, cx| {
                    if !same {
                        it.set_text(text, window, cx);
                    }
                    it.set_language(language, cx);
                });
            }
            None => {
                let options = Options {
                    name: "Response".into(),
                    language,
                    read_only: true,
                    breadcrumb: false,
                    ..Options::default()
                };
                let editor =
                    cx.new(|cx| EditorPane::with_text(text, options, Look::default(), window, cx));
                self.response = Some(editor);
            }
        }
        cx.notify();
    }

    pub fn show(&mut self, showing: Showing, window: &mut Window, cx: &mut Context<Self>) {
        self.showing = showing;
        self.response_tab = ResponseTab::Body;
        self.show_response(window, cx);
    }

    fn history_entries(&self, compare: bool, cx: &Context<Self>) -> Vec<Entry> {
        let view = cx.weak_entity();
        let list = self.sent(cx);
        let from = usize::from(compare);
        list.iter()
            .enumerate()
            .skip(from)
            .map(|(at, sent)| {
                let view = view.clone();
                let showing = if compare { Showing::Difference(at) } else { Showing::Earlier(at) };
                let title = sent.title(time);
                let checked = self.showing == showing
                    || (!compare && at == 0 && self.showing == Showing::Latest);
                Entry::Item(
                    MenuItem::new(title, move |window, cx| {
                        let _ = view.update(cx, |it, cx| {
                            let showing = if showing == Showing::Earlier(0) {
                                Showing::Latest
                            } else {
                                showing
                            };
                            it.show(showing, window, cx);
                        });
                    })
                    .checked(checked),
                )
            })
            .collect()
    }

    /// The status line, the history's menus, the tabs.
    fn response_head(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let hub = self.hub.read(cx);
        let result = hub.results.get(&self.path);
        let count = hub.history.get(&self.path).map_or(0, Vec::len);
        let sending = hub.is_sending(&self.path);
        let mut line = div().flex().items_center().gap(px(8.0)).min_w_0();
        if sending {
            line = line.child(div().text_color(theme.text2).child("Sending…"));
        } else if let Some(result) = result {
            match &result.response {
                Some(response) => {
                    let tone = if response.status < 400 { status::DONE } else { status::FAILED };
                    let words = format!("{} {}", response.status, status_text(response.status));
                    line = line
                        .child(
                            div()
                                .debug_selector(|| "status".into())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color(tone))
                                .child(words),
                        )
                        .child(
                            div().text_color(theme.text2).child(format_duration(response.duration)),
                        )
                        .child(
                            div().text_color(theme.text2).child(format_size(response.body.len())),
                        );
                }
                None => {
                    let error = result.error.clone().unwrap_or_else(|| "No response".into());
                    line = line.child(div().text_color(theme.orange_text).child(error));
                }
            }
            if let Some(plan) = &result.plan {
                let place = match &result.environment_name {
                    Some(name) => format!("{} {} · {name}", plan.method, plan.url),
                    None => format!("{} {}", plan.method, plan.url),
                };
                line = line.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_color(theme.text3)
                        .child(place),
                );
            }
        }
        let tabs = [ResponseTab::Body, ResponseTab::Headers, ResponseTab::Tests].map(|tab| {
            let words = match tab {
                ResponseTab::Body => "Body".to_owned(),
                ResponseTab::Headers => "Headers".to_owned(),
                ResponseTab::Tests => match result.filter(|it| !it.tests.is_empty()) {
                    Some(result) => format!("Tests {}/{}", result.passed(), result.tests.len()),
                    None => "Tests".to_owned(),
                },
            };
            div()
                .id(words.clone())
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .when(self.response_tab == tab, |it| it.bg(theme.row_selected))
                .when(self.response_tab != tab, |it| it.text_color(theme.text2))
                .child(words)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.response_tab = tab;
                    cx.notify();
                }))
        });
        let history = (count > 0).then(|| {
            push(format!("History {count}"), false, &theme)
                .debug_selector(|| "history".into())
                .h(px(20.0))
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    let entries = this.history_entries(false, cx);
                    this.open_menu(entries, event, window, cx);
                }))
        });
        let compare = (count > 1).then(|| {
            push("Compare", false, &theme).debug_selector(|| "compare".into()).h(px(20.0)).on_click(
                cx.listener(|this, event: &ClickEvent, window, cx| {
                    let entries = this.history_entries(true, cx);
                    this.open_menu(entries, event, window, cx);
                }),
            )
        });
        let showing = match self.showing {
            Showing::Latest => None,
            Showing::Earlier(_) => Some("an earlier response"),
            Showing::Difference(_) => Some("compared with the newest"),
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.0))
            .px(px(10.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme.border)
            .child(line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .children(tabs)
                    .child(div().flex_1())
                    .children(showing.map(|it| div().text_color(theme.text3).child(it)))
                    .children(history)
                    .children(compare),
            )
            .into_any_element()
    }

    fn headers_list(&self, theme: &ChromeTheme, cx: &gpui::App) -> AnyElement {
        let hub = self.hub.read(cx);
        let headers = match self.showing {
            Showing::Earlier(at) => {
                hub.history.get(&self.path).and_then(|it| it.get(at)).map(|it| it.headers.clone())
            }
            _ => hub
                .results
                .get(&self.path)
                .and_then(|it| it.response.as_ref())
                .map(|it| it.headers.clone()),
        }
        .unwrap_or_default();
        let lines = headers.into_iter().map(|(name, value)| {
            div()
                .flex()
                .gap(px(8.0))
                .child(div().w(px(200.0)).flex_none().text_color(theme.text2).child(name))
                .child(div().flex_1().min_w_0().child(value))
        });
        div()
            .id("response headers")
            .size_full()
            .p(px(10.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .overflow_y_scroll()
            .children(lines)
            .into_any_element()
    }

    fn tests_list(&self, theme: &ChromeTheme, cx: &gpui::App) -> AnyElement {
        let tests = self
            .hub
            .read(cx)
            .results
            .get(&self.path)
            .map(|it| it.tests.clone())
            .unwrap_or_default();
        let none = tests
            .is_empty()
            .then(|| div().text_color(theme.text3).child("No tests or assertions."));
        let lines = tests.into_iter().map(|test| {
            let (mark, tone) =
                if test.passed { ("✓", status::DONE) } else { ("✗", status::FAILED) };
            div()
                .flex()
                .gap(px(6.0))
                .child(div().text_color(color(tone)).child(mark))
                .child(test.name)
                .children(test.error.map(|it| div().text_color(theme.text3).child(it)))
        });
        div()
            .id("response tests")
            .size_full()
            .p(px(10.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .overflow_y_scroll()
            .children(none)
            .children(lines)
            .into_any_element()
    }

    /// The response half, where there is anything to show.
    pub(crate) fn response_half(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let has = self.response.is_some() || self.is_sending(cx);
        if !has {
            return None;
        }
        let head = self.response_head(cx);
        let body = match self.response_tab {
            ResponseTab::Body => match &self.response {
                Some(editor) => div().size_full().child(editor.clone()).into_any_element(),
                None => div().into_any_element(),
            },
            ResponseTab::Headers => self.headers_list(&theme, cx),
            ResponseTab::Tests => self.tests_list(&theme, cx),
        };
        Some(
            div()
                .flex()
                .flex_col()
                .h(gpui::relative(0.5))
                .flex_none()
                .border_t_1()
                .border_color(theme.border)
                .child(head)
                .child(div().flex_1().min_h_0().child(body))
                .into_any_element(),
        )
    }
}
