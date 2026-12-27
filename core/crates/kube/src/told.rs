//! What `kubectl` is told, and given.
//!
//! Whoever can open a proxy's socket is the person, for the cluster. So what goes
//! through is decided here and not by whoever asks:
//!
//! - nothing but `GET`: this crate has nothing else to send, and what isn't let
//!   through can't be sent by another program either;
//! - never into what runs there: `exec`, `attach`, `portforward`, and what the
//!   cluster's own proxies lead to, KubeVirt's too, by a `GET` either;
//! - only when it is asked as `localhost`, so by no page in a browser.
//!
//! A cluster's Prometheus is behind a Service, which the first of these keeps out of. It
//! has a proxy of its own, that lets through the two paths of that one Service that a query
//! is asked at, and nothing else of the cluster.
//!
//! `kubectl` looks for each pattern anywhere in the path, once it was decoded, so
//! each begins with `^`. A path with `//` or `/./` in it is sent back, not on.

use std::ffi::OsString;
use std::path::Path;

use overterm_kube_prometheus::service::Service;
use overterm_platform::process::Environment;

use crate::Context;

/// What goes into what runs there. `kubectl`'s own list is replaced by this one, so it is
/// in it.
const REFUSED_PATHS: &str = r"^/api/.*/pods/.*/(exec|attach|portforward|proxy),^/api/.*/nodes/.*/proxy,^/apis/subresources\.kubevirt\.io/";
/// And what goes through a Service.
const SERVICES: &str = "^/api/.*/services/.*/proxy";

/// Every method but `GET`, without a way to say "but". A method is any word, and
/// it is taken as it was sent, `Delete` or `PROPFIND`: naming those that change
/// something would leave some out.
const REFUSED_METHODS: &str = "^(?:[^G]|G$|G[^E]|GE$|GE[^T]|GET.)";

/// Who a proxy is asked as.
pub(crate) const HOST: &str = "localhost";

/// Always said: which context is current is for a person's terminal.
pub(crate) fn context(context: &Context) -> OsString {
    format!("--context={}", context.name).into()
}

/// For a proxy that takes requests at `socket`: of a cluster, or of its `prometheus` and
/// nothing else.
pub(crate) fn proxy(socket: &Path, prometheus: Option<&Service>) -> Vec<OsString> {
    let mut on = OsString::from("--unix-socket=");
    on.push(socket);
    let (accepted, refused) = match prometheus {
        // `kubectl`'s own, all of them.
        None => ("^.*".to_owned(), format!("{REFUSED_PATHS},{SERVICES}")),
        Some(service) => (service.accepts(), REFUSED_PATHS.to_owned()),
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
        format!("--reject-methods={REFUSED_METHODS}").into(),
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

/// Whether this line of a proxy's output says that it can be asked.
pub(crate) fn is_ready(line: &str) -> bool {
    line.starts_with("Starting to serve on ")
}

#[cfg(test)]
mod tests {
    use super::*;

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
