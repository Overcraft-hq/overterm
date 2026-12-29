//! Where a `kubectl` that somebody typed goes, as far as its own words and the person's files
//! say it. A line is read as a shell takes it apart, and never run.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use overterm_command_line::{Command, commands, commands_in_script};
use overterm_platform::Platform;
use overterm_platform::process::Environment;

use crate::files::{Kubeconfigs, full};

/// Those that go by the kubeconfig as `kubectl` does, and nothing else.
pub const TOOLS: [&str; 4] = ["kubectl", "helm", "k9s", "stern"];

/// One of them, as a line has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    pub tool: String,
    pub goes: Goes,
}

/// By what it goes where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goes {
    /// The context that its words name.
    To(String),
    /// The current one of the files that its words name: a `KUBECONFIG`.
    By(OsString),
    /// The current one of the files that a plain `kubectl` reads. The shell may have others,
    /// which nobody but it knows.
    Plain,
    /// Its words leave it to the shell (`$CTX`), or to a folder nobody knows.
    Unknown,
}

impl Typed {
    /// All in a line typed at a prompt in `folder`.
    pub fn of_line(line: &str, folder: Option<&Path>, home: &Path) -> Vec<Self> {
        commands(line).iter().filter_map(|it| Self::of(it, folder, home)).collect()
    }

    /// The same of a program that runs, by its words.
    pub fn of_program(words: &str, home: &Path) -> Option<Self> {
        commands_in_script(words).iter().find_map(|it| Self::of(it, None, home))
    }

    fn of(command: &Command, folder: Option<&Path>, home: &Path) -> Option<Self> {
        let tool = TOOLS.into_iter().find(|it| *it == command.tool)?;
        let context = if tool == "helm" { "--kube-context" } else { "--context" };
        let assigned = |name| command.assigned(name).filter(|it| !it.is_empty());
        let mut to = assigned("HELM_KUBECONTEXT").filter(|_| tool == "helm");
        let mut by = assigned("KUBECONFIG").map(|it| (it, true));
        let mut words = command.arguments.iter();
        // What comes after `--` is another program's, in a pod.
        while let Some(word) = words.next().filter(|it| *it != "--") {
            let mut value = |flag: &str| match word.strip_prefix(flag)? {
                "" => words.next().map(String::as_str),
                rest => rest.strip_prefix('='),
            };
            if let Some(it) = value(context) {
                to = Some(it).filter(|it| !it.is_empty());
            } else if let Some(it) = value("--kubeconfig").filter(|it| !it.is_empty()) {
                by = Some((it, false));
            }
        }
        let is_known = |it: &&str| !it.contains(['$', '`']);
        let goes = match (to, by) {
            (Some(name), _) => {
                Some(name).filter(is_known).map_or(Goes::Unknown, |it| Goes::To(it.into()))
            }
            (None, Some((files, is_list))) => {
                files_of(files, is_list, folder, home).map_or(Goes::Unknown, Goes::By)
            }
            (None, None) => Goes::Plain,
        };
        Some(Self { tool: tool.into(), goes })
    }
}

/// The files as a `KUBECONFIG` has them, each by its whole path. A flag names one, whatever
/// is in its name.
fn files_of(files: &str, is_list: bool, folder: Option<&Path>, home: &Path) -> Option<OsString> {
    let one = |path: PathBuf| {
        let whole = full(&path, home).or_else(|| {
            let is_left = path.to_string_lossy().contains(['$', '`', '~']);
            full(&folder.filter(|_| !is_left)?.join(&path), home)
        });
        whole.filter(|it| !it.to_string_lossy().contains(['$', '`']))
    };
    let named = if is_list { std::env::split_paths(files).collect() } else { vec![files.into()] };
    let named = named.into_iter().filter(|it: &PathBuf| !it.as_os_str().is_empty());
    let whole = named.map(one).collect::<Option<Vec<_>>>().filter(|it| !it.is_empty())?;
    std::env::join_paths(whole).ok()
}

/// The files of one such list, read for the context that is their current one.
pub struct Current(Kubeconfigs);

