//! The connection form, as a sheet over the window: a new connection, or one
//! edited. What is typed into a secret's field stays in memory until Save
//! hands it to the keychain; the file never has it. Test Connection opens a
//! driver of its own and closes it again.

use std::collections::HashMap;
use std::time::Instant;

use gpui::accesskit::Role;
use gpui::{
    App, AppContext as _, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Render, SharedString, Subscription, Task, Window, div, prelude::*, px,
};
use overterm_database::connection::{Connection, Kind};
use overterm_database::store::SecretKind;
use overterm_database_drivers::Secrets;
use overterm_field::{Field, FieldColors, FieldEvent};
use overterm_window::{ChromeTheme, push, tick};
use zeroize::Zeroizing;

use crate::form::{self, Flag, Row, Saved, Text};
use crate::hub::{Databases, Typed, secrets_of};
use crate::secret::{SecretEvent, SecretField};

pub enum SheetEvent {
    Closed,
    Saved(Box<Connection>),
    /// A field's clipboard, which it leaves to whoever has it.
    Said(Entity<Field>, FieldEvent),
}

pub struct ConnectionSheet {
    hub: Entity<Databases>,
    pub draft: Connection,
    original: Connection,
    pub is_new: bool,
    pub(crate) saved: Saved,
    theme: ChromeTheme,
    pub fields: HashMap<Text, Entity<Field>>,
    pub secrets: HashMap<SecretKind, Entity<SecretField>>,
    /// Why it can't be saved, or what the store refused.
    pub problem: Option<String>,
    /// What Test Connection came to: words, and whether it connected.
    pub tested: Option<(String, bool)>,
    testing: Option<Task<()>>,
    focus: FocusHandle,
    _hears: Vec<Subscription>,
}

impl EventEmitter<SheetEvent> for ConnectionSheet {}

impl Focusable for ConnectionSheet {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.fields.get(&Text::Name).map_or_else(|| self.focus.clone(), |it| it.focus_handle(cx))
    }
}

/// A new connection's id, as Swift's `UUID().uuidString` writes one.
pub fn new_id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system's random numbers");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|it| format!("{it:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

impl ConnectionSheet {
    /// `connection`: one to edit; `None`, a new one of PostgreSQL.
    pub fn new(
        hub: Entity<Databases>,
        connection: Option<Connection>,
        theme: ChromeTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let is_new = connection.is_none();
        let draft = connection.unwrap_or_else(|| {
            let mut it = Connection::new(new_id(), "", Kind::Postgres);
            form::change_kind(&mut it, Kind::Postgres);
            it.host = "localhost".into();
            it
        });
        let saved = if is_new { Saved::default() } else { hub.read(cx).saved(&draft.id) };
        let mut sheet = Self {
            hub,
            original: draft.clone(),
            draft,
            is_new,
            saved,
            theme,
            fields: HashMap::new(),
            secrets: HashMap::new(),
            problem: None,
            tested: None,
            testing: None,
            focus: cx.focus_handle(),
            _hears: Vec::new(),
        };
        sheet.make_fields(cx);
        sheet
    }

    /// A connection found elsewhere, new, filled in: its password in the
    /// form's field until Save puts it in the keychain.
    pub fn found(
        hub: Entity<Databases>,
        found: overterm_database::guess::Guess,
        theme: ChromeTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut connection = found.connection;
        // Its own, once saved: never the found one's stand-in.
        connection.id = new_id();
        let mut sheet = Self::new(hub, Some(connection), theme, cx);
        (sheet.is_new, sheet.saved) = (true, crate::form::Saved::default());
        sheet.problem = found.note;
        if let Some(password) = found.password.filter(|it| !it.is_empty())
            && let Some(field) = sheet.secrets.get(&SecretKind::Password)
        {
            field.update(cx, |it, _| it.fill(&password));
        }
        sheet
    }

