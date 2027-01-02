//! Whether the providers of a root may be started for an agent. They run outside whatever
//! keeps the agent in, and an agent may have put any program where `init` puts them. It
//! starts only with a lock file that names its hash, so that file has to be the one that
//! was committed, and a person hears of it where it isn't the base branch's
//! ([`base`](crate::base)).

use std::io::Read as _;

use overterm_bridge::Call;
use overterm_terraform::disk::{Checkout, Root};

use crate::Agents;
use crate::base::plain;
use crate::places::{At, Here};

const LOCK: &str = ".terraform.lock.hcl";

impl At {
    /// Its lock file, from the checkout's top.
    pub(crate) fn lock(&self) -> String {
        if self.path.is_empty() { LOCK.to_owned() } else { format!("{}/{LOCK}", self.path) }
    }
}

impl Here {
    pub(crate) fn text(&self, path: &str) -> Option<String> {
        text(&self.checkout, path)
    }
}

/// A file of the checkout as text, with git's ends of lines.
pub(crate) fn text(checkout: &Checkout, path: &str) -> Option<String> {
    const LARGEST: u64 = 1 << 20;
    let mut bytes = Vec::new();
    checkout.open_file(path).ok()?.take(LARGEST).read_to_end(&mut bytes).ok()?;
    Some(plain(String::from_utf8_lossy(&bytes).into_owned()))
}

impl Agents {
    /// Why they may not, whatever a person says. `None`: a lock file is there, it is the
    /// committed one, and `init` has put there what it names.
    pub(crate) fn withheld(&self, call: &Call, here: &Here, at: &At) -> Option<String> {
        if at.root.locked.is_none() {
            return Some(format!("it has no {LOCK}"));
        }
        // By its bytes: git can be told to say nothing of a file that has changed.
        let asked = format!("HEAD:./{}", at.lock());
        let committed = self.git(call, &here.checkout, &["cat-file", "blob", &asked]);
        if committed.is_none() || committed.map(plain) != here.text(&at.lock()) {
            return Some(format!("its {LOCK} isn't committed, or has changed since HEAD"));
        }
        missing(&at.root)
    }
}

/// What `init` hasn't put there.
fn missing(root: &Root) -> Option<String> {
    if !root.unlocked.is_empty() {
        return Some(format!("{} isn't in its lock file", root.unlocked.join(", ")));
    }
    let is_there = |name: &str| root.installed.iter().any(|module| module.key == name);
    let module = root.config.modules.iter().find(|module| !is_there(&module.name))?;
    Some(format!("the module {} isn't installed", module.name))
}

/// Nothing but what terraform has built in: there is no provider to start.
pub(crate) fn has_none(root: &Root) -> bool {
    let is_builtin =
        |kind: &String| matches!(&**kind, "terraform_data" | "data.terraform_remote_state");
    let config = &root.config;
    config.types.iter().all(is_builtin)
        && config.providers.is_empty()
        && config.required_providers.values().all(|provider| provider.is_builtin())
        && config.modules.is_empty()
        && config.unread.is_empty()
        && config.half_read.is_empty()
}
