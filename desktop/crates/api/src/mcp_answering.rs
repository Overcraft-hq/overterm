//! What the inspector asks of the person (Swift's `MCPArgumentForm` on the
//! Tools tab, `MCPServerRequestsView`, the sign-in): a tool's flat arguments
//! as a form over the arguments' JSON text, an elicitation's form and a
//! sampling request's hand-written reply, the roots each server is offered,
//! the logging level, and signing in to a server that wants OAuth.

use std::collections::{BTreeMap, HashMap};

use gpui::{
    AnyElement, AppContext as _, Context, Entity, FontWeight, Subscription, Window, div,
    prelude::*, px,
};
use overterm_api_script::mcp_forms::{
    ArgumentField, ArgumentForm, ElicitationForm, FieldKind, SamplingRequest,
};
use overterm_api_script::mcp_inspect::Kind;
use overterm_field::{Field, FieldEvent};
use overterm_window::{ChromeTheme, color, push, status, tick};
use serde_json::Value;

use crate::mcp::{LOG_LEVELS, Status};
use crate::mcp_view::McpView;

/// A tool's arguments as fields: a text field for what is typed, none for a
/// boolean or a choice, which are pressed.
pub struct ArgsForm {
    pub fields: Vec<(ArgumentField, Option<Entity<Field>>)>,
    _hears: Vec<Subscription>,
}

/// A waiting elicitation's form.
pub struct ElicitView {
    pub at: usize,
    pub form: ElicitationForm,
    /// The typed fields, by name.
    pub fields: HashMap<String, Entity<Field>>,
    /// What is pressed rather than typed: booleans and choices.
    pub values: BTreeMap<String, Value>,
}

/// A waiting sampling request, and the reply being written.
pub struct SamplingView {
    pub at: usize,
    pub request: SamplingRequest,
    pub model: Entity<Field>,
    pub role: String,
    pub text: Entity<Field>,
}

