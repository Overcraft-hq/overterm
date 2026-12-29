//! `k8s_logs`: the last lines of a pod's container, read once.

use overterm_bridge::{Call, ToolError};
use overterm_kube_detail::log::{containers, default_container};
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::escaped;

use crate::Agents;
use crate::place::{Place, name, needs, number, text};
use crate::reads::{Read, pods};
use crate::text::{LONGEST, Masker, duration, end, has, scrubbed, stamp};

const USUAL: usize = 200;
const MOST: usize = 2_000;
/// So many bytes are asked for, and of those the last so many are looked at.
const READ: usize = 1 << 20;
const KEPT: usize = 512 << 10;
/// A line is cut to this before it is masked.
const LINE: usize = 9 << 10;

/// Which of a container's lines.
pub(crate) struct Query<'a> {
    pub namespace: &'a str,
    pub pod: &'a str,
    pub container: &'a str,
    pub is_previous: bool,
    pub tail: usize,
    /// `sinceTime`, as the API takes it.
    pub since: Option<String>,
    pub bytes: usize,
}

impl Agents {
    pub(crate) fn logs(&self, call: &Call) -> Result<String, ToolError> {
        const TOOL: &str = "k8s_logs";
        let place = self.place(call)?;
        let pod = name(needs(call, TOOL, "pod", "its name, from k8s_get pods")?, "an object's")?;
        let namespace = place.needs_namespace(TOOL)?;
        let object = place.object(call, &pods(), Some(namespace), pod)?;
        let all: Vec<_> = containers(object.json()).into_iter().map(|it| it.name).collect();
        let usual = default_container(object.json());
        let container = text(call, "container").or(usual.as_deref());
        let Some(container) = container else {
            return Err(ToolError::refused(format!("pod/{pod} has no container.")));
        };
        if !all.iter().any(|it| it == container) {
            let all = all.join(", ");
            let why = format!("pod/{pod} has no container “{container}”. It has: {all}.");
            return Err(ToolError::refused(why));
        }
        let tail = number(call, "tail", USUAL, (1, MOST));
        let since = text(call, "since");
        let seconds = since.map(|it| {
            let why = "“since” is a duration — 30s, 10m, 2h, 1d.";
            duration(it).ok_or_else(|| ToolError::arguments(why))
        });
        let seconds = seconds.transpose()?;
        let is_previous = call.flag("previous");
        let now = place.now();
        let since_time = seconds.map(|it| stamp(now.saturating_sub(it.saturating_mul(1_000))));
        let (lines, is_cut) = place.log(
            call,
            &Query { namespace, pod, container, is_previous, tail, since: since_time, bytes: READ },
        )?;
        let (masker, grep) = (Masker::of(object.json()), text(call, "grep"));
        // Masked before it is looked through, and only what the container wrote is: a 500
        // among the digits of a time is no error.
        let shown = lines.iter().filter_map(|(time, line)| {
            let line = masker.mask(line);
            let is_it = grep.is_none_or(|it| has(&line, it));
            let time = time.as_ref().map(|it| format!("{it} ")).unwrap_or_default();
            is_it.then(|| format!("{time}{line}"))
        });
        let shown: Vec<_> = shown.collect();

        let mut head = format!("Log of pod {namespace}/{pod}, container {container}");
        if is_previous {
            head += ", its previous instance";
        }
        head = format!("{head}: the last {tail} lines");
        if let Some(since) = since {
            head = format!("{head} of the last {since}");
        }
        if let Some(grep) = grep {
            head = format!("{head}, those with “{}”", scrubbed(grep));
        }
        let shown = match shown.len() {
            0 => "(no lines)".to_owned(),
            count => shown[count.saturating_sub(tail)..].join("\n"),
        };
        let mut said = format!("{}\n{head}:\n{shown}", place.header(None));
        if is_cut {
            said = format!(
                "{said}\n… the server stopped at {} KB: ask for fewer lines (tail) for the newest.",
                READ >> 10
            );
        }
        Ok(end(&said, LONGEST))
    }
}

/// A line with the server's time of it.
pub(crate) type Line = (Option<String>, String);

impl Place {
    /// The lines, and whether the server ended them where they were too many.
    pub(crate) fn log(&self, call: &Call, query: &Query) -> Read<(Vec<Line>, bool)> {
        let (namespace, pod) = (escaped(query.namespace), escaped(query.pod));
        let mut path = format!(
            "/api/v1/namespaces/{namespace}/pods/{pod}/log?container={}",
            escaped(query.container)
        );
        if query.is_previous {
            path += "&previous=true";
        }
        if let Some(since) = &query.since {
            path = format!("{path}&sinceTime={}", escaped(since));
        }
        path =
            format!("{path}&tailLines={}&timestamps=true&limitBytes={}", query.tail, query.bytes);
        let answer = self.get(call, Ask { path, accept: "*/*" })?;
        let is_cut = answer.len() >= query.bytes;
        let mut kept = &answer[answer.len().saturating_sub(KEPT)..];
        // What is left of a line that was cut may be the end of a password.
        if kept.len() < answer.len() {
            let whole = kept.iter().position(|it| *it == b'\n').map_or(kept.len(), |at| at + 1);
            kept = &kept[whole..];
        }
        let lines = kept.split(|it| *it == b'\n').filter(|it| !it.is_empty()).map(line);
        Ok((lines.collect(), is_cut))
    }
}

fn line(bytes: &[u8]) -> Line {
    let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    let text = overterm_logs::line::strip_ansi(&String::from_utf8_lossy(bytes));
    let (time, text) = match text.split_once(' ') {
        Some((time, rest)) if overterm_kube_rows::time::parse(time).is_some() => {
            (Some(time.to_owned()), rest)
        }
        _ if overterm_kube_rows::time::parse(&text).is_some() => (Some(text.clone()), ""),
        _ => (None, &*text),
    };
    let most = text.floor_char_boundary(LINE);
    let cut = if most < text.len() { " …" } else { "" };
    (time, format!("{}{cut}", &text[..most]))
}
