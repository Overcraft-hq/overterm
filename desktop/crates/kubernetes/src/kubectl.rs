//! What the page shows as `kubectl` says it: text to be copied, never run from here. Always
//! with `--context`, so that it goes where the page looks and not to the current one.

use overterm_command_line::quote::quoted;
use overterm_kube::change::{Change, Hold};
use overterm_kube_rows::discovery::{Discovery, Served};
use overterm_kube_rows::row::Id;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::selectors::Selectors;

use crate::catalog::is_built_in;

/// What `kubectl` is told the kind is: a short name where that can mean only this, else
/// `plural.group`.
pub fn resource(served: &Served, discovery: &Discovery) -> String {
    let (kind, short) = (&served.kind, served.short.first());
    if kind.group.is_empty() {
        return short.unwrap_or(&kind.resource).clone();
    }
    if !is_built_in(&kind.group) {
        return kind.to_string();
    }
    let is_claimed = |name: &String| {
        let mut others = discovery.kinds().iter().filter(|other| {
            (&other.kind.group, &other.kind.resource) != (&kind.group, &kind.resource)
        });
        others
            .any(|it| it.kind.resource == *name || it.singular == *name || it.short.contains(name))
    };
    match short.filter(|name| !is_claimed(name)) {
        Some(short) => short.clone(),
        None if is_claimed(&kind.resource) => kind.to_string(),
        None => kind.resource.clone(),
    }
}

/// The list; one line for each of several namespaces, for `-n` takes one.
pub fn list(
    context: &str,
    served: &Served,
    discovery: &Discovery,
    scope: &Scope,
    selectors: &Selectors,
    is_wide: bool,
) -> String {
    let what = quoted(&resource(served, discovery));
    let line = |place: &str| {
        let mut line = format!("kubectl --context {} get {what}{place}", quoted(context));
        for (flag, selector) in [("-l", &selectors.label), ("--field-selector", &selectors.field)] {
            if let Some(selector) = selector {
                line += &format!(" {flag} {}", quoted(selector));
            }
        }
        if is_wide { line + " -o wide" } else { line }
    };
    match () {
        () if !served.kind.namespaced => line(""),
        () if scope.is_all() => line(" -A"),
        () => {
            let lines = scope.names().map(|name| line(&format!(" -n {}", quoted(name))));
            lines.collect::<Vec<_>>().join("\n")
        }
    }
}

fn at(context: &str, namespace: Option<&str>) -> String {
    let place = namespace.map(|it| format!(" -n {}", quoted(it))).unwrap_or_default();
    format!("kubectl --context {}{place}", quoted(context))
}

/// What the cluster says of a field.
pub fn explain(context: &str, resource: &str, path: &[String], api_version: &str) -> String {
    let field = [resource].into_iter().chain(path.iter().map(String::as_str));
    let field = quoted(&field.collect::<Vec<_>>().join("."));
    let version = quoted(api_version);
    format!("kubectl --context {} explain {field} --api-version={version}", quoted(context))
}

/// What was said about an object. A cluster-wide one's events are in whichever namespace
/// they were told of.
pub fn events(context: &str, served: &Served, discovery: &Discovery, id: Id) -> String {
    let everywhere = if id.namespace.is_none() { " -A" } else { "" };
    let what = format!("{}/{}", resource(served, discovery), id.name);
    format!("{} events{everywhere} --for {}", at(context, id.namespace), quoted(&what))
}

/// Whose log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Logs {
    Pod {
        container: Option<String>,
        is_previous: bool,
    },
    /// Of all pods with this label, so many at once.
    Of {
        label: String,
        most: usize,
    },
}

/// How far back a log goes, or from which time on.
pub enum Since {
    Seconds(u32),
    Time(String),
}

