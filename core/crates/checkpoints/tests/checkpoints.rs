//! Checkpoints of a repository of the test's own, with the computer's git.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use overterm_checkpoints::restore::{Change, Done, Question, Refused, What, Why};
use overterm_checkpoints::{Checkpoint, Checkpoints, Limits, Name, Reason, Taken, Trouble};
use overterm_git::program::Git;
use overterm_git::status::Kind;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Folder, Platform};

const APP: App = App { id: "overterm.test.checkpoints", name: "Test", folder: "test-checkpoints" };

/// Neither an option nor a pattern to git. Windows has no colon in a name.
const ODD: &str = if cfg!(windows) { "-odd (top).log" } else { "-odd :(top).log" };

struct Bench {
    platform: Platform,
    path: PathBuf,
    base: PathBuf,
    git: Git,
    checkpoints: Checkpoints,
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_798_000_000 + second).unwrap()
}

impl Bench {
    fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let git = Git::new(&processes, &platform.environment()).expect("git is installed");
        let home = platform.folders().path(Folder::Home).to_owned();
        // As git says it, where the way to it is through a link.
        #[cfg(unix)]
        let home = home.canonicalize().unwrap();
        let (path, base) = (home.join("code/shop"), home.join("support/Checkpoints"));
        fs::create_dir_all(&path).unwrap();
        let checkpoints = Checkpoints::new(&base, &processes, &platform.environment()).unwrap();
        let it = Self { platform, path, base, git, checkpoints };
        it.git(&["init", "--quiet", "--initial-branch=main"]);
        it.write("a.txt", "one\n");
        it.write(".gitignore", "*.log\n/out/\n");
        it.git(&["add", "--all"]);
        it.git(&["commit", "--quiet", "--message", "First"]);
        it
    }

    fn git(&self, arguments: &[&str]) -> String {
        self.git_in(&self.path, arguments)
    }

    fn git_in(&self, folder: &Path, arguments: &[&str]) -> String {
        let person =
            ["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
        let all: Vec<&str> = person.iter().chain(arguments).copied().collect();
        let ended = self.git.run(folder, &all, &Cancel::new());
        ended.unwrap_or_else(|error| panic!("git {arguments:?}: {error}")).text
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        let path = self.path.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, name: &str) -> Option<String> {
        fs::read(self.path.join(name)).ok().map(|it| String::from_utf8_lossy(&it).into_owned())
    }

    fn remove(&self, name: &str) {
        fs::remove_file(self.path.join(name)).unwrap();
    }

    fn try_take(&self, second: i64) -> Result<Taken, Trouble> {
        self.checkpoints.take(
            &self.path,
            Reason::TurnEnded,
            Some("Codex"),
            at(second),
            &Cancel::new(),
        )
    }

    fn take(&self, second: i64) -> Checkpoint {
        match self.try_take(second).unwrap() {
            Taken::New(checkpoint) => checkpoint,
            Taken::Same(same) => panic!("the same as {same:?}"),
        }
    }

    fn list(&self) -> Vec<Checkpoint> {
        self.checkpoints.list(&self.path, &Cancel::new()).unwrap()
    }

    fn question(&self, to: &Checkpoint) -> Question {
        self.checkpoints.question(&self.path, to, &Cancel::new()).unwrap()
    }

    fn answer(&self, question: &Question, not: &[&str]) -> Result<Done, Refused> {
        let not: BTreeSet<Name> = not.iter().map(|name| Name::from(*name)).collect();
        self.checkpoints.restore(question, &not, &[], at(1000), &Cancel::new())
    }

    fn restore(&self, to: &Checkpoint) -> Done {
        let done = self.answer(&self.question(to), &[]).unwrap();
        assert_eq!(done.left, [], "everything was done");
        done
    }

    fn store(&self) -> PathBuf {
        let mut stores = fs::read_dir(&self.base).unwrap();
        stores.next().unwrap().unwrap().path()
    }

    /// Every file there is but git's own, by its name as git has it, with what is in it or
    /// where it leads.
    fn all(&self) -> BTreeMap<String, String> {
        let mut all = BTreeMap::new();
        let mut folders = vec![self.path.clone()];
        while let Some(folder) = folders.pop() {
            for one in fs::read_dir(folder).unwrap().map(Result::unwrap) {
                let (path, kind) = (one.path(), one.file_type().unwrap());
                let name = path.strip_prefix(&self.path).unwrap().to_str().unwrap();
                let name = name.replace(std::path::MAIN_SEPARATOR, "/");
                if name == ".git" {
                } else if kind.is_dir() {
                    folders.push(path);
                } else if kind.is_symlink() {
                    all.insert(name, format!("-> {}", fs::read_link(path).unwrap().display()));
                } else {
                    all.insert(name, String::from_utf8_lossy(&fs::read(path).unwrap()).into());
                }
            }
        }
        all
    }
}

