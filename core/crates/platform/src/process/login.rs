//! What the person's own shell finds in its environment: his `PATH` above all. An app
//! that is started from the Finder or a desktop has a short one, for nothing that his
//! shell's files say has reached it.

use std::path::Path;
use std::time::Duration;

use super::{Cancel, Command, Environment, Processes, Run};

/// A file of his that waits for something is not waited for longer.
const LONGEST: Duration = Duration::from_secs(10);
/// Behind it stands the environment, before it whatever his files printed.
const MARK: &str = "__OVERTERM_SHELL_ENVIRONMENT__";

/// Starts `shell` as a terminal does, has it say its environment, and waits for that.
/// `None`: it didn't say. Nothing of it gets into his history.
///
/// Interactive too, and not only a login's: `nvm` is set up in `.zshrc`, which a login
/// shell alone doesn't read. On Windows there is nothing to ask: every program has the
/// person's `PATH`.
pub fn login_environment(
    shell: &Path,
    environment: &Environment,
    processes: &Processes,
) -> Option<Environment> {
    if cfg!(windows) {
        return Some(environment.clone());
    }
    let asked = environment.clone().with("HISTFILE", "/dev/null").with("SHELL", shell);
    let script = format!("printf '%s\\0' {MARK}; /usr/bin/env -0");
    let command = Command::new(shell, asked).args(["-lic", &script]);
    let finished = processes.run(Run::new(command).timeout(Some(LONGEST)), &Cancel::new()).ok()?;
    let mut said = finished.stopped.is_none().then(|| read(&finished.stdout))??;
    if said.get("HISTFILE").is_some_and(|it| it == "/dev/null") {
        match environment.get("HISTFILE") {
            Some(own) => said.set("HISTFILE", own),
            None => said = said.without("HISTFILE"),
        }
    }
    Some(said)
}

/// `NAME=value` each, a value with lines in it too. Without a `PATH` it isn't one.
fn read(said: &[u8]) -> Option<Environment> {
    let mut fields = said.split(|it| *it == 0);
    fields.find(|it| it.ends_with(MARK.as_bytes()))?;
    let mut environment = Environment::empty();
    for field in fields {
        let field = String::from_utf8_lossy(field);
        if let Some((name, value)) = field.split_once('=').filter(|it| !it.0.is_empty()) {
            environment.set(name, value);
        }
    }
    environment.get("PATH").is_some().then_some(environment)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::super::warden::Guard;
    use super::*;

    /// A shell whose files print a greeting and set something, asked with these.
    fn asked(files: &str, environment: Environment) -> Option<Environment> {
        let folder = tempfile::tempdir().unwrap();
        let shell = folder.path().join("made-up-sh");
        let runs = format!("#!/bin/sh\n[ \"$1\" = -lic ] || exit 9\n{files}\neval \"$2\"\n");
        std::fs::write(&shell, runs).unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
        login_environment(&shell, &environment, &Processes::new(Guard::Nobody).unwrap())
    }

    #[test]
    fn it_says_what_its_files_set() {
        let own = || Environment::empty().with("PATH", "/usr/bin:/bin");
        let files = "echo Good morning; export PATH=/opt/made-up:$PATH TWO='a\nb=c'";
        let said = asked(files, own().with("HISTFILE", "/home/me/.history")).unwrap();
        assert_eq!(said.get("PATH").unwrap(), "/opt/made-up:/usr/bin:/bin");
        assert_eq!(said.get("HISTFILE").unwrap(), "/home/me/.history");
        assert!(asked(files, own()).unwrap().get("HISTFILE").is_none());
        assert_eq!(asked("test $HISTFILE = /dev/null || exit 1", own()).map(|_| ()), Some(()));
        // One that ends before it says anything.
        assert!(asked("exit 0", own()).is_none());
    }
}