    /// A field for every row that has none yet, filled from the draft.
    fn make_fields(&mut self, cx: &mut Context<Self>) {
        let colors = FieldColors {
            text: self.theme.text,
            dim: self.theme.text3,
            selection: self.theme.accent.opacity(0.35),
        };
        for row in form::rows(&self.draft, &self.saved) {
            match row {
                Row::Text { which, label, hint } if !self.fields.contains_key(&which) => {
                    let placeholder = if hint.is_empty() { label } else { hint };
                    let value = form::get(&self.draft, which);
                    let field = cx.new(|cx| {
                        let mut field = Field::new(placeholder, cx).stops();
                        field.colors = colors;
                        field.set_text(&value, cx);
                        field
                    });
                    let hears = cx.subscribe(&field, move |this, field, event, cx| {
                        this.field_said(which, field, event, cx);
                    });
                    self._hears.push(hears);
                    self.fields.insert(which, field);
                }
                Row::Secret { kind, label } if !self.secrets.contains_key(&kind) => {
                    let theme = self.theme;
                    let field = cx.new(|cx| {
                        let mut field = SecretField::new(label, cx);
                        field.theme = theme;
                        field
                    });
                    let hears = cx.subscribe(&field, |this, _, event, cx| match event {
                        SecretEvent::Changed => {
                            this.tested = None;
                            cx.notify();
                        }
                        SecretEvent::Entered => this.save(cx),
                    });
                    self._hears.push(hears);
                    self.secrets.insert(kind, field);
                }
                _ => {}
            }
        }
    }

