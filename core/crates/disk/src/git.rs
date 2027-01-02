//! What Git says of a checkout's folders.
//!
//! A failure is no answer: a folder of which Git couldn't say whether it
//! tracks something is never one that it tracks nothing in.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use overterm_platform::process::{
    Cancel, Command, Environment, Finished, Keep, Processes, Run, find_program,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::system::{Computer, Files as _};

/// Folders are named from the checkout on, with `/`.
pub trait Git: Send + Sync {
    /// Those in which the last commit has something.
    fn folders(&self, checkout: &Path) -> Option<HashSet<String>>;

    /// Of `folders`, those in which it tracks something.
    fn tracks_in(&self, checkout: &Path, folders: &[String]) -> Option<HashSet<String>>;

    /// Of `folders`, those it ignores.
    fn ignores(&self, checkout: &Path, folders: &[String]) -> Option<HashSet<String>>;
}

/// The person's `git`, run in the checkout. Each question takes the thread
/// until it is answered.
#[derive(Debug, Clone)]
pub struct Program {
    processes: Processes,
    path: PathBuf,
    environment: Environment,
}

const TIMEOUT: Duration = Duration::from_secs(20);
/// The folders of a repository of a million files are a few megabytes.
const FOLDERS: usize = 16 << 20;
const TRACKED: usize = 4 << 20;
/// Windows takes 32,767 characters of a command line.
const ARGUMENTS: usize = 24 << 10;

/// What says which repository Git works in, rather than the folder it runs in.
/// An app that was started from a hook has the hook's.
const REPOSITORY: [&str; 20] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_CONFIG",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GIT_DIR",
    "GIT_GRAFT_FILE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_INTERNAL_SUPER_PREFIX",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_OBJECT_DIRECTORY",
    "GIT_PREFIX",
    "GIT_REPLACE_REF_BASE",
    "GIT_SHALLOW_FILE",
    "GIT_WORK_TREE",
    // And what makes a path of ours something else than we wrote.
    "GIT_LITERAL_PATHSPECS",
    "GIT_GLOB_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
];

/// Before a folder's name it makes it a path, whatever is in it. Where the disk
/// takes `Dist` for `dist`, Git may track one and the folder be the other.
const A_PATH: &str = if cfg!(target_os = "linux") { ":(literal)" } else { ":(literal,icase)" };

impl Program {
    /// `None`: there is no `git` in the environment's `PATH`.
    pub fn new(processes: &Processes, environment: &Environment) -> Option<Self> {
        let path = find_program("git", environment)?;
        let mut environment = environment.clone();
        environment.retain(|name, _| !REPOSITORY.iter().any(|one| name.eq_ignore_ascii_case(one)));
        // It asks nobody, and takes no lock that a commit waits for.
        environment.set("GIT_TERMINAL_PROMPT", "0");
        environment.set("GIT_OPTIONAL_LOCKS", "0");
        Some(Self { processes: processes.clone(), path, environment })
    }

    /// The folders that it ignores whole in `checkout`.
    pub fn ignored_folders(&self, checkout: &Path) -> Option<Vec<String>> {
        let arguments = [
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "--no-empty-directory",
        ];
        let run = Run::new(self.command(checkout, &arguments)).keep_stdout(Keep::First(TRACKED));
        let ended = self.run(run).filter(|it| it.succeeded() && !it.stdout_cut)?;
        // A file has no `/` at its end.
        let folders = names(&ended.stdout);
        let folders = folders.filter_map(|it| it.strip_suffix('/').map(str::to_owned));
        Some(folders.collect())
    }

    fn command(&self, checkout: &Path, arguments: &[&str]) -> Command {
        // No program of the repository's own is started to find what changed.
        Command::new(&self.path, self.environment.clone())
            .args(["-c", "core.fsmonitor=false"])
            .args(arguments.iter().copied())
            .directory(checkout)
    }

    fn run(&self, run: Run) -> Option<Finished> {
        self.processes.run(run.timeout(Some(TIMEOUT)), &Cancel::new()).ok()
    }

    /// The files that Git tracks at these. `None`: it couldn't say.
    fn tracked(
        &self,
        checkout: &Path,
        paths: impl Iterator<Item = String>,
        keep: Keep,
    ) -> Option<Finished> {
        let command = self.command(checkout, &["ls-files", "-z", "--"]).args(paths);
        let ended = self.run(Run::new(command).keep_stdout(keep))?;
        (ended.stdout_cut || ended.succeeded()).then_some(ended)
    }

