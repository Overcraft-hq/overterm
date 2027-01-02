//! What the Swift app answered (`Tests/Answers/database/list-export-inert`):
//! every list that is written for a spreadsheet says the same.

use overterm_answers::{load, text};
use overterm_swift_text::inert;
use serde_json::json;

#[test]
fn a_cell_made_inert() {
    load("database", "list-export-inert").check(|input| json!(inert(text(input, "cell"))));
}