fn said(files: &[Change]) -> Vec<(String, What)> {
    files.iter().map(|file| (file.name.shown(), file.what)).collect()
}

fn names(names: &[Name]) -> Vec<String> {
    names.iter().map(Name::shown).collect()
}

#[test]
fn a_turn_is_kept_beside_the_repository() {
    let it = Bench::new();
    assert_eq!(it.list(), []);
    assert!(!it.base.exists(), "nothing is made to look");
    it.write("staged.txt", "staged\n");
    it.git(&["add", "staged.txt"]);
    it.write("a.txt", "two\n");
    it.write("new.txt", "new\n");
    it.write("noise.log", "noise\n");
    let state = || {
        let status = it.git(&["status", "--porcelain=v1"]);
        let objects = it.git(&["count-objects", "-v"]);
        let refs = it.git(&["for-each-ref"]);
        (status, objects, refs, fs::read(it.path.join(".git/index")).unwrap())
    };
    let before = state();
    let one = it.take(1);
    assert_eq!(state(), before, "the person's repository is as it was");
    let expected = (Reason::TurnEnded, 1, 1, at(1), Some("Codex"));
    assert_eq!((one.reason, one.turn, one.number, one.at, one.agent.as_deref()), expected);
    let store = it.store();
    let tree = it.git_in(&store, &["ls-tree", "-r", "--name-only", &one.tree]);
    assert_eq!(tree.lines().collect::<Vec<_>>(), [".gitignore", "a.txt", "new.txt", "staged.txt"]);

    assert_eq!(it.try_take(2).unwrap(), Taken::Same(one.clone()));
    // From a folder in it, the same checkout.
    it.write("sub/b.txt", "b\n");
    let sub = it.path.join("sub");
    let taken = it.checkpoints.take(&sub, Reason::BeforePrompt, None, at(3), &Cancel::new());
    let Ok(Taken::New(two)) = taken else { panic!("{taken:?}") };
    assert_eq!((two.turn, two.number, two.title().as_str()), (1, 2, "Before a prompt"));
    assert_eq!(it.list(), [two, one]);
    // Without a parent, or nothing is ever let go of.
    assert_eq!(it.git_in(&store, &["rev-list", "--count", "refs/checkpoints/00000002"]), "1\n");
}

/// What the person never wants in git isn't in a checkpoint either, wherever he says so.
#[test]
fn what_the_person_ignores_is_left_out() {
    let it = Bench::new();
    let home = it.platform.folders().path(Folder::Home).to_owned();
    it.write(".git/info/exclude", "in-exclude\n");
    let own = home.join(".config/git");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("ignore"), "by-place\n").unwrap();
    fs::write(home.join("named"), "by-name\n").unwrap();
    for name in ["in-exclude", "by-place", "by-name", "seen"] {
        it.write(name, name);
    }
    let kept = |one: &Checkpoint| -> Vec<String> {
        let tree = it.git_in(&it.store(), &["ls-tree", "-r", "--name-only", &one.tree]);
        tree.lines()
            .filter(|name| !matches!(*name, "a.txt" | ".gitignore"))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(kept(&it.take(1)), ["by-name", "seen"]);
    it.git(&["config", "--global", "core.excludesFile", "~/named"]);
    // What the store knows by now, it goes on with.
    fs::remove_dir_all(&it.base).unwrap();
    assert_eq!(kept(&it.take(2)), ["by-place", "seen"]);
}

/// As a `git diff` holds it while it writes the index back: for a moment.
#[test]
fn a_lock_of_a_moment_is_waited_for() {
    let it = Bench::new();
    let lock = it.path.join(".git/index.lock");
    fs::write(&lock, "").unwrap();
    let goes = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        fs::remove_file(lock).unwrap();
    });
    it.take(1);
    goes.join().unwrap();
}

