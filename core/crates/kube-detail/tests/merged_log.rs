//! Which pods, containers and lines a merged log takes, and which streams it follows, as
//! Swift picks them (`Tests/Answers/kubernetes`, `KubernetesMergedLogAnswerTests`).

use std::collections::BTreeSet;

use overterm_kube_detail::log::{Filter, Key, Plan};
use overterm_logs::line::LogLine;
use serde_json::{Value, json};

const PARTS: [&str; 5] = ["pods", "exclude-pods", "containers", "lines", "exclude-lines"];

fn texts(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// The five parts, as the page has them; a problem, said.
fn filter(words: &Value) -> Result<Filter, String> {
    Filter::new(PARTS.map(|name| words[name].as_str().unwrap_or_default().to_owned()))
}

fn line(value: &Value) -> LogLine {
    let mut line = LogLine::new(None, None, value["message"].as_str().unwrap_or_default());
    let text = |it: &Value| it.as_str().unwrap_or_default().to_owned();
    let fields = value["fields"].as_array().into_iter().flatten();
    line.fields = fields.map(|it| (text(&it[0]), text(&it[1]))).collect();
    line
}

#[test]
fn the_filter_picks_as_swift_picks() {
    overterm_answers::load("kubernetes", "merged-log-filter").check(|input| {
        let words = &input["filter"];
        let count = PARTS.iter().filter(|it| words[**it].as_str().is_some_and(|it| !it.is_empty()));
        let count = count.count();
        let filter = match filter(words) {
            Err(problem) => {
                return json!({ "empty": count == 0, "count": count, "problem": problem });
            }
            Ok(filter) => filter,
        };
        let pods: Vec<_> = texts(&input["pods"]).iter().map(|it| filter.takes_pod(it)).collect();
        let containers = texts(&input["containers"]);
        let containers: Vec<_> = containers.iter().map(|it| filter.takes_container(it)).collect();
        let lines = input["lines"].as_array().into_iter().flatten().map(line);
        let lines: Vec<_> = lines.map(|it| filter.takes_line(&it)).collect();
        json!({
            "empty": count == 0,
            "count": filter.count(),
            "problem": null,
            "pods": pods,
            "containers": containers,
            "lines": lines,
        })
    });
}

fn key(value: &Value) -> Key {
    let text = |at: usize| value[at].as_str().unwrap_or_default().to_owned();
    Key { pod: text(0), container: text(1) }
}

#[test]
fn the_streams_followed_are_swifts() {
    overterm_answers::load("kubernetes", "merged-log-plan").check(|input| {
        let pod = |it: &Value| {
            let name = it["name"].as_str().unwrap_or_default().to_owned();
            (name, it["containers"].as_array().map(|_| texts(&it["containers"])))
        };
        let pods: Vec<_> = input["pods"].as_array().into_iter().flatten().map(pod).collect();
        let following = input["following"].as_array().into_iter().flatten().map(key);
        let following: BTreeSet<Key> = following.collect();
        let most = usize::try_from(input["cap"].as_i64().unwrap_or(0)).unwrap_or(0);
        let filter = filter(&input["filter"]).expect("a filter that is one");
        let pods = pods.iter().map(|(name, it)| (name.as_str(), it.as_deref()));
        let plan = Plan::of(pods, &following, most, &filter);
        let streams: Vec<_> = plan.streams.iter().map(|it| [&it.pod, &it.container]).collect();
        json!({ "streams": streams, "fetch": plan.fetch, "total": plan.total, "capped": plan.capped() })
    });
}
