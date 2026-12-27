//! PromQL, written so that a name in it can only be that name.
//!
//! Three things hold for every query here and in what builds on it:
//!
//! - **A series that is there twice counts once.** Two jobs may scrape the same, and a
//!   container that was restarted has its old series beside the new for some minutes. So a
//!   gauge is the highest of a container's, the rates of a counter are summed for each
//!   container, and kube-state-metrics' are taken by what tells them apart, before anything
//!   is added up.
//! - **A rate is over enough samples**: a step and a scrape, and four scrapes at least.
//! - **What a pod asks for counts while it holds its place**: kube-state-metrics keeps those
//!   that are over until somebody deletes them.

use crate::profile::Profile;

/// `text` as it stands between quotes.
pub fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

/// `text` as a pattern that is only it. It still has to be [`quoted`].
pub fn pattern(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\.+*?()|[]{}^$".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `namespace="shop"`.
pub fn is(label: &str, value: &str) -> String {
    format!("{label}=\"{}\"", quoted(value))
}

/// `pod=~"api-.+"`: `pattern` is RE2's, and has to hold for all of the value.
pub fn matches(label: &str, pattern: &str) -> String {
    format!("{label}=~\"{}\"", quoted(pattern))
}

/// One of these and no other.
pub fn is_one_of<S: AsRef<str>>(label: &str, values: &[S]) -> String {
    let values: Vec<_> = values.iter().map(|value| pattern(value.as_ref())).collect();
    matches(label, &values.join("|"))
}

/// Several of those at once. One that is empty says nothing.
pub fn all<S: AsRef<str>>(parts: &[S]) -> String {
    let parts = parts.iter().map(AsRef::as_ref).filter(|part: &&str| !part.is_empty());
    parts.collect::<Vec<_>>().join(",")
}

/// `30s`, `5m`, `1h`.
pub fn duration(seconds: i64) -> String {
    match seconds {
        _ if seconds % 3_600 == 0 => format!("{}h", seconds / 3_600),
        _ if seconds % 60 == 0 => format!("{}m", seconds / 60),
        _ => format!("{seconds}s"),
    }
}

/// Over how long a rate is taken where points are `step` seconds apart: with a window of one
/// scrape there is at most one sample in it, and so no rate. In whole minutes.
pub fn window(step: i64, scrape: i64) -> i64 {
    let window = (step + scrape).max(4 * scrape);
    (window + 59) / 60 * 60
}

/// The label by which the parts of a [`union`] are told apart. Labels with `__` are
/// Prometheus' own, and what stands before one may drop them.
pub const PART: &str = "overterm_s";

/// `query` with `part` written on every series of it.
pub fn part(query: &str, part: &str) -> String {
    format!("label_replace({query},\"{PART}\",\"{part}\",\"\",\"\")")
}

/// Several queries as one, for a server that answers four at a time. Each is written with
/// what it is.
pub fn union<Q: AsRef<str>, P: AsRef<str>>(parts: &[(Q, P)]) -> String {
    let parts = parts.iter().map(|(query, name)| part(query.as_ref(), name.as_ref()));
    parts.collect::<Vec<_>>().join(" or ")
}

/// The containers of cAdvisor's: not a pod's sandbox, nor a group without an image.
const CONTAINERS: &str = "container!=\"\",image!=\"\",container!=\"POD\"";

/// Two of a node's numbers, or of a pod's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Resource {
    Cpu,
    Memory,
}

impl Resource {
    /// As kube-state-metrics has it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Memory => "memory",
        }
    }

    /// As it had it before its second version.
    pub(crate) fn old_name(self) -> &'static str {
        match self {
            Self::Cpu => "cpu_cores",
            Self::Memory => "memory_bytes",
        }
    }
}

/// What a container asks for, or may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Share {
    Requests,
    Limits,
}

impl Share {
    fn name(self) -> &'static str {
        match self {
            Self::Requests => "requests",
            Self::Limits => "limits",
        }
    }
}

