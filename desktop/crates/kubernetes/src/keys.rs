//! The page's keys: what each does, and why one doesn't yet.

/// Why nothing is changed by any of them.
pub const NO_WRITES: &str = "This version only reads: nothing in a cluster is changed from here.";
const NO_TABS: &str = "This version opens no tab in a cluster: no shell, no attach, no kubectl.";
const NO_FORWARDS: &str = "Port forwards aren't in this version yet.";
const NO_DETAIL: &str = "An object's detail isn't in this version yet.";
const NO_AGENT: &str = "Asking an agent about an object isn't in this version yet.";
const NO_COMPARE: &str = "Comparing objects isn't in this version yet.";
const NO_GROUPS: &str = "Only GitOps is grouped, and it isn't in this version yet.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// The sign it writes, or what the key is called.
    pub sign: &'static str,
    pub title: &'static str,
    /// Why it does nothing, where it doesn't.
    pub why: Option<&'static str>,
}

const fn key(sign: &'static str, title: &'static str) -> Key {
    Key { sign, title, why: None }
}

const fn not(sign: &'static str, title: &'static str, why: &'static str) -> Key {
    Key { sign, title, why: Some(why) }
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
    not("↩", "The detail: overview, YAML, events — a pod's logs", NO_DETAIL),
    not("Space", "Quick look: a card over the list", NO_DETAIL),
    not("l", "Logs: the pod's, followed", NO_DETAIL),
    not("i", "YAML: the object's", NO_DETAIL),
    not("v", "Events: what the cluster said of the object", NO_DETAIL),
    not("h", "History: a workload's changes, newest first", NO_DETAIL),
    not("x", "Dependency tree: what it owns, what it uses", NO_DETAIL),
    not("m", "Metrics: CPU and memory", NO_DETAIL),
    not("a", "Ask an agent why", NO_AGENT),
    not("C", "Compare with… the same object elsewhere", NO_COMPARE),
    not("G", "GitOps: group by tool, source, owner or destination", NO_GROUPS),
    not("t", "Follow the pod's log in a tab", NO_TABS),
    not("e", "Shell in a tab", NO_TABS),
    not("A", "Attach in a tab", NO_TABS),
    not("f", "Port-forward", NO_FORWARDS),
    not("F", "Quick Forward", NO_FORWARDS),
    not("o", "Open a forward in the browser column", NO_FORWARDS),
    not("d", "Database client: a database, forwarded", NO_FORWARDS),
    not("r", "Rollout restart", NO_WRITES),
    not("+", "Scale up by one", NO_WRITES),
    not("-", "Scale down by one", NO_WRITES),
    not("=", "Scale to a number", NO_WRITES),
    not("p", "Pause or resume", NO_WRITES),
    not("s", "Trigger a CronJob now", NO_WRITES),
    not("u", "Cordon or uncordon a node", NO_WRITES),
    not("D", "Drain a node", NO_WRITES),
    not("N", "New namespace", NO_WRITES),
    not("E", "Debug container", NO_WRITES),
    not("y", "Edit the YAML", NO_WRITES),
    not("⌫", "Delete", NO_WRITES),
];

pub fn find(sign: &str) -> Option<&'static Key> {
    KEYS.iter().find(|key| key.sign == sign)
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