#[test]
fn what_is_too_much_or_in_somebodys_hands_is_not_taken() {
    let mut it = Bench::new();
    fs::write(it.path.join(".git/index.lock"), "").unwrap();
    let skipped = |it: &Bench| match it.try_take(1) {
        Err(Trouble::Skipped(why)) => why,
        other => panic!("{other:?}"),
    };
    assert_eq!(skipped(&it), "Not taken: git is busy in this checkout");
    fs::remove_file(it.path.join(".git/index.lock")).unwrap();
    it.checkpoints.limits.files = 1;
    assert_eq!(skipped(&it), "Not taken: 2 new or changed files, over the 1 a checkpoint reads");
    it.checkpoints.limits = Limits { bytes: 2 << 20, ..Limits::default() };
    it.write("big.bin", vec![b'x'; 5 << 20]);
    assert_eq!(
        skipped(&it),
        "Not taken: 5 MB of new or changed files, over the 2 MB a checkpoint reads"
    );
    it.remove("big.bin");
    it.take(2);
    let outside = it.platform.folders().path(Folder::Home).join("code");
    let taken = it.checkpoints.take(&outside, Reason::TurnEnded, None, at(3), &Cancel::new());
    assert!(matches!(taken, Err(Trouble::NoCheckout)), "{taken:?}");
}

#[test]
fn since_a_turn_and_its_diff() {
    let it = Bench::new();
    it.write("keep.txt", "good\n");
    let good = it.take(1);
    it.write("keep.txt", "broken\nmore\n");
    it.remove("a.txt");
    it.write("sub/odd [x].txt", "junk\n");
    let bad = it.take(2);
    let choose = |all: &[Checkpoint], now: &str| {
        overterm_checkpoints::checkpoint::first_choice(all, Some(now)).cloned()
    };
    let since = it.checkpoints.since(&it.path, choose, &Cancel::new()).unwrap().unwrap();
    assert_eq!((&since.one, &since.now, since.all.len()), (&good, &bad.tree, 2));
    let files: Vec<_> =
        since.files.iter().map(|it| (it.path.as_str(), it.kind, it.added, it.removed)).collect();
    assert_eq!(
        files,
        [
            ("a.txt", Kind::Deleted, Some(0), Some(1)),
            ("keep.txt", Kind::Modified, Some(2), Some(1)),
            ("sub/odd [x].txt", Kind::Added, Some(1), Some(0)),
        ]
    );
    let diff = |at: usize| {
        it.checkpoints.diff(&it.path, &since, &since.files[at], &Cancel::new()).unwrap()
    };
    assert!(diff(1).contains("-good\n+broken\n+more\n"), "{}", diff(1));
    assert!(diff(2).contains("+junk") && !diff(2).contains("broken"));
}

#[test]
fn a_turn_is_undone_and_done_again() {
    let it = Bench::new();
    it.write("keep.txt", "good\n");
    it.write("deep/er/x.txt", "x\n");
    it.git(&["add", "keep.txt"]);
    let good = it.take(1);
    let was = it.all();
    it.write("keep.txt", "broken\n");
    it.remove("a.txt");
    it.write("sub/deep/junk.txt", "junk\n");
    it.write("a-folder/now", "in the place of nothing\n");
    it.remove("deep/er/x.txt");
    fs::remove_dir_all(it.path.join("deep")).unwrap();
    it.write("deep", "a file where a folder was\n");
    it.write("noise.log", "ignored\n");
    it.git(&["commit", "--quiet", "--all", "--message", "a turn's"]);
    let head = it.git(&["rev-parse", "HEAD"]);
    let index = fs::read(it.path.join(".git/index")).unwrap();

    let question = it.question(&good);
    assert_eq!(question.title(), "Restore the checkout to “After turn 1”?");
    let warning = |working: &[&str]| Question::warning(working).unwrap_or_default();
    assert!(warning(&["Claude"]).starts_with("Claude is working in this checkout. Stop it first"));
    assert!(warning(&["Claude", "pi", "Codex"]).starts_with("Claude, pi and Codex are working"));
    assert_eq!(warning(&[]), "");
    let expected = [
        ("a-folder/now", What::Removed),
        ("a.txt", What::BroughtBack),
        ("deep", What::Removed),
        ("deep/er/x.txt", What::BroughtBack),
        ("keep.txt", What::WrittenBack),
        ("sub/deep/junk.txt", What::Removed),
    ];
    let expected = expected.map(|(name, what)| (name.to_owned(), what));
    assert_eq!(said(&question.files), expected);
    let broken = it.all();
    let done = it.answer(&question, &[]).unwrap();
    assert_eq!(names(&done.written), ["a.txt", "deep/er/x.txt", "keep.txt"]);
    assert_eq!(names(&done.removed), ["a-folder/now", "deep", "sub/deep/junk.txt"]);
    assert_eq!(done.left, []);
    assert_eq!(done.summary(), "3 files restored, 3 removed.");
    let mut now = it.all();
    assert_eq!(now.remove("noise.log").as_deref(), Some("ignored\n"));
    assert_eq!(now, was);
    assert!(!it.path.join("sub").exists() && !it.path.join("a-folder").exists());
    assert_eq!(it.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read(it.path.join(".git/index")).unwrap(), index);

    assert_eq!((done.before.reason, done.before.at), (Reason::BeforeRestore, at(1000)));
    assert_eq!(it.list()[0], done.before);
    it.restore(&done.before);
    assert_eq!(it.all(), broken);
    assert!(it.question(&done.before).does_nothing());
    // Nothing is left behind in the store.
    let odd = |name: &str| name.starts_with("overterm-re") || name.starts_with("overterm-ru");
    let left = fs::read_dir(it.store()).unwrap().map(|it| it.unwrap().file_name());
    assert!(!left.into_iter().any(|name| odd(name.to_str().unwrap())));
}

