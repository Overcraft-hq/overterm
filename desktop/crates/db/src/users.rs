//! A connection's Users page (Swift's `DatabaseUsersModel`): its users and
//! roles, a user's grants, and the changes its engine makes — a new user, a
//! password, a grant, a revoke, a drop — each asked first with every
//! statement shown (a password masked), sent once, kept nowhere: never in a
//! history, a log or a file. Read only while it shows.

use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::{
    AnyWindowHandle, AppContext as _, Context, Entity, Render, SharedString, Subscription, Task,
    WeakEntity, Window, div, prelude::*, px,
};
use overterm_database::connection::{Connection, Kind};
use overterm_database::monitoring::Monitored;
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, GrantFill, NewUser, UserAction, UserStatement, UserStatementMaking,
};
use overterm_database_drivers::Opened;
use overterm_field::{Field, FieldColors};
use overterm_window::{ChromeTheme, Confirmation, Workspace, push};

use crate::secret::SecretField;
use crate::session::Session;

/// Grant…'s choices: the kind of target, its fields, the privileges ticked.
pub struct Granting {
    pub kind: usize,
    /// Each field's text, by its title — kept as the kind changes.
    pub fields: Vec<(String, Entity<Field>)>,
    pub picked: Vec<String>,
    pub grant_option: bool,
}

pub struct Users {
    pub session: Entity<Session>,
    pub connection: Connection,
    pub users: Option<Result<Monitored<Vec<DatabaseUser>>, String>>,
    pub chosen: Option<String>,
    pub grants: Option<Result<Monitored<Vec<DatabaseGrant>>, String>>,
    maker: Option<Arc<dyn UserStatementMaking>>,
    pub is_shown: bool,
    /// What the last change came to; `true` where it failed.
    pub said: Option<(String, bool)>,
    /// The new user's name and password, while they are asked for.
    pub new_user: Option<(Entity<Field>, Entity<SecretField>)>,
    /// Change Password…: the new one twice, while it is asked for.
    pub password: Option<(Entity<SecretField>, Entity<SecretField>)>,
    /// Grant…: what is granted, while it is asked for.
    pub granting: Option<Granting>,
    workspace: WeakEntity<Workspace>,
    handle: AnyWindowHandle,
    theme: ChromeTheme,
    _reading: Option<Task<()>>,
    _hears: Vec<Subscription>,
}

/// Whether its statements are SQL, listed with `;`.
fn is_sql(kind: Kind, maker: Option<&Arc<dyn UserStatementMaking>>) -> bool {
    matches!(kind, Kind::Postgres | Kind::Redshift | Kind::Mysql | Kind::Mariadb)
        || maker.is_some_and(|it| it.form().sql)
}

/// The question a change is asked with (Swift's `UsersConfirm.question`):
/// every statement as shown; on production its scope red and its name typed.
pub fn question(
    title: &str,
    statements: &[UserStatement],
    button: &str,
    sql: bool,
    connection: &Connection,
) -> Confirmation {
    let end = if sql { ";" } else { "" };
    let mut lines: Vec<SharedString> =
        statements.iter().map(|it| format!("{}{end}", it.shown).into()).collect();
    let (mut scope, mut typed) = (connection.name.clone(), None);
    if connection.is_production {
        scope = format!("Production · {scope}");
        typed = Some(connection.name.clone().into());
        lines.push(format!("“{}” is production: type its name to go on.", connection.name).into());
    }
    Confirmation {
        title: title.to_owned().into(),
        scope: Some(scope.into()),
        is_grave: connection.is_production,
        lines,
        typed,
        button: button.to_owned().into(),
        is_destructive: connection.is_production,
        ..Confirmation::default()
    }
}