impl Current {
    /// `named`: a `KUBECONFIG`; without it the files that a plain `kubectl` reads, by what a
    /// login shell of the person's has.
    pub fn new(platform: &Platform, environment: &Environment, named: Option<&OsString>) -> Self {
        let mut environment = environment.clone();
        if let Some(named) = named {
            environment.set("KUBECONFIG", named);
        }
        Self(Kubeconfigs::of(platform, &environment, &[]))
    }

    /// Its name, and when to look again if somebody is writing a file. Only what changed is
    /// read, and only what this run may read.
    ///
    /// Blocks.
    pub fn read(&mut self) -> (Option<String>, Option<Duration>) {
        let read = self.0.read(&Default::default(), SystemTime::now());
        (read.contexts.current().map(|it| it.name.clone()), read.again)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goes(line: &str) -> Vec<Goes> {
        let home = std::env::temp_dir();
        Typed::of_line(line, Some(&home.join("work")), &home)
            .into_iter()
            .map(|it| it.goes)
            .collect()
    }

    fn to(name: &str) -> Vec<Goes> {
        vec![Goes::To(name.into())]
    }

    fn by(files: &[&str]) -> Vec<Goes> {
        let home = std::env::temp_dir();
        let files = files.iter().map(|it| home.join(it).components().collect::<PathBuf>());
        vec![Goes::By(std::env::join_paths(files).unwrap())]
    }

    #[test]
    fn a_line_says_where_it_goes() {
        assert_eq!(goes("kubectl get pods"), [Goes::Plain]);
        assert_eq!(goes("kubectl --context live get pods"), to("live"));
        assert_eq!(goes("sudo -E /usr/bin/kubectl get pods --context=live | less"), to("live"));
        // The last one counts, as it does to kubectl.
        assert_eq!(goes("kubectl --context dev get po --context live"), to("live"));
        assert_eq!(goes("cd charts && helm upgrade shop . --kube-context live"), to("live"));
        assert_eq!(goes("HELM_KUBECONTEXT=live helm ls"), to("live"));
        // Helm has none of kubectl's name, and the other way round.
        assert_eq!(goes("helm ls --context live"), [Goes::Plain]);
        assert_eq!(goes("k9s --context live"), to("live"));
        assert_eq!(goes("kubectl get po; stern cart --context live").len(), 2);
        assert_eq!(goes("echo kubectl --context live"), []);
        assert_eq!(goes("kubectx live"), []);
    }

    #[test]
    fn what_is_after_the_dashes_is_the_pods() {
        assert_eq!(goes("kubectl exec cart -- kubectl --context live get po"), [Goes::Plain]);
    }

    #[test]
    fn what_the_shell_fills_in_isnt_known() {
        for line in [
            "kubectl --context $CTX get po",
            "kubectl --context \"`pick`\" get po",
            "kubectl --kubeconfig $DIR/live get po",
            "KUBECONFIG=~jane/live kubectl get po",
        ] {
            assert_eq!(goes(line), [Goes::Unknown], "{line}");
        }
    }

    #[test]
    fn a_file_is_found_from_where_the_line_was_typed() {
        assert_eq!(goes("kubectl --kubeconfig live.yaml get po"), by(&["work/live.yaml"]));
        assert_eq!(goes("KUBECONFIG=~/live kubectl get po"), by(&["live"]));
        assert_eq!(goes("KUBECONFIG=~/live kubectl --kubeconfig ~/dev get po"), by(&["dev"]));
        let list = std::env::join_paths(["~/a", "b"]).unwrap().into_string().unwrap();
        assert_eq!(goes(&format!("KUBECONFIG='{list}' kubectl get po")), by(&["a", "work/b"]));
        // Of a program that runs nobody knows the folder.
        let of = |words: &str| Typed::of_program(words, &std::env::temp_dir()).unwrap().goes;
        assert_eq!(of("kubectl --kubeconfig live.yaml get po"), Goes::Unknown);
        assert_eq!(of("/usr/bin/kubectl get po --context live"), Goes::To("live".into()));
    }
}