#[test]
fn what_the_person_was_asked_is_what_is_done() {
    let it = Bench::new();
    let good = it.take(1);
    it.write("a.txt", "a turn's\n");
    let question = it.question(&good);
    it.write("mine.txt", "written while he read\n");
    let refused = it.answer(&question, &[]);
    let Err(Refused::Changed(again)) = refused else { panic!("{refused:?}") };
    assert_eq!(it.read("a.txt").unwrap(), "a turn's\n");
    assert_eq!(it.list().len(), 1, "nothing began");
    let expected = [("a.txt", What::WrittenBack), ("mine.txt", What::Removed)];
    assert_eq!(said(&again.files), expected.map(|(name, what)| (name.to_owned(), what)));

    // He keeps his.
    let done = it.answer(&again, &["mine.txt"]).unwrap();
    assert_eq!((names(&done.written), done.removed.len()), (vec!["a.txt".to_owned()], 0));
    assert_eq!(it.read("mine.txt").unwrap(), "written while he read\n");
    assert_eq!(it.read("a.txt").unwrap(), "one\n");
}

#[test]
fn what_came_into_view_stays() {
    let it = Bench::new();
    it.write(".gitignore", "*.log\n.env\n/out/\n");
    it.write("sub/.gitignore", "local.*\n!local.keep\n");
    it.write(".env", "TOKEN=x\n");
    it.write("sub/local.json", "{}\n");
    it.write("out/big.bin", "big\n");
    let good = it.take(1);
    it.remove(".gitignore");
    it.remove("sub/.gitignore");
    it.write("sub/local.keep", "made since\n");
    it.write("made.txt", "made since\n");
    it.write(ODD, "made since, and ignored\n");
    let question = it.question(&good);
    let left = What::Left(Why::Ignored);
    let expected = [
        (ODD, left),
        (".env", left),
        (".gitignore", What::BroughtBack),
        ("made.txt", What::Removed),
        ("out/big.bin", left),
        ("sub/.gitignore", What::BroughtBack),
        ("sub/local.json", left),
        ("sub/local.keep", What::Removed),
    ];
    assert_eq!(said(&question.files), expected.map(|(name, what)| (name.to_owned(), what)));
    it.restore(&good);
    let kept = [".env", "sub/local.json", "out/big.bin", ODD].map(|it| it.to_owned());
    let all = it.all();
    assert!(kept.iter().all(|name| all.contains_key(name)), "{all:?}");
    assert!(!all.contains_key("made.txt") && !all.contains_key("sub/local.keep"));
}