    /// Those of `folders` that Git tracks something in by a name that only the
    /// disk takes for theirs: `İş` for `i̇ş`, on a Mac `Straße` for `strasse`.
    /// Git names what may be meant, and the disk says which folder that is.
    fn tracked_by_another_name(&self, checkout: &Path, folders: &[String]) -> Option<Vec<String>> {
        /// Everything in a folder with such a name.
        const LETTERED: &str = ":(glob)**/*[! -~]*/**";
        let lettered = folders.iter().filter(|folder| !folder.is_ascii());
        let paths = lettered.map(|folder| pattern(folder)).chain([LETTERED.to_owned()]);
        let ended = self.tracked(checkout, paths, Keep::First(FOLDERS))?;
        if ended.stdout_cut {
            return None;
        }
        let depth = |folder: &str| folder.matches('/').count();
        let depths: HashSet<usize> = folders.iter().map(|folder| depth(folder)).collect();
        let mut tracked = HashSet::new();
        for file in names(&ended.stdout) {
            let above = file.match_indices('/').enumerate();
            for (_, (end, _)) in above.filter(|(depth, _)| depths.contains(depth)) {
                if !tracked.contains(&file[..end]) {
                    tracked.insert(file[..end].to_owned());
                }
            }
        }
        let identity = |folder: &String| Some(Computer.look(&checkout.join(folder)).ok()?.identity);
        let tracked: HashSet<_> = tracked.iter().filter_map(identity).collect();
        if tracked.is_empty() {
            return Some(Vec::new());
        }
        let is_one = |folder: &&String| identity(folder).is_some_and(|it| tracked.contains(&it));
        Some(folders.iter().filter(is_one).cloned().collect())
    }
}

/// The names in what Git wrote with `-z`.
fn names(written: &[u8]) -> impl Iterator<Item = String> + '_ {
    let names = written.split(|byte| *byte == 0).filter(|name| !name.is_empty());
    names.map(|name| String::from_utf8_lossy(name).into_owned())
}

/// Whether Git's `file` lies in `folder`, or is it: a submodule is listed as
/// the folder itself.
fn is_in(file: &str, folder: &str) -> bool {
    let Some((start, rest)) = file.split_at_checked(folder.len()) else { return false };
    let is_it = if cfg!(target_os = "linux") {
        start == folder
    } else {
        start.eq_ignore_ascii_case(folder)
    };
    is_it && (rest.is_empty() || rest.starts_with('/'))
}

/// How Git is asked for a folder that has letters outside ASCII, whose case it
/// doesn't fold: anything may stand for them. What it finds may be another's.
fn pattern(folder: &str) -> String {
    let mut pattern = ":(glob,icase)".to_owned();
    for letter in folder.graphemes(true) {
        match letter {
            // A pattern's own. A `\` before them would make them plain, but on
            // Windows Git reads it as `/`.
            "*" | "?" | "[" | "\\" => pattern.push('?'),
            _ if letter.is_ascii() => pattern.push_str(letter),
            // Two would be any number of folders.
            _ if pattern.ends_with('*') => {}
            _ => pattern.push('*'),
        }
    }
    pattern + "/**"
}

/// As many at a time as a command line takes.
fn batches(folders: &[String]) -> impl Iterator<Item = &[String]> {
    let mut rest = folders;
    std::iter::from_fn(move || {
        let mut length = 0;
        let fits = |folder: &&String| {
            length += folder.len() + A_PATH.len() + 3;
            length <= ARGUMENTS
        };
        let count = rest.iter().take_while(fits).count().max(1).min(rest.len());
        let (batch, after) = rest.split_at(count);
        rest = after;
        (!batch.is_empty()).then_some(batch)
    })
}

impl Git for Program {
    fn folders(&self, checkout: &Path) -> Option<HashSet<String>> {
        let command = self.command(checkout, &["ls-tree", "-r", "-d", "-z", "--name-only", "HEAD"]);
        let ended = self.run(Run::new(command).keep_stdout(Keep::First(FOLDERS)))?;
        (ended.succeeded() && !ended.stdout_cut).then(|| names(&ended.stdout).collect())
    }

    fn tracks_in(&self, checkout: &Path, folders: &[String]) -> Option<HashSet<String>> {
        let ask = |folders: &[String], keep| {
            let folders = folders.iter().map(|folder| format!("{A_PATH}{folder}"));
            self.tracked(checkout, folders, Keep::FirstThenStop(keep))
        };
        let mut found = HashSet::new();
        for batch in batches(folders) {
            let ended = ask(batch, TRACKED)?;
            if ended.stdout_cut {
                // Something of them is tracked, and much: one file each will do.
                for folder in batch {
                    if !ask(std::slice::from_ref(folder), 1)?.stdout.is_empty() {
                        found.insert(folder.clone());
                    }
                }
                continue;
            }
            for file in names(&ended.stdout) {
                found.extend(batch.iter().filter(|folder| is_in(&file, folder)).cloned());
            }
        }
        if !cfg!(target_os = "linux") {
            let rest = folders.iter().filter(|folder| !found.contains(*folder));
            let rest: Vec<String> = rest.cloned().collect();
            for batch in batches(&rest) {
                found.extend(self.tracked_by_another_name(checkout, batch)?);
            }
        }
        Some(found)
    }