pub fn boxed(field: &Entity<Field>, theme: &ChromeTheme) -> gpui::Div {
    div()
        .min_h(px(24.0))
        .px(px(6.0))
        .py(px(3.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(theme.menu_edge)
        .child(field.clone())
}

fn problems(list: &[String], selector: &'static str) -> Option<gpui::Div> {
    (!list.is_empty()).then(|| {
        div()
            .debug_selector(move || selector.into())
            .flex()
            .flex_col()
            .text_color(color(status::FAILED))
            .children(list.iter().map(|it| div().child(it.clone())))
    })
}

impl McpView {
    // MARK: A tool's arguments as a form

    /// The picked tool's form, when its schema is flat; its fields start
    /// from the arguments' text.
    pub(crate) fn make_argument_form(
        &mut self,
        schema: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.form = None;
        let Some(form) = ArgumentForm::make(schema).filter(|it| !it.fields.is_empty()) else {
            return;
        };
        let values = ArgumentForm::values(&self.arguments.read(cx).text().to_string());
        let mut hears = Vec::new();
        let fields = form
            .fields
            .into_iter()
            .map(|field| {
                if matches!(field.kind, Kind::Boolean | Kind::Choice(_)) {
                    return (field, None);
                }
                let placeholder =
                    if field.required { format!("{} *", field.name) } else { field.name.clone() };
                let shown = ArgumentForm::display(values.get(&field.name));
                let entity = cx.new(|cx| {
                    let mut it = Field::new(placeholder, cx);
                    it.set_text(&shown, cx);
                    it
                });
                let named = field.clone();
                hears.push(cx.subscribe_in(
                    &entity,
                    window,
                    move |this, entity, event, window, cx| {
                        if *event == FieldEvent::Changed {
                            let typed = entity.read(cx).text().to_owned();
                            this.set_argument(&named, &typed, window, cx);
                        }
                    },
                ));
                (field, Some(entity))
            })
            .collect();
        self.form = Some(ArgsForm { fields, _hears: hears });
    }

    /// A field typed or pressed: the arguments' text set from it.
    pub(crate) fn set_argument(
        &mut self,
        field: &ArgumentField,
        typed: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.arguments.read(cx).text().to_string();
        let next = ArgumentForm::setting(field, typed, &text);
        if next != text {
            self.arguments.update(cx, |it, cx| it.set_text(next, window, cx));
        }
        cx.notify();
    }

    /// Back from the JSON: each typed field shows what the text says, unless
    /// what is typed already says it.
    pub(crate) fn refresh_argument_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.form else { return };
        let values = ArgumentForm::values(&self.arguments.read(cx).text().to_string());
        for (field, entity) in &form.fields {
            let Some(entity) = entity else { continue };
            let typed = entity.read(cx).text().to_owned();
            if !ArgumentForm::says(field, &typed, values.get(&field.name)) {
                let shown = ArgumentForm::display(values.get(&field.name));
                entity.update(cx, |it, cx| it.set_text(&shown, cx));
            }
        }
    }

    pub(crate) fn argument_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let form = self.form.as_ref().filter(|_| !self.shows_json)?;
        let values = ArgumentForm::values(&self.arguments.read(cx).text().to_string());
        let rows = form.fields.iter().enumerate().map(|(at, (field, entity))| {
            let label = div()
                .flex()
                .gap(px(6.0))
                .text_size(px(11.0))
                .child(div().font_weight(FontWeight::MEDIUM).child(field.name.clone()))
                .when(field.required, |it| {
                    it.child(div().text_color(theme.orange_text).child("required"))
                })
                .when(!field.description.is_empty(), |it| {
                    it.child(div().text_color(theme.text3).child(field.description.clone()))
                });
            let input = match (&field.kind, entity) {
                (_, Some(entity)) => boxed(entity, &theme).into_any_element(),
                (Kind::Boolean, None) => {
                    let is_on = values.get(&field.name) == Some(&Value::Bool(true));
                    let named = field.clone();
                    div()
                        .id(("mcp argument tick", at))
                        .child(tick("mcp argument", "true", None, is_on, &theme).on_click(
                            cx.listener(move |this, _, window, cx| {
                                let typed = if is_on { "false" } else { "true" };
                                this.set_argument(&named, typed, window, cx);
                            }),
                        ))
                        .into_any_element()
                }
                (Kind::Choice(options), None) => {
                    let now = values.get(&field.name).and_then(Value::as_str).map(str::to_owned);
                    div()
                        .id(("mcp argument choices", at))
                        .flex()
                        .flex_wrap()
                        .gap(px(4.0))
                        .children(options.iter().map(|option| {
                            let named = field.clone();
                            let typed = option.clone();
                            let first = now.as_deref() == Some(option.as_str());
                            push(option.clone(), first, &theme).h(px(20.0)).on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.set_argument(&named, &typed, window, cx);
                                },
                            ))
                        }))
                        .into_any_element()
                }
                _ => div().into_any_element(),
            };
            div().flex().flex_col().gap(px(2.0)).child(label).child(input)
        });
        Some(div().flex().flex_col().gap(px(6.0)).children(rows).into_any_element())
    }

    // MARK: What the server asks

    /// The form of the request the hub shows, made again when that changes.
    pub(crate) fn sync_request(&mut self, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let picked = hub.mcp.picked_request;
        let waiting = hub.mcp.request().filter(|it| it.status == Status::Waiting).cloned();
        let Some((at, request)) = picked.zip(waiting) else {
            self.elicit = None;
            self.sampling = None;
            return;
        };
        match request.method.as_str() {
            "elicitation/create" if self.elicit.as_ref().is_none_or(|it| it.at != at) => {
                self.sampling = None;
                let form = ElicitationForm::make(&request.params);
                let initial = form.initial_values();
                let mut fields = HashMap::new();
                let mut values = BTreeMap::new();
                for field in &form.fields {
                    match field.kind {
                        FieldKind::Text { .. } | FieldKind::Number { .. } => {
                            let shown = ElicitationForm::display(initial.get(&field.name));
                            let placeholder = if field.required {
                                format!("{} *", field.title)
                            } else {
                                field.title.clone()
                            };
                            let entity = cx.new(|cx| {
                                let mut it = Field::new(placeholder, cx);
                                it.set_text(&shown, cx);
                                it
                            });
                            fields.insert(field.name.clone(), entity);
                        }
                        _ => {
                            if let Some(value) = initial.get(&field.name) {
                                values.insert(field.name.clone(), value.clone());
                            }
                        }
                    }
                }
                self.elicit = Some(ElicitView { at, form, fields, values });
            }
            "sampling/createMessage" if self.sampling.as_ref().is_none_or(|it| it.at != at) => {
                self.elicit = None;
                let request = SamplingRequest::make(&request.params);
                let suggested = request.suggested_model();
                let model = cx.new(|cx| {
                    let mut it = Field::new("Model", cx);
                    it.set_text(&suggested, cx);
                    it
                });
                let text = cx.new(|cx| Field::area("The reply", 3, 8, cx));
                self.sampling =
                    Some(SamplingView { at, request, model, role: "assistant".into(), text });
            }
            "elicitation/create" | "sampling/createMessage" => {}
            _ => {
                self.elicit = None;
                self.sampling = None;
            }
        }
    }

    /// The form's values: the typed ones read as their kind says.
    pub(crate) fn elicitation_values(&self, cx: &gpui::App) -> BTreeMap<String, Value> {
        let Some(view) = &self.elicit else { return BTreeMap::new() };
        let mut values = view.values.clone();
        for field in &view.form.fields {
            if let Some(entity) = view.fields.get(&field.name) {
                let typed = entity.read(cx).text().to_owned();
                values.insert(field.name.clone(), ElicitationForm::value(&typed, field));
            }
        }
        values
    }

    pub fn accept_elicitation(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.elicit.as_ref().map(|it| it.at) else { return };
        let values = self.elicitation_values(cx);
        self.hub.update(cx, |it, cx| it.accept_mcp_elicitation(at, &values, cx));
    }

    pub fn reply_sampling(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.sampling else { return };
        let (at, role) = (view.at, view.role.clone());
        let model = view.model.read(cx).text().to_owned();
        let text = view.text.read(cx).text().to_owned();
        self.hub.update(cx, |it, cx| it.reply_mcp_sampling(at, &model, &role, &text, cx));
    }

    /// An elicitation's choice or boolean pressed.
    fn press_value(&mut self, name: &str, value: Value, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.elicit {
            view.values.insert(name.to_owned(), value);
            cx.notify();
        }
    }

    fn elicitation_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let view = self.elicit.as_ref()?;
        let at = view.at;
        let message = (!view.form.message.is_empty())
            .then(|| div().font_weight(FontWeight::MEDIUM).child(view.form.message.clone()));
        let unsupported = (!view.form.unsupported.is_empty()).then(|| {
            div().text_size(px(11.0)).text_color(theme.text3).child(format!(
                "Not shown here: {} — Decline, or answer it another way.",
                view.form.unsupported.join(", ")
            ))
        });
        let rows = view.form.fields.iter().enumerate().map(|(row, field)| {
            let label = div()
                .flex()
                .gap(px(6.0))
                .text_size(px(11.0))
                .child(div().font_weight(FontWeight::MEDIUM).child(field.title.clone()))
                .when(field.required, |it| {
                    it.child(div().text_color(theme.orange_text).child("required"))
                })
                .when(!field.description.is_empty(), |it| {
                    it.child(div().text_color(theme.text3).child(field.description.clone()))
                });
            let now = view.values.get(&field.name).cloned().unwrap_or(Value::Null);
            let input = match &field.kind {
                FieldKind::Text { .. } | FieldKind::Number { .. } => view
                    .fields
                    .get(&field.name)
                    .map(|it| boxed(it, &theme).into_any_element())
                    .unwrap_or_else(|| div().into_any_element()),
                FieldKind::Boolean => {
                    let is_on = now == Value::Bool(true);
                    let name = field.name.clone();
                    div()
                        .id(("mcp elicit tick", row))
                        .child(tick("mcp elicit", "Yes", None, is_on, &theme).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.press_value(&name, Value::Bool(!is_on), cx);
                            }),
                        ))
                        .into_any_element()
                }
                FieldKind::Choice(choices) => div()
                    .id(("mcp elicit choice", row))
                    .flex()
                    .flex_wrap()
                    .gap(px(4.0))
                    .children(choices.iter().map(|choice| {
                        let name = field.name.clone();
                        let value = Value::String(choice.value.clone());
                        let first = now == value;
                        push(choice.title.clone(), first, &theme).h(px(20.0)).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.press_value(&name, value.clone(), cx);
                            },
                        ))
                    }))
                    .into_any_element(),
                FieldKind::Choices { choices, .. } => {
                    let picked: Vec<String> = now
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|it| it.as_str().map(str::to_owned))
                        .collect();
                    div()
                        .id(("mcp elicit choices", row))
                        .flex()
                        .flex_wrap()
                        .gap(px(4.0))
                        .children(choices.iter().map(|choice| {
                            let name = field.name.clone();
                            let is_on = picked.contains(&choice.value);
                            let mut next = picked.clone();
                            if is_on {
                                next.retain(|it| *it != choice.value);
                            } else {
                                next.push(choice.value.clone());
                            }
                            let value = Value::Array(next.into_iter().map(Value::String).collect());
                            push(choice.title.clone(), is_on, &theme).h(px(20.0)).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.press_value(&name, value.clone(), cx);
                                }),
                            )
                        }))
                        .into_any_element()
                }
            };
            div().flex().flex_col().gap(px(2.0)).child(label).child(input)
        });
        let wrong = problems(&self.hub.read(cx).mcp.elicitation_problems, "mcp elicit problems");
        let buttons = div()
            .flex()
            .gap(px(6.0))
            .child(div().flex_1())
            .child(push("Cancel", false, &theme).h(px(22.0)).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.hub.update(cx, |it, cx| it.cancel_mcp_elicitation(at, cx));
                },
            )))
            .child(
                push("Decline", false, &theme)
                    .debug_selector(|| "mcp elicit decline".into())
                    .h(px(22.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.hub.update(cx, |it, cx| it.decline_mcp(at, cx));
                    })),
            )
            .child(
                push("Accept", true, &theme)
                    .debug_selector(|| "mcp elicit accept".into())
                    .h(px(22.0))
                    .on_click(cx.listener(|this, _, _, cx| this.accept_elicitation(cx))),
            );
        Some(
            div()
                .debug_selector(|| "mcp elicitation".into())
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(8.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.orange_text)
                .children(message)
                .children(rows)
                .children(unsupported)
                .children(wrong)
                .child(buttons)
                .into_any_element(),
        )
    }

    fn sampling_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let view = self.sampling.as_ref()?;
        let at = view.at;
        let system = view.request.system_prompt.clone().map(|it| {
            div().text_size(px(11.0)).text_color(theme.text3).child(format!("System: {it}"))
        });
        let messages = view.request.messages.iter().map(|(role, text)| {
            div()
                .flex()
                .gap(px(6.0))
                .text_size(px(11.0))
                .child(div().flex_none().text_color(theme.text3).child(role.clone()))
                .child(div().flex_1().min_w_0().child(text.clone()))
        });
        let limit = view.request.max_tokens.map(|it| {
            div().text_size(px(11.0)).text_color(theme.text3).child(format!("At most {it} tokens"))
        });
        let roles = ["assistant", "user"].map(|role| {
            let first = view.role == role;
            push(role, first, &theme).h(px(20.0)).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(view) = &mut this.sampling {
                    view.role = role.into();
                    cx.notify();
                }
            }))
        });
        Some(
            div()
                .debug_selector(|| "mcp sampling".into())
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(8.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.orange_text)
                .child(div().text_size(px(11.0)).text_color(theme.text2).child(
                    "The server asks for a model's reply. No model is called: write it by hand, or decline.",
                ))
                .children(system)
                .children(messages)
                .children(limit)
                .child(boxed(&view.model, &theme))
                .child(div().flex().gap(px(4.0)).children(roles))
                .child(boxed(&view.text, &theme))
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(div().flex_1())
                        .child(
                            push("Decline", false, &theme)
                                .debug_selector(|| "mcp sampling decline".into())
                                .h(px(22.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.hub.update(cx, |it, cx| it.decline_mcp(at, cx));
                                })),
                        )
                        .child(
                            push("Send Reply", true, &theme)
                                .debug_selector(|| "mcp sampling reply".into())
                                .h(px(22.0))
                                .on_click(cx.listener(|this, _, _, cx| this.reply_sampling(cx))),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The form of the request shown, if it waits for the person.
    pub(crate) fn request_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.elicitation_form(cx).or_else(|| self.sampling_form(cx))
    }

    /// The roots the server is offered, and the logging level it takes.
    pub(crate) fn roots(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let hub = self.hub.read(cx);
        let roots = hub.mcp.picked_roots().to_vec();
        let checkout = hub.mcp.checkout().map(std::path::Path::to_owned);
        let offers_checkout = checkout.as_ref().is_some_and(|it| {
            let root = overterm_api_script::mcp::Root::folder(it);
            !roots.iter().any(|kept| kept.uri == root.uri)
        });
        let logs = hub.mcp.shown.logs_offered.then(|| hub.mcp.shown.log_level.clone());
        let count = if roots.is_empty() {
            "none — the server is told of no folder".to_owned()
        } else {
            roots.len().to_string()
        };
        let head = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text3)
                    .child("Roots"),
            )
            .child(
                div()
                    .debug_selector(|| "mcp roots count".into())
                    .text_size(px(10.5))
                    .text_color(theme.text3)
                    .child(count),
            )
            .child(div().flex_1())
            .when(offers_checkout, |it| {
                it.child(
                    push("Add Checkout", false, &theme)
                        .debug_selector(|| "mcp add checkout root".into())
                        .h(px(18.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let Some(checkout) = checkout.clone() else { return };
                            let root = overterm_api_script::mcp::Root::folder(&checkout);
                            this.hub.update(cx, |it, cx| it.add_mcp_root(root, cx));
                        })),
                )
            });
        let rows = roots.into_iter().enumerate().map(|(at, root)| {
            let uri = root.uri.clone();
            div()
                .id(("mcp root", at))
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.0))
                .child(div().flex_1().min_w_0().text_color(theme.text2).child(root.uri.clone()))
                .child(push("Remove", false, &theme).h(px(18.0)).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.hub.update(cx, |it, cx| it.remove_mcp_root(&uri, cx));
                    },
                )))
        });
        let typed = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().flex_1().child(boxed(&self.root_field, &theme)))
            .child(
                push("Add", false, &theme)
                    .debug_selector(|| "mcp add root".into())
                    .h(px(20.0))
                    .on_click(cx.listener(|this, _, _, cx| this.add_typed_root(cx))),
            );
        let levels = logs.map(|now| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(4.0))
                .child(div().text_size(px(10.5)).text_color(theme.text3).child("Logging level"))
                .children(LOG_LEVELS.iter().map(|level| {
                    let first = now.as_deref() == Some(*level);
                    push(*level, first, &theme).h(px(18.0)).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.hub.update(cx, |it, cx| it.set_mcp_log_level(level, cx));
                        },
                    ))
                }))
        });
        div()
            .debug_selector(|| "mcp roots".into())
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.0))
            .pb(px(6.0))
            .border_b_1()
            .border_color(theme.border)
            .child(head)
            .children(rows)
            .child(typed)
            .children(levels)
            .into_any_element()
    }

    pub fn add_typed_root(&mut self, cx: &mut Context<Self>) {
        let typed = self.root_field.read(cx).text().to_owned();
        let added = self.hub.update(cx, |it, cx| it.add_typed_mcp_root(&typed, cx));
        if added {
            self.root_field.update(cx, |it, cx| it.set_text("", cx));
        }
    }

    // MARK: Signing in

    pub fn sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.hub.read(cx).mcp.selected.clone() else { return };
        let typed = self.client_id.read(cx).text().trim().to_owned();
        let client_id = (!typed.is_empty()).then_some(typed);
        self.hub.update(cx, |it, cx| it.sign_in_mcp(&id, client_id, cx));
    }

    /// What a server that answered 401 offers: Sign In, and a client ID to
    /// type for an issuer that registers none.
    pub(crate) fn sign_in_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let signing = self.hub.read(cx).mcp.signing_in.is_some();
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(div().text_color(theme.text2).child(
                "This server wants a sign-in (OAuth). Overterm opens its authorization page in your browser; the token goes to the system's store, never a file.",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().w(px(260.0)).child(boxed(&self.client_id, &theme)))
                    .child(
                        push(if signing { "Signing In…" } else { "Sign In" }, !signing, &theme)
                            .debug_selector(|| "mcp sign in".into())
                            .h(px(22.0))
                            .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
                    ),
            )
            .child(div().text_size(px(11.0)).text_color(theme.text3).child(format!(
                "The client ID only for an issuer that registers no clients by itself, registered there with the redirect {}.",
                overterm_api_script::mcp_sign_in::typed_redirect_uri()
            )))
            .into_any_element()
    }
}
