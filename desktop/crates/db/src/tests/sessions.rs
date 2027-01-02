//! What a Server page stops and what a Users page changes, over a driver of
//! the test's own: a session's statement cancelled, a password changed, a
//! privilege granted and revoked — each asked first, the password never shown.

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext};
use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::{Connection, Kind};
use overterm_database::dialect::TableName;
use overterm_database::driver::{Answer, Driver, Told};
use overterm_database::monitoring::{MonitorPart, Monitored, Monitoring, ServerOverview, Session};
use overterm_database::result::QueryResult;
use overterm_database::users::{
    DatabaseGrant, DatabaseUser, GrantTarget, SqlUserStatements, UserDialect, UserManagement,
    UserStatement, UserStatementMaking,
};
use overterm_database_drivers::Opened;

use super::Stage;
use crate::console::Console;

#[derive(Clone, Default)]
struct Fake {
    stopped: Arc<Mutex<Vec<(String, bool)>>>,
    sent: Arc<Mutex<Vec<(String, String)>>>,
}

impl Driver for Fake {
    fn connect(&self) -> Answer<'_, ()> {
        Box::pin(async { Ok(()) })
    }
    fn close(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        Box::pin(async {})
    }
    fn execute<'a>(&'a self, _: &'a str, _: usize) -> Answer<'a, QueryResult> {
        Box::pin(async { Ok(QueryResult::said("Done")) })
    }
    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async { Ok(vec!["public".into()]) })
    }
    fn tables<'a>(&'a self, _: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn columns<'a>(&'a self, _: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }
    fn user_management(&self) -> Option<&dyn UserManagement> {
        Some(self)
    }
}

fn session(id: &str, own: bool) -> Session {
    Session {
        id: id.into(),
        user: Some("app".into()),
        state: Some("active".into()),
        statement: Some("SELECT pg_sleep(60)".into()),
        is_own: own,
        ..Session::default()
    }
}

impl Monitoring for Fake {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![MonitorPart::Activity]
    }
    fn overview(&self) -> Answer<'_, ServerOverview> {
        Box::pin(async { Ok(ServerOverview::default()) })
    }
    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async { Ok(Monitored::Value(vec![session("41", true), session("42", false)])) })
    }
    fn stop_session<'a>(&'a self, id: &'a str, terminate: bool) -> Answer<'a, ()> {
        self.stopped.lock().unwrap().push((id.to_owned(), terminate));
        Box::pin(async { Ok(()) })
    }
}

impl UserManagement for Fake {
    fn users(&self) -> Answer<'_, Monitored<Vec<DatabaseUser>>> {
        Box::pin(async { Ok(Monitored::Value(vec![DatabaseUser::new("app")])) })
    }
    fn grants<'a>(&'a self, _: &'a DatabaseUser) -> Answer<'a, Monitored<Vec<DatabaseGrant>>> {
        let table = TableName { schema: Some("public".into()), name: "orders".into() };
        let grant = DatabaseGrant {
            kind: "table".into(),
            object: "public.orders".into(),
            privileges: vec!["SELECT".into()],
            grantable: false,
            target: Some(GrantTarget::Table(table)),
        };
        Box::pin(async move { Ok(Monitored::Value(vec![grant])) })
    }
    fn run(&self, statements: Vec<UserStatement>) -> Answer<'_, ()> {
        let mut sent = self.sent.lock().unwrap();
        sent.extend(statements.into_iter().map(|it| (it.sql.clone(), it.shown.clone())));
        Box::pin(async { Ok(()) })
    }
    fn statements(&self) -> Told<'_, Box<dyn UserStatementMaking>> {
        Box::pin(async {
            Box::new(SqlUserStatements { dialect: UserDialect::Postgres })
                as Box<dyn UserStatementMaking>
        })
    }
}

/// A PostgreSQL connection over the fake, open, its console shown.
fn open(stage: &mut Stage, fake: &Fake) -> Entity<Console> {
    let session = stage.hub.update(&mut stage.cx, |it, cx| {
        let connection = it.connection("1").unwrap();
        it.session(&connection, cx)
    });
    let opened = Opened { driver: Box::new(fake.clone()), tunnel: None };
    stage.cx.update(|_, cx| session.update(cx, |it, cx| it.opened_with(opened, cx)));
    stage.console("1")
}

fn postgres() -> Connection {
    let mut it = Connection::new("1", "Shop", Kind::Postgres);
    it.host = "db".into();
    it.database = "shop".into();
    it
}

