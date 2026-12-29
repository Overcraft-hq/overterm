//! What the place of the plans has from the app: a block opened in its editor, and what an
//! output leads to.

use std::path::Path;

use gpui::{App, Context, Entity, Window};
use overterm_database::connection::{Connection, Kind};
use overterm_database::guess::{Guess, UNSAVED_ID};
use overterm_editor::Target;
use overterm_kubernetes::show_cluster;
use overterm_terraform::opens::{Database, Engine, Opens};
use overterm_terraform_view::Around;
use overterm_window::Workspace;

use crate::host::go_to;
use crate::settings::Settings;

pub struct Beside(pub Entity<Settings>);

/// A connection as the form starts it. An output says no user and no password: nobody but the
/// person does, in the form.
fn found(it: &Database) -> Guess {
    let kind = match it.engine {
        Engine::Postgres => Kind::Postgres,
        Engine::Mysql => Kind::Mysql,
        Engine::Mariadb => Kind::Mariadb,
        Engine::Redshift => Kind::Redshift,
        Engine::Clickhouse => Kind::Clickhouse,
    };
    let mut connection = Connection::new(UNSAVED_ID, it.path.clone(), kind);
    connection.host.clone_from(&it.host);
    connection.port = it.port.map(i64::from).or(connection.port);
    connection.database = it.name.clone().unwrap_or_default();
    Guess { connection, password: None, note: None }
}

impl Around for Beside {
    fn open_at(
        &self,
        _: &mut Workspace,
        file: &Path,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let target = Target::Line { file: file.to_owned(), line, column: None };
        let here = window.window_handle().downcast::<Workspace>();
        // Which window has it is looked for in all of them, this one too.
        cx.defer(move |cx| go_to(&target, here, cx));
    }

    fn has(&self, opens: &Opens, cx: &App) -> bool {
        let is_on = |key| self.0.read(cx).is_on(key);
        match opens {
            Opens::Web(_) => true,
            Opens::Database(_) => is_on("database.enabled"),
            Opens::Cluster(_) => is_on("kubernetes.enabled"),
        }
    }

    /// An address goes where every other link of the app's goes: to the system's browser.
    fn go_to(
        &self,
        workspace: &mut Workspace,
        opens: &Opens,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match opens {
            Opens::Web(address) => cx.open_url(address),
            Opens::Database(it) => overterm_database_page::open_found(found(it), window, cx),
            Opens::Cluster(cluster) => {
                let (missing, cluster) = (cluster.missing(), cluster.clone());
                let finds = move |all: &[overterm_kubernetes::Known]| {
                    let all = all.iter().map(|it| (&*it.name, &*it.cluster, it.server.as_deref()));
                    cluster.context(all).map(str::to_owned)
                };
                show_cluster(workspace, Box::new(finds), missing, window, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_has_no_user_and_no_password_of_its_own() {
        let (path, host) = ("db.host".to_owned(), "shop.acme.example".to_owned());
        let it = Database { path, engine: Engine::Mysql, host, port: None, name: None };
        let Guess { connection, password, note } = found(&it);
        assert_eq!((connection.kind, connection.port), (Kind::Mysql, Some(3306)));
        assert_eq!((&*connection.host, &*connection.user), ("shop.acme.example", ""));
        assert!(password.is_none() && note.is_none() && !connection.is_production);
        let it = Database { port: Some(3307), name: Some("shop".to_owned()), ..it };
        let made = found(&it).connection;
        assert_eq!((made.port, &*made.database), (Some(3307), "shop"));
    }
}
