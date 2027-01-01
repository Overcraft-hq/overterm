//! What a GraphQL request's query offers as one types (Swift's GraphQL
//! completion): a type's fields inside its selection set, a field's arguments
//! inside its parentheses, a type's name after `on` or a variable's colon,
//! and the document's words at its start — from the schema read by
//! introspection from the request's own URL (`overterm_api::graphql`). A
//! schema not read yet is read, and the list comes once it is. The editor
//! asks it as it would a language server (`overterm_editor::Knows`).

use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Task, WeakEntity};
use overterm_api::graphql::{Place, Schema};
use overterm_editor::{Completion, Knower, Knows, Rope};

use crate::graphql::Known;
use crate::request::RequestView;

/// How long the schema's read is waited for before the list comes without it.
const WAIT: Duration = Duration::from_millis(50);
const WAITS: usize = 60;

/// The query's source, for the request's GraphQL body.
pub fn knower(request: WeakEntity<RequestView>) -> Knower {
    Knower(Rc::new(Queried { request }))
}

struct Queried {
    request: WeakEntity<RequestView>,
}

impl Knows for Queried {
    fn offers(&self, text: &Rope, caret: usize, cx: &mut App) -> Task<Vec<Completion>> {
        let caret = caret.min(text.len());
        let before = text.slice(..caret).to_string();
        let request = self.request.clone();
        cx.spawn(async move |cx| {
            for waits in (0..WAITS).rev() {
                let known = cx.update(|cx| {
                    let request = request.upgrade()?;
                    let ask = request.read(cx).ask();
                    let hub = request.read(cx).hub.clone();
                    let known = hub.read(cx).schema(&ask).ok().and_then(|(_, known)| known);
                    if known.is_none() {
                        hub.update(cx, |it, cx| it.read_schema(&ask, false, cx));
                    }
                    Some(known)
                });
                match known {
                    Some(Some(Known::Read(schema))) => return offered(&schema, &before, caret),
                    Some(Some(Known::Failed(_))) | None => break,
                    Some(_) if waits > 0 => cx.background_executor().timer(WAIT).await,
                    Some(_) => break,
                }
            }
            Vec::new()
        })
    }
}

/// What may finish the word at the end of `before`, as the editor lists it: a
/// field's, an argument's, a type's or a keyword's kind in the protocol's
/// numbers, the word replaced what is typed of it.
pub fn offered(schema: &Schema, before: &str, caret: usize) -> Vec<Completion> {
    let (typed, found) = schema.complete(before);
    let kind = match schema.place(&before[..before.len() - typed.len()]) {
        Place::Field(_) => 5,
        Place::Argument { .. } => 6,
        Place::Type => 7,
        Place::Document => 14,
    };
    let replaces = caret - typed.len()..caret;
    found
        .into_iter()
        .map(|it| Completion {
            text: it.label.clone(),
            sort_text: Some(it.label.clone()),
            label: it.label,
            kind: Some(kind),
            detail: (!it.detail.is_empty()).then_some(it.detail),
            replaces: Some(replaces.clone()),
            ..Completion::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::tests::ANSWER;

    fn schema() -> Schema {
        let Known::Read(schema) = crate::graphql::read(200, ANSWER.as_bytes()) else {
            panic!("read")
        };
        *schema
    }

    fn labels(before: &str) -> Vec<(String, Option<u8>, Option<String>)> {
        offered(&schema(), before, before.len())
            .into_iter()
            .map(|it| (it.label, it.kind, it.detail))
            .collect()
    }

    #[test]
    fn fields_arguments_types_and_the_documents_words() {
        let field =
            |label: &str, detail: &str| (label.to_owned(), Some(5), Some(detail.to_owned()));
        assert_eq!(labels("query { users { "), [field("id", "ID"), field("nick", "String")]);
        assert_eq!(labels("{ u"), [field("users", "[User]!")]);
        assert_eq!(labels("{ users(f"), [("first".to_owned(), Some(6), Some("Int".to_owned()))]);
        assert_eq!(labels("que"), [("query".to_owned(), Some(14), None)]);
        let types = labels("query ($role: R");
        assert_eq!(types, [("Role".to_owned(), Some(7), Some("enum".to_owned()))]);
        // The word typed is replaced, whatever came before it.
        let one = offered(&schema(), "{ users { ni", 12);
        assert_eq!(one[0].replaces, Some(10..12));
    }
}
