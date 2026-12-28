//! The three-pane resolver's sides, against what Swift answered
//! (`Tests/Answers/git`, `GitConflictSidesAnswerTests`): the marks read by
//! `overterm_text`, the ranges counted in UTF-16 as Swift's panes count.

use overterm_answers::{load, text};
use overterm_git::conflict::Side;
use overterm_git::conflict_sides;
use overterm_text::{Cancel, MARK_SIZE, MergeConflict, Rope, Sides};
use serde_json::json;

#[test]
fn sides() {
    load("git", "conflict-sides").check(|input| {
        let text = text(input, "text");
        let conflicts =
            MergeConflict::all_in(&Rope::from(text), MARK_SIZE, &Cancel::default()).unwrap();
        let side = |side: Side| {
            let (made, ranges) = conflict_sides::text(side, text, &conflicts);
            let ranges: Vec<[usize; 2]> = ranges
                .iter()
                .map(|range| {
                    let (location, length) = conflict_sides::utf16(&made, range);
                    [location, length]
                })
                .collect();
            json!({"text": made, "ranges": ranges})
        };
        let labels: Vec<[String; 2]> = conflicts
            .iter()
            .filter_map(|it| it.sides.as_ref().ok())
            .map(|Sides { ours, theirs, .. }| [ours.name.clone(), theirs.name.clone()])
            .collect();
        json!({"ours": side(Side::Ours), "theirs": side(Side::Theirs), "labels": labels})
    });
    load("git", "conflict-side-title").check(|input| {
        let side = if text(input, "side") == "ours" { Side::Ours } else { Side::Theirs };
        json!(conflict_sides::title(side, input["label"].as_str()))
    });
}
