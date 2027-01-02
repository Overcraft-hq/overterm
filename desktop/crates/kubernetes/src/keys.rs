//! The page's keys, and what each does.

use overterm_kube::change::{Act, Steer};
use overterm_kube::inside::Inside;
use overterm_kube_gitops::object::{Role, Tool};
use overterm_kube_rows::kind::Kind;

use crate::running::has_source;

/// Why nothing is changed by some of them.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// The sign it writes, or what the key is called.
    pub sign: &'static str,
    pub title: &'static str,
}

const fn key(sign: &'static str, title: &'static str) -> Key {
    Key { sign, title }
}

/// All but the sections', in the order of the help.
pub const KEYS: &[Key] = &[
    key(":", "A kind by name — :deploy, :po shop, :svc @fake-dev, :widgets /blue; :ctx, :ns"),
    key("n", "Namespaces — one listed or typed; several ticked (⌥↩), or typed a,b"),
    key("c", "Context"),
    key("0", "All namespaces"),
    key("w", "Wide columns — what kubectl get -o wide adds (IP, Node…)"),
    key("/", "Filter — web status:crashloopbackoff ns:shop -status:running label:app=web"),
    key("k", "Copy as kubectl — the selected objects' commands, else the list's"),
    key("?", "These keys"),
    key("↩", "The detail: overview, YAML, events — a pod's logs"),
    key("Space", "Quick look: a card over the list"),
    key("l", "Logs: the pod's, followed"),
    key("i", "YAML: the object's"),
    key("v", "Events: what the cluster said of the object"),
    key("h", "History: a workload's changes, newest first"),
    key("m", "Metrics: CPU and memory, and what changed"),
    key(",", "The charts of a shorter time, . of a longer one"),
    key("x", "Dependency tree: what it owns, what it uses"),
    key("[", "Back to the object before, ] forward again"),
    key("{", "The detail's tab before, } the next"),
    key("Esc", "Close the detail"),
    key("a", "Ask an agent why an object isn't well — shown first, and to which"),
    key("C", "Compare with… the same object elsewhere; of a namespace, all of it"),
    key("P", "The same list of all pinned contexts, and back"),
    key("⇥", "GitOps: to the objects of an app that is open, and back"),
    key("G", "GitOps: group by tool, source, owner or destination"),
    key("t", "Follow the pod's log in a tab — on production asked first"),
    key("e", "Shell in a tab — on production asked first; of a forward, another port"),
    key("A", "Attach in a tab — on production asked first"),
    key("f", "Port-forward: a port of it on this computer — on production asked first"),
    key("F", "Quick Forward: its first port, opened in the browser"),
    key("o", "Open a forward in the browser column, or an Ingress"),
    key("d", "Database: a pod's, forwarded, in the Database page's form"),
    key("r", "Rollout restart; of Flux's, reconcile; of an Application, refresh — asked first"),
    key("+", "Scale up by one — asked first"),
    key("-", "Scale down by one — asked first"),
    key("=", "Scale to a number — asked first"),
    key("R", "Resize a pod in place: its CPU and memory, typed, then asked"),
    key("p", "Pause or resume a rollout, a schedule or what Flux does — asked first"),
    key("s", "Trigger a CronJob now — asked first"),
    key("u", "Cordon or uncordon a node — asked first"),
    key("D", "Drain a node in a tab — asked first"),
    key("N", "New namespace — its name, then asked"),
    key("T", "New object from a template, or from your own: its YAML, tried, then asked"),
    key("E", "Debug container in a tab — its image, then asked"),
    key("y", "Edit the YAML — tried by the server, then asked"),
    key("⌫", "Delete what is selected — asked first"),
];