impl Users {
    pub fn new(
        session: Entity<Session>,
        workspace: WeakEntity<Workspace>,
        handle: AnyWindowHandle,
        theme: ChromeTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let connection = session.read(cx).connection.clone();
        Self {
            session,
            connection,
            users: None,
            chosen: None,
            grants: None,
            maker: None,
            is_shown: false,
            said: None,
            new_user: None,
            password: None,
            granting: None,
            workspace,
            handle,
            theme,
            _reading: None,
            _hears: Vec::new(),
        }
    }

    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        match is_shown {
            true => self.read(cx),
            false => self._reading = None,
        }
        cx.notify();
    }

    fn opened(&self, cx: &gpui::App) -> Option<Arc<Opened>> {
        self.session.read(cx).opened()
    }

    /// The users, and how its statements are made.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        let Some(opened) = self.opened(cx) else { return };
        let work = cx.background_spawn(async move {
            let users = opened.driver.user_management().ok_or("This engine has no users here.")?;
            let maker: Arc<dyn UserStatementMaking> = users.statements().await.into();
            let listed = users.users().await.map_err(|it| it.to_string())?;
            Ok::<_, String>((maker, listed))
        });
        self._reading = Some(cx.spawn(async move |this, cx| {
            let read = work.await;
            let _ = this.update(cx, |this, cx| {
                match read {
                    Ok((maker, listed)) => {
                        this.maker = Some(maker);
                        this.users = Some(Ok(listed));
                    }
                    Err(why) => this.users = Some(Err(why)),
                }
                cx.notify();
            });
        }));
    }

    pub fn listed(&self) -> Vec<DatabaseUser> {
        match &self.users {
            Some(Ok(Monitored::Value(users))) => users.clone(),
            _ => Vec::new(),
        }
    }

    /// Whether the engine offers `action` on the chosen user, and the
    /// connection may change anything.
    pub fn offers(&self, action: UserAction) -> bool {
        let (Some(user), Some(maker)) = (self.user(), &self.maker) else { return false };
        !self.connection.read_only && maker.offers(action, &user)
    }

    fn user(&self) -> Option<DatabaseUser> {
        let chosen = self.chosen.as_ref()?;
        self.listed().into_iter().find(|it| it.id() == *chosen)
    }

    /// A user's grants, read as it is chosen.
    pub fn choose(&mut self, id: String, cx: &mut Context<Self>) {
        self.chosen = Some(id);
        self.grants = None;
        let (Some(opened), Some(user)) = (self.opened(cx), self.user()) else { return };
        let work = cx.background_spawn(async move {
            let users = opened.driver.user_management().ok_or("This engine has no users here.")?;
            users.grants(&user).await.map_err(|it| it.to_string())
        });
        self._reading = Some(cx.spawn(async move |this, cx| {
            let grants = work.await;
            let _ = this.update(cx, |this, cx| {
                this.grants = Some(grants);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Asked first, then sent once; the list read again after.
    fn ask(&mut self, asks: Confirmation, statements: Vec<UserStatement>, cx: &mut Context<Self>) {
        if self.connection.read_only {
            self.said = Some(("This connection is read-only: nothing is changed.".into(), true));
            return cx.notify();
        }
        let users = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
            if yes {
                let _ = users.update(cx, |it, cx| it.send(statements, cx));
            }
        };
        let (workspace, handle) = (self.workspace.clone(), self.handle);
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
            });
        });
    }

    fn send(&mut self, statements: Vec<UserStatement>, cx: &mut Context<Self>) {
        let Some(opened) = self.opened(cx) else { return };
        let work = cx.background_spawn(async move {
            let users = opened.driver.user_management().ok_or("This engine has no users here.")?;
            users.run(statements).await.map_err(|it| it.to_string())
        });
        self._reading = Some(cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |this, cx| {
                this.said = Some(match done {
                    Ok(()) => ("Done.".into(), false),
                    Err(why) => (why, true),
                });
                this.read(cx);
                cx.notify();
            });
        }));
    }

    pub fn ask_drop(&mut self, cx: &mut Context<Self>) {
        let (Some(user), Some(maker)) = (self.user(), self.maker.clone()) else { return };
        let statement = match UserStatementMaking::drop(&*maker, &user) {
            Ok(it) => it,
            Err(refusal) => {
                self.said = Some((refusal.message().to_owned(), true));
                return cx.notify();
            }
        };
        let sql = is_sql(self.connection.kind, Some(&maker));
        let end = if sql { ";" } else { "" };
        let after = if sql {
            "Type its name to drop it. What it owns must be dropped or reassigned first; the \
             server says so if not."
        } else {
            "Type its name to drop it."
        };
        let mut asks = question(
            &format!("Drop {}?", user.display()),
            std::slice::from_ref(&statement),
            "Drop",
            sql,
            &self.connection,
        );
        asks.lines = vec![format!("{}{end}", statement.shown).into(), after.into()];
        asks.typed = Some(user.name.clone().into());
        (asks.is_grave, asks.is_destructive) = (true, true);
        self.ask(asks, vec![statement], cx);
    }

    /// The name and password asked for in place.
    pub fn begin_new(&mut self, cx: &mut Context<Self>) {
        let colors = FieldColors {
            text: self.theme.text,
            dim: self.theme.text3,
            selection: self.theme.accent.opacity(0.35),
        };
        let name = cx.new(|cx| {
            let mut field = Field::new("Name", cx).stops();
            field.colors = colors;
            field
        });
        let theme = self.theme;
        let password = cx.new(|cx| {
            let mut field = SecretField::new("Password", cx);
            field.theme = theme;
            field
        });
        self.new_user = Some((name, password));
        cx.notify();
    }

    /// Change Password…: the new one asked for twice, in place.
    pub fn begin_password(&mut self, cx: &mut Context<Self>) {
        let theme = self.theme;
        let field = |label: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut field = SecretField::new(label, cx);
                field.theme = theme;
                field
            })
        };
        let pair = (field("Password", cx), field("Password again", cx));
        (self.new_user, self.granting) = (None, None);
        self.password = Some(pair);
        cx.notify();
    }

    pub fn ask_password(&mut self, cx: &mut Context<Self>) {
        let (Some((first, again)), Some(maker), Some(user)) =
            (self.password.clone(), self.maker.clone(), self.user())
        else {
            return;
        };
        let password = first.read(cx).secret();
        if *password != *again.read(cx).secret() {
            self.said = Some(("The two passwords differ.".into(), true));
            return cx.notify();
        }
        match maker.password(&user, &password) {
            Ok(statement) => {
                self.password = None;
                let sql = is_sql(self.connection.kind, Some(&maker));
                let title = format!("Change {}'s password?", user.display());
                let asks = question(
                    &title,
                    std::slice::from_ref(&statement),
                    "Change",
                    sql,
                    &self.connection,
                );
                self.ask(asks, vec![statement], cx);
            }
            Err(refusal) => self.said = Some((refusal.message().to_owned(), true)),
        }
        cx.notify();
    }

    /// Grant…: the engine's kinds of target, the first Database's, its
    /// fields filled as the engine says.
    pub fn begin_grant(&mut self, cx: &mut Context<Self>) {
        let Some(maker) = self.maker.clone() else { return };
        let kinds = maker.form().grant_kinds;
        let kind = kinds.iter().position(|it| it.title == "Database").unwrap_or(0);
        let colors = FieldColors {
            text: self.theme.text,
            dim: self.theme.text3,
            selection: self.theme.accent.opacity(0.35),
        };
        let mut fields: Vec<(String, Entity<Field>)> = Vec::new();
        for field in kinds.iter().flat_map(|it| it.fields.iter()) {
            if fields.iter().any(|(title, _)| *title == field.title) {
                continue;
            }
            let text = match &field.fill {
                GrantFill::Empty => String::new(),
                GrantFill::Database => self.connection.database.clone(),
                GrantFill::Schema => "public".into(),
                GrantFill::Text(text) => text.clone(),
            };
            let made = cx.new(|cx| {
                let mut made = Field::new(field.title.clone(), cx);
                made.colors = colors;
                made.set_text(&text, cx);
                made
            });
            self._hears.push(cx.observe(&made, |_, _, cx| cx.notify()));
            fields.push((field.title.clone(), made));
        }
        (self.new_user, self.password) = (None, None);
        self.granting = Some(Granting { kind, fields, picked: Vec::new(), grant_option: false });
        cx.notify();
    }

    /// What Grant… would grant now: its target and the privileges offered on it.
    pub fn grant_target(
        &self,
        cx: &gpui::App,
    ) -> Option<(overterm_database::users::GrantTarget, Vec<String>)> {
        let (granting, maker) = (self.granting.as_ref()?, self.maker.as_ref()?);
        let kinds = maker.form().grant_kinds;
        let kind = kinds.get(granting.kind).or(kinds.first())?;
        let values: Vec<String> = kind
            .fields
            .iter()
            .map(|field| {
                granting
                    .fields
                    .iter()
                    .find(|(title, _)| *title == field.title)
                    .map(|(_, it)| it.read(cx).text().to_owned())
                    .unwrap_or_default()
            })
            .collect();
        let target = maker.target(kind, &values);
        let privileges = maker.privileges(&target);
        Some((target, privileges))
    }

    pub fn ask_grant(&mut self, cx: &mut Context<Self>) {
        let (Some(maker), Some(user)) = (self.maker.clone(), self.user()) else { return };
        let Some((target, offered)) = self.grant_target(cx) else {
            self.said = Some(("Nothing is granted here.".into(), true));
            return cx.notify();
        };
        let Some(granting) = &self.granting else { return };
        let privileges: Vec<String> =
            offered.into_iter().filter(|it| granting.picked.contains(it)).collect();
        match maker.grant(&privileges, &target, &user, granting.grant_option) {
            Ok(statement) => {
                self.granting = None;
                let sql = is_sql(self.connection.kind, Some(&maker));
                let title = format!("Grant to {}?", user.display());
                let asks = question(
                    &title,
                    std::slice::from_ref(&statement),
                    "Grant",
                    sql,
                    &self.connection,
                );
                self.ask(asks, vec![statement], cx);
            }
            Err(refusal) => self.said = Some((refusal.message().to_owned(), true)),
        }
        cx.notify();
    }

    /// A listed grant taken back, asked first.
    pub fn ask_revoke(&mut self, grant: &DatabaseGrant, cx: &mut Context<Self>) {
        let (Some(maker), Some(user)) = (self.maker.clone(), self.user()) else { return };
        let Some(statement) = maker.revoke(grant, &user) else { return };
        let sql = is_sql(self.connection.kind, Some(&maker));
        let title = format!("Revoke from {}?", user.display());
        let asks =
            question(&title, std::slice::from_ref(&statement), "Revoke", sql, &self.connection);
        self.ask(asks, vec![statement], cx);
    }

    /// Whether a listed grant can be taken back here.
    pub fn revokes(&self, grant: &DatabaseGrant) -> bool {
        let (Some(maker), Some(user)) = (&self.maker, self.user()) else { return false };
        !self.connection.read_only && maker.revoke(grant, &user).is_some()
    }

    pub fn ask_create(&mut self, cx: &mut Context<Self>) {
        let (Some((name, password)), Some(maker)) = (self.new_user.clone(), self.maker.clone())
        else {
            return;
        };
        let user = NewUser {
            name: name.read(cx).text().to_owned(),
            password: password.read(cx).secret().to_string(),
            ..NewUser::default()
        };
        match maker.create(&user) {
            Ok(statements) => {
                self.new_user = None;
                let sql = is_sql(self.connection.kind, Some(&maker));
                let title = format!("Create {}?", user.name.trim());
                let asks = question(&title, &statements, "Create", sql, &self.connection);
                self.ask(asks, statements, cx);
            }
            Err(refusal) => self.said = Some((refusal.message().to_owned(), true)),
        }
        cx.notify();
    }
}

