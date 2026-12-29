//! Into a pod: a shell in one of its containers, its own program at a terminal, or its log as
//! it goes on. `kubectl` does it, in a terminal of the person's ([`pin`](crate::pin)). Here is
//! whether that may be, into which containers, and the words it is told.
//!
//! These change no object, so a context that is read-only has them; `shells: false` in its
//! settings takes the first two away. A debug container is another thing: it is put into the
//! pod and stays there, so it needs both, and a person's yes each time. So does a node that is
//! drained, which is here for it is done by a `kubectl` in a terminal too: who drains a node
//! wants to see what blocks it, and to end it. And a Deployment that is rolled back, for
//! `kubectl` knows how a revision is made the newest again.

use overterm_kube_detail::log::{Role, containers, default_container};
use overterm_kube_detail::object::Place;
use overterm_kube_rows::kind::Kind;
use serde_json::Value;

use crate::Context;
use crate::change::{Access, READ_ONLY};
use crate::within::Home;

pub const NO_SHELLS: &str = "Shells and attach are off for this context (its shells setting).";
/// What is run in the container: not every image has bash.
const SHELL: &str = "command -v bash >/dev/null && exec bash || exec sh";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Inside {
    Shell,
    Attach,
    /// Its log, followed.
    Log,
    /// A container that is put in beside the others, to look at one of them from there.
    Debug,
    /// A node is cordoned, and its pods are evicted.
    Drain,
    /// A Deployment gets the template of that revision again.
    RollBack(i64),
    /// Its files are listed and copied: no terminal has it, but [`within`](crate::within).
    Files,
}

/// So many lines of a log are there at once.
const TAIL: &str = "--tail=200";

/// A pod that may be entered, as it was when that was looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub context: Context,
    pub place: Place,
    pub inside: Inside,
    /// Those that run beside each other, and for a log the others too; first the one that
    /// `kubectl` would take. None: the pod has said none, and `kubectl` chooses.
    pub containers: Vec<String>,
    /// What a debug container is made of, once the person has said it; or which images the
    /// revision has that comes back.
    pub image: Option<String>,
    /// That nobody knows whether this person may, and why.
    pub note: Option<String>,
    /// Of its files: which pod it is, and each container with where it begins.
    pub uid: Option<String>,
    pub homes: Vec<Home>,
}

impl Inside {
    /// Why nobody does it in `context`.
    pub fn refused(self, context: &Context) -> Option<&'static str> {
        if self.writes() && !context.is_writable() {
            return Some(READ_ONLY);
        }
        let is_shell = !matches!(self, Self::Log | Self::Drain | Self::RollBack(_));
        (is_shell && context.settings.shells == Some(false)).then_some(NO_SHELLS)
    }

    /// Whether the cluster is another after it: then it is asked about each time.
    pub fn writes(self) -> bool {
        matches!(self, Self::Debug | Self::Drain | Self::RollBack(_))
    }

    /// All that the cluster has to allow for it, each with what it is asked of: whose pods
    /// are on a node isn't known before.
    pub(crate) fn accesses(self, place: &Place) -> Vec<(Access, Place)> {
        let all: &[_] = match self {
            Self::Shell | Self::Files => &[("create", "exec")],
            Self::Attach => &[("create", "attach")],
            Self::Log => &[("get", "log")],
            Self::Debug => &[("patch", "ephemeralcontainers"), ("create", "attach")],
            Self::Drain => &[("create", "eviction")],
            Self::RollBack(_) => {
                let access = Access {
                    verb: "patch",
                    group: place.kind.group.clone(),
                    resource: place.kind.resource.clone(),
                    subresource: None,
                };
                return vec![(access, place.clone())];
            }
        };
        let any = Place::new(Kind::pods(), "Pod", None, "");
        let of = |verb, resource: &str, subresource| Access {
            verb,
            group: String::new(),
            resource: resource.into(),
            subresource,
        };
        let is_drain = self == Self::Drain;
        let node = is_drain.then(|| (of("patch", "nodes", None), place.clone()));
        let on = if is_drain { &any } else { place };
        let pods = all.iter().map(|it| (of(it.0, "pods", Some(it.1)), on.clone()));
        node.into_iter().chain(pods).collect()
    }
}

