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
//! `kubectl` looks for each pattern anywhere in the path, once it was decoded, so
//! each begins with `^`. A path with `//` or `/./` in it is sent back, not on.

use std::ffi::OsString;
use std::path::Path;

use overterm_platform::process::Environment;

use crate::Context;

/// `kubectl`'s own list is replaced by this one, so it is in it.
const REFUSED_PATHS: &str = r"^/api/.*/pods/.*/(exec|attach|portforward|proxy),^/api/.*/services/.*/proxy,^/api/.*/nodes/.*/proxy,^/apis/subresources\.kubevirt\.io/";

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

/// For a proxy that takes requests at `socket`.
pub(crate) fn proxy(socket: &Path) -> Vec<OsString> {
    let mut on = OsString::from("--unix-socket=");
    on.push(socket);
    vec![
        "proxy".into(),
        on,
        // `kubectl` takes what isn't said from a file of the person's own
        // (`~/.kube/kuberc`), and this one would undo all the others.
        "--disable-filter=false".into(),
        format!("--accept-hosts=^{HOST}$").into(),
        format!("--reject-paths={REFUSED_PATHS}").into(),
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

/// Whether this line of a proxy's output says that it can be asked.
pub(crate) fn is_ready(line: &str) -> bool {
    line.starts_with("Starting to serve on ")
}