pub fn logs(context: &str, id: Id, logs: &Logs, since: Option<Since>, has_times: bool) -> String {
    let mut line = at(context, id.namespace) + " logs";
    match logs {
        Logs::Pod { container, is_previous } => {
            line += &format!(" {}", quoted(id.name));
            if let Some(container) = container {
                line += &format!(" -c {}", quoted(container));
            }
            if *is_previous {
                line += " --previous";
            }
        }
        Logs::Of { label, most } => {
            let label = quoted(label);
            line += &format!(" -l {label} --all-containers --prefix --max-log-requests={most}");
        }
    }
    match since {
        Some(Since::Seconds(since)) => line += &format!(" --since={since}s"),
        Some(Since::Time(time)) => line += &format!(" --since-time={}", quoted(&time)),
        None => {}
    }
    if has_times { line + " --timestamps" } else { line }
}

/// What the page is about to do, after a yes; `with`: the name of what is made by it, or the
/// patch.
pub fn change(
    context: &str,
    served: &Served,
    discovery: &Discovery,
    id: Id,
    change: Change,
    with: Option<&str>,
) -> String {
    let object = || quoted(&format!("{}/{}", resource(served, discovery), id.name));
    let line = at(context, id.namespace);
    match change {
        Change::Restart => restart(context, served, discovery, id.namespace, &[id.name]),
        Change::Hold { hold: Hold::Rollout, on } => {
            format!("{line} rollout {} {}", if on { "pause" } else { "resume" }, object())
        }
        // A merge patch, as it is sent: a strategic one is what kubectl sends by itself.
        Change::Hold { hold: Hold::Schedule, on } => {
            let what = quoted(&resource(served, discovery));
            let patch = quoted(&format!("{{\"spec\":{{\"suspend\":{on}}}}}"));
            format!("{line} patch {what} {} --type=merge -p {patch}", quoted(id.name))
        }
        Change::Hold { hold: Hold::Node, on } => {
            format!("{line} {} {}", if on { "cordon" } else { "uncordon" }, quoted(id.name))
        }
        // The tools' own programs are named for these.
        Change::Steer { .. } | Change::Hold { hold: Hold::Flux, .. } => String::new(),
        Change::Trigger => {
            let job = quoted(with.unwrap_or_default());
            format!("{line} create job {job} --from=cronjob/{}", quoted(id.name))
        }
        Change::Resize => {
            let (what, patch) = (resource(served, discovery), with.unwrap_or_default());
            let (what, patch) = (quoted(&what), quoted(patch));
            format!("{line} patch {what} {} --subresource=resize -p {patch}", quoted(id.name))
        }
        Change::Create => format!("{line} create namespace {}", quoted(id.name)),
        Change::Scale { to, .. } => format!("{line} scale {} --replicas={to}", object()),
        Change::Apply { forced } => {
            let forced = if forced { " --force-conflicts" } else { "" };
            format!("{line} apply --server-side --field-manager=overterm{forced} -f -")
        }
        Change::Delete => delete(context, served, discovery, id.namespace, &[id.name]),
    }
}

/// All that a file has.
pub fn apply(context: &str, namespace: Option<&str>, forced: bool, file: &str) -> String {
    let forced = if forced { " --force-conflicts" } else { "" };
    let (line, file) = (at(context, namespace), quoted(file));
    format!("{line} apply --server-side --field-manager=overterm{forced} -f {file}")
}

/// Those of one namespace.
pub fn restart(
    context: &str,
    served: &Served,
    discovery: &Discovery,
    namespace: Option<&str>,
    names: &[&str],
) -> String {
    let what = resource(served, discovery);
    let names: Vec<_> = names.iter().map(|it| quoted(&format!("{what}/{it}"))).collect();
    format!("{} rollout restart {}", at(context, namespace), names.join(" "))
}

/// The same.
pub fn delete(
    context: &str,
    served: &Served,
    discovery: &Discovery,
    namespace: Option<&str>,
    names: &[&str],
) -> String {
    let what = resource(served, discovery);
    let names: Vec<_> = names.iter().map(|it| quoted(it)).collect();
    format!("{} delete {} {}", at(context, namespace), quoted(&what), names.join(" "))
}

