//! The pure parts of what an agent is told about a container: what an exit
//! code means, the names a brief says anyway, a health check's durations, its
//! last log lines and its compose service, each scrubbed of the env's
//! secrets and bounded. Swift's `DockerAgentText`.

use std::collections::BTreeSet;

use overterm_logs::LogLine;
use overterm_masking::arguments::{is_reference, mask_arguments};
use overterm_masking::names::{
    is_secret, mask, mask_urls, masked as masked_value, redact, scrub_env, values,
};
use serde_json::Value;

use crate::models::ContainerSummary;

/// The log lines a failure brings.
pub const LOG_LINES: usize = 80;
/// What goes into a prompt typed into a terminal: bounded.
pub const MAX_LOG_BYTES: usize = 12 << 10;
pub const MAX_SERVICE_BYTES: usize = 8 << 10;
pub const MAX_ENV: usize = 50;
pub const MAX_CHECK_OUTPUT: usize = 2_000;

/// Linux's signal numbers: the container's, not the computer's.
const SIGNALS: [&str; 31] = [
    "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "BUS", "FPE", "KILL", "USR1", "SEGV", "USR2",
    "PIPE", "ALRM", "TERM", "STKFLT", "CHLD", "CONT", "STOP", "TSTP", "TTIN", "TTOU", "URG",
    "XCPU", "XFSZ", "VTALRM", "PROF", "WINCH", "IO", "PWR", "SYS",
];

/// What an exit code means, when it says more than "it failed": the shell's
/// 126 and 127, and 128 + a signal's number.
pub fn exit_meaning(code: i64, out_of_memory: bool) -> Option<String> {
    match code {
        126 => Some("the command couldn't be run (not executable)".to_owned()),
        127 => Some("a command wasn't found (its entrypoint, or one its script ran)".to_owned()),
        129..=159 => {
            let number = code - 128;
            let name = usize::try_from(number - 1)
                .ok()
                .and_then(|at| SIGNALS.get(at))
                .map(|it| format!(" (SIG{it})"))
                .unwrap_or_default();
            let mut meaning = format!("killed by signal {number}{name}");
            match number {
                9 if !out_of_memory => meaning.push_str(", not by the kernel for memory: something killed it (docker kill, or a stop that ran out of time)"),
                11 => meaning.push_str(": it crashed, a segmentation fault"),
                15 => meaning.push_str(", as docker stop asks a process to end"),
                _ => {}
            }
            Some(meaning)
        }
        _ => None,
    }
}

/// What a brief names anyway — the project, the service, the container, its
/// image's repository — kept out of what scrubbing takes out.
pub fn names(container: &ContainerSummary, image: Option<&str>) -> BTreeSet<String> {
    let mut names = BTreeSet::from([container.name()]);
    names.extend(container.compose_project().map(str::to_owned));
    names.extend(container.compose_service().map(str::to_owned));
    for reference in image.into_iter().chain([container.image.as_str()]) {
        // `registry:5000/team/postgres:16@sha256:…` → its path's names.
        let mut repository = reference.split('@').find(|it| !it.is_empty()).unwrap_or(reference);
        if let Some(colon) = repository.rfind(':')
            && !repository[colon..].contains('/')
        {
            repository = &repository[..colon];
        }
        names.insert(repository.to_owned());
        names.extend(repository.split('/').filter(|it| !it.is_empty()).map(str::to_owned));
    }
    names
}

/// Nanoseconds, as a person says them: `30s`, `1.5s`, `2m`.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub fn duration(nanoseconds: i64) -> String {
    let seconds = nanoseconds as f64 / 1_000_000_000.0;
    if seconds >= 60.0 && seconds % 60.0 == 0.0 {
        return format!("{}m", (seconds / 60.0) as i64);
    }
    if seconds == seconds.round() {
        return format!("{}s", seconds as i64);
    }
    format!("{seconds:.1}s")
}

/// At most `bytes` of UTF-8, cut between characters.
pub fn cut(text: &str, bytes: usize) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    if text.len() <= bytes {
        return text.to_owned();
    }
    let mut end = 0;
    for (at, character) in text.grapheme_indices(true) {
        if at + character.len() > bytes {
            break;
        }
        end = at + character.len();
    }
    text[..end].to_owned()
}

