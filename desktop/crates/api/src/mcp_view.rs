//! The MCP inspector on the page (Swift's `MCPServersSection` and
//! `MCPPageView`): the servers under the collections — a click inspects
//! one, + adds one —, and the one inspected in the request's place: what it
//! says it is, its tools called with JSON arguments, resources read,
//! prompts got, the requests it makes of the client, every message both
//! ways.

use std::collections::BTreeMap;

use gpui::{
    AnyElement, AppContext as _, ClickEvent, ClipboardItem, Context, Entity, Focusable as _,
    FontWeight, MouseButton, MouseDownEvent, Subscription, Window, div, prelude::*, px,
};
use overterm_api::mcp_config::Source;
use overterm_api::response::format_duration;
use overterm_api_script::mcp::Direction;
use overterm_api_script::mcp_inspect::{self, Part, skeleton};
use overterm_editor::{EditorPane, Look, Options};
use overterm_field::Field;
use overterm_resource_list::Lists as _;
use overterm_window::{ChromeTheme, Entry, MenuItem, color, push, status};

use crate::hub::Apis;
use crate::mcp::{State, Status, Tab};
use crate::mcp_answering::{ArgsForm, ElicitView, SamplingView};
use crate::page::ApiPage;

pub struct McpView {
    pub(crate) hub: Entity<Apis>,
    page: gpui::WeakEntity<ApiPage>,
    pub theme: ChromeTheme,
    /// The picked tool's arguments, as JSON.
    pub arguments: Entity<EditorPane>,
    pub uri: Entity<Field>,
    /// The picked prompt's arguments, by name.
    pub prompt_fields: Vec<(String, bool, Entity<Field>)>,
    /// The picked tool's arguments as a form, when its schema is flat.
    pub form: Option<ArgsForm>,
    /// The arguments shown as their JSON rather than the form.
    pub shows_json: bool,
    /// The waiting request's form: an elicitation's, or a sampling reply.
    pub elicit: Option<ElicitView>,
    pub sampling: Option<SamplingView>,
    /// A root typed: a path, or a URL.
    pub root_field: Entity<Field>,
    /// A client ID typed for a sign-in.
    pub client_id: Entity<Field>,
    _hub: Subscription,
}

fn state_tone(state: &State, theme: &ChromeTheme) -> gpui::Hsla {
    match state {
        State::Idle => theme.text3,
        State::Connecting | State::SignIn(_) => theme.orange_text,
        State::Connected => color(status::DONE),
        State::Failed(_) => color(status::FAILED),
    }
}