    fn ignores(&self, checkout: &Path, folders: &[String]) -> Option<HashSet<String>> {
        let command = self.command(checkout, &["check-ignore", "-z", "--stdin"]);
        // It takes no `--literal-pathspecs`; with this before it a name that
        // begins with a colon is a name.
        const HERE: &str = "./";
        let input: String = folders.iter().map(|folder| format!("{HERE}{folder}\0")).collect();
        let ended = self.run(Run::new(command).input(input))?;
        // 1: none of them.
        let is_answer = ended.succeeded() || ended.exit.shell_code() == Some(1);
        let plain = |name: String| name.strip_prefix(HERE).map(str::to_owned).unwrap_or(name);
        (is_answer && ended.stopped.is_none() && !ended.stdout_cut)
            .then(|| names(&ended.stdout).map(plain).collect())
    }
}

#[cfg(test)]
pub mod tests {
    use overterm_platform::process::warden::Guard;
    use overterm_platform::{App, Folder, Platform};

    use super::*;

    /// A repository of its own: `code/shop` in a home folder that was made for
    /// the test.
    pub struct Repository {
        pub platform: Platform,
        path: PathBuf,
        git: Program,
    }

    impl Repository {
        pub fn new(files: &[&str]) -> Self {
            const APP: App = App { id: "overterm.test.disk", name: "Test", folder: "test-disk" };
            let platform = Platform::isolated(APP).unwrap();
            let processes = Processes::new(Guard::Nobody).unwrap();
            let git = Program::new(&processes, &platform.environment()).expect("git is installed");
            let path = platform.folders().path(Folder::Home).join("code/shop");
            std::fs::create_dir_all(&path).unwrap();
            let one = Self { platform, path, git };
            one.git(&["init", "--quiet"]);
            for file in files {
                one.write(file);
            }
            one.commit();
            one
        }

        pub fn git(&self, arguments: &[&str]) {
            self.git_in(self.path(), arguments);
        }

        pub fn git_in(&self, folder: &Path, arguments: &[&str]) {
            let run = Run::new(self.git.command(folder, arguments));
            let ended = self.git.run(run).unwrap();
            assert!(ended.succeeded(), "{}", String::from_utf8_lossy(&ended.stderr));
        }

        pub fn commit(&self) {
            self.git(&["add", "--all"]);
            let person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
            let commit = ["commit", "--quiet", "--message", "one"];
            self.git(&[&person[..], &commit[..]].concat());
        }

        pub fn path(&self) -> &Path {
            &self.path
        }

        /// Another path to it, as a tab may have it: through a link, on Windows
        /// in other capitals.
        pub fn other_path(&self) -> PathBuf {
            #[cfg(windows)]
            let other = PathBuf::from(self.path().to_string_lossy().to_uppercase());
            #[cfg(unix)]
            let other = {
                let home = self.platform.folders().path(Folder::Home);
                std::os::unix::fs::symlink(home.join("code"), home.join("way")).unwrap();
                home.join("way/shop")
            };
            assert_ne!(other, self.path());
            other
        }

        pub fn asked(&self) -> &Program {
            &self.git
        }

        /// `name: text`, or a name alone.
        pub fn write(&self, file: &str) {
            let (name, text) = file.split_once(": ").unwrap_or((file, "x"));
            let path = self.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }

    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn git_says_what_it_tracks_and_what_it_ignores() {
        let one = Repository::new(&["src/a/b.rs", "dist/kept.js", ".gitignore: dist\n*.tmp\nçöp"]);
        one.git(&["add", "--force", "dist/kept.js"]);
        one.commit();
        one.write("çöp/x");
        one.write("new/x");
        let git = one.asked();
        assert_eq!(git.folders(one.path()), Some(set(&["src", "src/a", "dist"])));
        let asked = list(&["src", "src/a", "dist", "çöp", "new", "s"]);
        assert_eq!(git.tracks_in(one.path(), &asked), Some(set(&["src", "src/a", "dist"])));
        assert_eq!(git.ignores(one.path(), &asked), Some(set(&["çöp"])));
        // By its rules `dist` is ignored, but Git tracks something in it.
        assert_eq!(git.ignores(one.path(), &list(&["src"])), Some(HashSet::new()));
    }