impl Entry {
    /// What `kubectl` is told. The context and the namespace are named always, also where the
    /// terminal is pinned to them.
    pub fn words(&self, container: Option<&str>) -> Vec<String> {
        let words = match self.inside {
            Inside::Shell | Inside::Files => vec!["exec", "-it"],
            Inside::Attach => vec!["attach", "-it"],
            Inside::Log => vec!["logs", "-f", TAIL],
            Inside::Debug => vec!["debug", "-it"],
            Inside::Drain => vec!["drain"],
            Inside::RollBack(_) => vec!["rollout", "undo"],
        };
        let mut words: Vec<String> = words.into_iter().map(ToOwned::to_owned).collect();
        words.push(match self.inside {
            Inside::RollBack(_) => format!("deployment/{}", self.place.name),
            _ => self.place.name.clone(),
        });
        if self.inside == Inside::Debug {
            words.extend(self.image.iter().map(|it| format!("--image={it}")));
            words.extend(container.map(|it| format!("--target={it}")));
        } else {
            words.extend(container.into_iter().flat_map(|it| ["-c".into(), it.to_owned()]));
        }
        if self.inside == Inside::Drain {
            words.push("--ignore-daemonsets".into());
        }
        if let Inside::RollBack(to) = self.inside {
            words.push(format!("--to-revision={to}"));
        }
        words.extend(["--context".into(), self.context.name.clone()]);
        words.extend(self.place.namespace.iter().flat_map(|it| ["-n".into(), it.clone()]));
        if self.inside == Inside::Shell {
            words.extend(["--", "sh", "-c", SHELL].map(ToOwned::to_owned));
        }
        words
    }
}

