//! What a status dot says besides its colour, as Swift's `StatusDotKind` and
//! `StatusShapes` answer (`Tests/Answers/settings/status-*`).

use overterm_answers::{load, text};
use overterm_settings::status_dot::{Shape, StatusDotKind, differentiate};
use serde_json::json;

#[test]
fn a_status_dots_shape() {
    load("settings", "status-dot").check(|input| {
        let kind = StatusDotKind::from_raw(text(input, "kind")).expect("a kind");
        let shape = match kind.shape(input["differentiate"].as_bool().expect("a flag")) {
            Shape::Dot => json!("dot"),
            Shape::Ring => json!("ring"),
            Shape::Symbol(name) => json!({"symbol": name}),
        };
        json!({"shape": shape, "word": kind.word()})
    });
}

#[test]
fn whether_dots_take_shapes() {
    load("settings", "status-shapes").check(|input| {
        let flag = |key: &str| input[key].as_bool().expect("a flag");
        json!(differentiate(input["override"].as_bool(), flag("always"), flag("system")))
    });
}
