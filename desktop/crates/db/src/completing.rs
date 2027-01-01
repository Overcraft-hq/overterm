//! What the console's editor offers as one types (Swift's
//! `EditorViewController.updateSQLCompletion`): tables, columns and keywords
//! from the connection's catalog for SQL; a metric, label or tag and the
//! language's words for Prometheus, Loki and Tempo. A schema completion needs
//! and hasn't read is read, and the list comes when it has answered. The
//! editor asks it as it would a language server (`overterm_editor::Knows`).

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use gpui::{App, Task, WeakEntity};
use overterm_database::completion::{self, Candidate, CandidateKind, Catalog};
use overterm_database::connection::Kind;
use overterm_database::console::kind as console_kind;
use overterm_database::observability;
use overterm_database::sql::{self, CompletionContext};
use overterm_editor::{Completion, Knower, Knows, Rope};

use crate::session::Session;

/// As many are offered, as Swift's list had.
const OFFERED: usize = 200;
/// How long a schema's read is waited for before the list comes without it.
const WAIT: Duration = Duration::from_millis(50);
const WAITS: usize = 60;

/// A console's source, for the kinds whose language it knows.
pub fn knower(session: WeakEntity<Session>, kind: Kind) -> Option<Knower> {
    let completes = kind.is_observability()
        || (console_kind::completes_sql(kind) && !kind.is_mongo() && !kind.is_redis());
    completes.then(|| Knower(std::rc::Rc::new(Catalogued { session, kind })))
}

struct Catalogued {
    session: WeakEntity<Session>,
    kind: Kind,
}

impl Knows for Catalogued {
    fn offers(&self, text: &Rope, caret: usize, cx: &mut App) -> Task<Vec<Completion>> {
        let (session, kind, text) = (self.session.clone(), self.kind, text.to_string());
        cx.spawn(async move |cx| {
            for waits in (0..WAITS).rev() {
                let asked = session.update(cx, |session, cx| {
                    let (found, is_waiting) = ask(session, kind, &text, caret, cx);
                    (!is_waiting || waits == 0).then_some(found)
                });
                match asked {
                    Ok(Some(found)) => return found,
                    Ok(None) => cx.background_executor().timer(WAIT).await,
                    Err(_) => break,
                }
            }
            Vec::new()
        })
    }

    fn opens(&self, typed: char) -> bool {
        typed == '.' && !self.kind.is_observability()
    }

    /// What it offers is of the word typed so far, and of where it is.
    fn is_incomplete(&self) -> bool {
        true
    }
}

/// What to offer at `caret` (in bytes of `text`), and whether a schema it
/// needs is being read.
fn ask(
    session: &mut Session,
    kind: Kind,
    text: &str,
    caret: usize,
    cx: &mut gpui::Context<Session>,
) -> (Vec<Completion>, bool) {
    if !session.is_open() {
        return (Vec::new(), false);
    }
    let caret = floor(text, caret);
    if kind.is_observability() {
        return observed(session, kind, text, caret, cx);
    }
    let units = |byte: usize| text[..byte].encode_utf16().count();
    let caret16 = units(caret);
    let range =
        console_kind::statement_at(kind, caret16, text).unwrap_or(0..text.encode_utf16().count());
    let start = byte(text, range.start.min(caret16));
    let end = byte(text, range.end.max(caret16));
    let (before, statement) = (&text[start..caret], &text[start..end]);
    let context = sql::completion_context(before);
    let catalog = catalog(session);
    let missing: Vec<String> = completion::missing(&context, statement, &catalog)
        .into_iter()
        .filter(|schema| !session.failed(schema))
        .collect();
    for schema in &missing {
        session.read_tables(schema, cx);
        session.read_columns(schema, cx);
    }
    let is_waiting = missing.iter().any(|schema| !session.settled(schema));
    let found = completion::candidates(&context, statement, &catalog);
    let (CompletionContext::Table { prefix, .. }
    | CompletionContext::QualifiedColumn { prefix, .. }
    | CompletionContext::Any { prefix }) = &context;
    (offered(found, prefix, caret), is_waiting)
}

/// Prometheus's, Loki's, Tempo's: on the caret's line, the catalog's names.
fn observed(
    session: &mut Session,
    kind: Kind,
    text: &str,
    caret: usize,
    cx: &mut gpui::Context<Session>,
) -> (Vec<Completion>, bool) {
    let line = text[..caret].rfind('\n').map_or(0, |at| at + 1);
    let Some(schema) = session.schemas.first().cloned() else { return (Vec::new(), false) };
    session.read_tables(&schema, cx);
    let names: Vec<String> = session
        .tables
        .get(&schema)
        .map(|tables| tables.iter().map(|it| it.name.clone()).collect())
        .unwrap_or_default();
    let is_waiting = !session.tables.contains_key(&schema) && !session.failed(&schema);
    let (typed, found) =
        observability::complete(&text[line..caret], kind, &names).unwrap_or_default();
    (offered(found, &typed, caret), is_waiting)
}

/// The session's catalog, as completion reads it.
fn catalog(session: &Session) -> Catalog {
    Catalog {
        schemas: session.schemas.clone(),
        default_schema: session.schema(),
        tables: sorted(&session.tables),
        columns: sorted(&session.columns),
    }
}

fn sorted<T: Clone>(map: &HashMap<String, Vec<T>>) -> BTreeMap<String, Vec<T>> {
    map.iter().map(|(key, value)| (key.clone(), value.clone())).collect()
}

/// As the editor's list has them: a kind the protocol's, the word replaced
/// what is typed of it.
fn offered(found: Vec<Candidate>, typed: &str, caret: usize) -> Vec<Completion> {
    let replaces = caret.saturating_sub(typed.len())..caret;
    found
        .into_iter()
        .take(OFFERED)
        .map(|it| Completion {
            kind: Some(match it.kind {
                CandidateKind::Table | CandidateKind::View => 7,
                CandidateKind::Column => 5,
                CandidateKind::Schema => 9,
                CandidateKind::Keyword => 14,
            }),
            detail: (!it.detail.is_empty()).then_some(it.detail),
            sort_text: Some(it.label.clone()),
            text: it.insert,
            label: it.label,
            replaces: Some(replaces.clone()),
            ..Completion::default()
        })
        .collect()
}

/// `caret` at a character's boundary.
fn floor(text: &str, mut caret: usize) -> usize {
    caret = caret.min(text.len());
    while !text.is_char_boundary(caret) {
        caret -= 1;
    }
    caret
}

/// UTF-16 units to the text's bytes.
fn byte(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (at, c) in text.char_indices() {
        if seen >= units {
            return at;
        }
        seen += c.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_and_bytes() {
        let text = "SELECT 'ğü' FROM t";
        assert_eq!(byte(text, 10), "SELECT 'ğü".len());
        assert_eq!(floor(text, 9), 8);
    }
}
