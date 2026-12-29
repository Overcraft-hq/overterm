//! Into a pod: a shell in one of its containers, its own program at a terminal, or its log as
//! it goes on. `kubectl` does it, in a terminal of the person's ([`pin`](crate::pin)). Here is
//! whether that may be, into which containers, and the words it is told.
//!
//! It changes no object, so a context that is read-only has it; `shells: false` in its
//! settings takes the first two away.

use overterm_kube_detail::log::{Role, containers, default_container};
use overterm_kube_detail::object::Place;
use serde_json::Value;

use crate::Context;
use crate::change::Access;

pub const NO_SHELLS: &str = "Shells and attach are off for this context (its shells setting).";
/// What is run in the container: not every image has bash.
const SHELL: &str = "command -v bash >/dev/null && exec bash || exec sh";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Inside {
    Shell,
    Attach,
    /// Its log, followed.
    Log,
}

/// So many lines of a log are there at once.
const TAIL: &str = "--tail=200";

/// A pod that may be entered, as it was when that was looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub context: Context,
    pub place: Place,
    pub inside: Inside,
    /// Those that run beside each other, and for a log the others too; first the one `kubectl` would take first. None: the pod
    /// has said none, and `kubectl` chooses.
    pub containers: Vec<String>,
    /// That nobody knows whether this person may, and why.
    pub note: Option<String>,
}

impl Inside {
    /// Why nobody does it in `context`.
    pub fn refused(self, context: &Context) -> Option<&'static str> {
        (self != Self::Log && context.settings.shells == Some(false)).then_some(NO_SHELLS)
    }

    pub(crate) fn access(self) -> Access {
        let (verb, subresource) = match self {
            Self::Shell => ("create", "exec"),
            Self::Attach => ("create", "attach"),
            Self::Log => ("get", "log"),
        };
        Access {
            verb,
            group: String::new(),
            resource: "pods".into(),
            subresource: Some(subresource),
        }
    }

    /// What `kubectl` is told. The context and the namespace are named always, also where the
    /// terminal is pinned to them.
    pub fn words(self, context: &str, place: &Place, container: Option<&str>) -> Vec<String> {
        let mut words = match self {
            Self::Shell => vec!["exec", "-it"],
            Self::Attach => vec!["attach", "-it"],
            Self::Log => vec!["logs", "-f", TAIL],
        };
        words.push(&place.name);
        words.extend(container.into_iter().flat_map(|it| ["-c", it]));
        words.extend(["--context", context]);
        words.extend(place.namespace.iter().flat_map(|it| ["-n", it.as_str()]));
        if self == Self::Shell {
            words.extend(["--", "sh", "-c", SHELL]);
        }
        words.into_iter().map(ToOwned::to_owned).collect()
    }
}

/// Those that a person may go into, from the pod: not those that ran before it began, nor
/// one that was put in to look at another. A log they all have.
pub(crate) fn enterable(pod: &Value, inside: Inside) -> Vec<String> {
    let first = default_container(pod);
    let mut all: Vec<_> = containers(pod)
        .into_iter()
        .filter(|it| inside == Inside::Log || it.role == Role::Container)
        .map(|it| it.name)
        .collect();
    all.sort_by_key(|it| Some(it) != first.as_ref());
    all
}

#[cfg(test)]
mod tests {
    use overterm_kube_rows::kind::Kind;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_line_names_where_it_goes() {
        let pod = Place::new(Kind::new("", "v1", "pods", true), "Pod", Some("shop"), "cart-0");
        let words = Inside::Shell.words("fake dev", &pod, Some("web"));
        let wanted = ["exec", "-it", "cart-0", "-c", "web", "--context", "fake dev", "-n", "shop"];
        assert_eq!(words[..9], wanted);
        assert_eq!(words[9..], ["--", "sh", "-c", SHELL]);
        let words = Inside::Attach.words("dev", &pod, None);
        assert_eq!(words, ["attach", "-it", "cart-0", "--context", "dev", "-n", "shop"]);
        let words = Inside::Log.words("dev", &pod, Some("web")).join(" ");
        assert_eq!(words, "logs -f --tail=200 cart-0 -c web --context dev -n shop");
    }

    #[test]
    fn the_default_container_is_first() {
        let mut pod = json!({
            "metadata": {"annotations": {}},
            "spec": {
                "initContainers": [{"name": "migrate"}],
                "containers": [{"name": "proxy"}, {"name": "web"}],
                "ephemeralContainers": [{"name": "debug"}],
            },
        });
        assert_eq!(enterable(&pod, Inside::Shell), ["proxy", "web"]);
        let default = "kubectl.kubernetes.io/default-container";
        pod["metadata"]["annotations"][default] = "web".into();
        assert_eq!(enterable(&pod, Inside::Attach), ["web", "proxy"]);
        let mut all = enterable(&pod, Inside::Log);
        assert_eq!(all[0], "web");
        all.sort();
        assert_eq!(all, ["debug", "migrate", "proxy", "web"]);
        // One that is none of them.
        pod["metadata"]["annotations"][default] = "migrate".into();
        assert_eq!(enterable(&pod, Inside::Shell), ["proxy", "web"]);
        assert!(enterable(&json!({}), Inside::Log).is_empty());
    }
}
