//! A container's Inspect against Swift's answers (`Tests/Answers/docker`,
//! written by `DockerInspectAnswerTests`): its env's secrets taken out, and
//! the text folded and searched.

use std::collections::BTreeSet;

use overterm_answers::{load, text};
use overterm_docker::inspect::{self, Outline};
use serde_json::{Value, json};

fn pairs(map: &std::collections::BTreeMap<usize, usize>) -> Vec<[usize; 2]> {
    map.iter().map(|(key, value)| [*key, *value]).collect()
}

#[test]
fn an_outline_folds_and_finds_as_swifts() {
    load("docker", "inspect-outline").check(|input| {
        let outline = Outline::new(text(input, "text"));
        if input.get("depths").is_some() {
            return json!({
                "blocks": pairs(&outline.blocks),
                "depths": pairs(&outline.depths),
                "one": outline.folds(Some(1)),
                "two": outline.folds(Some(2)),
                "none": outline.folds(None),
            });
        }
        let folded: BTreeSet<usize> = input["folded"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| it.as_u64().unwrap() as usize)
            .collect();
        let query = text(input, "query");
        let matches = outline.matches(query);
        let visible: Vec<Value> = outline
            .visible(&folded, query)
            .into_iter()
            .map(|it| json!({"source": it.source, "text": it.text, "hidden": it.hidden}))
            .collect();
        json!({"visible": visible, "matches": matches, "opened": outline.opened(&matches)})
    });
}

#[test]
fn inspect_hides_the_envs_secrets_as_swifts() {
    load("docker", "inspect-redacted").check(|input| json!(inspect::redacted(text(input, "text"))));
}
