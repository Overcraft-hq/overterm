//! A pod's template as an agent may read it, and what is new in it.

use overterm_kube_detail::history::compare::{Change, changed};
use overterm_masking::arguments::mask_arguments;
use overterm_masking::names::masked;
use serde_json::Value;

use super::words::words;
use crate::text::{cut, each, said};

const LONGEST: usize = 8 << 10;
const LONGEST_CHANGES: usize = 6 << 10;
const LISTS: [&str; 3] = ["initContainers", "containers", "ephemeralContainers"];
/// Where else a container has a command.
const RUNS: [&str; 5] =
    ["livenessProbe", "readinessProbe", "startupProbe", "lifecycle/postStart", "lifecycle/preStop"];
/// Of a masked value that isn't what it was: a password that was changed breaks a pod more
/// often than anything else does.
const CHANGED: &str = " (changed)";

/// Without what its controller adds.
fn own(template: &Value) -> Value {
    let mut template = template.clone();
    let metadata = template.get_mut("metadata").and_then(Value::as_object_mut);
    let Some(metadata) = metadata else { return template };
    metadata.remove("creationTimestamp");
    if let Some(labels) = metadata.get_mut("labels").and_then(Value::as_object_mut) {
        labels.remove("pod-template-hash");
        if labels.is_empty() {
            metadata.remove("labels");
        }
    }
    if metadata.is_empty()
        && let Some(all) = template.as_object_mut()
    {
        all.remove("metadata");
    }
    template
}

/// A container's environment masked by its names, and its command and arguments as the one
/// line they are: `--requirepass` has its value in the next word.
fn shut(template: &Value) -> Value {
    let mut template = template.clone();
    for key in LISTS {
        for container in list(&mut template, &format!("/spec/{key}")) {
            for variable in list(container, "/env") {
                let (name, value) = (variable["name"].as_str(), variable["value"].as_str());
                if let (Some(name), Some(value)) = (name, value) {
                    let shown = masked(name, value);
                    variable["value"] = shown.into();
                }
            }
            let all = mask_arguments(&line(container));
            set_line(container, all);
            for runs in RUNS {
                if let Some(command) = container.pointer_mut(&format!("/{runs}/exec/command")) {
                    *command = mask_arguments(&words(command)).into();
                }
            }
        }
    }
    template
}

/// What is in the list at `path`; looking for it changes nothing.
fn list<'a>(of: &'a mut Value, path: &str) -> impl Iterator<Item = &'a mut Value> {
    let list = of.pointer_mut(path).and_then(Value::as_array_mut);
    list.into_iter().flatten().filter(|it| it.is_object())
}

fn line(container: &Value) -> Vec<String> {
    [words(&container["command"]), words(&container["args"])].concat()
}

fn set_line(container: &mut Value, mut all: Vec<String>) {
    let args = all.split_off(words(&container["command"]).len().min(all.len()));
    for (key, words) in [("command", all), ("args", args)] {
        if let Some(it) = container.get_mut(key).filter(|it| it.is_array()) {
            *it = words.into();
        }
    }
}

/// `None` where there is none.
pub(super) fn whole(template: &Value, of: &str) -> Option<String> {
    if template.as_object().is_none_or(serde_json::Map::is_empty) {
        return None;
    }
    let text = bounded(overterm_kube_detail::yaml::write(&shut(&own(template))), LONGEST);
    Some(format!(
        "The pod template of {of} (env values and arguments that look secret masked; a \
         Secret's keys named, never read):\n{text}"
    ))
}

fn bounded(text: String, most: usize) -> String {
    match text.len() > most {
        true => format!("{}\n… the rest left out", cut(&text, most)),
        false => text,
    }
}

/// What is new in `new`, of the ReplicaSet `name`, since `old`, of the one before.
pub(super) fn changes((old, before): (&Value, &str), (new, name): (&Value, &str)) -> String {
    let (old, new) = (own(old), own(new));
    if old == new {
        return format!(
            "The pod template of ReplicaSet {name} is the same as the previous one's ({before})."
        );
    }
    let was = shut(&old);
    let mut is = shut(&new);
    let marked = mark(&mut is, &new, &old, &was);
    let mut text = format!(
        "What changed in the pod template, previous ReplicaSet {before} → current {name}:\n"
    );
    if !marked.is_empty() {
        let marked = marked.join(", ");
        text =
            format!("{text}Masked values that changed (not shown, marked{CHANGED}): {marked}.\n");
    }
    let write = overterm_kube_detail::yaml::write;
    let (was, is) = (write(&was), write(&is));
    if was == is {
        return text + "Nothing else: only values masked here differ.";
    }
    let lines = changed(&was, &is);
    let last = lines.len().saturating_sub(1);
    let lines = lines.iter().enumerate().filter_map(|(at, line)| match line.change {
        Change::Same => Some(format!("  {}", line.text)),
        Change::Added => Some(format!("+ {}", line.text)),
        Change::Removed => Some(format!("- {}", line.text)),
        Change::Skipped => (at > 0 && at < last).then(|| "@@".to_owned()),
    });
    let lines = bounded(lines.collect::<Vec<_>>().join("\n"), LONGEST_CHANGES);
    format!("{text}--- {before}\n+++ {name}\n{lines}")
}

fn named<'a>(list: &'a Value, name: &str) -> Option<&'a Value> {
    each(list).find(|it| it["name"] == name)
}

/// Marks what is masked in `shown` as it was before and isn't the same, and says what each
/// of them is.
fn mark(shown: &mut Value, new: &Value, old: &Value, was: &Value) -> Vec<String> {
    let mut marked = Vec::new();
    for key in LISTS {
        for container in list(shown, &format!("/spec/{key}")) {
            let Some(name) = said(&container["name"]).map(ToOwned::to_owned) else { continue };
            let find = |it| named(it, &name);
            let (Some(new), Some(old), Some(was)) =
                (find(&new["spec"][key]), find(&old["spec"][key]), find(&was["spec"][key]))
            else {
                continue;
            };
            for variable in list(container, "/env") {
                let Some(of) = said(&variable["name"]) else { continue };
                let value = |it| named(it, of).and_then(|it| it["value"].as_str());
                let of_all = [value(&new["env"]), value(&old["env"]), value(&was["env"])];
                let [Some(new), Some(old), Some(was)] = of_all else { continue };
                if new != old && variable["value"] == was {
                    marked.push(format!("{of}'s value (container {name})"));
                    variable["value"] = format!("{was}{CHANGED}").into();
                }
            }
            let (mut now, was) = (line(container), line(was));
            let (new, old) = (line(new), line(old));
            let counts = [was.len(), new.len(), old.len()];
            let mut is_marked = false;
            if counts.iter().all(|it| *it == now.len()) {
                for at in 0..now.len() {
                    if now[at] == was[at] && new[at] != old[at] {
                        now[at] += CHANGED;
                        is_marked = true;
                    }
                }
            }
            if is_marked {
                set_line(container, now);
                marked.push(format!("an argument of container {name}'s command"));
            }
        }
    }
    marked
}
