//! What `kubectl` is told, and given.
//!
//! Whoever can open a proxy's socket is the person, for the cluster. So what goes
//! through is decided here and not by whoever asks:
//!
//! - nothing but `GET`: what isn't let through can't be sent by another program either;
//! - never into what runs there: `exec`, `attach`, `portforward`, and what the
//!   cluster's own proxies lead to, KubeVirt's too, by a `GET` either;
//! - only when it is asked as `localhost`, so by no page in a browser.
//!
//! A cluster's Prometheus is behind a Service, which the first of these keeps out of. It
//! has a proxy of its own, that lets through the two paths of that one Service that a query
//! is asked at, and nothing else of the cluster.
//!
//! A change that a person said yes to, and the review before it, go by a proxy of their own
//! ([`Only`]): one method, one path to the letter, for as long as that one request takes. A yes
//! to several has the path of each of them, and no other. What no proxy lets through, that one
//! doesn't either.
//!
//! `kubectl` looks for each pattern anywhere in the path, once it was decoded, so
//! each begins with `^`. A path with `//` or `/./` in it is sent back, not on.

use std::ffi::OsString;
use std::path::Path;

use overterm_kube_prometheus::service::Service;
use overterm_net::Method;
use overterm_platform::process::Environment;

use crate::Context;
use crate::change::Request;
use crate::forward::Line;

/// What goes into what runs there. `kubectl`'s own list is replaced by this one, so it is
/// in it.
const REFUSED_PATHS: &str = r"^/api/.*/pods/.*/(exec|attach|portforward|proxy),^/api/.*/nodes/.*/proxy,^/apis/subresources\.kubevirt\.io/";
/// And what goes through a Service.
const SERVICES: &str = "^/api/.*/services/.*/proxy";

/// Every method but `GET`, without a way to say "but". A method is any word, and
/// it is taken as it was sent, `Delete` or `PROPFIND`: naming those that change
/// something would leave some out.
///
/// `GET`'s own is `^(?:[^G]|G$|G[^E]|GE$|GE[^T]|GET.)`.
fn all_methods_but(method: &Method) -> String {
    let (method, mut before) = (method.as_str(), String::new());
    let mut parts = Vec::new();
    for letter in method.chars() {
        if !before.is_empty() {
            parts.push(format!("{before}$"));
        }
        parts.push(format!("{before}[^{letter}]"));
        before.push(letter);
    }
    format!("^(?:{}|{method}.)", parts.join("|"))
}

/// What a proxy lets through.
#[derive(Clone, Copy, Debug)]
pub enum Lets<'a> {
    /// All that is read of a cluster.
    Cluster,
    /// The queries of a Prometheus in it.
    Prometheus(&'a Service),
    /// What one yes was for, or its review.
    Only(&'a Only),
}

/// One method at one path, or at those of several objects. Nobody but this crate makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Only {
    method: Method,
    /// As `kubectl` has them: decoded.
    paths: Vec<String>,
}

impl Only {
    /// All that `first` and `others` ask for, which is by one method.
    pub(crate) fn of(first: &Request, others: &[Request]) -> Self {
        let all = std::iter::once(first).chain(others);
        let paths = all.filter(|it| it.method == first.method).map(|it| decoded(&it.path));
        Self { method: first.method.clone(), paths: paths.collect() }
    }

    /// `PATCH /apis/apps/v1/namespaces/shop/deployments/cart`.
    pub fn said(&self) -> String {
        format!("{} {}", self.method, self.paths.join(" "))
    }

    /// `kubectl` takes a list of patterns with commas between them. A name may have one in it,
    /// so all but the plainest signs are said by their numbers.
    fn accepts(&self) -> String {
        let pattern = |path: &String| {
            let mut pattern = String::from("^");
            for sign in path.chars() {
                match sign {
                    'a'..='z' | 'A'..='Z' | '0'..='9' | '/' | '-' => pattern.push(sign),
                    _ => pattern += &format!("\\x{{{:x}}}", u32::from(sign)),
                }
            }
            pattern + "$"
        };
        self.paths.iter().map(pattern).collect::<Vec<_>>().join(",")
    }
}

