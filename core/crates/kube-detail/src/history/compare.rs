//! What is new in a revision, line by line. Both sides are masked together: a value that
//! looks like a password and isn't the same any more says so, and not what it is.

use overterm_masking::names::{is_secret, masked};
use overterm_masking::{MASK, scrub};
use serde_json::{Map, Value};

use super::Revision;
use crate::object::Object;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Same,
    Added,
    Removed,
    /// So many lines that are the same are left out here.
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub change: Change,
    pub text: String,
}

/// As many lines around a change.
const AROUND: usize = 3;
/// A template of more lines is compared as a whole: every line removed, every line added.
const LONGEST: usize = 2_000;

/// `new` against `old`; against nothing, all of it is added.
pub fn compare(old: Option<&Revision>, new: &Revision) -> Vec<Line> {
    match old {
        Some(old) => {
            let (before, after) = together(&old.template, &new.template);
            changed(&crate::yaml::write(&before), &crate::yaml::write(&after))
        }
        None => changed("", &crate::yaml::write(&together(&Value::Null, &new.template).1)),
    }
}

/// What names one copy of an object, and is another wherever it is.
const OWN: [&str; 5] = ["uid", "creationTimestamp", "generation", "selfLink", "namespace"];
/// How often a Deployment was rolled out where it is.
const REVISION: &str = "deployment.kubernetes.io/revision";
/// A Service's, each cluster's own.
const GIVEN: [&str; 3] = ["clusterIP", "clusterIPs", "healthCheckNodePort"];

/// The same object at two places, without what differs wherever one is: its state, and
/// what names the copy. None where they are the same.
pub fn elsewhere(here: &Object, there: &Object) -> Vec<Line> {
    values(&meant(here), &meant(there))
}

/// What somebody meant one to be: all of it but its state and what its cluster gave it.
pub(crate) fn meant(it: &Object) -> Value {
    let mut it = it.json().clone();
    if let Some(whole) = it.as_object_mut() {
        whole.remove("status");
    }
    if let Some(metadata) = it.get_mut("metadata").and_then(Value::as_object_mut) {
        metadata.retain(|key, _| key != "resourceVersion" && !OWN.contains(&&**key));
        if let Some(Value::Array(owners)) = metadata.get_mut("ownerReferences") {
            owners.iter_mut().filter_map(Value::as_object_mut).for_each(|it| {
                it.remove("uid");
            });
        }
        if let Some(Value::Object(notes)) = metadata.get_mut("annotations") {
            notes.remove(REVISION);
            if notes.is_empty() {
                metadata.remove("annotations");
            }
        }
    }
    if it["kind"] == "Service"
        && let Some(spec) = it.get_mut("spec").and_then(Value::as_object_mut)
    {
        spec.retain(|key, _| !GIVEN.contains(&&**key));
        if let Some(Value::Array(ports)) = spec.get_mut("ports") {
            ports.iter_mut().filter_map(Value::as_object_mut).for_each(|it| {
                it.remove("nodePort");
            });
        }
    }
    it
}

/// Two values as they are written, line by line.
pub(crate) fn values(before: &Value, after: &Value) -> Vec<Line> {
    let (before, after) = together(before, after);
    changed(&crate::yaml::write(&before), &crate::yaml::write(&after))
}

/// Two texts, line by line. What has the look of a credential is masked in it.
pub fn changed(before: &str, after: &str) -> Vec<Line> {
    let (before, after): (Vec<_>, Vec<_>) = (before.lines().collect(), after.lines().collect());
    let mut lines = shortened(lines(&before, &after));
    for line in &mut lines {
        // A token in an argument has no name that tells it.
        line.text = scrub(&line.text).into_owned();
    }
    lines
}

/// Both sides of a template, an environment's values masked by their names.
fn together(a: &Value, b: &Value) -> (Value, Value) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let name = x.get("name").or(y.get("name")).and_then(Value::as_str);
            if let Some((x, y)) = name.and_then(|name| variable(name, x, y)) {
                return (x, y);
            }
            let (mut left, mut right) = (Map::new(), Map::new());
            for key in x.keys().chain(y.keys().filter(|key| !x.contains_key(*key))) {
                let (l, r) = together(&a[key], &b[key]);
                if x.contains_key(key) {
                    left.insert(key.clone(), l);
                }
                if y.contains_key(key) {
                    right.insert(key.clone(), r);
                }
            }
            (left.into(), right.into())
        }
        (Value::Array(x), Value::Array(y)) => {
            // By name, so that one that is put in between doesn't move the others.
            let of = |list: &[Value], at: usize, it: &Value| {
                let name = it["name"].as_str();
                let named = name.and_then(|name| list.iter().find(|it| it["name"] == name));
                named.or_else(|| list.get(at).filter(|_| name.is_none())).cloned()
            };
            let left = x.iter().enumerate();
            let left = left.map(|(at, it)| together(it, &of(y, at, it).unwrap_or_default()).0);
            let right = y.iter().enumerate();
            let right = right.map(|(at, it)| together(&of(x, at, it).unwrap_or_default(), it).1);
            (left.collect(), right.collect())
        }
        // One side alone: as if the other were empty, for what is in it to be masked.
        (Value::Object(_), _) => (together(a, &Map::new().into()).0, crate::yaml::masking(b)),
        (_, Value::Object(_)) => (crate::yaml::masking(a), together(&Map::new().into(), b).1),
        (Value::Array(_), _) => (together(a, &Vec::<Value>::new().into()).0, b.clone()),
        (_, Value::Array(_)) => (a.clone(), together(&Vec::<Value>::new().into(), b).1),
        _ => (a.clone(), b.clone()),
    }
}

