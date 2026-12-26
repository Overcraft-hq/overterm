//! Edits a server asks for: of one text, and of a checkout's files.
//!
//! Nothing is written here. An edit comes back as data, checked, and the
//! editor makes it: in the texts that are open, as an edit that can be
//! undone, and in the files that aren't.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use overterm_text::{Change, Rope};
use serde_json::Value;

use crate::answers::{list, range};
use crate::place::{Encoding, Range};
use crate::uri;

/// More than this is no rename of anything a person wrote.
const MOST_FILES: usize = 5_000;
const MOST_EDITS: usize = 200_000;

/// `changes` as one edit has them: in the text's order, and what is put in at
/// one place in the server's order, as the protocol says. Nothing if two of
/// them are over one another.
pub(crate) fn in_order(mut changes: Vec<Change>) -> Option<Vec<Change>> {
    changes.sort_by_key(|change| change.range.start);
    let mut ordered: Vec<Change> = Vec::with_capacity(changes.len());
    for change in changes {
        match ordered.last_mut() {
            Some(last)
                if last.range.start == change.range.start
                    && (last.range.is_empty() || change.range.is_empty()) =>
            {
                last.range.end = last.range.end.max(change.range.end);
                last.text.push_str(&change.text);
            }
            Some(last) if change.range.start < last.range.end => return None,
            _ => ordered.push(change),
        }
    }
    Some(ordered)
}

/// A change of several files, all of them in the checkout.
#[derive(Debug, Clone, Default)]
pub struct WorkspaceEdit {
    pub files: Vec<FileEdit>,
}

/// What changes in one file.
#[derive(Debug, Clone)]
pub struct FileEdit {
    /// An open text's as it was opened, else as the server names it.
    pub path: PathBuf,
    /// The text that is open, as the server has it.
    open: Option<Rope>,
    edits: Vec<(Range, String)>,
    encoding: Encoding,
}

impl FileEdit {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The changes, in the file's text: the open one, or what is read from
    /// the disk now. Nothing if that isn't the text the server spoke of, as
    /// far as it can be told: an open one that was edited since, or edits
    /// over one another.
    pub fn changes(&self, text: &Rope) -> Option<Vec<Change>> {
        if self.open.as_ref().is_some_and(|open| open != text) {
            return None;
        }
        let edits = self.edits.iter();
        let edits = edits.map(|(range, new)| Change::new(self.encoding.bytes(text, *range), new));
        in_order(edits.collect())
    }
}

/// Why a server's edit isn't made. None of it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BadWorkspaceEdit {
    /// This file isn't in the checkout, isn't there, or is git's own.
    Outside(PathBuf),
    /// An open text was edited since the server looked at it.
    Edited(PathBuf),
    /// It makes, moves or deletes a file (its name for it): we never said
    /// that we do.
    Unasked(String),
    TooLarge,
    /// It can't be read.
    Odd,
}

impl fmt::Display for BadWorkspaceEdit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Outside(path) => {
                write!(f, "it would change {}, which is not in the checkout", path.display())
            }
            Self::Edited(path) => write!(f, "{} was edited meanwhile", path.display()),
            Self::Unasked(what) => write!(f, "it would {what} a file, which is not done here"),
            Self::TooLarge => f.write_str("it changes too much at once"),
            Self::Odd => f.write_str("the server's edit can't be read"),
        }
    }
}

impl std::error::Error for BadWorkspaceEdit {}

/// An open text, for [`WorkspaceEdit::read`].
#[derive(Clone)]
pub(crate) struct Open {
    pub(crate) path: PathBuf,
    pub(crate) version: i32,
    pub(crate) text: Rope,
}