#[gpui::test]
fn a_sessions_statement_is_cancelled_asked_first_never_its_own(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let mut stage = Stage::new(vec![postgres()], cx);
    let console = open(&mut stage, &fake);
    stage.cx.update(|_, cx| console.update(cx, |it, cx| it.toggle_server(cx)));
    let server = stage.cx.update(|_, cx| console.read(cx).server.clone()).unwrap();
    stage.until("listed", |it| it.cx.update(|_, cx| !server.read(cx).stoppable(cx).is_empty()));
    let listed = stage.cx.update(|_, cx| server.read(cx).stoppable(cx));
    assert!(listed[0].1.is_empty(), "its own session isn't stopped from here");
    assert_eq!(listed[1].1.len(), 2, "cancel, terminate");
    let (session, stops) = listed[1].clone();
    let cancel = stops.into_iter().find(|it| !it.terminate).unwrap();
    stage.cx.update(|_, cx| server.update(cx, |it, cx| it.ask_stop(session, cancel, cx)));
    stage.until("asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert_eq!(asked.title.as_ref(), "Cancel session 42's statement?");
    assert_eq!(asked.lines[0].as_ref(), "pg_cancel_backend(42)");
    stage.press("say yes");
    stage.until("stopped", |_| !fake.stopped.lock().unwrap().is_empty());
    assert_eq!(fake.stopped.lock().unwrap()[0], ("42".to_owned(), false));
}

#[gpui::test]
fn a_password_is_changed_a_privilege_granted_and_revoked(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let mut stage = Stage::new(vec![postgres()], cx);
    let console = open(&mut stage, &fake);
    stage.cx.update(|_, cx| console.update(cx, |it, cx| it.toggle_users(cx)));
    let users = stage.cx.update(|_, cx| console.read(cx).users.clone()).unwrap();
    stage.until("listed", |it| it.cx.update(|_, cx| !users.read(cx).listed().is_empty()));
    let id = stage.cx.update(|_, cx| users.read(cx).listed()[0].id());
    stage.cx.update(|_, cx| users.update(cx, |it, cx| it.choose(id, cx)));
    stage.until("its grants", |it| it.cx.update(|_, cx| users.read(cx).grants.is_some()));
    // The password twice; differing, refused.
    stage.cx.update(|_, cx| {
        users.update(cx, |it, cx| {
            it.begin_password(cx);
            let (first, again) = it.password.clone().unwrap();
            first.update(cx, |it, _| it.fill("made-up-pw"));
            again.update(cx, |it, _| it.fill("made-up-px"));
            it.ask_password(cx);
        })
    });
    let said = stage.cx.update(|_, cx| users.read(cx).said.clone());
    assert_eq!(said, Some(("The two passwords differ.".to_owned(), true)));
    stage.cx.update(|_, cx| {
        users.update(cx, |it, cx| {
            let (_, again) = it.password.clone().unwrap();
            again.update(cx, |it, _| it.fill("made-up-pw"));
            it.ask_password(cx);
        })
    });
    stage.until("asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert_eq!(asked.title.as_ref(), "Change app's password?");
    let shown = asked.lines.iter().map(|it| it.to_string()).collect::<Vec<_>>().join("\n");
    assert!(!shown.contains("made-up-pw"), "masked: {shown}");
    stage.press("say yes");
    stage.until("sent", |_| !fake.sent.lock().unwrap().is_empty());
    let (sent, shown) = fake.sent.lock().unwrap()[0].clone();
    assert!(sent.starts_with("ALTER ROLE") && !shown.contains("made-up-pw"), "{shown}");
    // A grant on a schema's tables.
    stage.cx.update(|_, cx| users.update(cx, |it, cx| it.begin_grant(cx)));
    let offered = stage.cx.update(|_, cx| users.read(cx).grant_target(cx).unwrap().1);
    assert!(offered.contains(&"CONNECT".to_owned()), "{offered:?}");
    stage.cx.update(|_, cx| {
        users.update(cx, |it, cx| {
            it.granting.as_mut().unwrap().picked.push("CONNECT".into());
            it.ask_grant(cx);
        })
    });
    stage.until("asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert_eq!(asked.title.as_ref(), "Grant to app?");
    assert!(asked.lines[0].starts_with("GRANT CONNECT ON DATABASE"), "{:?}", asked.lines);
    stage.press("say yes");
    stage.until("granted", |_| fake.sent.lock().unwrap().len() == 2);
    // The listed grant revoked.
    stage.until("its grants", |it| it.cx.update(|_, cx| users.read(cx).grants.is_some()));
    stage.press("revoke 0");
    stage.until("asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert_eq!(asked.title.as_ref(), "Revoke from app?");
    assert!(asked.lines[0].starts_with("REVOKE SELECT ON"), "{:?}", asked.lines);
    stage.press("say yes");
    stage.until("revoked", |_| fake.sent.lock().unwrap().len() == 3);
}
