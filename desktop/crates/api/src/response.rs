//! A request's answer (Swift's `APIResponseView`): its status, where it went,
//! its body as text in a read-only editor (JSON indented), its headers, its
//! tests; the responses of the session, newest first, one shown again or
//! compared with the newest.

use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, FontWeight, Window, div, prelude::*, px,
};
use overterm_api::example::Example;
use overterm_api::response::{
    BodyKind, StreamEvent, body_kind, format, format_duration, format_size, media_type,
    status_text, suggested_file_name,
};
use overterm_api_script::history::{self, Entry as Sent};
use overterm_editor::{EditorPane, Look, Options};
use overterm_window::{ChromeTheme, Entry, MenuItem, color, push, status};

use overterm_api_script::ScriptResponse;

use crate::hub::Ask;
use crate::request::RequestView;

/// The response's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseTab {
    Body,
    Headers,
    Tests,
    /// An event stream's events, one a row; only where the response is one.
    Events,
}

/// An event stream's line (Swift's `APIResponseView.streamSummary`): how many
/// events, how soon the first came, why it ended early.
pub fn stream_summary(count: usize, first: Option<f64>, end: Option<&str>) -> String {
    let mut parts = vec![format!("{count} event{}", if count == 1 { "" } else { "s" })];
    if let Some(first) = first {
        parts.push(format!("first after {}", format_duration(first)));
    }
    if let Some(end) = end {
        parts.push(end.to_owned());
    }
    parts.join(" · ")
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

/// The response's `Content-Type`, its media type alone.
fn media_of(response: &ScriptResponse) -> String {
    let found = response.headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("content-type"));
    found.map(|(_, value)| media_type(value)).unwrap_or_default()
}

fn kind_of(response: &ScriptResponse) -> BodyKind {
    body_kind(&media_of(response), &response.body)
}

fn file_name(response: &ScriptResponse) -> String {
    let disposition = response
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-disposition"))
        .map(|(_, value)| value.as_str());
    suggested_file_name(disposition, response.url.as_deref(), &media_of(response), &response.body)
}

/// A body that isn't text, said in words: what it is, and its size.
pub fn body_words(response: &ScriptResponse) -> String {
    let size = format_size(response.body.len());
    let media = media_of(response);
    let kind = if media.is_empty() { "of no type".to_owned() } else { media };
    match kind_of(response) {
        BodyKind::Image => format!("An image, {kind}, {size}"),
        BodyKind::Pdf => format!("A PDF, {size}"),
        _ => format!("Binary, {size}, {kind}: not shown as text"),
    }
}