#[test]
fn a_repository_inside_is_left_alone() {
    let it = Bench::new();
    it.write("lib/a.txt", "ours\n");
    let good = it.take(1);
    it.write("a.txt", "a turn's\n");
    // One that is made since, and one in a folder that was the checkout's.
    for name in ["made", "lib"] {
        let folder = it.path.join(name);
        fs::create_dir_all(&folder).unwrap();
        it.git_in(&folder, &["init", "--quiet"]);
        it.write(&format!("{name}/a.txt"), "theirs\n");
        it.git_in(&folder, &["add", "--all"]);
        it.git_in(&folder, &["commit", "--quiet", "--message", "theirs"]);
        it.write(&format!("{name}/not-committed.txt"), "nobody has it\n");
    }
    let question = it.question(&good);
    let of = |name: &str| question.files.iter().find(|it| it.name == Name::from(name));
    assert_eq!(of("made").unwrap().what, What::Left(Why::Repository));
    assert_eq!(of("a.txt").unwrap().what, What::WrittenBack);
    let inside = question.files.iter().filter(|it| it.name.shown().starts_with("lib"));
    assert!(inside.into_iter().all(|it| it.what == What::Left(Why::Repository)), "{question:?}");
    it.restore(&good);
    for name in ["made", "lib"] {
        assert_eq!(it.read(&format!("{name}/a.txt")).unwrap(), "theirs\n");
        assert!(it.read(&format!("{name}/not-committed.txt")).is_some());
    }
    assert_eq!(it.read("a.txt").unwrap(), "one\n");
}

#[test]
fn what_would_be_lost_refuses_all_of_it() {
    let it = Bench::new();
    it.write("thing", "a file\n");
    it.write("folder/x.txt", "x\n");
    let good = it.take(1);
    it.write("a.txt", "a turn's\n");
    it.remove("thing");
    it.write("thing/out.log", "ignored, and nowhere else\n");
    let refused = it.answer(&it.question(&good), &[]);
    let Err(Refused::InTheWay { name, there }) = refused else { panic!("{refused:?}") };
    assert_eq!((name.shown().as_str(), there.shown().as_str()), ("thing", "thing/out.log"));
    assert_eq!(it.read("a.txt").unwrap(), "a turn's\n", "and nothing else was done");
    assert_eq!(it.list().len(), 1);
    it.remove("thing/out.log");
    it.write("thing/made.txt", "made since\n");
    // What the person keeps is in the way, too.
    let question = it.question(&good);
    let refused = it.answer(&question, &["thing/made.txt"]);
    assert!(matches!(refused, Err(Refused::InTheWay { .. })), "{refused:?}");
    it.restore(&good);
    assert_eq!(it.read("thing").unwrap(), "a file\n");

    // A file where a folder was, which he keeps.
    fs::remove_dir_all(it.path.join("folder")).unwrap();
    it.write("folder", "a file now\n");
    let refused = it.answer(&it.question(&good), &["folder"]);
    assert!(matches!(refused, Err(Refused::InTheWay { .. })), "{refused:?}");

    // Text that is in an editor alone.
    it.write("a.txt", "a turn's\n");
    let unsaved = [it.path.join("sub/../a.txt"), it.path.join("nowhere")];
    fs::create_dir(it.path.join("sub")).unwrap();
    let (not, now, cancel) = (BTreeSet::new(), at(1000), Cancel::new());
    let refused = it.checkpoints.restore(&it.question(&good), &not, &unsaved, now, &cancel);
    let Err(refused) = refused else { panic!("{refused:?}") };
    assert_eq!(
        refused.to_string(),
        "Nothing was restored: a.txt has changes that aren't saved. Save or discard them first: \
         no checkpoint has them."
    );
    fs::write(it.path.join(".git/HEAD.lock"), "").unwrap();
    let asked = it.checkpoints.question(&it.path, &good, &cancel);
    assert!(matches!(asked, Err(Trouble::Skipped(_))), "{asked:?}");
}