impl WorkspaceEdit {
    /// `checkout` is a real path. `open` finds an open text by its path and
    /// its real path.
    pub(crate) fn read(
        value: &Value,
        checkout: &Path,
        encoding: Encoding,
        open: impl Fn(&Path, &Path) -> Option<Open>,
    ) -> Result<Self, BadWorkspaceEdit> {
        let mut named: Vec<(&str, Option<i64>, &Value)> = Vec::new();
        if let Some(changes) = value["documentChanges"].as_array() {
            for change in changes {
                if let Some(kind) = change["kind"].as_str() {
                    return Err(BadWorkspaceEdit::Unasked(kind.to_owned()));
                }
                let document = &change["textDocument"];
                let uri = document["uri"].as_str().ok_or(BadWorkspaceEdit::Odd)?;
                named.push((uri, document["version"].as_i64(), &change["edits"]));
            }
        } else if let Some(changes) = value["changes"].as_object() {
            named.extend(changes.iter().map(|(uri, edits)| (uri.as_str(), None, edits)));
        } else if !value.is_null() && !value["changes"].is_null() {
            return Err(BadWorkspaceEdit::Odd);
        }
        let count: usize = named.iter().map(|(_, _, edits)| list(edits).count()).sum();
        if named.len() > MOST_FILES || count > MOST_EDITS {
            return Err(BadWorkspaceEdit::TooLarge);
        }
        let mut files: Vec<FileEdit> = Vec::with_capacity(named.len());
        let mut places: HashMap<PathBuf, usize> = HashMap::with_capacity(named.len());
        let is_in_order = value["documentChanges"].is_array();
        for (uri, version, edits) in named {
            let path = uri::path(uri).ok_or(BadWorkspaceEdit::Odd)?;
            let real =
                real_in(checkout, &path).ok_or_else(|| BadWorkspaceEdit::Outside(path.clone()))?;
            let open = open(&path, &real);
            if let (Some(open), Some(version)) = (&open, version)
                && i64::from(open.version) != version
            {
                return Err(BadWorkspaceEdit::Edited(open.path.clone()));
            }
            // Half of an edit is worse than none: one that is odd is all odd.
            let edit =
                |edit: &Value| Some((range(&edit["range"])?, edit["newText"].as_str()?.to_owned()));
            let edits: Option<Vec<_>> =
                edits.as_array().and_then(|edits| edits.iter().map(edit).collect());
            let edits = edits.ok_or(BadWorkspaceEdit::Odd)?;
            if let Some(&at) = places.get(&real) {
                // clangd has a file opened through a link twice, once by each
                // name. Another second list is of the text the first leaves.
                if !is_in_order && files[at].edits == edits {
                    continue;
                }
                return Err(BadWorkspaceEdit::Odd);
            }
            let (path, open) = match open {
                Some(open) => (open.path, Some(open.text)),
                None => (path, None),
            };
            places.insert(real, files.len());
            files.push(FileEdit { path, open, edits, encoding });
        }
        Ok(Self { files })
    }
}