    fn field_said(
        &mut self,
        which: Text,
        field: Entity<Field>,
        event: &FieldEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                form::set(&mut self.draft, which, &text);
                self.problem = None;
                self.tested = None;
                // A region names S3's endpoint: the field says it again.
                if which == Text::Location
                    && let Some(host) = self.fields.get(&Text::Host)
                {
                    let host_text = self.draft.host.clone();
                    if host.read(cx).text() != host_text {
                        host.update(cx, |it, cx| it.set_text(&host_text, cx));
                    }
                }
                self.make_fields(cx);
            }
            FieldEvent::Entered(_) => self.save(cx),
            FieldEvent::Escaped => cx.emit(SheetEvent::Closed),
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                cx.emit(SheetEvent::Said(field, event.clone()));
            }
        }
        cx.notify();
    }

    /// Another kind: its rows, its port.
    pub fn kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if self.draft.kind == kind {
            return;
        }
        form::change_kind(&mut self.draft, kind);
        // What the fields show now: the port has changed.
        for (which, field) in &self.fields {
            let value = form::get(&self.draft, *which);
            if field.read(cx).text() != value {
                field.update(cx, |it, cx| it.set_text(&value, cx));
            }
        }
        (self.problem, self.tested) = (None, None);
        self.make_fields(cx);
        cx.notify();
    }

    pub fn turn(&mut self, which: Flag, cx: &mut Context<Self>) {
        let on = !form::is_on(&self.draft, which);
        form::turn(&mut self.draft, which, on);
        if which == Flag::InMemory
            && let Some(file) = self.fields.get(&Text::File)
        {
            let path = self.draft.file_path.clone();
            file.update(cx, |it, cx| it.set_text(&path, cx));
        }
        (self.problem, self.tested) = (None, None);
        self.make_fields(cx);
        cx.notify();
    }

    pub fn choose(&mut self, which: form::Pick, raw: &str, cx: &mut Context<Self>) {
        form::choose(&mut self.draft, which, raw);
        if which == form::Pick::Provider {
            for (text, field) in &self.fields {
                let value = form::get(&self.draft, *text);
                if field.read(cx).text() != value {
                    field.update(cx, |it, cx| it.set_text(&value, cx));
                }
            }
        }
        (self.problem, self.tested) = (None, None);
        self.make_fields(cx);
        cx.notify();
    }

    /// What the form makes: the draft, its origin dropped where its address
    /// was changed.
    fn edited(&self) -> Connection {
        self.draft.edited(&self.original)
    }

    /// What was typed into the secrets' fields that are on the form now.
    fn typed(&self, cx: &App) -> Typed {
        let shown: Vec<SecretKind> = form::rows(&self.draft, &self.saved)
            .into_iter()
            .filter_map(|row| match row {
                Row::Secret { kind, .. } => Some(kind),
                _ => None,
            })
            .collect();
        shown
            .into_iter()
            .filter_map(|kind| {
                let field = self.secrets.get(&kind)?.read(cx);
                Some((kind, (!field.is_empty()).then(|| field.secret())))
            })
            .collect()
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(problem) = form::problem(&self.draft) {
            self.problem = Some(problem);
            return cx.notify();
        }
        let connection = self.edited();
        let typed = self.typed(cx);
        let saved = self.hub.update(cx, |it, cx| it.save(connection.clone(), typed, cx));
        match saved {
            Ok(()) => cx.emit(SheetEvent::Saved(Box::new(connection))),
            Err(error) => {
                self.problem = Some(error.to_string());
                cx.notify();
            }
        }
    }

    /// Opens the connection as the form has it — the keychain's secrets where
    /// nothing was typed — and closes it again.
    pub fn test(&mut self, cx: &mut Context<Self>) {
        if let Some(problem) = form::problem(&self.draft) {
            self.problem = Some(problem);
            return cx.notify();
        }
        self.problem = None;
        let drivers = match self.hub.update(cx, |it, _| it.drivers()) {
            Ok(drivers) => drivers,
            Err(why) => {
                self.tested = Some((why, false));
                return cx.notify();
            }
        };
        let connection = self.edited();
        let typed = self.typed(cx);
        let store = self.hub.read(cx).store_handle();
        let is_new = self.is_new;
        let id = connection.id.clone();
        let reaches = self.hub.read(cx).reaches().and_then(|it| it(&connection, true, cx));
        let work = async move |connection: Connection| {
            let mut secrets = if is_new {
                Secrets::default()
            } else {
                secrets_of(&store, &id).unwrap_or_default()
            };
            for (kind, text) in typed {
                let Some(text) = text else { continue };
                let slot = match kind {
                    SecretKind::Password => &mut secrets.password,
                    SecretKind::ServiceAccount => &mut secrets.service_account,
                    SecretKind::Ssh => &mut secrets.ssh,
                    SecretKind::Registry => &mut secrets.registry,
                    SecretKind::ClientKey => &mut secrets.client_key,
                    SecretKind::ClientPassphrase => &mut secrets.client_passphrase,
                };
                *slot = Some(Zeroizing::new(text.to_string()));
            }
            let started = Instant::now();
            let opened = crate::session::open(&drivers, &connection, &secrets).await?;
            opened.driver.close().await;
            Ok::<_, overterm_database::result::DatabaseError>(started.elapsed())
        };
        self.tested = Some(("Testing…".into(), true));
        self.testing = Some(cx.spawn(async move |this, cx| {
            let reached = match reaches {
                Some(reaches) => reaches.await,
                None => Ok(connection),
            };
            let answer = match reached {
                Ok(connection) => cx.background_spawn(work(connection)).await,
                Err(why) => Err(overterm_database::result::DatabaseError::failed(why)),
            };
            let _ = this.update(cx, |this, cx| {
                this.testing = None;
                this.tested = Some(match answer {
                    Ok(took) => (format!("Connected in {} ms", took.as_millis()), true),
                    Err(error) => (error.to_string(), false),
                });
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn is_testing(&self) -> bool {
        self.testing.is_some()
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" => cx.emit(SheetEvent::Closed),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn small(&self, words: impl Into<SharedString>) -> Div {
        div().text_size(px(11.0)).text_color(self.theme.text3).child(words.into())
    }

    fn boxed(&self, child: impl IntoElement) -> Div {
        div()
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(self.theme.menu_edge)
            .bg(self.theme.term)
            .child(child)
    }

    fn line(&self, label: impl Into<SharedString>, child: impl IntoElement) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(div().w(px(150.0)).flex_none().text_color(self.theme.text2).child(label.into()))
            .child(div().flex_1().min_w_0().child(child))
    }

    fn row(&self, row: Row, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let theme = self.theme;
        Some(match row {
            Row::Text { which, label, .. } => {
                let field = self.fields.get(&which)?.clone();
                self.line(label, self.boxed(field)).into_any_element()
            }
            Row::Secret { kind, label } => {
                let field = self.secrets.get(&kind)?.clone();
                self.line(label, self.boxed(field)).into_any_element()
            }
            Row::Flag { which, label, note } => {
                let on = form::is_on(&self.draft, which);
                tick(flag_id(which), label, note.map(SharedString::from), on, &theme)
                    .on_click(cx.listener(move |this, _, _, cx| this.turn(which, cx)))
                    .into_any_element()
            }
            Row::Pick { which, label, options } => {
                let now = form::chosen(&self.draft, which);
                let choices = options.into_iter().map(|(raw, title)| {
                    let is_on = raw == now;
                    let id = SharedString::from(format!("{which:?} {raw}"));
                    div()
                        .id(id)
                        .role(Role::RadioButton)
                        .aria_label(title.clone())
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .map(|it| match is_on {
                            true => it.bg(theme.accent).text_color(gpui::white()),
                            false => it.bg(theme.icon).hover(move |s| s.bg(theme.row_hovered)),
                        })
                        .child(title)
                        .on_click(cx.listener(move |this, _, _, cx| this.choose(which, &raw, cx)))
                });
                let choices = div().flex().flex_wrap().gap(px(4.0)).children(choices);
                self.line(label, choices).into_any_element()
            }
            Row::Note(words) => self.small(words).pl(px(160.0)).into_any_element(),
        })
    }

    fn kinds(&self, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let chips = form::kinds().iter().map(|kind| {
            let kind = *kind;
            let is_on = kind == self.draft.kind;
            div()
                .id(SharedString::from(format!("kind {}", kind.raw())))
                .role(Role::RadioButton)
                .aria_label(kind.title())
                .px(px(7.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .map(|it| match is_on {
                    true => it.bg(theme.accent).text_color(gpui::white()),
                    false => it.bg(theme.icon).hover(move |s| s.bg(theme.row_hovered)),
                })
                .child(kind.title())
                .on_click(cx.listener(move |this, _, _, cx| this.kind(kind, cx)))
        });
        self.line("Database", div().flex().flex_wrap().gap(px(4.0)).children(chips))
    }
}

fn flag_id(which: Flag) -> &'static str {
    match which {
        Flag::ReadOnly => "read-only",
        Flag::Production => "production",
        Flag::Ssh => "ssh",
        Flag::Srv => "srv",
        Flag::InMemory => "in memory",
        Flag::SeesSecrets => "sees secrets",
        Flag::PathStyle => "path style",
        Flag::Https => "https",
    }
}

impl Render for ConnectionSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, size) = (self.theme, window.viewport_size());
        let named = if self.is_new { "New Connection" } else { "Edit Connection" };
        let title = div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).child(named);
        let rows = form::rows(&self.draft, &self.saved);
        let mut lines: Vec<gpui::AnyElement> = Vec::new();
        let mut rows = rows.into_iter();
        if let Some(name) = rows.next() {
            lines.extend(self.row(name, cx));
        }
        lines.push(self.kinds(cx).into_any_element());
        lines.extend(rows.filter_map(|row| self.row(row, cx)));
        let origin = self.original.origin.as_ref().map(|origin| {
            let kept = self.edited().origin.is_some();
            let words = if kept {
                origin.form_note()
            } else {
                format!(
                    "No longer looked up from {}: it connects to the address here.",
                    origin.said()
                )
            };
            self.small(words)
        });
        let status =
            self.problem.clone().map(|it| (it, false)).or_else(|| self.tested.clone()).map(
                |(words, good)| {
                    let color = if good { theme.text2 } else { theme.orange_text };
                    self.small(words).text_color(color)
                },
            );
        let testing = self.is_testing();
        let test = push(if testing { "Testing…" } else { "Test Connection" }, false, &theme)
            .on_click(cx.listener(|this, _, _, cx| this.test(cx)));
        let cancel = push("Cancel", false, &theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SheetEvent::Closed)));
        let save = push(if self.is_new { "Add" } else { "Save" }, true, &theme)
            .on_click(cx.listener(|this, _, _, cx| this.save(cx)));
        div()
            .id("connection form")
            .debug_selector(|| "connection form".into())
            .role(Role::Dialog)
            .aria_label(named)
            .tab_group()
            .on_key_down(cx.listener(Self::key))
            .w(px(620.0))
            .max_w(size.width - px(48.0))
            .max_h(size.height - px(64.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(18.0))
            .rounded(px(12.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(title)
            .children(origin)
            .child(
                div()
                    .id("connection fields")
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(lines),
            )
            .children(status)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(test)
                    .child(div().flex_1())
                    .child(cancel)
                    .child(save),
            )
    }
}
