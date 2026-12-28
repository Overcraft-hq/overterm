//! A workload's rollout in `kubectl rollout status`'s words, as Swift says it
//! (`Tests/Answers/kubernetes`, `KubernetesRolloutAnswerTests`).

use overterm_kube_detail::rollout::{Rollout, State};
use serde_json::{Value, json};

fn said(state: State) -> &'static str {
    match state {
        State::Complete => "complete",
        State::Progressing => "progressing",
        State::WaitingForSpec => "waiting-for-spec",
        State::Stuck => "stuck",
        State::Paused => "paused",
        State::NotTracked => "not-tracked",
    }
}

#[test]
fn rollouts_are_said_as_swift_says_them() {
    overterm_answers::load("kubernetes", "rollout").check(|object| {
        let kind = object["kind"].as_str().unwrap_or_default();
        let rollout = Rollout::of(object, kind);
        rollout.map_or(Value::Null, |it| {
            json!({
                "state": said(it.state),
                "message": it.words,
                "problem": it.state == State::Stuck,
            })
        })
    });
}