impl McpView {
    pub fn new(
        hub: Entity<Apis>,
        page: gpui::WeakEntity<ApiPage>,
        theme: ChromeTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let options = Options {
            name: "arguments".into(),
            language: overterm_syntax::Language::named("json"),
            line_numbers: false,
            breadcrumb: false,
            ..Options::default()
        };
        let arguments =
            cx.new(|cx| EditorPane::with_text("{}", options, Look::default(), window, cx));
        let uri = cx.new(|cx| Field::new("URI", cx));
        let root_field = cx.new(|cx| Field::new("A folder's path, or a file:// URL", cx));
        let client_id = cx.new(|cx| Field::new("Client ID (optional)", cx));
        let hears = cx.observe(&hub, |this, _, cx| {
            this.sync_request(cx);
            cx.notify();
        });
        McpView {
            hub,
            page,
            theme,
            arguments,
            uri,
            prompt_fields: Vec::new(),
            form: None,
            shows_json: false,
            elicit: None,
            sampling: None,
            root_field,
            client_id,
            _hub: hears,
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let _ = self.page.update(cx, |it, cx| {
            it.shows_mcp = false;
            cx.notify();
        });
    }

    /// A tool picked: its arguments' skeleton to start from.
    pub fn pick_tool(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let schema = self.hub.update(cx, |it, cx| {
            let shown = &mut it.mcp.shown;
            shown.picked_tool = Some(name.to_owned());
            shown.problems.clear();
            shown.outcome = None;
            cx.notify();
            shown.tools.iter().find(|it| it.name == name).map(|it| it.input_schema.clone())
        });
        let schema = schema.unwrap_or_default();
        let text = mcp_inspect::pretty(&skeleton(&schema));
        self.arguments.update(cx, |it, cx| it.set_text(text, window, cx));
        self.make_argument_form(&schema, window, cx);
    }

    /// The arguments as their JSON, or back to the form.
    pub fn toggle_json(&mut self, cx: &mut Context<Self>) {
        self.shows_json = !self.shows_json;
        if !self.shows_json {
            self.refresh_argument_form(cx);
        }
        cx.notify();
    }

    pub fn call_tool(&mut self, cx: &mut Context<Self>) {
        let text = self.arguments.read(cx).text().to_string();
        self.hub.update(cx, |it, cx| it.call_mcp_tool(&text, cx));
    }

    /// A resource picked: its URI in the field; read unless a template.
    pub fn pick_resource(&mut self, uri: &str, template: bool, cx: &mut Context<Self>) {
        self.hub.update(cx, |it, cx| {
            it.mcp.shown.picked_resource = Some(uri.to_owned());
            it.mcp.shown.outcome = None;
            cx.notify();
        });
        self.uri.update(cx, |it, cx| it.set_text(uri, cx));
        if !template {
            self.read_resource(cx);
        }
    }

    pub fn read_resource(&mut self, cx: &mut Context<Self>) {
        let uri = self.uri.read(cx).text().to_owned();
        self.hub.update(cx, |it, cx| it.read_mcp_resource(&uri, cx));
    }

    pub fn pick_prompt(&mut self, name: &str, cx: &mut Context<Self>) {
        let arguments = self.hub.update(cx, |it, cx| {
            it.mcp.shown.picked_prompt = Some(name.to_owned());
            it.mcp.shown.outcome = None;
            cx.notify();
            it.mcp.shown.prompts.iter().find(|it| it.name == name).map(|it| it.arguments.clone())
        });
        self.prompt_fields = arguments
            .unwrap_or_default()
            .into_iter()
            .map(|argument| {
                let placeholder = if argument.required {
                    format!("{} *", argument.name)
                } else {
                    argument.name.clone()
                };
                let field = cx.new(|cx| Field::new(placeholder, cx));
                (argument.name, argument.required, field)
            })
            .collect();
    }

    pub fn get_prompt(&mut self, cx: &mut Context<Self>) {
        let arguments: BTreeMap<String, String> = self
            .prompt_fields
            .iter()
            .map(|(name, _, field)| (name.clone(), field.read(cx).text().to_owned()))
            .collect();
        self.hub.update(cx, |it, cx| it.get_mcp_prompt(arguments, cx));
    }

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let hub = self.hub.read(cx);
        let Some(server) = hub.mcp.picked() else { return div().into_any_element() };
        let id = server.id();
        let state = hub.mcp.state(&id);
        let info = &hub.mcp.shown.server_info;
        let said = info["name"].as_str().map(|name| {
            format!("{name} {}", info["version"].as_str().unwrap_or_default()).trim().to_owned()
        });
        let transport = format!(
            "{} · {} · {}",
            server.transport.kind(),
            server.transport.summary(),
            server.source.title()
        );
        let instructions = hub.mcp.shown.instructions.clone().filter(|it| !it.is_empty());
        let signed = hub.mcp.auth_summary.get(&id).cloned().map(|said| {
            let id = id.clone();
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .debug_selector(|| "mcp signed in".into())
                        .text_size(px(11.0))
                        .text_color(color(status::DONE))
                        .child(said),
                )
                .child(
                    push("Sign Out", false, &theme)
                        .debug_selector(|| "mcp sign out".into())
                        .h(px(18.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.hub.update(cx, |it, cx| it.sign_out_mcp(&id, cx));
                        })),
                )
        });
        let reconnect = (state == State::Connected).then(|| {
            let id = id.clone();
            push("Reconnect", false, &theme)
                .debug_selector(|| "mcp reconnect".into())
                .h(px(20.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.hub.update(cx, |it, cx| it.connect_mcp(&id, cx));
                }))
        });
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.0))
            .px(px(12.0))
            .py(px(8.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().size(px(8.0)).rounded(px(4.0)).bg(state_tone(&state, &theme)))
                    .child(
                        div()
                            .debug_selector(|| "mcp name".into())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(13.0))
                            .child(server.name.clone()),
                    )
                    .children(said.map(|it| div().text_color(theme.text3).child(it)))
                    .child(div().flex_1())
                    .children(reconnect)
                    .child(
                        push("Close", false, &theme)
                            .debug_selector(|| "mcp close".into())
                            .h(px(20.0))
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    ),
            )
            .child(div().text_size(px(11.0)).text_color(theme.text3).child(transport))
            .children(signed)
            .children(instructions.map(|it| {
                let short: String = it.chars().take(600).collect();
                div().text_size(px(11.0)).text_color(theme.text2).child(short)
            }))
            .into_any_element()
    }

    fn tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let hub = self.hub.read(cx);
        let shown = &hub.mcp.shown;
        let waiting = hub.mcp.waiting();
        let server =
            if waiting > 0 { format!("From Server {waiting}") } else { "From Server".into() };
        let tabs = [
            (Tab::Tools, format!("Tools {}", shown.tools.len())),
            (Tab::Resources, format!("Resources {}", shown.resources.len())),
            (Tab::Prompts, format!("Prompts {}", shown.prompts.len())),
            (Tab::Server, server),
            (Tab::Log, "Log".into()),
        ];
        let now = hub.mcp.tab;
        div()
            .flex()
            .flex_none()
            .gap(px(2.0))
            .px(px(10.0))
            .py(px(6.0))
            .children(tabs.into_iter().enumerate().map(|(at, (tab, words))| {
                div()
                    .id(("mcp tab", at))
                    .debug_selector(move || format!("mcp tab {at}"))
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded(px(5.0))
                    .when(now == tab, |it| it.bg(theme.row_selected))
                    .when(now != tab, |it| it.text_color(theme.text2))
                    .child(words)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.hub.update(cx, |it, cx| {
                            it.mcp.tab = tab;
                            cx.notify();
                        });
                    }))
            }))
            .into_any_element()
    }

    /// A list of what the server has; a click picks one.
    fn list(
        &self,
        items: Vec<(String, String, String, Option<String>)>,
        picked: Option<String>,
        pick: impl Fn(&mut Self, &str, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let pick = std::rc::Rc::new(pick);
        let none = items
            .is_empty()
            .then(|| div().p(px(12.0)).text_color(theme.text3).child("This server has none."));
        let rows = items.into_iter().enumerate().map(|(at, (id, title, detail, badge))| {
            let is_picked = picked.as_deref() == Some(id.as_str());
            let pick = pick.clone();
            div()
                .id(("mcp item", at))
                .debug_selector(move || format!("mcp item {at}"))
                .flex()
                .flex_col()
                .px(px(12.0))
                .py(px(4.0))
                .when(is_picked, |it| it.bg(theme.row_selected))
                .hover(|it| it.bg(theme.row_hovered))
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(div().font_weight(FontWeight::MEDIUM).child(title))
                        .children(badge.map(|badge| {
                            let tone = if badge == "destructive" {
                                color(status::FAILED)
                            } else {
                                theme.text3
                            };
                            div().text_size(px(10.0)).text_color(tone).child(badge)
                        })),
                )
                .when(!detail.is_empty(), |it| {
                    it.child(div().text_size(px(11.0)).text_color(theme.text3).child(detail))
                })
                .on_click(cx.listener(move |this, _, window, cx| pick(this, &id, window, cx)))
        });
        div()
            .id("mcp list")
            .flex()
            .flex_col()
            .max_h(px(220.0))
            .flex_none()
            .overflow_y_scroll()
            .border_b_1()
            .border_color(theme.border)
            .children(none)
            .children(rows)
            .into_any_element()
    }

    /// What came back: its text as text, the rest as JSON.
    fn outcome(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let shown = &self.hub.read(cx).mcp.shown;
        let problems = (!shown.problems.is_empty()).then(|| {
            div()
                .debug_selector(|| "mcp problems".into())
                .flex()
                .flex_col()
                .text_color(color(status::FAILED))
                .children(shown.problems.iter().map(|it| div().child(it.clone())))
        });
        let error = shown.error.clone().map(|it| {
            div().debug_selector(|| "mcp error".into()).text_color(color(status::FAILED)).child(it)
        });
        let outcome = shown.outcome.clone().map(|outcome| {
            let (words, tone) = if outcome.is_error {
                ("Error", color(status::FAILED))
            } else {
                ("Result", color(status::DONE))
            };
            let json = mcp_inspect::pretty(&outcome.value);
            let millis = outcome.duration.as_secs_f64() * 1000.0;
            let parts = mcp_inspect::parts(&outcome.value).into_iter().map(|part| match part {
                Part::Text(text) => div().child(text),
                Part::Image { mime_type, data } => div()
                    .text_color(theme.text3)
                    .child(format!("An image, {mime_type}, {} base64 characters", data.len())),
                Part::Json(value) => {
                    div().text_color(theme.text2).child(mcp_inspect::pretty(&value))
                }
            });
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .debug_selector(|| "mcp outcome".into())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tone)
                                .child(words),
                        )
                        .child(div().text_color(theme.text3).child(format_duration(millis)))
                        .child(div().flex_1())
                        .child(push("Copy JSON", false, &theme).h(px(20.0)).on_click(
                            move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(json.clone()))
                            },
                        )),
                )
                .child(
                    div()
                        .debug_selector(|| "mcp parts".into())
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .children(parts),
                )
        });
        if problems.is_none() && error.is_none() && outcome.is_none() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(problems)
                .children(error)
                .children(outcome)
                .into_any_element(),
        )
    }

    fn tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let shown = &self.hub.read(cx).mcp.shown;
        let items = shown
            .tools
            .iter()
            .map(|it| {
                let title = it.title.clone().unwrap_or_else(|| it.name.clone());
                (it.name.clone(), title, it.description.clone(), it.badge().map(str::to_owned))
            })
            .collect();
        let picked = shown.picked_tool.clone();
        let tool = picked.as_ref().and_then(|name| shown.tools.iter().find(|it| &it.name == name));
        let detail = tool.map(|tool| (tool.name.clone(), tool.description.clone()));
        let running = shown.running;
        let (has_form, shows_json) = (self.form.is_some(), self.shows_json);
        let list =
            self.list(items, picked, |this, name, window, cx| this.pick_tool(name, window, cx), cx);
        let form = detail.as_ref().and_then(|_| self.argument_form(cx));
        let body = detail.map(|(name, description)| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                .when(!description.is_empty(), |it| {
                    it.child(div().text_size(px(11.0)).text_color(theme.text2).child(description))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(11.0))
                                .text_color(theme.text3)
                                .child("Arguments"),
                        )
                        .when(has_form, |it| {
                            it.child(
                                push(if shows_json { "Form" } else { "JSON" }, false, &theme)
                                    .debug_selector(|| "mcp arguments json".into())
                                    .h(px(18.0))
                                    .on_click(cx.listener(|this, _, _, cx| this.toggle_json(cx))),
                            )
                        }),
                )
                .children(form)
                .when(!has_form || shows_json, |it| {
                    it.child(
                        div()
                            .h(px(140.0))
                            .flex_none()
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(theme.border)
                            .overflow_hidden()
                            .child(self.arguments.clone()),
                    )
                })
                .child(
                    div().flex().child(div().flex_1()).child(
                        push(if running { "Calling…" } else { "Call Tool" }, !running, &theme)
                            .debug_selector(|| "mcp call".into())
                            .h(px(22.0))
                            .on_click(cx.listener(|this, _, _, cx| this.call_tool(cx))),
                    ),
                )
                .children(self.outcome(cx))
        });
        self.pane(list, body)
    }

    fn resources(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let shown = &self.hub.read(cx).mcp.shown;
        let items = shown
            .resources
            .iter()
            .map(|it| {
                let title = if it.name.is_empty() { it.uri.clone() } else { it.name.clone() };
                let detail =
                    if it.is_template { format!("template · {}", it.uri) } else { it.uri.clone() };
                (
                    format!("{}|{}", u8::from(it.is_template), it.uri),
                    title,
                    detail,
                    it.mime_type.clone(),
                )
            })
            .collect();
        let picked = shown.picked_resource.clone();
        let picked_key = picked.as_ref().and_then(|uri| {
            shown
                .resources
                .iter()
                .find(|it| &it.uri == uri)
                .map(|it| format!("{}|{}", u8::from(it.is_template), it.uri))
        });
        let list = self.list(
            items,
            picked_key,
            |this, key, _, cx| {
                let (template, uri) = key.split_once('|').unwrap_or(("0", key));
                this.pick_resource(uri, template == "1", cx);
            },
            cx,
        );
        let body = picked.map(|_| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .h(px(24.0))
                                .px(px(6.0))
                                .rounded(px(5.0))
                                .border_1()
                                .border_color(theme.menu_edge)
                                .child(self.uri.clone()),
                        )
                        .child(
                            push("Read", true, &theme)
                                .debug_selector(|| "mcp read".into())
                                .h(px(22.0))
                                .on_click(cx.listener(|this, _, _, cx| this.read_resource(cx))),
                        ),
                )
                .children(self.outcome(cx))
        });
        self.pane(list, body)
    }

    fn prompts(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let shown = &self.hub.read(cx).mcp.shown;
        let items = shown
            .prompts
            .iter()
            .map(|it| {
                let badge =
                    (!it.arguments.is_empty()).then(|| format!("{} arguments", it.arguments.len()));
                (it.name.clone(), it.name.clone(), it.description.clone(), badge)
            })
            .collect();
        let picked = shown.picked_prompt.clone();
        let list =
            self.list(items, picked.clone(), |this, name, _, cx| this.pick_prompt(name, cx), cx);
        let body = picked.map(|_| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(self.prompt_fields.iter().map(|(_, _, field)| {
                    div()
                        .h(px(24.0))
                        .px(px(6.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(theme.menu_edge)
                        .child(field.clone())
                }))
                .child(
                    div().flex().child(div().flex_1()).child(
                        push("Get Prompt", true, &theme)
                            .debug_selector(|| "mcp get prompt".into())
                            .h(px(22.0))
                            .on_click(cx.listener(|this, _, _, cx| this.get_prompt(cx))),
                    ),
                )
                .children(self.outcome(cx))
        });
        self.pane(list, body)
    }

    /// The requests the server made of the client, and its notices.
    fn server_requests(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let (roots, form) = (self.roots(cx), self.request_form(cx));
        let hub = self.hub.read(cx);
        let Some(id) = hub.mcp.selected.clone() else { return div().into_any_element() };
        let requests = hub.mcp.requests.get(&id).cloned().unwrap_or_default();
        let notices = hub.mcp.notices.get(&id).cloned().unwrap_or_default();
        let none = (requests.is_empty() && notices.is_empty()).then(|| {
            div().text_color(theme.text3).child(
                "Nothing yet: what the server asks of Overterm — sampling, elicitation, roots — and its log messages show here.",
            )
        });
        let picked_request = hub.mcp.picked_request;
        let rows = requests.into_iter().enumerate().rev().map(|(at, request)| {
            let (words, tone) = match &request.status {
                Status::Waiting => ("Waiting for you".to_owned(), theme.orange_text),
                Status::Answered(_) => ("Answered".to_owned(), theme.text3),
                Status::Ended(why) => (why.clone(), theme.text3),
            };
            let decline = (request.status == Status::Waiting
                && matches!(
                    request.method.as_str(),
                    "sampling/createMessage" | "elicitation/create"
                ))
            .then(|| {
                push("Decline", false, &theme)
                    .debug_selector(move || format!("mcp decline {at}"))
                    .h(px(20.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.hub.update(cx, |it, cx| it.decline_mcp(at, cx));
                    }))
            });
            let is_picked = picked_request == Some(at);
            div()
                .id(("mcp request", at))
                .debug_selector(move || format!("mcp request {at}"))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .p(px(6.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(theme.border)
                .when(is_picked, |it| it.bg(theme.row_selected))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.hub.update(cx, |it, cx| {
                        it.mcp.picked_request = Some(at);
                        it.mcp.elicitation_problems.clear();
                        cx.notify();
                    });
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div().font_weight(FontWeight::SEMIBOLD).child(request.method.clone()),
                        )
                        .child(div().text_color(tone).child(words))
                        .child(div().flex_1())
                        .children(decline),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text2)
                        .child(mcp_inspect::pretty(&request.params)),
                )
        });
        let notices = notices.into_iter().rev().take(100).map(|(method, params)| {
            let said = params["data"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| mcp_inspect::pretty(&params));
            div()
                .flex()
                .gap(px(8.0))
                .text_size(px(11.0))
                .child(div().text_color(theme.text3).child(method))
                .child(div().flex_1().min_w_0().child(said))
        });
        div()
            .id("mcp from server")
            .debug_selector(|| "mcp from server".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .overflow_y_scroll()
            .child(roots)
            .children(form)
            .children(none)
            .children(rows)
            .children(notices)
            .into_any_element()
    }

    fn log(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let hub = self.hub.read(cx);
        let id = hub.mcp.selected.clone().unwrap_or_default();
        let lines = hub.mcp.logs.get(&id).cloned().unwrap_or_default();
        let count = lines.len();
        let rows = lines.into_iter().rev().take(300).map(|(direction, text)| {
            let (mark, tone) = match direction {
                Direction::Sent => ("→", theme.accent_text),
                Direction::Received => ("←", theme.accent_text),
                Direction::Stderr => ("!", theme.orange_text),
                Direction::Note => ("·", theme.text3),
            };
            let short: String = text.chars().take(2000).collect();
            div()
                .flex()
                .gap(px(6.0))
                .text_size(px(11.0))
                .child(div().flex_none().text_color(tone).child(mark))
                .child(div().flex_1().min_w_0().text_color(theme.text2).child(short))
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .px(px(12.0))
                    .py(px(4.0))
                    .child(
                        div()
                            .debug_selector(|| "mcp log count".into())
                            .flex_1()
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(format!("{count} messages")),
                    )
                    .child(
                        push("Clear", false, &theme)
                            .debug_selector(|| "mcp log clear".into())
                            .h(px(20.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.hub.update(cx, |it, cx| it.clear_mcp_log(cx));
                            })),
                    ),
            )
            .child(
                div()
                    .id("mcp log")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .px(px(12.0))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .into_any_element()
    }

    fn pane(&self, list: AnyElement, body: Option<impl IntoElement>) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(list)
            .child(
                div()
                    .id("mcp pane")
                    .flex_1()
                    .min_h_0()
                    .p(px(10.0))
                    .overflow_y_scroll()
                    .children(body),
            )
            .into_any_element()
    }

    fn note(&self, words: String) -> AnyElement {
        div().p(px(16.0)).text_color(self.theme.text3).child(words).into_any_element()
    }
}