/// One object. A Secret is described, which says how long its values are: `-o yaml` would
/// print them.
pub fn object(context: &str, served: &Served, discovery: &Discovery, id: Id) -> String {
    let what = quoted(&resource(served, discovery));
    let line = at(context, id.namespace);
    let name = quoted(id.name);
    if is_secret(served) {
        format!("{line} describe {what} {name}")
    } else {
        format!("{line} get {what} {name} -o yaml")
    }
}

pub fn is_secret(served: &Served) -> bool {
    served.kind.group.is_empty() && served.kind.resource == "secrets"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::discovery;

    #[test]
    fn a_line_goes_where_the_page_looks() {
        let discovery = discovery();
        let served = |name: &str| discovery.find(name).unwrap();
        let selectors = Selectors { label: Some("app in (web)".into()), field: None };
        let several = Scope::of(["pay", "shop"]);
        let line = list("fake dev", served("deployments"), &discovery, &several, &selectors, true);
        let wanted = "kubectl --context 'fake dev' get deploy -n pay -l 'app in (web)' -o wide\n\
                      kubectl --context 'fake dev' get deploy -n shop -l 'app in (web)' -o wide";
        assert_eq!(line, wanted);
        let nothing = Selectors::default();
        let of = |name| list("dev", served(name), &discovery, &Scope::all(), &nothing, false);
        assert_eq!(of("pods"), "kubectl --context dev get po -A");
        assert_eq!(of("nodes"), "kubectl --context dev get no");
        assert_eq!(
            of("events.events.k8s.io"),
            "kubectl --context dev get events.events.k8s.io -A",
            "the core's have both of its names",
        );
        let id = Id { namespace: Some("shop"), name: "db" };
        assert_eq!(
            object("dev", served("secrets"), &discovery, id),
            "kubectl --context dev -n shop describe secrets db",
        );
        assert_eq!(
            object("dev", served("pods"), &discovery, id),
            "kubectl --context dev -n shop get po db -o yaml",
        );
        assert_eq!(
            events("dev", served("deployments"), &discovery, id),
            "kubectl --context dev -n shop events --for deploy/db",
        );
        assert_eq!(
            change("dev", served("deployments"), &discovery, id, Change::Delete, None),
            "kubectl --context dev -n shop delete deploy db",
        );
        assert_eq!(
            change("dev", served("deployments"), &discovery, id, Change::Restart, None),
            "kubectl --context dev -n shop rollout restart deploy/db",
        );
        assert_eq!(
            change(
                "dev",
                served("deployments"),
                &discovery,
                id,
                Change::Scale { from: 2, to: 3 },
                None
            ),
            "kubectl --context dev -n shop scale deploy/db --replicas=3",
        );
        let node = Id { namespace: None, name: "one" };
        assert_eq!(
            events("dev", served("nodes"), &discovery, node),
            "kubectl --context dev events -A --for no/one",
        );
        let pod = Logs::Pod { container: Some("app".into()), is_previous: true };
        assert_eq!(
            logs("dev", id, &pod, Some(Since::Seconds(300)), true),
            "kubectl --context dev -n shop logs db -c app --previous --since=300s --timestamps",
        );
        let since = Since::Time("2026-11-03T10:00:00Z".into());
        assert_eq!(
            logs("dev", id, &Logs::Pod { container: None, is_previous: false }, Some(since), false),
            "kubectl --context dev -n shop logs db --since-time=2026-11-03T10:00:00Z",
        );
        let of = Logs::Of { label: "app in (web)".into(), most: 10 };
        assert_eq!(
            logs("dev", id, &of, None, false),
            "kubectl --context dev -n shop logs -l 'app in (web)' --all-containers --prefix \
             --max-log-requests=10",
        );
    }
}