/// Whether a text names an image as a registry has them: `busybox:1.36`,
/// `registry.acme.example:5000/tools/net@sha256:…`. A container that can't be started can't be
/// taken out of its pod again either.
pub fn is_image(text: &str) -> bool {
    let is_word = |it: &str, also: &str| {
        !it.is_empty() && it.chars().all(|it| it.is_ascii_alphanumeric() || also.contains(it))
    };
    let (name, digest) = text.split_once('@').map_or((text, None), |it| (it.0, Some(it.1)));
    let is_digest = |it: &str| {
        let (how, sum) = it.split_once(':').unwrap_or_default();
        is_word(how, "+._-") && sum.len() >= 32 && sum.bytes().all(|it| it.is_ascii_hexdigit())
    };
    // A port is in front of a `/`, a tag behind the last one.
    let (name, tag) = match name.rsplit_once(':') {
        Some((name, tag)) if !tag.contains('/') => (name, Some(tag)),
        _ => (name, None),
    };
    let is_tag = |it: &str| it.len() <= 128 && !it.starts_with(['.', '-']) && is_word(it, "_.-");
    let mut parts: Vec<_> = name.split('/').collect();
    let is_host = parts.len() > 1
        && (parts[0].contains(['.', ':'])
            || parts[0] == "localhost"
            || parts[0].bytes().any(|it| it.is_ascii_uppercase()));
    if is_host {
        let host = parts.remove(0);
        let (host, port) =
            host.split_once(':').map_or((host, None), |(host, port)| (host, Some(port)));
        let is_end = |it: &str| !it.starts_with(['.', '-']) && !it.ends_with(['.', '-']);
        let is_port = port.is_none_or(|it| it.parse::<u16>().is_ok());
        if !is_word(host, ".-") || !is_end(host) || !is_port {
            return false;
        }
    }
    let is_part = |it: &&str| {
        let is_end = |it: Option<char>| it.is_some_and(|it| it.is_ascii_alphanumeric());
        let doubled = ["..", "___", "._", "_.", "-.", ".-", "_-", "-_"];
        is_word(it, "._-")
            && !it.bytes().any(|it| it.is_ascii_uppercase())
            && is_end(it.chars().next())
            && is_end(it.chars().last())
            && !doubled.iter().any(|two| it.contains(two))
    };
    text.len() <= 512
        && parts.iter().all(is_part)
        && tag.is_none_or(is_tag)
        && digest.is_none_or(is_digest)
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
    use serde_json::json;

    use super::*;
    use crate::ways::tests::contexts;

    fn context(name: &str) -> Context {
        let text = format!("contexts: [{{name: {name}, context: {{cluster: it, user: nobody}}}}]");
        contexts(&text).get(name).unwrap().clone()
    }

    fn entry(inside: Inside, of: &str) -> Entry {
        Entry {
            context: context(of),
            place: Place::new(Kind::pods(), "Pod", Some("shop"), "cart-0"),
            inside,
            containers: Vec::new(),
            image: (inside == Inside::Debug).then(|| "busybox:1.36".into()),
            note: None,
            uid: None,
            homes: Vec::new(),
        }
    }

    #[test]
    fn a_line_names_where_it_goes() {
        let words = entry(Inside::Shell, "fake dev").words(Some("web"));
        let wanted = ["exec", "-it", "cart-0", "-c", "web", "--context", "fake dev", "-n", "shop"];
        assert_eq!(words[..9], wanted);
        assert_eq!(words[9..], ["--", "sh", "-c", SHELL]);
        let words = entry(Inside::Attach, "dev").words(None);
        assert_eq!(words, ["attach", "-it", "cart-0", "--context", "dev", "-n", "shop"]);
        let words = entry(Inside::Log, "dev").words(Some("web")).join(" ");
        assert_eq!(words, "logs -f --tail=200 cart-0 -c web --context dev -n shop");
        let words = entry(Inside::Debug, "dev").words(Some("web")).join(" ");
        let wanted = "debug -it cart-0 --image=busybox:1.36 --target=web --context dev -n shop";
        assert_eq!(words, wanted);
        let place = Place::new(Kind::new("", "v1", "nodes", false), "Node", None, "one");
        let words = Entry { place, ..entry(Inside::Drain, "dev") }.words(None).join(" ");
        assert_eq!(words, "drain one --ignore-daemonsets --context dev");
    }

    #[test]
    fn what_puts_something_into_a_pod_needs_a_context_that_is_writable() {
        let mut context = context("dev");
        assert_eq!(Inside::Debug.refused(&context), None);
        context.settings.shells = Some(false);
        assert_eq!(Inside::Debug.refused(&context), Some(NO_SHELLS));
        assert_eq!(Inside::Log.refused(&context), None);
        assert_eq!(Inside::Drain.refused(&context), None);
        context.settings.writable = Some(false);
        assert_eq!(Inside::Debug.refused(&context), Some(READ_ONLY));
        assert_eq!(Inside::Drain.refused(&context), Some(READ_ONLY));
        context.settings.shells = None;
        assert_eq!(Inside::Shell.refused(&context), None);
    }

    #[test]
    fn an_image_is_named_as_a_registry_has_it() {
        let sum = "0123456789abcdef".repeat(4);
        for it in [
            "busybox",
            "busybox:1.36",
            "nicolaka/netshoot",
            "registry.acme.example:5000/tools/net_shoot--it:v1_2",
            "localhost/it",
            &format!("ghcr.io/acme/tools@sha256:{sum}"),
            &format!("ghcr.io/acme/tools:1@sha256:{sum}"),
        ] {
            assert!(is_image(it), "{it}");
        }
        for it in [
            "",
            " ",
            "--privileged",
            "-it",
            "busybox 1.36",
            "Busybox",
            "acme/Tools",
            "busybox:",
            "busybox:-1",
            "a//b",
            "/a",
            "a/",
            "-host.example/a",
            "host.example:port/a",
            "a@sha256:12",
            "a;b",
            "a$(b)",
            "a...b",
            "ş",
        ] {
            assert!(!is_image(it), "{it}");
        }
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