#[cfg(unix)]
#[test]
fn a_link_is_a_link() {
    use std::os::unix::fs::symlink;
    let it = Bench::new();
    // Neither here nor anywhere is the person's configuration read.
    it.git(&["config", "--global", "core.symlinks", "false"]);
    let outside = it.path.parent().unwrap().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("x.txt"), "outside\n").unwrap();
    symlink("a.txt", it.path.join("link")).unwrap();
    symlink("../outside/x.txt", it.path.join("out-link")).unwrap();
    it.write("src/x.txt", "ours\n");
    let good = it.take(1);
    let was = it.all();
    it.remove("link");
    it.write("link", "a file now\n");
    it.remove("out-link");
    symlink("../outside/y.txt", it.path.join("out-link")).unwrap();
    symlink("a.txt", it.path.join("made")).unwrap();
    it.restore(&good);
    assert_eq!(it.all(), was);
    assert_eq!(fs::read_to_string(outside.join("x.txt")).unwrap(), "outside\n");
    assert_eq!(it.read("a.txt").unwrap(), "one\n");

    // The folder of a file leads out of the checkout now.
    fs::remove_dir_all(it.path.join("src")).unwrap();
    symlink("../outside", it.path.join("src")).unwrap();
    let refused = it.answer(&it.question(&good), &[]);
    let Err(Refused::Link(name)) = refused else { panic!("{refused:?}") };
    assert_eq!(name.shown(), "src");
    assert_eq!(fs::read_to_string(outside.join("x.txt")).unwrap(), "outside\n");
}

#[cfg(unix)]
#[test]
fn a_files_rights_stay_its_own() {
    use std::os::unix::fs::PermissionsExt;
    let it = Bench::new();
    let set = |name: &str, mode: u32| {
        let rights = fs::Permissions::from_mode(mode);
        fs::set_permissions(it.path.join(name), rights).unwrap();
    };
    let mode = |name: &str| fs::metadata(it.path.join(name)).unwrap().permissions().mode() & 0o777;
    it.write("run", "#!/bin/sh\n");
    set("run", 0o755);
    it.write("secret", "one\n");
    set("secret", 0o600);
    it.write("tool", "#!/bin/sh\n");
    set("tool", 0o700);
    it.write("plain", "one\n");
    let good = it.take(1);
    set("plain", 0o755);
    set("run", 0o644);
    it.write("secret", "two\n");
    set("tool", 0o600);
    let question = it.question(&good);
    let expected = ["plain", "run", "secret", "tool"];
    let expected = expected.map(|name| (name.to_owned(), What::WrittenBack));
    assert_eq!(said(&question.files), expected);
    it.restore(&good);
    assert_eq!((mode("run"), mode("secret"), mode("tool")), (0o755, 0o600, 0o700));
    assert_eq!(mode("plain"), 0o644);
    assert_eq!(it.read("secret").unwrap(), "one\n");
    assert!(it.question(&good).files.is_empty());
}

#[test]
fn a_name_in_other_capitals_is_the_same_file() {
    let it = Bench::new();
    it.write("README.md", "one\n");
    let good = it.take(1);
    fs::rename(it.path.join("README.md"), it.path.join("Readme.md")).unwrap();
    let is_one = it.path.join("README.md").exists();
    if is_one {
        // git doesn't see it either.
        assert!(it.question(&good).files.is_empty());
    }
    it.write("Readme.md", "two\n");
    it.restore(&good);
    assert_eq!(it.read("README.md").unwrap(), "one\n");

    // Gone, and then made anew in others.
    for name in ["README.md", "Readme.md"] {
        let _ = fs::remove_file(it.path.join(name));
    }
    it.take(2);
    it.write("Readme.md", "two\n");
    let question = it.question(&good);
    let expected: &[(&str, What)] = if is_one {
        &[("README.md", What::WrittenBack)]
    } else {
        &[("README.md", What::BroughtBack), ("Readme.md", What::Removed)]
    };
    let expected: Vec<_> =
        expected.iter().map(|(name, what)| ((*name).to_owned(), *what)).collect();
    assert_eq!(said(&question.files), expected);
    it.restore(&good);
    let all = it.all();
    assert_eq!(all.get("README.md").map(String::as_str), Some("one\n"), "{all:?}");
    assert!(!all.contains_key("Readme.md"));
}

