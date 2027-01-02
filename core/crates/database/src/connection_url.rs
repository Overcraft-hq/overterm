//! A connection URL pasted into the page (Swift's `ConnectionURL`):
//! `postgres://user:password@host:5432/db?sslmode=require` read into a
//! connection, its password apart — for the form's secret field, never the
//! file — and what of it wasn't read counted, so the form can say so.

use crate::connection::{Connection, Kind, SslMode};

/// What a URL gave.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub connection: Connection,
    /// For the form's field until Save hands it to the keychain.
    pub password: Option<String>,
    /// The query's parameters that weren't read, by name.
    pub unread: Vec<String>,
}

impl Read {
    /// What the form says of it; `None` when all of it was read.
    pub fn note(&self) -> Option<String> {
        match self.unread.len() {
            0 => None,
            1 => Some(format!("1 setting of the URL wasn't read: {}.", self.unread[0])),
            count => Some(format!(
                "{count} settings of the URL weren't read: {}.",
                self.unread.join(", ")
            )),
        }
    }
}

fn kind_of(scheme: &str) -> Option<Kind> {
    Some(match scheme.to_ascii_lowercase().as_str() {
        "postgres" | "postgresql" => Kind::Postgres,
        "mysql" => Kind::Mysql,
        "mariadb" => Kind::Mariadb,
        "redis" | "rediss" => Kind::Redis,
        "mongodb" | "mongodb+srv" => Kind::Mongodb,
        "clickhouse" => Kind::Clickhouse,
        "sqlite" | "file" => Kind::Sqlite,
        _ => return None,
    })
}

/// `%xx` read; `None` where it isn't UTF-8.
fn decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' && at + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[at + 1..at + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The URL read into a new connection with `id`; `None` when it isn't one.
pub fn read(url: &str, id: &str) -> Option<Read> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;
    let kind = kind_of(scheme)?;
    let mut connection = Connection::new(id, "", kind);
    connection.port = kind.default_port().map(i64::from);
    let (rest, query) = match rest.split_once('?') {
        Some((rest, query)) => (rest, Some(query)),
        None => (rest, None),
    };
    let rest = rest.split('#').next().unwrap_or_default();
    if kind == Kind::Sqlite {
        connection.file_path = decoded(rest)?;
        connection.name = std::path::Path::new(&connection.file_path)
            .file_stem()
            .map(|it| it.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Some(Read { connection, password: None, unread: unread_all(query) });
    }
    let (authority, path) = match rest.split_once('/') {
        Some((authority, path)) => (authority, path),
        None => (rest, ""),
    };
    let (user_part, host_part) = match authority.rsplit_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, authority),
    };
    let mut password = None;
    if let Some(user_part) = user_part {
        let (user, secret) = match user_part.split_once(':') {
            Some((user, secret)) => (user, Some(secret)),
            None => (user_part, None),
        };
        connection.user = decoded(user)?;
        password = match secret {
            Some(secret) => Some(decoded(secret)?).filter(|it| !it.is_empty()),
            None => None,
        };
    }
    let (host, port) = match host_part.strip_prefix('[') {
        Some(bracketed) => {
            let (host, after) = bracketed.split_once(']')?;
            (host.to_owned(), after.strip_prefix(':'))
        }
        None => match host_part.rsplit_once(':') {
            Some((host, port)) => (host.to_owned(), Some(port)),
            None => (host_part.to_owned(), None),
        },
    };
    if host.is_empty() {
        return None;
    }
    connection.host = decoded(&host)?;
    if let Some(port) = port.filter(|it| !it.is_empty()) {
        connection.port = Some(port.parse::<u16>().ok()?.into());
    }
    let database = decoded(path.trim_end_matches('/'))?;
    if kind == Kind::Redis {
        // Redis's path is its database's number.
        if !database.is_empty() && database.parse::<u32>().is_err() {
            return None;
        }
    }
    connection.database = database;
    connection.name = if connection.database.is_empty() {
        connection.host.clone()
    } else {
        format!("{} on {}", connection.database, connection.host)
    };
    connection.srv = scheme.eq_ignore_ascii_case("mongodb+srv");
    let mut unread = Vec::new();
    for pair in query.unwrap_or_default().split('&').filter(|it| !it.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = decoded(value).unwrap_or_default();
        match (kind, name.to_ascii_lowercase().as_str()) {
            (Kind::Postgres, "sslmode") => match SslMode::from_raw(&value) {
                Some(mode) => connection.ssl_mode = mode,
                None => unread.push(name.to_owned()),
            },
            (Kind::Mongodb, "authsource") => connection.auth_source = value,
            _ => unread.push(name.to_owned()),
        }
    }
    if scheme.eq_ignore_ascii_case("rediss") {
        connection.ssl_mode = SslMode::Require;
    }
    Some(Read { connection, password, unread })
}

fn unread_all(query: Option<&str>) -> Vec<String> {
    let pairs = query.unwrap_or_default().split('&').filter(|it| !it.is_empty());
    pairs.map(|it| it.split('=').next().unwrap_or_default().to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_postgres_url_its_password_apart_and_what_wasnt_read_counted() {
        let read = read(
            "postgres://shop:s%40cret@db.example.com:6543/orders?sslmode=require&application_name=x&connect_timeout=5",
            "ID",
        )
        .unwrap();
        let it = &read.connection;
        assert_eq!(
            (it.kind, it.host.as_str(), it.port),
            (Kind::Postgres, "db.example.com", Some(6543))
        );
        assert_eq!((it.user.as_str(), it.database.as_str()), ("shop", "orders"));
        assert_eq!(it.ssl_mode, SslMode::Require);
        assert_eq!(it.name, "orders on db.example.com");
        assert_eq!(read.password.as_deref(), Some("s@cret"));
        assert_eq!(read.unread, ["application_name", "connect_timeout"]);
        assert!(read.note().unwrap().starts_with("2 settings of the URL weren't read"));
    }

    #[test]
    fn other_kinds_and_what_isnt_a_url() {
        let redis = read("rediss://:pw@cache:6380/2", "ID").unwrap();
        assert_eq!((redis.connection.kind, redis.connection.port), (Kind::Redis, Some(6380)));
        assert_eq!(redis.password.as_deref(), Some("pw"));
        let mysql = read("mysql://root@[::1]/app", "ID").unwrap();
        assert_eq!((mysql.connection.host.as_str(), mysql.connection.port), ("::1", Some(3306)));
        assert_eq!(mysql.password, None);
        assert!(read("https://example.com", "ID").is_none());
        assert!(read("postgres://", "ID").is_none());
        assert!(read("postgres://h:notaport/db", "ID").is_none());
        assert!(read("not a url", "ID").is_none());
    }
}