/// Its last lines, newest last, scrubbed (but `keeping`) — the newest that
/// fit in [`MAX_LOG_BYTES`], saying when earlier ones were left out. The
/// newest alone too long is cut, not dropped: it is the crash. None for none.
pub fn logs(
    lines: &[LogLine],
    env: &[(String, String)],
    keeping: &[&str],
) -> Option<(usize, String)> {
    if lines.is_empty() {
        return None;
    }
    let secrets = values(env, keeping);
    let mut kept: Vec<String> = Vec::new();
    let mut size = 0;
    for line in lines.iter().rev() {
        let mut text = mask_urls(&redact(&line.plain(), &secrets));
        let fits = size + text.len() < MAX_LOG_BYTES;
        if !fits {
            if !kept.is_empty() {
                break;
            }
            text = format!("{} … (line cut)", cut(&text, MAX_LOG_BYTES - 64));
        }
        size += text.len() + 1;
        kept.push(text);
        if !fits {
            break;
        }
    }
    let heading = format!(
        "Its last {} log line{} (newest last, secrets taken out):\n",
        kept.len(),
        if kept.len() == 1 { "" } else { "s" }
    );
    let earlier = if kept.len() < lines.len() { "… earlier lines left out\n" } else { "" };
    kept.reverse();
    Some((kept.len(), format!("{heading}{earlier}{}", kept.join("\n"))))
}

/// The keys whose words are a command: a literal password in one is masked
/// as the inspect's is.
const COMMANDS: [&str; 3] = ["command", "entrypoint", "test"];

fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Bool(it) => Some(if *it { "1" } else { "0" }.to_owned()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn masked(value: &Value, under: Option<&str>) -> Value {
    let commands = under.is_some_and(|it| COMMANDS.contains(&it));
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (inner, item) in map {
                let text = scalar_text(item).filter(|_| is_secret(inner) && !item.is_null());
                out.insert(
                    inner.clone(),
                    match text {
                        Some(text) => {
                            Value::String(if is_reference(&text) { text } else { mask(&text) })
                        }
                        None => masked(item, Some(inner)),
                    },
                );
            }
            Value::Object(out)
        }
        Value::Array(list) => {
            if commands
                && let Some(words) =
                    list.iter().map(|it| it.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>()
            {
                return Value::Array(
                    mask_arguments(&words).iter().map(|it| Value::String(mask_urls(it))).collect(),
                );
            }
            let entries = matches!(under, Some("environment" | "args"));
            Value::Array(
                list.iter()
                    .map(|item| {
                        match item
                            .as_str()
                            .and_then(|entry| entry.split_once('='))
                            .filter(|_| entries)
                        {
                            Some((name, value)) => Value::String(format!(
                                "{name}={}",
                                if is_reference(value) {
                                    value.to_owned()
                                } else {
                                    masked_value(name, value)
                                }
                            )),
                            None => masked(item, None),
                        }
                    })
                    .collect(),
            )
        }
        Value::String(text) if commands => {
            Value::String(mask_urls(&mask_arguments(std::slice::from_ref(text))[0]))
        }
        Value::String(text) => Value::String(mask_urls(text)),
        other => other.clone(),
    }
}

/// Its service of `docker compose config --format json`'s model: a
/// secret-looking key's value masked (a `${VAR}` it names kept), an
/// `environment` or `args` entry by its key, every URL's password; then
/// scrubbed and bounded. None when it isn't there.
pub fn service(
    name: &str,
    config: &[u8],
    env: &[(String, String)],
    keeping: &[&str],
) -> Option<String> {
    let model: Value = serde_json::from_slice(config).ok()?;
    let service = model.as_object()?.get("services")?.as_object()?.get(name)?;
    if !service.is_object() {
        return None;
    }
    let bytes = serde_json::to_vec(&masked(service, None)).ok()?;
    let pretty = crate::engine::pretty_json(&bytes).ok()?;
    let mut text = scrub_env(&pretty, env, keeping);
    if text.len() > MAX_SERVICE_BYTES {
        text = format!("{}\n… the rest left out", cut(&text, MAX_SERVICE_BYTES));
    }
    Some(format!(
        "Its service in the compose file, as Compose reads it (variables as written):\n{text}"
    ))
}