impl Profile {
    /// Whose cAdvisor's series are read, where two say the same.
    pub fn cadvisor_pins(&self) -> String {
        let path = self.cadvisor_path.as_ref().map(|path| is("metrics_path", path));
        let job = self.cadvisor_job.as_ref().filter(|_| self.is_cadvisor_twice);
        let job = job.map(|job| is("job", job));
        all(&[path.unwrap_or_default(), job.unwrap_or_default()])
    }

    /// The containers of `scope`.
    pub fn containers(&self, scope: &str) -> String {
        all(&[CONTAINERS, &self.cadvisor_pins(), scope])
    }

    /// The same of kube-state-metrics.
    pub fn states(&self, scope: &str) -> String {
        let job = self.states_job.as_ref().map(|job| is("job", job));
        all(&[&job.unwrap_or_default(), scope])
    }

    /// The pods of `scope` that hold a place, 1 for each.
    pub fn active(&self, scope: &str) -> String {
        let states = self.states(&all(&[scope, "phase=~\"Pending|Running\""]));
        format!("max by (namespace,pod)(kube_pod_status_phase{{{states}}} == 1)")
    }

    /// What the pods of `scope` ask for or may have, all together. `scope` is of
    /// kube-state-metrics' labels, `among` of those that a pod's phase has too.
    pub fn sum_of(&self, share: Share, resource: Resource, scope: &str, among: &str) -> String {
        let (share, name) = (share.name(), resource.name());
        const BY: &str = "namespace,pod,container,node";
        if self.has_active_rules() && scope == among {
            let rule =
                format!("cluster:namespace:pod_{name}:active:kube_pod_container_resource_{share}");
            let scope = if scope.is_empty() { String::new() } else { format!("{{{scope}}}") };
            return format!("sum(max by ({BY})({rule}{scope}))");
        }
        let metric = format!("kube_pod_container_resource_{share}");
        let series = match self.states_version() {
            Some(1) => format!("{metric}_{}{{{}}}", resource.old_name(), self.states(scope)),
            _ => {
                let states = self.states(&all(&[scope, &is("resource", name)]));
                format!("{metric}{{{states}}}")
            }
        };
        let active = self.active(among);
        format!("sum(max by ({BY})({series}) * on(namespace,pod) group_left() {active})")
    }

    /// Over how long a rate is taken for points `step` seconds apart.
    pub fn window(&self, step: i64) -> String {
        duration(window(step, self.scrape()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_only_ever_a_name() {
        assert_eq!(is("pod", "a\"} or up{x=\"\\"), r#"pod="a\"} or up{x=\"\\""#);
        assert_eq!(quoted("a\nb"), "a\\nb");
        assert_eq!(is_one_of("pod", &["web.v2", "a|b"]), r#"pod=~"web\\.v2|a\\|b""#);
        assert_eq!(pattern("a.b[c]{2}$^(d)*+?|\\"), r"a\.b\[c\]\{2\}\$\^\(d\)\*\+\?\|\\");
        assert_eq!(all(&["", "a=\"b\"", "", "c=\"d\""]), "a=\"b\",c=\"d\"");
    }

    #[test]
    fn a_window_has_samples_in_it() {
        assert_eq!([7_200, 300, 90].map(duration), ["2h", "5m", "90s"]);
        for (step, scrape, expected) in
            [(30, 15, 60), (30, 30, 120), (60, 60, 240), (300, 30, 360), (1_800, 60, 1_860)]
        {
            assert_eq!(window(step, scrape), expected, "{step} {scrape}");
        }
    }

    #[test]
    fn several_queries_are_one_and_told_apart() {
        assert_eq!(
            union(&[("sum(a)", "used"), ("sum(b)", "size")]),
            "label_replace(sum(a),\"overterm_s\",\"used\",\"\",\"\") or \
             label_replace(sum(b),\"overterm_s\",\"size\",\"\",\"\")"
        );
    }
}