impl Render for McpView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let root = div()
            .id("mcp view")
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.term)
            .text_color(theme.text)
            .text_size(px(12.0));
        let hub = self.hub.read(cx);
        let Some(server) = hub.mcp.picked().cloned() else {
            return root.child(self.note("Pick an MCP server under the collections.".into()));
        };
        let id = server.id();
        let state = hub.mcp.state(&id);
        let tab = hub.mcp.tab;
        let root = root.child(self.header(cx));
        let body = match state {
            State::Connected => {
                let content = match tab {
                    Tab::Tools => self.tools(cx),
                    Tab::Resources => self.resources(cx),
                    Tab::Prompts => self.prompts(cx),
                    Tab::Server => self.server_requests(cx),
                    Tab::Log => self.log(cx),
                };
                let error = self.hub.read(cx).mcp.shown.error.clone().filter(|_| tab == Tab::Log);
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.tabs(cx))
                    .children(
                        error.map(|it| {
                            div().px(px(12.0)).text_color(color(status::FAILED)).child(it)
                        }),
                    )
                    .child(content)
                    .into_any_element()
            }
            State::Connecting => self.note(format!("Connecting to {}…", server.name)),
            State::Idle => div()
                .p(px(16.0))
                .child(
                    push("Connect", true, &theme).debug_selector(|| "mcp connect".into()).on_click(
                        cx.listener(move |this, _, _, cx| {
                            let id = id.clone();
                            this.hub.update(cx, |it, cx| it.connect_mcp(&id, cx));
                        }),
                    ),
                )
                .into_any_element(),
            State::Failed(ref message) | State::SignIn(ref message) => {
                let (message, signs_in) = (message.clone(), matches!(state, State::SignIn(_)));
                let again = push("Try Again", false, &theme)
                    .debug_selector(|| "mcp again".into())
                    .h(px(22.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let id = id.clone();
                        this.hub.update(cx, |it, cx| it.connect_mcp(&id, cx));
                    }));
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .p(px(12.0))
                    .child(
                        div()
                            .debug_selector(|| "mcp failed".into())
                            .text_color(color(status::FAILED))
                            .child(message),
                    )
                    .when(signs_in, |it| it.child(self.sign_in_panel(cx)))
                    .child(div().flex().child(again))
                    .child(self.log(cx))
                    .into_any_element()
            }
        };
        root.child(body)
    }
}