    /// Git goes on tracking `Dist` when the folder is called `dist` since, on a
    /// disk that takes one for the other.
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn a_folder_that_git_writes_differently_is_tracked_all_the_same() {
        let one = Repository::new(&["Dist/a", "web/Out/a", "src/a"]);
        for (from, to) in [("Dist", "dist"), ("web/Out", "web/out")] {
            std::fs::rename(one.path().join(from), one.path().join("between")).unwrap();
            std::fs::rename(one.path().join("between"), one.path().join(to)).unwrap();
        }
        let tracks = |names: &[&str]| one.asked().tracks_in(one.path(), &list(names));
        assert_eq!(tracks(&["dist"]), Some(set(&["dist"])));
        let all = ["dist", "web/out", "src", "other"];
        assert_eq!(tracks(&all), Some(set(&["dist", "web/out", "src"])));
    }

    /// The case of a letter outside ASCII, which Git doesn't fold.
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn nor_does_it_matter_which_letters_they_are() {
        let one = Repository::new(&["Çöp [a]/Dist/x", "src/a"]);
        std::fs::rename(one.path().join("Çöp [a]"), one.path().join("between")).unwrap();
        std::fs::rename(one.path().join("between"), one.path().join("çöp [a]")).unwrap();
        let tracks = |names: &[&str]| one.asked().tracks_in(one.path(), &list(names));
        assert_eq!(tracks(&["çöp [a]/dist"]), Some(set(&["çöp [a]/dist"])));
        let all = ["src", "çöp [a]", "çöp [a]/dist", "çöp [a]/other", "ş"];
        assert_eq!(tracks(&all), Some(set(&["src", "çöp [a]", "çöp [a]/dist"])));
        assert_eq!(pattern("a*[çı]\\/ş"), ":(glob,icase)a??*]?/*/**");
    }

    /// To a Mac's disk these are the same, whichever of them Git tracks.
    #[cfg(target_os = "macos")]
    #[test]
    fn nor_how_many_letters_they_take() {
        for (git, disk) in [
            ("İşler/dist", "i\u{307}şler/dist"),
            ("Straße/dist", "strasse/dist"),
            ("strasse/dist", "Straße/dist"),
            ("Straße/ü/dist", "strasse/ü/dist"),
            ("ss/x", "ß/x"),
            ("web/ﬁn", "web/fin"),
        ] {
            let one = Repository::new(&[&format!("{git}/a"), "src/a", "other/ö/a"]);
            let asked = list(&[disk, "src", "strass", "none"]);
            let expected = Some(set(&[disk, "src"]));
            assert_eq!(one.asked().tracks_in(one.path(), &asked), expected, "{git} as {disk}");
        }
    }

    /// The Finder writes `ü` as two characters, and Git as one.
    #[cfg(target_os = "macos")]
    #[test]
    fn nor_does_it_matter_how_a_letter_is_put_together() {
        let one = Repository::new(&["src/a"]);
        one.write("bu\u{308}ro/dist/a");
        one.commit();
        let asked = list(&["bu\u{308}ro/dist", "src"]);
        assert_eq!(
            one.asked().tracks_in(one.path(), &asked),
            Some(set(&["bu\u{308}ro/dist", "src"]))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_name_is_never_a_pattern() {
        let one = Repository::new(&["src/x", ".gitignore: a b\n"]);
        let asked = list(&["s*", ":(glob)**", "a\"b", "a b"]);
        assert_eq!(one.asked().tracks_in(one.path(), &asked), Some(HashSet::new()));
        assert_eq!(one.asked().ignores(one.path(), &asked), Some(set(&["a b"])));
    }

    #[test]
    fn where_there_is_no_repository_there_is_no_answer() {
        let one = Repository::new(&["src/x"]);
        let other = tempfile::tempdir().unwrap();
        // Nor is there one above it: temporary folders are in none.
        assert_eq!(one.asked().folders(other.path()), None);
        assert_eq!(one.asked().tracks_in(other.path(), &list(&["src"])), None);
        assert_eq!(one.asked().ignores(other.path(), &list(&["src"])), None);
    }

    #[test]
    fn many_folders_are_asked_in_batches() {
        let folders: Vec<String> = (0..1_000).map(|at| format!("{at:0100}")).collect();
        let sizes: Vec<usize> = batches(&folders).map(<[String]>::len).collect();
        assert_eq!(sizes.iter().sum::<usize>(), 1_000);
        assert!(sizes.iter().all(|size| size * (103 + A_PATH.len()) <= ARGUMENTS), "{sizes:?}");
        // One that is longer than all of it is asked alone.
        assert_eq!(batches(&["x".repeat(ARGUMENTS), "y".to_owned()]).count(), 2);
        assert_eq!(batches(&[]).count(), 0);
    }
}
