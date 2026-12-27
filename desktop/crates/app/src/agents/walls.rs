//! What an isolated agent is held behind: read from the disk for each start, since another
//! worktree or another key may be there since the last.

use std::path::{Path, PathBuf};

use overterm_activity::agent::Agent;
use overterm_agents::isolation::{self, Lack, Repository, System, Walls};
use overterm_platform::process::{Environment, find_program};

pub(super) const SYSTEM: System = if cfg!(target_os = "macos") {
    System::Mac
} else if cfg!(windows) {
    System::Windows
} else {
    System::Linux
};

/// The checkout can't be told from the repository's others, so nobody could say what the
/// agent is kept from.
const UNREADABLE: Lack = Lack {
    why: "what this checkout's .git says can't be read",
    help: "`git worktree repair` may mend it.",
};

/// The paths, for [`Walls`] to borrow.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Read {
    shared: Option<String>,
    own: Option<String>,
    credentials: Vec<String>,
    others: Vec<String>,
}

impl Read {
    /// `top` is the checkout, `home` the person's own folder.
    pub(super) fn of(top: &Path, home: &Path) -> Result<Self, Lack> {
        let credentials = isolation::credentials(SYSTEM, &home.to_string_lossy());
        let mut credentials: Vec<String> = credentials.iter().flat_map(|it| both(it)).collect();
        credentials.dedup();
        let git = top.join(".git");
        if git.symlink_metadata().is_err() {
            return Ok(Self { credentials, ..Self::default() });
        }
        let (shared, own) = folders(&git).ok_or(UNREADABLE)?;
        let others = others(&shared, own.as_deref()).ok_or(UNREADABLE)?;
        let text = |it: PathBuf| it.into_os_string().into_string().map_err(|_| UNREADABLE);
        Ok(Self {
            shared: Some(text(shared)?),
            own: own.map(text).transpose()?,
            credentials,
            others: others.into_iter().map(text).collect::<Result<_, _>>()?,
        })
    }

    pub(super) fn walls(&self, has_ports: bool) -> Walls<'_> {
        let own = self.own.as_deref();
        Walls {
            repository: self.shared.as_deref().map(|shared| Repository { shared, own }),
            credentials: &self.credentials,
            others: &self.others,
            has_ports,
        }
    }
}

/// A path that is there, and where it leads: a sandbox may go by either.
fn both(path: &str) -> Vec<String> {
    let Ok(real) = Path::new(path).canonicalize() else { return Vec::new() };
    let real = real.to_string_lossy().into_owned();
    if real == path { vec![real] } else { vec![path.to_owned(), real] }
}

/// The git folder that all worktrees share, and this one's own if it is a linked one.
fn folders(git: &Path) -> Option<(PathBuf, Option<PathBuf>)> {
    if git.is_dir() {
        return Some((git.canonicalize().ok()?, None));
    }
    let said = std::fs::read_to_string(git).ok()?;
    let own = git.parent()?.join(said.strip_prefix("gitdir:")?.trim()).canonicalize().ok()?;
    match std::fs::read_to_string(own.join("commondir")) {
        Ok(shared) => Some((own.join(shared.trim()).canonicalize().ok()?, Some(own))),
        // A submodule has its git folder elsewhere, and shares it with nobody.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some((own, None)),
        Err(_) => None,
    }
}

/// The linked worktrees that are there, without the one whose own folder is `own`.
fn others(shared: &Path, own: Option<&Path>) -> Option<Vec<PathBuf>> {
    let all = match std::fs::read_dir(shared.join("worktrees")) {
        Ok(all) => all,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let mut others = Vec::new();
    for entry in all {
        let entry = entry.ok()?.path();
        if !entry.is_dir() || own.is_some_and(|own| own == entry) {
            continue;
        }
        let said = std::fs::read_to_string(entry.join("gitdir")).ok()?;
        // Git names its `.git`, by a path from here where it was told to.
        let top = entry.join(said.trim()).parent()?.to_owned();
        // One that is gone holds nothing.
        others.extend(top.canonicalize().ok());
    }
    others.sort();
    Some(others)
}

/// What this computer hasn't got for the agent's sandbox.
pub(super) fn lacks(agent: Agent, environment: &Environment) -> Option<Lack> {
    if SYSTEM != System::Linux {
        return None;
    }
    let has = |name| find_program(name, environment).is_some();
    let has_bubblewrap = has("bwrap");
    let says = |name: &str| {
        let said = std::fs::read_to_string(Path::new("/proc/sys").join(name)).ok()?;
        said.trim().parse::<u64>().ok()
    };
    let is_closed = says("kernel/unprivileged_userns_clone") == Some(0)
        || says("user/max_user_namespaces") == Some(0);
    // Ubuntu closes it to every program that has no profile.
    let needs_profile = says("kernel/apparmor_restrict_unprivileged_userns") == Some(1);
    let has_profile = has_bubblewrap && Path::new("/etc/apparmor.d/bwrap-userns-restrict").exists();
    let may_make = !is_closed && (!needs_profile || has_profile);
    isolation::linux_lacks(agent, has_bubblewrap, has("socat"), may_make)
}

// Its paths are a Unix system's.
#[cfg(all(test, unix))]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn what_a_checkout_shares_and_what_isnt_its_own() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let home = root.join("home");
        fs::create_dir_all(home.join(".ssh")).unwrap();
        let shared = root.join("shop/.git");
        for name in ["web", "api", "gone"] {
            let (own, top) = (shared.join("worktrees").join(name), root.join(name));
            fs::create_dir_all(&own).unwrap();
            fs::write(own.join("commondir"), "../..\n").unwrap();
            fs::write(own.join("gitdir"), format!("{}\n", top.join(".git").display())).unwrap();
            if name != "gone" {
                fs::create_dir_all(&top).unwrap();
                fs::write(top.join(".git"), format!("gitdir: {}\n", own.display())).unwrap();
            }
        }
        let text = |it: PathBuf| it.to_str().unwrap().to_owned();
        let credentials = vec![text(home.join(".ssh"))];
        let main = Read::of(&root.join("shop"), &home).unwrap();
        let others = vec![text(root.join("api")), text(root.join("web"))];
        let shares = Some(text(shared.clone()));
        let of = |own, others| Read {
            shared: shares.clone(),
            own,
            credentials: credentials.clone(),
            others,
        };
        assert_eq!(main, of(None, others));
        let web = Read::of(&root.join("web"), &home).unwrap();
        let own = Some(text(shared.join("worktrees/web")));
        assert_eq!(web, of(own, vec![text(root.join("api"))]));

        // In no repository.
        fs::create_dir(root.join("plain")).unwrap();
        let plain = Read::of(&root.join("plain"), &home).unwrap();
        assert_eq!(plain, Read { credentials: credentials.clone(), ..Read::default() });
        // One that can't be read isn't one without others.
        fs::write(root.join("plain/.git"), "nonsense").unwrap();
        assert_eq!(Read::of(&root.join("plain"), &home), Err(UNREADABLE));
        fs::remove_file(shared.join("worktrees/api/gitdir")).unwrap();
        assert_eq!(Read::of(&root.join("web"), &home), Err(UNREADABLE));
    }
}