/// Nobody's program runs, and no line ending is turned.
#[test]
fn bytes_are_as_they_lie_there() {
    let it = Bench::new();
    let home = it.platform.folders().path(Folder::Home).to_owned();
    let ran = home.join("ran");
    let program =
        format!("sh -c 'echo ran >> \"{}\"; cat'", ran.to_str().unwrap().replace('\\', "/"));
    for scope in ["--local", "--global"] {
        for (name, value) in [
            ("core.autocrlf", "true"),
            ("core.eol", "crlf"),
            ("core.safecrlf", "false"),
            ("filter.lfs.clean", program.as_str()),
            ("filter.lfs.smudge", program.as_str()),
            ("filter.lfs.required", "true"),
            ("diff.external", program.as_str()),
            ("core.hooksPath", home.to_str().unwrap()),
        ] {
            it.git(&["config", scope, name, value]);
        }
    }
    it.write(".gitattributes", "*.txt text eol=crlf\n*.bin filter=lfs diff=lfs merge=lfs -text\n*.id ident\n*.w working-tree-encoding=UTF-16LE\n");
    let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:00\nsize 7\n";
    let files = [
        ("mixed.txt", "one\r\ntwo\nthree\r\n"),
        ("unix.txt", "one\ntwo\n"),
        ("big.bin", "\0\u{1}as it is"),
        ("pointer.bin", pointer),
        ("x.id", "$Id$\n$Id: before$\n"),
        ("x.w", "no such encoding!"),
    ];
    for (name, text) in files {
        it.write(name, text);
    }
    let good = it.take(1);
    for (name, _) in files {
        it.write(name, "changed\n");
    }
    it.take(2);
    it.restore(&good);
    for (name, text) in files {
        assert_eq!(it.read(name).unwrap(), text, "{name}");
    }
    assert!(!ran.exists(), "{}", fs::read_to_string(&ran).unwrap());
    // It does run for the person himself.
    it.git(&["add", "big.bin"]);
    assert!(ran.exists());
}

#[test]
fn the_oldest_are_let_go_of_and_their_room_comes_back() {
    let mut it = Bench::new();
    it.checkpoints.limits.kept = 3;
    // Nothing that git could make small.
    let mut seed = 7_u64;
    let mut noise = move |length: usize| -> Vec<u8> {
        let mut next = || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as u8
        };
        (0..length).map(|_| next()).collect()
    };
    let size = |it: &Bench| -> u64 {
        let objects = it.store().join("objects");
        let folders = fs::read_dir(objects).unwrap().map(|it| it.unwrap().path());
        let files = folders.filter(|it| it.is_dir()).flat_map(|it| fs::read_dir(it).unwrap());
        files.map(|it| it.unwrap().metadata().unwrap().len()).sum()
    };
    for turn in 1..=6 {
        it.write("big.bin", noise(1 << 20));
        it.take(turn);
    }
    let turns = |it: &Bench| -> Vec<u32> { it.list().iter().map(|it| it.turn).collect() };
    assert_eq!(turns(&it), [6, 5, 4]);
    assert!(size(&it) < 4 << 20, "{}", size(&it));

    it.checkpoints.limits = Limits { store: 5 << 19, ..Limits::default() };
    it.write("big.bin", noise(1 << 20));
    it.take(7);
    assert_eq!(turns(&it), [7, 6], "two fit");

    // By age, all but the last.
    it.checkpoints.limits = Limits { age: Duration::from_secs(60), ..Limits::default() };
    it.write("a.txt", "later\n");
    it.take(500);
    assert_eq!(turns(&it), [8]);

    // What undoes a restore of the last day stays, whatever it takes.
    it.checkpoints.limits = Limits { store: 1, ..Limits::default() };
    let to = it.list()[0].clone();
    it.write("a.txt", "a turn's\n");
    let undoes = it.restore(&to).before;
    assert_eq!(it.list(), [undoes.clone(), to]);
    it.write("a.txt", "another turn's\n");
    let last = it.take(1100);
    assert_eq!(it.list(), [last, undoes.clone()]);
    it.write("a.txt", "the next day\n");
    let last = it.take(1000 + 24 * 60 * 60);
    assert_eq!(it.list(), [last]);
}

/// One file that can't be written doesn't stop the others, and the end says so.
#[cfg(unix)]
#[test]
fn what_the_system_refuses_is_said() {
    use std::os::unix::fs::PermissionsExt;
    let it = Bench::new();
    it.write("shut/x.txt", "x\n");
    let good = it.take(1);
    it.write("shut/x.txt", "a turn's\n");
    it.write("a.txt", "a turn's\n");
    let folder = it.path.join("shut");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    let is_root = fs::write(folder.join("probe"), "").is_ok();
    let done = it.answer(&it.question(&good), &[]).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    if !is_root {
        assert_eq!(names(&done.written), ["a.txt"]);
        let [(name, why)] = done.left.as_slice() else { panic!("{done:?}") };
        assert_eq!(name.shown(), "shut/x.txt");
        assert!(why.contains("denied"), "{why}");
        let said = done.summary();
        assert!(said.starts_with("1 file restored, 0 removed. shut/x.txt was left: "), "{said}");
        assert_eq!(it.read("shut/x.txt").unwrap(), "a turn's\n");
    }
}

