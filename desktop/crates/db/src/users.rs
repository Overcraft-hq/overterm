//! A connection's Users page (Swift's `DatabaseUsersModel`): its users and
//! roles, a user's grants, and the changes its engine makes — a new user, a
//! password, a drop — each asked first with every statement shown (a
//! password masked), sent once, kept nowhere. Read only while it shows.

use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::{
    AnyWindowHandle, AppContext as _, Context, Entity, Render, SharedString, Subscription, Task,
    WeakEntity, Window, div, prelude::*, px,
};
use overterm_database::connection::{Connection, Kind};
use overterm_database::monitoring::Monitored;
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, NewUser, UserStatement, UserStatementMaking,
};
use overterm_database_drivers::Opened;
use overterm_field::{Field, FieldColors};
use overterm_window::{ChromeTheme, Confirmation, Workspace, push};

use crate::secret::SecretField;
use crate::session::Session;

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
        let grants = match &self.grants {
            Some(Ok(Monitored::Value(grants))) => grants
                .iter()
                .map(|it| format!("{} {}: {}", it.kind, it.object, it.privileges.join(", ")))
                .collect::<Vec<_>>(),
            Some(Ok(Monitored::Unavailable(gap))) => vec![gap.reason.clone()],
            Some(Err(why)) => vec![why.clone()],
            None => Vec::new(),
        };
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
                    .children(drop),
            )
            .children(asking)
            .children(said)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(div().w(px(260.0)).h_full().child(list))
                    .child(div().w(px(1.0)).h_full().bg(theme.border))
                    .child(
                        div()
                            .flex_1()
                            .p(px(10.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .children(grants.into_iter().map(|it| div().child(it))),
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