/// The picture's format, by its type, else its first bytes.
fn picture_format(response: &ScriptResponse) -> Option<gpui::ImageFormat> {
    use gpui::ImageFormat;
    let body = &response.body;
    let by_type = match media_of(response).as_str() {
        "image/png" => Some(ImageFormat::Png),
        "image/jpeg" | "image/jpg" => Some(ImageFormat::Jpeg),
        "image/gif" => Some(ImageFormat::Gif),
        "image/webp" => Some(ImageFormat::Webp),
        "image/bmp" => Some(ImageFormat::Bmp),
        "image/tiff" => Some(ImageFormat::Tiff),
        _ => None,
    };
    by_type.or_else(|| {
        if body.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
            Some(ImageFormat::Png)
        } else if body.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(ImageFormat::Jpeg)
        } else if body.starts_with(b"GIF8") {
            Some(ImageFormat::Gif)
        } else if body.starts_with(b"BM") {
            Some(ImageFormat::Bmp)
        } else if body.starts_with(b"RIFF") {
            Some(ImageFormat::Webp)
        } else if body.starts_with(&[0x49, 0x49, 0x2A, 0x00])
            || body.starts_with(&[0x4D, 0x4D, 0x00, 0x2A])
        {
            Some(ImageFormat::Tiff)
        } else {
            None
        }
    })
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
        if self.is_websocket() {
            return self.websocket_return(window, cx);
        }
        if self.is_grpc() {
            return self.invoke(window, cx);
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
            scope: Some(self.hub.read(cx).scope(&environment, &collection).into()),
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
        let (one, two, three) = (view.clone(), view.clone(), view);
        vec![
            Entry::Item(MenuItem::new("Copy as cURL", move |_, cx| {
                let _ = one.update(cx, |it, cx| it.copy_curl(cx));
            })),
            Entry::Item(MenuItem::new("Prettify Body", move |window, cx| {
                let _ = two.update(cx, |it, cx| it.prettify(window, cx));
            })),
            Entry::Item(
                MenuItem::new("Save Response as Example…", move |window, cx| {
                    let _ = three.update(cx, |it, cx| it.save_example(window, cx));
                })
                .enabled(self.can_save_example(cx)),
            ),
        ]
    }

    /// Whether the latest response can be saved as an example.
    pub fn can_save_example(&self, cx: &gpui::App) -> bool {
        self.kind == crate::form::Kind::Request
            && !self.file.is_grpc()
            && !self.file.is_websocket()
            && self.hub.read(cx).results.get(&self.path).is_some_and(|it| it.response.is_some())
    }

    /// The latest response as Bruno's example block (Swift's
    /// `saveResponseAsExample`): what it writes shown and asked, then the
    /// block added to the editor's text — every other byte of the file kept,
    /// unsaved until ⌘S as any edit. Its name the status, made unique.
    pub fn save_example(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_save_example(cx) {
            return;
        }
        let hub = self.hub.read(cx);
        let Some(response) = hub.results.get(&self.path).and_then(|it| it.response.clone()) else {
            return;
        };
        let words = status_text(response.status);
        let base = format!("{} {words}", response.status);
        let name = Example::unique_name(base.trim(), &self.file);
        let example = Example::of_response(
            &name,
            &self.file,
            i64::from(response.status),
            words,
            &response.headers,
            &response.body,
        );
        let file_name = self.path.file_name().map(|it| it.to_string_lossy().into_owned());
        let mut lines = vec![
            format!(
                "Adds Bruno's example block “{name}” — {} {words}, {} — at the end of {}. Nothing else in the file changes; it is saved as any edit is.",
                response.status,
                format_size(response.body.len()),
                file_name.unwrap_or_default()
            )
            .into(),
            "Mock servers answer this request with it; Bruno shows it under the request's examples."
                .into(),
        ];
        let text = example.text();
        if hub.holds_secret(self.collection.as_ref(), &text) {
            lines.push(
                "The response looks like it holds a secret: the file is committed with the code."
                    .into(),
            );
        }
        let asks = overterm_window::Confirmation {
            title: "Save the Response as an Example?".into(),
            lines,
            button: "Add Example".into(),
            ..overterm_window::Confirmation::default()
        };
        let view = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut gpui::App| {
            if yes {
                let _ = view.update(cx, |it, cx| {
                    it.edit(|file| file.add_example(&example), window, cx);
                });
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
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
                    Some(response) if kind_of(response) != BodyKind::Text => {
                        Some((body_words(response), None))
                    }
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

    /// The latest response, while it is the one shown.
    pub fn latest_response<'a>(&self, cx: &'a gpui::App) -> Option<&'a ScriptResponse> {
        let hub = self.hub.read(cx);
        let result = hub.results.get(&self.path).filter(|_| self.showing == Showing::Latest)?;
        result.response.as_ref()
    }

    /// What the latest response's body is to the pane.
    pub fn body_kind(&self, cx: &gpui::App) -> Option<BodyKind> {
        self.latest_response(cx).map(kind_of)
    }

    /// The name Save Body As… offers.
    pub fn body_file_name(&self, cx: &gpui::App) -> Option<String> {
        self.latest_response(cx).map(file_name)
    }

    /// Save Body As…'s file: the bytes as they came, never the text shown.
    pub fn save_body_to(&self, target: &std::path::Path, cx: &gpui::App) -> std::io::Result<()> {
        let response = self
            .latest_response(cx)
            .ok_or_else(|| std::io::Error::other("There is no response to save."))?;
        let body = response.body.clone();
        std::fs::write(target, body)
    }

    /// Save Body As…: where, asked, then written.
    pub fn save_body(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.body_file_name(cx) else { return };
        let downloads =
            self.hub.read(cx).platform.folders().path(overterm_platform::Folder::Downloads);
        let asked = cx.prompt_for_new_path(downloads, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(target))) = asked.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.said = match this.save_body_to(&target, cx) {
                    Ok(()) => Some(format!("Saved the body to {}.", target.display())),
                    Err(why) => Some(format!("The body couldn't be saved: {why}")),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// A PDF body opened in a tab of its own, where the app's preview lays it
    /// out: written into Overterm's folder first, under the name it would be
    /// saved as.
    pub fn open_body(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(response) = self.latest_response(cx).cloned() else { return };
        let folder = self
            .hub
            .read(cx)
            .platform
            .folders()
            .path(overterm_platform::Folder::Support)
            .join("api-responses");
        let target = crate::files::unique(&folder.join(file_name(&response)), false);
        let written =
            std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&target, &response.body));
        if let Err(why) = written {
            self.said = Some(format!("The body couldn't be opened: {why}"));
            return cx.notify();
        }
        let _ = self.window.update(cx, |it, cx| {
            it.open_file(&target, window, cx);
        });
    }

    /// The response's editor, made or given its text again.
    pub(crate) fn show_response(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.undefined = self.undefined_now(cx);
        self.show_schema(window, cx);
        self.picture =
            self.latest_response(cx).filter(|it| kind_of(it) == BodyKind::Image).and_then(|it| {
                let format = picture_format(it)?;
                Some(std::sync::Arc::new(gpui::Image::from_bytes(format, it.body.clone())))
            });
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
        let live = hub.live_events(&self.path).map(|it| (it.len(), it.first().map(|it| it.at)));
        let mut line = div().flex().items_center().gap(px(8.0)).min_w_0();
        if let Some((count, first)) = live {
            let words = format!("Streaming — {}", stream_summary(count, first, None));
            line = line
                .child(
                    div()
                        .debug_selector(|| "stream live".into())
                        .font_weight(FontWeight::MEDIUM)
                        .child(words),
                )
                .child(div().flex_1())
                // Its own id around it: the toolbar's Stop has the same words.
                .child(
                    div().id("stream").child(
                        push("Stop", false, &theme)
                            .debug_selector(|| "stream stop".into())
                            .h(px(20.0))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop(cx))),
                    ),
                );
        } else if sending {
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
                    if let Some(events) = &response.events {
                        let words = stream_summary(
                            events.len(),
                            response.first_event,
                            response.stream_end.as_deref(),
                        );
                        line = line.child(
                            div()
                                .id("stream summary")
                                .debug_selector(|| "stream summary".into())
                                .text_color(theme.text2)
                                .child(words)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.response_tab = ResponseTab::Events;
                                    cx.notify();
                                })),
                        );
                    }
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
        let events = result
            .and_then(|it| it.response.as_ref())
            .and_then(|it| it.events.as_ref())
            .filter(|_| self.showing == Showing::Latest && live.is_none())
            .map(Vec::len);
        let mut shown = vec![ResponseTab::Body, ResponseTab::Headers, ResponseTab::Tests];
        if events.is_some() {
            shown.push(ResponseTab::Events);
        }
        let tabs = shown.into_iter().map(|tab| {
            let words = match tab {
                ResponseTab::Events => format!("Events {}", events.unwrap_or_default()),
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
        let save = self.can_save_example(cx).then(|| {
            push("Save as Example…", false, &theme)
                .debug_selector(|| "save example".into())
                .h(px(20.0))
                .on_click(cx.listener(|this, _, window, cx| this.save_example(window, cx)))
        });
        let save_body = self.latest_response(cx).filter(|it| !it.body.is_empty()).map(|_| {
            push("Save Body As…", false, &theme)
                .debug_selector(|| "save body".into())
                .h(px(20.0))
                .on_click(cx.listener(|this, _, _, cx| this.save_body(cx)))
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
                    .children(save_body)
                    .children(save)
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

    /// Events, one a row: when it came, its name, its data (Swift's
    /// `APITimedList`).
    fn events_list(&self, events: &[StreamEvent], theme: &ChromeTheme) -> AnyElement {
        let none =
            events.is_empty().then(|| div().text_color(theme.text3).child("No events came."));
        let lines = events.iter().map(|event| {
            div()
                .flex()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(64.0))
                        .flex_none()
                        .text_color(theme.text3)
                        .child(format!("+{}", format_duration(event.at))),
                )
                .children(
                    event
                        .name
                        .clone()
                        .map(|it| div().flex_none().text_color(theme.accent_text).child(it)),
                )
                .child(div().flex_1().min_w_0().child(event.data.clone()))
        });
        div()
            .id("response events")
            .debug_selector(|| "events".into())
            .size_full()
            .p(px(10.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .overflow_y_scroll()
            .track_scroll(&self.events_scroll)
            .children(none)
            .children(lines)
            .into_any_element()
    }

    /// The body by what it is: text in the editor, an image as one, a PDF a
    /// press from a tab of its own, bytes of no kind said with their size —
    /// never decoded as text.
    fn body_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let kind = self.body_kind(cx).unwrap_or(BodyKind::Text);
        let words = || self.latest_response(cx).map(body_words).unwrap_or_default();
        match kind {
            BodyKind::Text => match &self.response {
                Some(editor) => div().size_full().child(editor.clone()).into_any_element(),
                None => div().into_any_element(),
            },
            BodyKind::Image => match &self.picture {
                Some(picture) => div()
                    .size_full()
                    .p(px(10.0))
                    .debug_selector(|| "response picture".into())
                    .child(
                        gpui::img(picture.clone()).size_full().object_fit(gpui::ObjectFit::Contain),
                    )
                    .into_any_element(),
                None => div().p(px(10.0)).text_color(theme.text3).child(words()).into_any_element(),
            },
            BodyKind::Pdf => div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(10.0))
                .child(div().text_color(theme.text2).child(words()))
                .child(
                    div().flex().child(
                        push("Open in a Tab", false, &theme)
                            .debug_selector(|| "open body".into())
                            .h(px(22.0))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_body(window, cx)),
                            ),
                    ),
                )
                .into_any_element(),
            BodyKind::Binary => div()
                .p(px(10.0))
                .debug_selector(|| "binary body".into())
                .text_color(theme.text2)
                .child(words())
                .into_any_element(),
        }
    }

    /// The response half, where there is anything to show.
    pub(crate) fn response_half(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let has = self.response.is_some() || self.is_sending(cx);
        if !has {
            return None;
        }
        let head = self.response_head(cx);
        let live = self.hub.read(cx).live_events(&self.path).map(<[StreamEvent]>::to_vec);
        let body = match (live, self.response_tab) {
            // A stream going on: its events as they come, the newest followed.
            (Some(events), _) => {
                if self.events_followed.replace(events.len()) != events.len() {
                    self.events_scroll.scroll_to_bottom();
                }
                self.events_list(&events, &theme)
            }
            (None, tab) => match tab {
                ResponseTab::Body => self.body_view(cx),
                ResponseTab::Headers => self.headers_list(&theme, cx),
                ResponseTab::Tests => self.tests_list(&theme, cx),
                ResponseTab::Events => {
                    let events = self
                        .hub
                        .read(cx)
                        .results
                        .get(&self.path)
                        .and_then(|it| it.response.as_ref())
                        .and_then(|it| it.events.clone())
                        .unwrap_or_default();
                    self.events_list(&events, &theme)
                }
            },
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
