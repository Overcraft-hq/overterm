//! What a bucket's writes ask before they go (Swift's `StorageCopy.question`,
//! `uploadQuestion`, the window's delete sheet, `DatabaseProduction.guarded`):
//! a delete always; a copy, a move or a rename over a file already there, or
//! when that couldn't be read; on production every change, the connection's
//! name typed. Pure.

use gpui::SharedString;
use overterm_database::connection::Connection;
use overterm_database::storage_copy::{folder, name};
use overterm_window::Confirmation;

/// Production's guard over a question: red, destroying, its scope marked,
/// the connection's name typed where nothing else is.
pub fn guarded(mut asked: Confirmation, connection: &Connection) -> Confirmation {
    if !connection.is_production {
        return asked;
    }
    asked.is_grave = true;
    asked.is_destructive = true;
    let scope = asked.scope.take().unwrap_or_else(|| connection.name.clone().into());
    asked.scope = Some(format!("Production · {scope}").into());
    if asked.typed.is_none() {
        asked.typed = Some(connection.name.clone().into());
        asked
            .lines
            .push(format!("“{}” is production: type its name to go on.", connection.name).into());
    }
    asked
}

/// The first five of a list, a line each, and `…` past them.
fn listed(names: &[String]) -> Vec<SharedString> {
    let mut lines: Vec<SharedString> =
        names.iter().take(5).map(|it| SharedString::from(it.clone())).collect();
    if names.len() > 5 {
        lines.push("…".into());
    }
    lines
}

/// A file's or a folder's every key deleted, from `place` (`s3://bucket/`).
pub fn delete(keys: &[String], place: &str, connection: &Connection) -> Confirmation {
    let files: Vec<String> = keys.iter().filter(|it| !it.ends_with('/')).cloned().collect();
    let title = if files.len() <= 1 {
        let first = keys
            .first()
            .map(|it| it.rsplit('/').find(|part| !part.is_empty()).unwrap_or(it).to_owned());
        format!("Delete “{}”?", first.unwrap_or_default())
    } else {
        format!("Delete {} files?", files.len())
    };
    let mut lines = if files.len() > 1 { listed(&files) } else { Vec::new() };
    lines.push(format!("From {place}. This can't be undone.").into());
    guarded(
        Confirmation {
            title: title.into(),
            scope: Some(place.to_owned().into()),
            lines,
            button: "Delete".into(),
            is_destructive: true,
            ..Confirmation::default()
        },
        connection,
    )
}

/// An upload's question: none off production; on production its name
/// typed, since a file there under the same name is replaced.
pub fn upload(names: &[String], place: &str, connection: &Connection) -> Option<Confirmation> {
    if !connection.is_production || names.is_empty() {
        return None;
    }
    let title = match names {
        [one] => format!("Upload “{one}”?"),
        _ => format!("Upload {} items?", names.len()),
    };
    let mut lines = if names.len() > 1 { listed(names) } else { Vec::new() };
    lines.push(
        format!("To {place}. A file already there under the same name is replaced, and what it held can't be had back.")
            .into(),
    );
    Some(guarded(
        Confirmation {
            title: title.into(),
            scope: Some(place.to_owned().into()),
            lines,
            button: "Upload".into(),
            is_destructive: true,
            ..Confirmation::default()
        },
        connection,
    ))
}

/// A Rename, Move or Copy's question; none when it asks nothing. It asks
/// over a file already at `target` — or when that couldn't be read
/// (`exists` none) — and always on production.
pub fn copy(
    key: &str,
    target: &str,
    is_move: bool,
    exists: Option<bool>,
    place: &str,
    connection: &Connection,
) -> Option<Confirmation> {
    let verb = match (is_move, folder(key) == folder(target)) {
        (false, _) => "Copy",
        (true, true) => "Rename",
        (true, false) => "Move",
    };
    let overwrites = exists != Some(false);
    if !overwrites && !connection.is_production {
        return None;
    }
    let mut lines: Vec<SharedString> = vec![format!("{} → {target}", name(key)).into()];
    match exists {
        Some(true) => lines.push(
            format!(
                "A file is already at {target}: it is replaced, and what it held can't be had back."
            )
            .into(),
        ),
        None => lines.push(
            format!(
                "Whether a file is already at {target} couldn't be read: if one is, it is replaced."
            )
            .into(),
        ),
        Some(false) => {}
    }
    if is_move {
        lines.push(format!("{} is deleted once the copy is there.", name(key)).into());
    }
    let (title, button) = if overwrites {
        (format!("Replace “{}”?", name(target)), "Replace".to_owned())
    } else {
        (format!("{verb} “{}”?", name(key)), verb.to_owned())
    };
    Some(guarded(
        Confirmation {
            title: title.into(),
            scope: Some(place.to_owned().into()),
            lines,
            button: button.into(),
            is_destructive: overwrites || is_move,
            ..Confirmation::default()
        },
        connection,
    ))
}