/// An environment's variable whose value isn't shown.
fn variable(name: &str, x: &Map<String, Value>, y: &Map<String, Value>) -> Option<(Value, Value)> {
    let value =
        |it: &Map<String, Value>| it.get("value").and_then(Value::as_str).map(str::to_owned);
    let (old, new) = (value(x), value(y));
    if old.is_none() && new.is_none() {
        return None;
    }
    let is_changed = matches!((&old, &new), (Some(old), Some(new)) if old != new);
    let said = |of: &Map<String, Value>, value: Option<String>, when: &str| {
        let mut of = of.clone();
        if let Some(value) = value {
            let said = masked(name, &value);
            // Masked in part, what is left may be the same on both sides.
            let is_hidden = is_secret(name) || said.contains(MASK);
            let said = if is_hidden && is_changed { format!("{said} ({when})") } else { said };
            of.insert("value".into(), said.into());
        }
        Value::Object(of)
    };
    Some((said(x, old, "before"), said(y, new, "after")))
}

/// The longest that both have in common stays.
fn lines(a: &[&str], b: &[&str]) -> Vec<Line> {
    let line = |change, text: &str| Line { change, text: text.to_owned() };
    let same = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let (a_rest, b_rest) = (&a[same..], &b[same..]);
    let end = a_rest.iter().rev().zip(b_rest.iter().rev()).take_while(|(a, b)| a == b).count();
    let (a_mid, b_mid) = (&a_rest[..a_rest.len() - end], &b_rest[..b_rest.len() - end]);
    let mut out: Vec<_> = a[..same].iter().map(|it| line(Change::Same, it)).collect();
    if a_mid.len().max(b_mid.len()) > LONGEST {
        out.extend(a_mid.iter().map(|it| line(Change::Removed, it)));
        out.extend(b_mid.iter().map(|it| line(Change::Added, it)));
    } else {
        // How long the longest is from each pair of places on.
        let wide = b_mid.len() + 1;
        let mut longest = vec![0_u16; (a_mid.len() + 1) * wide];
        for i in (0..a_mid.len()).rev() {
            for j in (0..b_mid.len()).rev() {
                longest[i * wide + j] = if a_mid[i] == b_mid[j] {
                    longest[(i + 1) * wide + j + 1] + 1
                } else {
                    longest[(i + 1) * wide + j].max(longest[i * wide + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a_mid.len() || j < b_mid.len() {
            if i < a_mid.len() && j < b_mid.len() && a_mid[i] == b_mid[j] {
                out.push(line(Change::Same, a_mid[i]));
                (i, j) = (i + 1, j + 1);
            } else if j == b_mid.len()
                || (i < a_mid.len() && longest[(i + 1) * wide + j] >= longest[i * wide + j + 1])
            {
                out.push(line(Change::Removed, a_mid[i]));
                i += 1;
            } else {
                out.push(line(Change::Added, b_mid[j]));
                j += 1;
            }
        }
    }
    out.extend(a_rest[a_mid.len()..].iter().map(|it| line(Change::Same, it)));
    out
}

/// What is far from any change is left out.
fn shortened(lines: Vec<Line>) -> Vec<Line> {
    let mut near = vec![false; lines.len()];
    for at in (0..lines.len()).filter(|at| lines[*at].change != Change::Same) {
        let until = (at + AROUND + 1).min(lines.len());
        near[at.saturating_sub(AROUND)..until].fill(true);
    }
    let mut out = Vec::new();
    let mut skipped = 0;
    let said = |count: usize| Line { change: Change::Skipped, text: format!("{count} lines") };
    for (line, near) in lines.into_iter().zip(near) {
        if near {
            if skipped > 0 {
                out.push(said(skipped));
                skipped = 0;
            }
            out.push(line);
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 && !out.is_empty() {
        out.push(said(skipped));
    }
    out
}