/// What can be done to an object of `kind`, by name and key. Not all of it is there yet.
pub fn verbs(kind: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let role = role(kind);
    let (is_app, is_flux) = (role == Some(Role::Application), is_flux(role));
    let is_run = matches!(kind, "pods" | "deployments.apps" | "statefulsets.apps");
    let all = [
        ("Ask an Agent Why…", "a", true),
        ("Follow Logs in a Tab", "t", kind == "pods"),
        ("Shell in a Tab", "e", kind == "pods"),
        ("Attach in a Tab", "A", kind == "pods"),
        ("Debug Container in a Tab…", "E", kind == "pods"),
        ("Port-Forward…", "f", is_run || kind == "services"),
        ("Quick Forward", "F", is_run || kind == "services"),
        ("Open in Database…", "d", is_run),
        ("Open in Browser", "o", kind == "ingresses.networking.k8s.io"),
        ("Restart…", "r", is_run || kind == "daemonsets.apps"),
        ("Reconcile…", "r", is_flux),
        ("Force…", FORCE, role == Some(Role::HelmRelease)),
        ("Refresh…", "r", is_app),
        ("Hard Refresh…", HARD_REFRESH, is_app),
        ("Turn Auto-Sync On or Off…", AUTO_SYNC, is_app),
        ("Terminate Operation…", TERMINATE, is_app),
        ("Sync in a Tab…", "s", is_app),
        ("Roll Back to History Entry in a Tab…", TO_ENTRY, is_app),
        ("Reconcile with Source in a Tab…", "s", has_source(role)),
        ("Scale…", "=", is_run && kind != "pods"),
        ("Resize in Place…", "R", kind == "pods"),
        ("Pause or Resume…", "p", kind == "deployments.apps"),
        // Its History has a button beside each revision.
        ("Roll Back…", "h", kind == "deployments.apps"),
        ("Trigger Now…", "s", kind == "cronjobs.batch"),
        ("Suspend or Resume…", "p", kind == "cronjobs.batch" || is_flux),
        ("Cordon or Uncordon…", "u", kind == "nodes"),
        ("Drain in a Tab…", "D", kind == "nodes"),
        ("Edit YAML", "y", true),
        ("Delete…", "⌫", true),
    ];
    all.into_iter().filter(|it| it.2).map(|it| (it.0, it.1))
}

/// What has no key: it is in the menus, by these words.
pub const FORCE: &str = "force";
pub const HARD_REFRESH: &str = "hard refresh";
pub const AUTO_SYNC: &str = "auto-sync";
pub const TERMINATE: &str = "terminate";
pub const TO_ENTRY: &str = "roll back sync";

/// What another program than `kubectl` does in a terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tabbed {
    Sync,
    /// An Application goes back to an entry of its history.
    ToEntry,
    WithSource,
}

/// The same by its sign, for an object of that kind.
pub fn tabbed(sign: &str, kind: Option<&Kind>) -> Option<Tabbed> {
    let role = Role::of_kind(kind?);
    match sign {
        "s" if role == Some(Role::Application) => Some(Tabbed::Sync),
        "s" if has_source(role) => Some(Tabbed::WithSource),
        TO_ENTRY => Some(Tabbed::ToEntry),
        _ => None,
    }
}

/// Whether there is a key of that sign.
pub fn is_a_key(sign: &str) -> bool {
    KEYS.iter().any(|key| key.sign == sign)
}

/// By a kind's `plural.group`.
fn role(kind: &str) -> Option<Role> {
    let (plural, group) = kind.split_once('.')?;
    Role::of_kind(&Kind::new(group, "", plural, true))
}

fn is_flux(role: Option<Role>) -> bool {
    role.is_some_and(|it| it.tool() == Tool::Flux)
}

/// What a key would change of an object of that kind.
pub fn act(sign: &str, kind: Option<&Kind>) -> Option<Act> {
    let role = kind.and_then(Role::of_kind);
    match sign {
        "r" if is_flux(role) => Some(Act::Steer(Steer::Reconcile)),
        "r" if role == Some(Role::Application) => Some(Act::Steer(Steer::Refresh)),
        FORCE => Some(Act::Steer(Steer::Force)),
        HARD_REFRESH => Some(Act::Steer(Steer::HardRefresh)),
        AUTO_SYNC => Some(Act::Steer(Steer::AutoSync)),
        TERMINATE => Some(Act::Steer(Steer::Terminate)),
        "r" => Some(Act::Restart),
        "+" | "-" | "=" => Some(Act::Scale),
        "R" => Some(Act::Resize),
        "p" => Some(Act::Pause),
        "u" => Some(Act::Cordon),
        "s" => Some(Act::Trigger),
        "y" => Some(Act::Apply),
        "⌫" => Some(Act::Delete),
        _ => None,
    }
}

/// What a key has done by a `kubectl` in a terminal.
pub fn inside(sign: &str) -> Option<Inside> {
    match sign {
        "e" => Some(Inside::Shell),
        "A" => Some(Inside::Attach),
        "t" => Some(Inside::Log),
        "E" => Some(Inside::Debug),
        "D" => Some(Inside::Drain),
        _ => None,
    }
}

/// Whether a key forwards a port, and whether at once.
pub fn forward(sign: &str) -> Option<bool> {
    match sign {
        "f" => Some(false),
        "F" => Some(true),
        _ => None,
    }
}

/// Whether a key is for the page, and not for objects that are chosen.
pub fn is_the_pages(sign: &str) -> bool {
    !matches!(sign, "d" | "o")
        && act(sign, None).is_none()
        && inside(sign).is_none()
        && forward(sign).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Section;

    #[test]
    fn no_sign_means_two_things() {
        let mut signs: Vec<_> = KEYS.iter().map(|key| key.sign).collect();
        signs.extend(Section::ALL.map(Section::key));
        let count = signs.len();
        signs.sort_unstable();
        signs.dedup();
        assert_eq!(signs.len(), count);
    }
}
