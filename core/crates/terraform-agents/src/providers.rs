//! Whether the providers of a root may be started for an agent. They run outside whatever
//! keeps the agent in, and an agent may have put any program where `init` puts them. It
//! starts only with a lock file that names its hash, so that file has to be the one that
//! was committed.

use overterm_bridge::Call;
use overterm_terraform::disk::Root;

use crate::Agents;
use crate::places::{At, Here};

const LOCK: &str = ".terraform.lock.hcl";

impl Agents {
    /// Why they may not. `None`: they may.
    pub(crate) fn withheld(&self, call: &Call, here: &Here, at: &At) -> Option<String> {
        if at.root.locked.is_none() {
            return Some(format!("it has no {LOCK}"));
        }
        let path = if at.path.is_empty() { LOCK.to_owned() } else { format!("{}/{LOCK}", at.path) };
        // By its bytes: git can be told to say nothing of a file that has changed.
        let committed =
            self.git(call, &here.checkout, &["cat-file", "blob", &format!("HEAD:./{path}")]);
        let there = here.checkout.open_file(&path).ok().and_then(|file| {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut std::io::Read::take(file, 1 << 20), &mut bytes).ok()?;
            Some(String::from_utf8_lossy(&bytes).into_owned())
        });
        // Where git writes a file with Windows' ends of lines it is the same one.
        let plain = |text: String| text.replace("\r\n", "\n");
        if committed.is_none() || committed.map(plain) != there.map(plain) {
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