impl Render for Users {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let list: gpui::AnyElement = match &self.users {
            None => div().p(px(10.0)).text_color(theme.text3).child("Reading…").into_any_element(),
            Some(Err(why)) => div()
                .p(px(10.0))
                .text_color(theme.orange_text)
                .child(why.clone())
                .into_any_element(),
            Some(Ok(Monitored::Unavailable(gap))) => div()
                .p(px(10.0))
                .text_color(theme.text3)
                .child(gap.reason.clone())
                .into_any_element(),
            Some(Ok(Monitored::Value(users))) => {
                let rows = users.iter().enumerate().map(|(at, user)| {
                    let id = user.id();
                    let is_chosen = self.chosen.as_deref() == Some(id.as_str());
                    let what = if user.is_role { "role" } else { "user" };
                    div()
                        .id(("user", at))
                        .role(Role::ListItem)
                        .flex()
                        .gap(px(8.0))
                        .px(px(10.0))
                        .py(px(2.0))
                        .when(is_chosen, |it| it.bg(theme.row_selected))
                        .child(user.display())
                        .child(div().text_color(theme.text3).child(what))
                        .on_click(cx.listener(move |this, _, _, cx| this.choose(id.clone(), cx)))
                });
                div()
                    .id("users")
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .size_full()
                    .children(rows)
                    .into_any_element()
            }
        };
        let grants: Vec<gpui::AnyElement> = match &self.grants {
            Some(Ok(Monitored::Value(grants))) => grants
                .iter()
                .enumerate()
                .map(|(at, grant)| {
                    let words = format!(
                        "{} {}: {}{}",
                        grant.kind,
                        grant.object,
                        grant.privileges.join(", "),
                        if grant.grantable { " +grant" } else { "" }
                    );
                    let revoke = self.revokes(grant).then(|| {
                        let grant = grant.clone();
                        push("Revoke…", false, &theme)
                            .debug_selector(move || format!("revoke {at}"))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.ask_revoke(&grant, cx)),
                            )
                    });
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().flex_1().child(words))
                        .children(revoke)
                        .into_any_element()
                })
                .collect(),
            Some(Ok(Monitored::Unavailable(gap))) => {
                vec![div().child(gap.reason.clone()).into_any_element()]
            }
            Some(Err(why)) => vec![div().child(why.clone()).into_any_element()],
            None => Vec::new(),
        };
        let password_button = self.offers(UserAction::Password).then(|| {
            push("Change Password…", false, &theme)
                .debug_selector(|| "change password".into())
                .on_click(cx.listener(|this, _, _, cx| this.begin_password(cx)))
        });
        let grant_button = self.offers(UserAction::Grant).then(|| {
            push("Grant…", false, &theme)
                .debug_selector(|| "grant".into())
                .on_click(cx.listener(|this, _, _, cx| this.begin_grant(cx)))
        });
        let boxed = move |child: gpui::AnyElement| {
            div()
                .w(px(180.0))
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(theme.menu_edge)
                .bg(theme.term)
                .child(child)
        };
        let changing = self.password.clone().map(|(first, again)| {
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(10.0))
                .py(px(4.0))
                .child(boxed(first.into_any_element()))
                .child(boxed(again.into_any_element()))
                .child(
                    push("Change…", true, &theme)
                        .debug_selector(|| "change the password".into())
                        .on_click(cx.listener(|this, _, _, cx| this.ask_password(cx))),
                )
        });
        let granting = self.granting.as_ref().zip(self.maker.clone()).map(|(granting, maker)| {
            let form = maker.form();
            let kinds = form.grant_kinds.clone();
            let kind = kinds.get(granting.kind).or(kinds.first()).cloned();
            let pickers = (kinds.len() > 1).then(|| {
                div().flex().gap(px(4.0)).children(kinds.iter().enumerate().map(|(at, it)| {
                    push(it.title.clone(), at == granting.kind, &theme).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if let Some(granting) = &mut this.granting {
                                granting.kind = at;
                            }
                            cx.notify();
                        },
                    ))
                }))
            });
            let fields = kind.iter().flat_map(|kind| kind.fields.clone()).filter_map(|field| {
                let made = granting.fields.iter().find(|(title, _)| *title == field.title)?;
                Some(boxed(made.1.clone().into_any_element()))
            });
            let offered = self.grant_target(cx).map(|it| it.1).unwrap_or_default();
            let privileges = offered.into_iter().map(|privilege| {
                let on = granting.picked.contains(&privilege);
                let name = privilege.clone();
                push(privilege.clone(), on, &theme)
                    .debug_selector(move || format!("privilege {name}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(granting) = &mut this.granting {
                            match granting.picked.iter().position(|it| *it == privilege) {
                                Some(at) => {
                                    granting.picked.remove(at);
                                }
                                None => granting.picked.push(privilege.clone()),
                            }
                        }
                        cx.notify();
                    }))
            });
            let option = form.grant_option.then(|| {
                let on = granting.grant_option;
                push("With grant option", on, &theme).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(granting) = &mut this.granting {
                        granting.grant_option = !granting.grant_option;
                    }
                    cx.notify();
                }))
            });
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .px(px(10.0))
                .py(px(4.0))
                .children(pickers)
                .child(div().flex().gap(px(6.0)).children(fields))
                .child(div().flex().flex_wrap().gap(px(4.0)).children(privileges))
                .child(
                    div().flex().gap(px(6.0)).children(option).child(
                        push("Grant…", true, &theme)
                            .debug_selector(|| "grant them".into())
                            .on_click(cx.listener(|this, _, _, cx| this.ask_grant(cx))),
                    ),
                )
        });
        let new = push("New User…", false, &theme)
            .debug_selector(|| "new user".into())
            .on_click(cx.listener(|this, _, _, cx| this.begin_new(cx)));
        let drop = self.chosen.is_some().then(|| {
            push("Drop…", false, &theme)
                .debug_selector(|| "drop user".into())
                .on_click(cx.listener(|this, _, _, cx| this.ask_drop(cx)))
        });
        let asking = self.new_user.clone().map(|(name, password)| {
            let boxed = |child: gpui::AnyElement| {
                div()
                    .w(px(180.0))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(theme.menu_edge)
                    .bg(theme.term)
                    .child(child)
            };
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(10.0))
                .py(px(4.0))
                .child(boxed(name.into_any_element()))
                .child(boxed(password.into_any_element()))
                .child(
                    push("Create…", true, &theme)
                        .debug_selector(|| "create user".into())
                        .on_click(cx.listener(|this, _, _, cx| this.ask_create(cx))),
                )
        });
        let said = self.said.clone().map(|(words, failed)| {
            let color = if failed { theme.orange_text } else { theme.text3 };
            div().px(px(10.0)).py(px(4.0)).text_color(color).child(words)
        });
        div()
            .id("users page")
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .child(new)
                    .children(password_button)
                    .children(grant_button)
                    .children(drop),
            )
            .children(asking)
            .children(changing)
            .children(granting)
            .children(said)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(div().w(px(260.0)).h_full().child(list))
                    .child(div().w(px(1.0)).h_full().bg(theme.border))
                    .child(
                        div().flex_1().p(px(10.0)).flex().flex_col().gap(px(2.0)).children(grants),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_asked_with_every_statement_and_production_typed() {
        let mut shop = Connection::new("1", "Shop", Kind::Postgres);
        let statements =
            [UserStatement::masked("CREATE ROLE a PASSWORD 'x'", "CREATE ROLE a PASSWORD '••'")];
        let asked = question("Create a?", &statements, "Create", true, &shop);
        assert_eq!(asked.title.as_ref(), "Create a?");
        assert_eq!(asked.lines, [SharedString::from("CREATE ROLE a PASSWORD '••';")]);
        assert_eq!(asked.typed, None);
        assert!(!asked.lines.iter().any(|it| it.contains("'x'")), "the password is masked");
        shop.is_production = true;
        let asked = question("Create a?", &statements, "Create", false, &shop);
        assert_eq!(asked.typed.as_deref(), Some("Shop"));
        assert!(asked.is_grave);
        assert!(asked.scope.is_some_and(|it| it.starts_with("Production")));
    }

    #[test]
    fn the_sql_engines_list_their_statements_with_semicolons() {
        assert!(is_sql(Kind::Mysql, None));
        assert!(!is_sql(Kind::Mongodb, None));
    }
}