/// A path that this crate has [escaped](overterm_kube_rows::kind::escaped).
fn decoded(path: &str) -> String {
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let hex = after.get(..2).filter(|_| *first == b'%');
        let read = hex.and_then(|it| u8::from_str_radix(std::str::from_utf8(it).ok()?, 16).ok());
        bytes.push(read.unwrap_or(*first));
        rest = if read.is_some() { &after[2..] } else { after };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Who a proxy is asked as.
pub(crate) const HOST: &str = "localhost";

/// Always said: which context is current is for a person's terminal.
pub(crate) fn context(context: &Context) -> OsString {
    format!("--context={}", context.name).into()
}

/// For a proxy that takes requests at `socket`.
pub(crate) fn proxy(socket: &Path, lets: Lets) -> Vec<OsString> {
    let mut on = OsString::from("--unix-socket=");
    on.push(socket);
    let of_the_cluster = || format!("{REFUSED_PATHS},{SERVICES}");
    let (method, accepted, refused) = match lets {
        // `kubectl`'s own, all of them.
        Lets::Cluster => (&Method::GET, "^.*".to_owned(), of_the_cluster()),
        Lets::Prometheus(service) => (&Method::GET, service.accepts(), REFUSED_PATHS.to_owned()),
        Lets::Only(only) => (&only.method, only.accepts(), of_the_cluster()),
    };
    vec![
        "proxy".into(),
        on,
        // `kubectl` takes what isn't said from a file of the person's own
        // (`~/.kube/kuberc`), and this one would undo all the others.
        "--disable-filter=false".into(),
        format!("--accept-hosts=^{HOST}$").into(),
        format!("--accept-paths={accepted}").into(),
        format!("--reject-paths={refused}").into(),
        format!("--reject-methods={}", all_methods_but(method)).into(),
    ]
}

/// `base` is what programs are started with. `kubectl` reads the files that
/// `context` was found in, and no other.
pub(crate) fn environment(base: Environment, context: &Context) -> Option<Environment> {
    let files = std::env::join_paths(context.files()).ok().filter(|files| !files.is_empty())?;
    // Off in both ways there were to say so.
    Some(base.with("KUBECONFIG", files).with("KUBERC", "off").with("KUBECTL_KUBERC", "false"))
}

/// Whether a proxy has `printed` by now why it answered a request with `body`: it says
/// there what failed, and what the program that signs in said of it stands before that.
pub(crate) fn has_said(printed: &str, body: &[u8]) -> bool {
    // All of it: whoever answers behind a Service knows how `kubectl` begins.
    let body = bare(&String::from_utf8_lossy(body));
    !body.is_empty() && bare(printed).contains(&body)
}

/// A text without what one of two writes and the other doesn't: what `kubectl` prints
/// may be in quotes, with those in it and the ends of its lines escaped.
fn bare(text: &str) -> String {
    let mut chars = text.chars().peekable();
    let mut bare = String::new();
    while let Some(char) = chars.next() {
        if char == '\\' {
            chars.next_if(|next| matches!(next, 'n' | 'r' | 't'));
        } else if char != '"' && !char.is_whitespace() {
            bare.push(char);
        }
    }
    bare
}

/// For a forward: one pod, and this computer alone may connect.
pub(crate) fn forward(line: &Line) -> Vec<OsString> {
    let Line { namespace, to, local } = line;
    vec![
        "port-forward".into(),
        format!("--namespace={namespace}").into(),
        "--address=127.0.0.1".into(),
        format!("pod/{}", to.pod).into(),
        format!("{local}:{}", to.port).into(),
    ]
}

/// Whether this line of a forward's output says that one can connect.
pub(crate) fn is_forwarding(line: &str) -> bool {
    line.starts_with("Forwarding from ")
}

/// Whether this line of a proxy's output says that it can be asked.
pub(crate) fn is_ready(line: &str) -> bool {
    line.starts_with("Starting to serve on ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_request_is_said_to_the_letter() {
        assert_eq!(all_methods_but(&Method::GET), "^(?:[^G]|G$|G[^E]|GE$|GE[^T]|GET.)");
        assert_eq!(
            all_methods_but(&Method::POST),
            "^(?:[^P]|P$|P[^O]|PO$|PO[^S]|POS$|POS[^T]|POST.)",
        );
        let of = |paths: &[&str]| Only {
            method: Method::PATCH,
            paths: paths.iter().map(|it| decoded(it)).collect(),
        };
        let only = |path: &str| of(&[path]).accepts();
        assert_eq!(of(&["/api/v1/a", "/api/v1/b"]).accepts(), "^/api/v1/a$,^/api/v1/b$");
        assert_eq!(
            only("/apis/apps/v1/namespaces/shop/deployments/cart/scale"),
            "^/apis/apps/v1/namespaces/shop/deployments/cart/scale$",
        );
        assert_eq!(
            only("/apis/rbac.acme/v1/clusterroles/a%2Cb%3A%C3%A7.%25"),
            "^/apis/rbac\\x{2e}acme/v1/clusterroles/a\\x{2c}b\\x{3a}\\x{e7}\\x{2e}\\x{25}$",
        );
        let service = Service::new("monitoring", "prometheus", "9090").unwrap();
        for reads in [Lets::Cluster, Lets::Prometheus(&service)] {
            let told = proxy(Path::new("/tmp/a"), reads);
            let methods = "--reject-methods=^(?:[^G]|G$|G[^E]|GE$|GE[^T]|GET.)";
            assert_eq!(told.last().unwrap(), methods);
        }
    }

    #[test]
    fn a_proxy_prints_what_it_answers() {
        let body = b"Get \"https://shop:6443/version\": getting credentials: exec: executable aws \
                     failed with exit code 255\n";
        let line = "E1227 12:00:00.000001 1 proxy_server.go:147] Error while proxying request: ";
        let said = String::from_utf8_lossy(body);
        assert!(has_said(&format!("the token has expired\n{line}{said}"), body));
        let escaped = said.trim().replace('"', "\\\"");
        assert!(has_said(&format!("{line}err=\"{escaped}\"\n"), body));
        for printed in ["", "the token has expired\n", line, "exec: executable aws failed"] {
            assert!(!has_said(printed, body), "{printed}");
        }
        let long = "exec: executable aws not found\n\nIt looks like you are \"trying\"\tto";
        for printed in [long.to_owned(), format!("{line}err={long:?}\n")] {
            assert!(has_said(&printed, long.as_bytes()), "{printed}");
        }
        // A part of what was printed, and then what wasn't.
        let printed = format!("Starting to serve on /tmp/a\n{line}\"{said}\"");
        for of_its_own in ["", " \n", "\"\"", "S\nexec: executable aws failed", "aws failed\" S"] {
            assert!(!has_said(&printed, of_its_own.as_bytes()), "{of_its_own:?}");
        }
    }
}