/// The file's real path, if it is one of the checkout's: links lead out of it.
fn real_in(checkout: &Path, path: &Path) -> Option<PathBuf> {
    let real = path.canonicalize().ok()?;
    let below = real.strip_prefix(checkout).ok()?;
    let is_gits = below.components().any(|part| part.as_os_str().eq_ignore_ascii_case(".git"));
    (!is_gits && real.is_file()).then_some(real)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use overterm_text::{Buffer, Edit, Kind};
    use serde_json::json;

    use super::*;
    use crate::answers::About;

    fn span([a, b, c, d]: [u32; 4]) -> Value {
        json!({"start": {"line": a, "character": b}, "end": {"line": c, "character": d}})
    }

    fn edit(at: [u32; 4], new: &str) -> Value {
        json!({"range": span(at), "newText": new})
    }

    /// `edits` made in `text`, as the editor will.
    fn made(text: &str, edits: Value) -> Option<String> {
        let mut buffer = Buffer::new(text);
        let about = About { text: &buffer.text().clone(), encoding: Encoding::Utf16 };
        let changes = in_order(about.changes(&edits))?;
        buffer.edit(Edit::carrying(changes, &[]), Kind::Command, &[]).unwrap();
        Some(buffer.text().to_string())
    }

    #[test]
    fn edits_are_of_the_text_before_any_of_them() {
        assert_eq!(
            made(
                "one two\nthree\n",
                json!([edit([0, 0, 0, 3], "1"), edit([1, 0, 1, 5], "3"), edit([0, 4, 0, 7], "2")])
            )
            .as_deref(),
            Some("1 2\n3\n")
        );
        // In UTF-16, and before a line's `\r\n`.
        assert_eq!(
            made("a🎉b\r\nc\r\n", json!([edit([0, 3, 0, 99], "B"), edit([1, 1, 1, 1], "!")]))
                .as_deref(),
            Some("a🎉B\r\nc!\r\n")
        );
        // A whole text, as some formatters answer.
        assert_eq!(
            made("func  main() {}", json!([edit([0, 0, 1, 0], "func main() {}\n")])).as_deref(),
            Some("func main() {}\n")
        );
    }

    #[test]
    fn what_goes_in_at_one_place_keeps_the_servers_order() {
        let at = [0, 1, 0, 1];
        assert_eq!(
            made("ab", json!([edit(at, "1"), edit(at, "2"), edit(at, "3")])).as_deref(),
            Some("a123b")
        );
        let over = [0, 1, 0, 2];
        assert_eq!(made("abc", json!([edit(at, "1"), edit(over, "B")])).as_deref(), Some("a1Bc"));
        assert_eq!(made("abc", json!([edit(over, "B"), edit(at, "1")])).as_deref(), Some("aB1c"));
        // One right after another is not over it.
        assert_eq!(
            made("abc", json!([edit(over, "B"), edit([0, 2, 0, 3], "C")])).as_deref(),
            Some("aBC")
        );
        assert_eq!(made("abc", json!([edit([0, 0, 0, 2], "x"), edit(over, "y")])), None);
        assert_eq!(made("abc", json!([edit(over, "x"), edit(over, "y")])), None);
    }

    struct Checkout {
        _folder: tempfile::TempDir,
        root: PathBuf,
    }

    fn checkout() -> Checkout {
        let folder = tempfile::tempdir().unwrap();
        let real = folder.path().canonicalize().unwrap();
        for (name, text) in [
            ("repo/a.go", "old := old\n"),
            ("repo/pkg/b.go", "old\n"),
            ("repo/.git/config", "old\n"),
            ("beside/c.go", "old\n"),
        ] {
            fs::create_dir_all(real.join(name).parent().unwrap()).unwrap();
            fs::write(real.join(name), text).unwrap();
        }
        Checkout { _folder: folder, root: real.join("repo") }
    }

    impl Checkout {
        fn uri(&self, name: &str) -> String {
            uri::of(&self.root.join(name)).unwrap()
        }

        fn read(&self, value: Value, open: &[(&str, i32, &str)]) -> Result<Vec<String>, String> {
            // By the real path: Windows writes that in a way of its own.
            let find = |path: &Path, real: &Path| {
                let &(_, version, text) =
                    open.iter().find(|(name, _, _)| *real == self.root.join(name))?;
                Some(Open { path: path.to_owned(), version, text: text.into() })
            };
            let edit = WorkspaceEdit::read(&value, &self.root, Encoding::Utf8, find);
            let made = |file: &FileEdit| {
                let text = match &file.open {
                    Some(open) => open.clone(),
                    None => fs::read_to_string(&file.path).unwrap().into(),
                };
                let mut buffer = Buffer::new(text.clone());
                let changes = file.changes(&text).unwrap();
                buffer.edit(Edit { changes, selections: vec![] }, Kind::Command, &[]).unwrap();
                buffer.text().to_string()
            };
            edit.map(|edit| edit.files.iter().map(made).collect()).map_err(|bad| bad.to_string())
        }
    }

    #[test]
    fn a_rename_in_both_of_its_forms() {
        let checkout = checkout();
        let (a, b) = (checkout.uri("a.go"), checkout.uri("pkg/b.go"));
        let in_a = json!([edit([0, 0, 0, 3], "new"), edit([0, 7, 0, 10], "new")]);
        let in_b = json!([edit([0, 0, 0, 3], "new")]);
        let made = ["new := new\n".to_owned(), "new\n".to_owned()];
        assert_eq!(
            checkout.read(json!({"changes": {&a: in_a, &b: in_b}}), &[]).as_deref(),
            Ok(&made[..])
        );
        let versioned = json!({"documentChanges": [
            {"textDocument": {"uri": a, "version": 3}, "edits": in_a},
            {"textDocument": {"uri": b, "version": null}, "edits": in_b}]});
        let open = [("a.go", 3, "old := old\n")];
        assert_eq!(checkout.read(versioned.clone(), &open).as_deref(), Ok(&made[..]));
        let since = checkout.read(versioned, &[("a.go", 4, "older := old\n")]).unwrap_err();
        assert!(since.contains("was edited meanwhile"), "{since}");
        assert_eq!(checkout.read(json!(null), &[]), Ok(vec![]));
        assert_eq!(checkout.read(json!({}), &[]), Ok(vec![]));
    }

    #[test]
    fn an_open_text_edited_since_takes_nothing() {
        let checkout = checkout();
        let value = json!({"changes": {checkout.uri("a.go"): [edit([0, 0, 0, 3], "new")]}});
        let open = |path: &Path, _: &Path| {
            Some(Open { path: path.to_owned(), version: 1, text: "old := old\n".into() })
        };
        let edit = WorkspaceEdit::read(&value, &checkout.root, Encoding::Utf8, open).unwrap();
        assert!(edit.files[0].is_open());
        assert!(edit.files[0].changes(&"old := old\n".into()).is_some());
        assert!(edit.files[0].changes(&"x old := old\n".into()).is_none());
    }

    #[test]
    fn nothing_outside_the_checkout() {
        let checkout = checkout();
        #[cfg(unix)]
        std::os::unix::fs::symlink(checkout.root.join("../beside"), checkout.root.join("linked"))
            .unwrap();
        let change = |uri: String| json!({"changes": {uri: [edit([0, 0, 0, 3], "new")]}});
        for name in ["../beside/c.go", "linked/c.go", ".git/config", "pkg", "not-there.go"] {
            let answer = checkout.read(change(checkout.uri(name)), &[]);
            assert!(
                answer.as_ref().is_err_and(|why| why.contains("not in the checkout")),
                "{name}"
            );
        }
        for uri in ["https://example.com/a.go", "untitled:1"] {
            assert!(checkout.read(change(uri.to_owned()), &[]).is_err(), "{uri}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_by_two_of_its_names_is_changed_once() {
        let checkout = checkout();
        std::os::unix::fs::symlink(checkout.root.join("pkg"), checkout.root.join("same")).unwrap();
        let (b, linked) = (checkout.uri("pkg/b.go"), checkout.uri("same/b.go"));
        let edits = json!([edit([0, 0, 0, 3], "new")]);
        let both = checkout.read(json!({"changes": {&b: edits, &linked: edits}}), &[]);
        assert_eq!(both, Ok(vec!["new\n".to_owned()]));
        let others = json!([edit([0, 0, 0, 3], "newer")]);
        assert!(checkout.read(json!({"changes": {b: edits, linked: others}}), &[]).is_err());
    }

    #[test]
    fn an_edit_that_is_odd_anywhere_is_not_made() {
        let checkout = checkout();
        let a = checkout.uri("a.go");
        let text =
            |edits: Value| json!({"textDocument": {"uri": a, "version": null}, "edits": edits});
        let good = text(json!([edit([0, 0, 0, 3], "new")]));
        for (odd, why) in [
            (json!([good, {"kind": "delete", "uri": a}]), "delete"),
            (json!([good, {"kind": "create", "uri": checkout.uri("d.go")}]), "create"),
            (json!([text(json!([edit([0, 0, 0, 3], "new"), {"newText": "x"}]))]), "can't be read"),
            (json!([good, good]), "can't be read"),
            (json!([{"edits": []}]), "can't be read"),
        ] {
            let answer = checkout.read(json!({"documentChanges": odd}), &[]);
            assert!(answer.as_ref().is_err_and(|error| error.contains(why)), "{why}: {answer:?}");
        }
        let many: Vec<_> = (0..=MOST_EDITS).map(|_| edit([0, 0, 0, 0], "")).collect();
        let answer = checkout.read(json!({"changes": {a: many}}), &[]);
        assert!(answer.is_err_and(|error| error.contains("too much")));
    }
}