#[test]
fn a_restore_that_overterm_didnt_live_to_end_is_known() {
    let it = Bench::new();
    let interrupted = || it.checkpoints.interrupted(&it.path, &Cancel::new()).unwrap();
    assert_eq!(interrupted(), None);
    let good = it.take(1);
    it.write("a.txt", "a turn's\n");
    let before = it.restore(&good).before;
    assert_eq!(interrupted(), None);
    // As it is while one is under way.
    let mark = it.store().join("overterm-restoring");
    fs::write(&mark, format!("{}\n{}\n", good.id, before.id)).unwrap();
    let found = interrupted().unwrap();
    assert_eq!((&found.to, &found.before), (&good, &before));
    it.checkpoints.leave_interrupted(&it.path, &Cancel::new()).unwrap();
    assert_eq!(interrupted(), None);
    it.checkpoints.leave_interrupted(&it.path, &Cancel::new()).unwrap();
}

#[test]
fn each_checkout_has_a_store_which_goes_with_it() {
    let it = Bench::new();
    let linked = it.path.parent().unwrap().join("shop wt");
    it.git(&["worktree", "add", "--quiet", "-b", "wt", linked.to_str().unwrap()]);
    it.take(1);
    fs::write(linked.join("b.txt"), "b\n").unwrap();
    let take = |folder: &Path| {
        it.checkpoints.take(folder, Reason::TurnEnded, None, at(2), &Cancel::new()).unwrap()
    };
    assert!(matches!(take(&linked), Taken::New(one) if one.number == 1));
    let count = || fs::read_dir(&it.base).unwrap().count();
    assert_eq!(count(), 2);
    let deleted = linked.file_name();
    it.checkpoints.forget_deleted(|_| false).unwrap();
    assert_eq!(count(), 2);
    it.checkpoints.forget_deleted(|path| path.file_name() == deleted).unwrap();
    assert_eq!((count(), it.list().len()), (1, 1));
    fs::remove_dir_all(&it.base).unwrap();
    it.checkpoints.forget_deleted(|_| true).unwrap();
}

/// Whatever a turn did, the checkout is as it was, but for what is ignored.
#[test]
fn any_turn_is_undone() {
    let it = Bench::new();
    let mut seed = 184_u64;
    let mut below = move |count: usize| -> usize {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % count
    };
    let parts = ["a", "b", "ü x", "-c", "d.log"];
    let mut turn = |it: &Bench| {
        for _ in 0..8 {
            let depth = 1 + below(3);
            let name: Vec<&str> = (0..depth).map(|_| parts[below(parts.len())]).collect();
            let path = it.path.join(name.join("/"));
            match (below(4), path.symlink_metadata()) {
                (0, Ok(there)) if there.is_dir() => fs::remove_dir_all(&path).unwrap(),
                (0, Ok(_)) => fs::remove_file(&path).unwrap(),
                (0, Err(_)) => {}
                (_, Ok(there)) if there.is_dir() => {}
                (what, _) => {
                    let folder = path.parent().unwrap();
                    if fs::create_dir_all(folder).is_ok() && folder.is_dir() {
                        fs::write(&path, format!("{what}{}\n", below(50))).unwrap();
                    }
                }
            }
        }
    };
    let without_ignored = |it: &Bench| -> BTreeMap<String, String> {
        let is_seen = |name: &String| !Path::new(name).iter().any(|part| part == "d.log");
        it.all().into_iter().filter(|(name, _)| is_seen(name)).collect()
    };
    let mut undone = 0;
    for round in 0..12 {
        turn(&it);
        it.write("round", round.to_string());
        let (before, was) = (it.take(round * 10), without_ignored(&it));
        turn(&it);
        let after = without_ignored(&it);
        match it.answer(&it.question(&before), &[]) {
            Ok(done) => {
                assert_eq!(done.left, [], "round {round}");
                assert_eq!(without_ignored(&it), was, "round {round}");
                undone += 1;
            }
            // Something ignored lies in a folder that was a file.
            Err(Refused::InTheWay { .. }) => assert_eq!(without_ignored(&it), after),
            Err(refused) => panic!("round {round}: {refused:?}"),
        }
    }
    assert!(undone >= 6, "{undone}");
}