// MARK: The servers, under the collections

impl ApiPage {
    /// The inspector, made the first time it is asked for.
    pub fn mcp_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<McpView> {
        if let Some(view) = &self.mcp_view {
            return view.clone();
        }
        let (hub, page, theme) = (self.hub.clone(), cx.weak_entity(), self.theme);
        let view = cx.new(|cx| McpView::new(hub, page, theme, window, cx));
        self.mcp_view = Some(view.clone());
        view
    }

    /// A server inspected in the request's place, connected unless it is.
    pub fn open_mcp(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.mcp_view(window, cx);
        self.shows_mcp = true;
        self.shows_run = false;
        self.hub.update(cx, |it, cx| it.open_mcp(id, cx));
        cx.notify();
    }

    fn mcp_entries(&self, id: &str, cx: &Context<Self>) -> Vec<Entry> {
        let page = cx.weak_entity();
        let hub = self.hub.read(cx);
        let Some(server) = hub.mcp.server(id).cloned() else { return Vec::new() };
        let connected = hub.mcp.state(id) == State::Connected;
        let summary = server.transport.summary();
        let mut entries = Vec::new();
        let (one, two, own) = (page.clone(), page.clone(), id.to_owned());
        entries.push(Entry::Item(MenuItem::new("Inspect", move |window, cx| {
            let id = own.clone();
            let _ = one.update(cx, |it, cx| it.open_mcp(&id, window, cx));
        })));
        let own = id.to_owned();
        let (title, connects) = if connected { ("Disconnect", false) } else { ("Connect", true) };
        entries.push(Entry::Item(MenuItem::new(title, move |_, cx| {
            let id = own.clone();
            let _ = two.update(cx, |it, cx| {
                it.hub.update(cx, |hub, cx| {
                    if connects {
                        hub.connect_mcp(&id, cx);
                    } else {
                        hub.disconnect_mcp(&id, cx);
                    }
                });
            });
        })));
        entries.push(Entry::Item(MenuItem::new("Copy Command or URL", move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(summary.clone()));
        })));
        if server.source == Source::Overterm {
            let own = id.to_owned();
            entries.push(Entry::Line);
            entries.push(Entry::Item(MenuItem::new("Remove", move |_, cx| {
                let id = own.clone();
                let _ = page.update(cx, |it, cx| {
                    let removed = it.hub.update(cx, |hub, cx| hub.remove_mcp(&id, cx));
                    it.said = removed.err();
                    cx.notify();
                });
            })));
        }
        entries
    }

    /// Add an MCP server: its name and a command or URL typed.
    pub fn begin_adding_mcp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| Field::new("Name", cx));
        let reach = cx.new(|cx| Field::new("Command, or URL", cx));
        let focus = name.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.adding_mcp = Some((name, reach));
        cx.notify();
    }

    pub fn add_mcp(&mut self, cx: &mut Context<Self>) {
        let Some((name, reach)) = &self.adding_mcp else { return };
        let typed = crate::mcp::typed_server(name.read(cx).text(), reach.read(cx).text());
        let added = typed.and_then(|server| {
            let id = server.id();
            self.hub.update(cx, |it, cx| it.add_mcp(server, cx)).map(|()| id)
        });
        match added {
            Ok(_) => {
                self.adding_mcp = None;
                self.said = None;
            }
            Err(why) => self.said = Some(why),
        }
        cx.notify();
    }

    /// The section under the tree: the servers, a dot each.
    pub(crate) fn mcp_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let hub = self.hub.read(cx);
        let servers = hub.mcp.servers.clone();
        let picked = hub.mcp.selected.clone().filter(|_| self.shows_mcp);
        let states: Vec<State> = servers.iter().map(|it| hub.mcp.state(&it.id())).collect();
        let head = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(12.0))
            .py(px(4.0))
            .child(
                div()
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text2)
                    .child("MCP SERVERS"),
            )
            .child(
                div().text_size(px(10.0)).text_color(theme.text3).child(servers.len().to_string()),
            )
            .child(div().flex_1())
            .child(
                push("+", false, &theme)
                    .debug_selector(|| "mcp add".into())
                    .h(px(18.0))
                    .on_click(cx.listener(|this, _, window, cx| this.begin_adding_mcp(window, cx))),
            );
        let none = servers.is_empty().then(|| {
            div().px(px(12.0)).text_size(px(11.0)).text_color(theme.text3).child(
                "None configured — .mcp.json and the agents' own servers (Claude Code, Codex, opencode, Gemini CLI) show here; + adds one.",
            )
        });
        let rows = servers.into_iter().zip(states).enumerate().map(|(at, (server, state))| {
            let id = server.id();
            let is_picked = picked.as_deref() == Some(id.as_str());
            let (open, menu) = (id.clone(), id.clone());
            div()
                .id(("mcp server", at))
                .debug_selector(move || format!("mcp server {at}"))
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(12.0))
                .py(px(3.0))
                .when(is_picked, |it| it.bg(theme.row_selected))
                .hover(|it| it.bg(theme.row_hovered))
                .child(
                    div().flex_none().size(px(6.0)).rounded(px(3.0)).bg(state_tone(&state, &theme)),
                )
                .child(div().child(server.name.clone()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(10.5))
                        .text_color(theme.text3)
                        .child(server.source.title()),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_mcp(&open, window, cx)
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        let entries = this.mcp_entries(&menu, cx);
                        this.open_menu(entries, event.position, window, cx);
                    }),
                )
        });
        let adding = self.adding_mcp.as_ref().map(|(name, reach)| {
            let boxed = |field: &Entity<Field>| {
                div()
                    .h(px(24.0))
                    .px(px(6.0))
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(theme.menu_edge)
                    .child(field.clone())
            };
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .px(px(12.0))
                .py(px(4.0))
                .child(boxed(name))
                .child(boxed(reach))
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(div().flex_1())
                        .child(push("Cancel", false, &theme).h(px(20.0)).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.adding_mcp = None;
                                cx.notify();
                            },
                        )))
                        .child(
                            push("Add", true, &theme)
                                .debug_selector(|| "mcp add server".into())
                                .h(px(20.0))
                                .on_click(cx.listener(|this, _, _, cx| this.add_mcp(cx))),
                        ),
                )
        });
        div()
            .id("mcp servers")
            .debug_selector(|| "mcp servers".into())
            .flex()
            .flex_none()
            .flex_col()
            .max_h(px(240.0))
            .overflow_y_scroll()
            .border_t_1()
            .border_color(theme.border)
            .child(head)
            .children(adding)
            .children(none)
            .children(rows)
            .into_any_element()
    }
}
