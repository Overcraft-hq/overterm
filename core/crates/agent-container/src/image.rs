//! The image: what it is built from, and the command that builds it. The person's own
//! `docker` builds it, in a terminal where he sees it work, since it downloads a Linux,
//! its packages and both agents.

use std::io;
use std::path::PathBuf;

use overterm_command_line::typed::Shell;
use overterm_platform::kept;

use crate::{IMAGE, Store};

const DOCKERFILE: &str = include_str!("../../../../Resources/agent-container/Dockerfile");
const EGRESS: &str = include_str!("../../../../Resources/agent-container/egress.py");
const GITCONFIG: &str = include_str!("../../../../Resources/agent-container/gitconfig");
/// The repository's git folder is read-only there but for what a commit writes, and git
/// would say after each that it can't tidy it. It is tidied here.
const NO_TIDYING: &str = "[gc]\n\tauto = 0\n[maintenance]\n\tauto = false\n";

/// What builds it in a `shell` here, once its files are [written](write).
pub fn builds(store: &Store, engine: &str, shell: Shell) -> Option<String> {
    let folder = folder(store);
    let words = ["build", "-t", IMAGE, &folder.to_string_lossy()].map(str::to_owned);
    shell.line(&[("DOCKER_HOST", engine)], "docker", &words)
}

fn folder(store: &Store) -> PathBuf {
    store.folder().join("image")
}

/// The files that it is built from.
pub fn write(store: &Store) -> io::Result<()> {
    let folder = folder(store);
    let gitconfig = format!("{GITCONFIG}{NO_TIDYING}");
    for (name, text) in
        [("Dockerfile", DOCKERFILE), ("egress.py", EGRESS), ("gitconfig", &gitconfig)]
    {
        // Checked out on Windows they may have its line ends, which Linux wouldn't read.
        kept::write(&folder.join(name), text.replace("\r\n", "\n").as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_is_built_from() {
        assert!(
            DOCKERFILE.contains("USER agent") && !DOCKERFILE.contains("apt-get install -y sudo")
        );
        // By digest, and by sums: nothing of it is another thing tomorrow.
        assert!(DOCKERFILE.contains("debian:trixie-slim@sha256:"));
        assert!(DOCKERFILE.contains("sha256sum -c"));
        for line in ["directory = *", "checkStat = minimal", "trustctime = false"] {
            assert!(GITCONFIG.contains(line), "{line}");
        }
        assert!(GITCONFIG.ends_with('\n'));
    }

    #[test]
    fn the_person_builds_it_on_the_engine_that_will_have_it() {
        let support = tempfile::tempdir().unwrap();
        let store = Store::new(support.path());
        write(&store).unwrap();
        let line = builds(&store, "unix:///d.sock", Shell::Posix).unwrap();
        let begins = "DOCKER_HOST=unix:///d.sock docker build -t overterm-preview/agent:3 ";
        assert!(line.starts_with(begins), "{line}");
        for name in ["Dockerfile", "egress.py", "gitconfig"] {
            let text = std::fs::read_to_string(store.folder().join("image").join(name)).unwrap();
            assert!(!text.is_empty() && !text.contains('\r'), "{name}");
        }
    }
}