/// A new folder or bucket on production: named, then asked with the
/// connection's name typed. Off production the name given is the ask.
pub fn create(
    what: &str,
    name: &str,
    place: &str,
    connection: &Connection,
) -> Option<Confirmation> {
    connection.is_production.then(|| {
        guarded(
            Confirmation {
                title: format!("Create the {what} “{name}”?").into(),
                scope: Some(place.to_owned().into()),
                lines: Vec::new(),
                button: "Create".into(),
                ..Confirmation::default()
            },
            connection,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use overterm_database::connection::Kind;

    fn files(production: bool) -> Connection {
        let mut it = Connection::new("1", "Files", Kind::S3);
        it.is_production = production;
        it
    }

    fn words(asked: &Confirmation) -> Vec<String> {
        asked.lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_delete_is_always_asked_and_production_types_its_name() {
        let one = delete(&["logs/a.csv".into()], "s3://logs/", &files(false));
        assert_eq!(one.title.as_ref(), "Delete “a.csv”?");
        assert!(one.is_destructive && one.typed.is_none());
        assert_eq!(words(&one), ["From s3://logs/. This can't be undone."]);
        let keys: Vec<String> = (1..=7).map(|it| format!("f/{it}")).collect();
        let many = delete(&keys, "s3://logs/", &files(true));
        assert_eq!(many.title.as_ref(), "Delete 7 files?");
        assert_eq!(words(&many).len(), 5 + 1 + 1 + 1, "five, …, where, the name to type");
        assert_eq!(many.typed.as_deref(), Some("Files"));
        assert_eq!(many.scope.as_deref(), Some("Production · s3://logs/"));
        let folder = delete(&["f/".into()], "s3://logs/", &files(false));
        assert_eq!(folder.title.as_ref(), "Delete “f”?");
    }

    #[test]
    fn an_upload_is_asked_on_production_only() {
        assert!(upload(&["a.csv".into()], "s3://logs/", &files(false)).is_none());
        let asked = upload(&["a.csv".into()], "s3://logs/", &files(true)).unwrap();
        assert_eq!(asked.title.as_ref(), "Upload “a.csv”?");
        assert_eq!(asked.typed.as_deref(), Some("Files"));
    }

    #[test]
    fn a_copy_asks_over_a_file_there_or_unread() {
        assert!(copy("a/x", "a/y", true, Some(false), "s3://b/", &files(false)).is_none());
        let over = copy("a/x", "a/y", true, Some(true), "s3://b/", &files(false)).unwrap();
        assert_eq!(over.title.as_ref(), "Replace “y”?");
        assert_eq!(over.button.as_ref(), "Replace");
        assert!(words(&over).iter().any(|it| it.contains("deleted once the copy")));
        let unread = copy("a/x", "b/x", false, None, "s3://b/", &files(false)).unwrap();
        assert!(words(&unread)[1].starts_with("Whether a file"));
        let moved = copy("a/x", "b/x", true, Some(false), "s3://b/", &files(true)).unwrap();
        assert_eq!(moved.title.as_ref(), "Move “x”?");
        assert_eq!(moved.typed.as_deref(), Some("Files"));
        let renamed = copy("a/x", "a/z", true, Some(false), "s3://b/", &files(true)).unwrap();
        assert_eq!(renamed.button.as_ref(), "Rename");
    }
}
