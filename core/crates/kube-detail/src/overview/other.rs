//! A kind without words of its own, mostly somebody's custom resource: its status and its
//! spec as rows, its pod template as a workload's.

use overterm_masking::names::{is_secret, is_secret_column, mask, mask_urls};
use overterm_masking::tokens::mask_tokens;
use serde_json::Value;

use super::{Item, Overview, Tone, clipped, pod};
use crate::object::{map, plural, said};

/// The longest list of rows, and how deep they go.
const MOST: usize = 40;
const DEEPEST: usize = 3;

impl Overview {
    pub(super) fn any(&mut self, object: &Value) {
        let (spec, status) = (&object["spec"], &object["status"]);
        // The conditions have a section of their own.
        let status = rows(status, &["conditions", "observedGeneration"]);
        self.section_of("Status", status);
        let template = &spec["template"]["spec"];
        let is_pod = template["containers"].is_array();
        self.section_of("Spec", rows(spec, if is_pod { &["template"] } else { &[] }));
        if is_pod {
            let namespace = object["metadata"]["namespace"].as_str();
            self.sections.extend(pod::configuration(template, namespace));
        }
    }
}

/// Each value by its path, `strategy.type`, but those of `besides`. A short list is joined;
/// what is deeper is a count.
pub(super) fn rows(values: &Value, besides: &[&str]) -> Vec<Item> {
    let mut rows = Rows { items: Vec::new(), left_out: 0 };
    let mut fields: Vec<_> = map(values).filter(|it| !besides.contains(&it.0.as_str())).collect();
    fields.sort_unstable_by_key(|it| it.0);
    for (key, value) in fields {
        rows.add(value, &[key]);
    }
    if rows.left_out > 0 {
        let words = format!("and {} more, in the YAML tab", rows.left_out);
        rows.items.push(Item::new("", words).tone(Tone::Dim));
    }
    rows.items
}

struct Rows {
    items: Vec<Item>,
    left_out: usize,
}

impl Rows {
    fn add(&mut self, value: &Value, path: &[&str]) {
        if let Value::Object(fields) = value
            && !fields.is_empty()
            && path.len() < DEEPEST
        {
            let mut fields: Vec<_> = fields.iter().collect();
            fields.sort_unstable_by_key(|it| it.0);
            for (key, value) in fields {
                self.add(value, &[path, &[key]].concat());
            }
            return;
        }
        if self.items.len() == MOST {
            self.left_out += 1;
            return;
        }
        let item = |value: String| Item::new(path.join("."), value);
        self.items.push(match value {
            Value::Object(fields) if fields.is_empty() => item("empty".into()).tone(Tone::Dim),
            Value::Object(fields) => {
                let count = plural(fields.len(), "field");
                item(format!("{count}, in the YAML tab")).tone(Tone::Dim)
            }
            Value::Array(list) if list.is_empty() => item("none".into()).tone(Tone::Dim),
            Value::Array(list)
                if list.len() <= 10 && !list.iter().any(|it| it.is_object() || it.is_array()) =>
            {
                let all: Vec<_> = list.iter().map(|it| value_shown(it, path)).collect();
                item(clipped(&all.join(", "), 400))
            }
            Value::Array(list) => {
                let count = plural(list.len(), "item");
                item(format!("{count}, in the YAML tab")).tone(Tone::Dim)
            }
            value => match value_shown(value, path) {
                none if none.is_empty() => item("empty".into()).tone(Tone::Dim),
                shown => item(clipped(&shown, 400)),
            },
        });
    }
}

fn value_shown(value: &Value, path: &[&str]) -> String {
    match value {
        Value::String(text) => shown(text, path),
        _ => said(value),
    }
}

/// Masked where a word of its path names a secret, but for the name of one (`secretName`,
/// `secretRef.name`), and where it is a token itself or an address with a password.
pub(super) fn shown(text: &str, path: &[&str]) -> String {
    let (last, above) = path
        .split_last()
        .map_or(("", ""), |(last, above)| (*last, above.last().copied().unwrap_or("")));
    let is_reference = ["Ref", "Selector", "Reference"].iter().any(|it| above.ends_with(it))
        && ["name", "namespace", "key", "kind"].contains(&last);
    let is_name =
        is_reference || last == "name" || last.ends_with("Name") || last.ends_with("Namespace");
    if !is_name && path.iter().any(|it| is_secret(it) || is_secret_column(it)) {
        return mask(text);
    }
    mask_tokens(&mask_urls(text)).0
}
