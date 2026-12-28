//! What is said of a new task while it is typed, and its worktree made in a repository of
//! the test's own. The first cases are the Swift app's.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use overterm_disk::git::Program;
use overterm_git::program::Git;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Folder, Platform};
use overterm_tasks::fields::{Behind, Location, base_note, branch_note, branch_problem, slug};
use overterm_tasks::making::{
    Branches, Step, Wanted, behind, fetch, main_checkout, make, resolves,
};
use overterm_tasks::words::{Look, SETTLES, Step as Sends, Waits, typed};

const APP: App = App { id: "overterm.test.tasks", name: "Test", folder: "test-tasks" };

struct Office {
    _platform: Platform,
    root: PathBuf,
    git: Git,
    disk: Program,
}

impl Office {
    /// A repository with one commit on `main`, by nobody's settings but its own.
    fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        let home = platform.folders().path(Folder::Home).to_owned();
        // As git says it, where the way to it is through a link.
        #[cfg(unix)]
        let home = home.canonicalize().unwrap();
        let root = home.join("work");
        fs::create_dir(&root).unwrap();
        let mut environment = platform.environment();
        environment.set("GIT_CONFIG_NOSYSTEM", "1");
        for name in ["GIT_AUTHOR_NAME", "GIT_COMMITTER_NAME"] {
            environment.set(name, "Somebody");
        }
        for name in ["GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"] {
            environment.set(name, "somebody@example.test");
        }
        let processes = Processes::new(Guard::Nobody).unwrap();
        let git = Git::new(&processes, &environment).unwrap();
        let disk = Program::new(&processes, &environment).unwrap();
        let office = Self { _platform: platform, root, git, disk };
        fs::create_dir(office.shop()).unwrap();
        office.run("shop", &["init", "-q", "-b", "main"]);
        fs::write(office.shop().join(".gitignore"), "node_modules/\n.env\n").unwrap();
        fs::write(office.shop().join("package.json"), "{}").unwrap();
        office.run("shop", &["add", "."]);
        office.commits("shop", "first");
        office
    }

    fn shop(&self) -> PathBuf {
        self.root.join("shop")
    }

    fn run(&self, folder: &str, arguments: &[&str]) -> String {
        let said = self.git.run(&self.root.join(folder), arguments, &Cancel::new());
        said.unwrap_or_else(|it| panic!("git {arguments:?}: {it}")).text.trim().to_owned()
    }

    fn commits(&self, folder: &str, words: &str) {
        self.run(folder, &["commit", "-q", "--allow-empty", "-m", words]);
    }

    fn wants(&self, branch: &str) -> Wanted {
        Wanted {
            repository: self.shop(),
            branch: branch.into(),
            base: "main".into(),
            location: Location::Beside,
            copy: Vec::new(),
            clones: false,
        }
    }

    /// Why it isn't made, with what was left.
    fn refuses(&self, wanted: &Wanted) -> String {
        make(&self.git, Some(&self.disk), wanted, |_| ()).unwrap_err().words()
    }

    fn has_branch(&self, name: &str) -> bool {
        Branches::read(&self.git, &self.shop()).has(name)
    }
}

#[test]
fn a_branch_is_named_by_gits_rules() {
    for good in ["", "feat/sign-in", "v1.2_x", "ünsal/iş", "a.b"] {
        assert_eq!(branch_problem(good), None, "{good}");
    }
    let bad = [
        "a b", "-x", "a..b", "a~1", "a^", "a:b", "a?", "a*", "a[b", "a\\b", "a@{1}", "/a", "a/",
        "a//b", "a.", ".a", "a/.b", "a.lock", "a.lock/b", "@", "HEAD", "a\tb",
    ];
    let office = Office::new();
    for bad in bad {
        assert!(branch_problem(bad).is_some(), "{bad}");
        let asked = ["check-ref-format", "--branch", bad];
        // Git takes this one for a branch's name and then refuses to make it.
        let is_gits = bad == "HEAD" || bad == "@";
        let said = office.git.run(&office.shop(), &asked, &Cancel::new());
        assert!(is_gits || said.is_err(), "git takes {bad}");
    }
    let note = branch_note("main", true).unwrap();
    assert!(!note.is_problem && note.text.starts_with("main exists"), "{note:?}");
    assert_eq!(branch_note("feat/new", false), None);
    assert!(branch_note("a b", false).unwrap().is_problem);
    assert_eq!(base_note("mian", None, false), None, "not read yet");
    assert_eq!(base_note("main", Some(true), false), None);
    assert!(base_note("mian", Some(false), false).unwrap().is_problem);
    assert_eq!(base_note("mian", Some(false), true), None, "not used for one that is there");
    assert!(base_note("--orphan", None, false).unwrap().is_problem);
}

#[test]
fn a_worktree_goes_beside_or_into_the_repository() {
    assert_eq!(slug("feat/cosign"), "feat-cosign");
    assert_eq!(slug("Fix: Tab // Focus!"), "fix-tab-focus");
    assert_eq!(slug("v1.2_x"), "v1.2_x");
    let shop = Path::new("/work/shop");
    let beside = Location::named("sibling").worktree(shop, "feat/X y");
    assert_eq!(beside, Path::new("/work/shop-wt-feat-x-y"));
    let inside = Location::named("inside").worktree(shop, "feat/X y");
    assert_eq!(inside, Path::new("/work/shop/.worktrees/feat-x-y"));
}

#[test]
fn a_new_branch_and_one_that_is_there() {
    let office = Office::new();
    let mut steps = Vec::new();
    let made = make(&office.git, None, &office.wants(" feat/x "), |it| steps.push(it)).unwrap();
    assert_eq!(steps, [Step::Worktree]);
    assert!(made.is_new_branch);
    assert_eq!((made.branch.as_str(), made.lacks()), ("feat/x", None));
    assert_eq!(made.worktree, office.root.join("shop-wt-feat-x"));
    assert_eq!(office.run("shop-wt-feat-x", &["branch", "--show-current"]), "feat/x");
    // The folders in it lead to the main one.
    let main = main_checkout(&office.git, &made.worktree).unwrap();
    assert_eq!(main, (office.shop(), Some("main".into())));
    assert_eq!(main_checkout(&office.git, &office.root), None, "in no repository");
    office.run("shop", &["branch", "existing"]);
    let wanted = Wanted { base: "no-such-base".into(), ..office.wants("existing") };
    let made = make(&office.git, None, &wanted, |_| ()).unwrap();
    assert!(!made.is_new_branch);
    assert_eq!(office.run("shop-wt-existing", &["branch", "--show-current"]), "existing");
}

#[test]
fn inside_the_repository_git_doesnt_tell_of_them() {
    let office = Office::new();
    for branch in ["feat/in", "feat/two"] {
        let wanted = Wanted { location: Location::Inside, ..office.wants(branch) };
        let made = make(&office.git, None, &wanted, |_| ()).unwrap();
        assert!(made.worktree.starts_with(office.shop().join(".worktrees")));
    }
    assert_eq!(office.run("shop", &["status", "--porcelain"]), "");
    let excludes = fs::read_to_string(office.shop().join(".git/info/exclude")).unwrap();
    assert_eq!(excludes.matches("\n.worktrees/\n").count(), 1, "{excludes}");
}

#[test]
fn what_cant_be_made_is_said_before_anything_is() {
    let office = Office::new();
    let refuses = |change: fn(&mut Wanted)| {
        let mut wanted = office.wants("feat/no");
        change(&mut wanted);
        office.refuses(&wanted)
    };
    assert_eq!(refuses(|it| it.branch = "bad..name".into()), "A branch name can’t hold “..”.");
    assert_eq!(refuses(|it| it.branch = " ".into()), "The task has no branch.");
    let unknown = refuses(|it| it.base = "mian".into());
    assert!(unknown.starts_with("No branch, tag or commit is called “mian” here."), "{unknown}");
    assert!(refuses(|it| it.base = "--orphan".into()).starts_with("No branch"), "no option");
    fs::create_dir(office.root.join("shop-wt-feat-no")).unwrap();
    let there = refuses(|_| ());
    assert!(there.ends_with("shop-wt-feat-no already exists."), "{there}");
    assert!(!office.has_branch("feat/no"));
    let all: Vec<_> = fs::read_dir(&office.root).unwrap().collect();
    assert_eq!(all.len(), 2, "the shop and the folder that was there");
}

/// A hook of the person's own that fails comes after the worktree was made.
#[cfg(unix)]
#[test]
fn a_step_that_fails_says_what_is_there_and_leaves_it() {
    use std::os::unix::fs::PermissionsExt as _;
    let office = Office::new();
    let hook = office.shop().join(".git/hooks/post-checkout");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho no such luck >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let said = office.refuses(&office.wants("feat/half"));
    let worktree = office.root.join("shop-wt-feat-half");
    assert!(said.contains("no such luck"), "{said}");
    assert!(said.contains("The branch feat/half was made, and is still there."), "{said}");
    let left = format!("What was made of the worktree is still at {}.", worktree.display());
    assert!(said.contains(&left), "{said}");
    assert!(office.has_branch("feat/half") && worktree.join("package.json").is_file());
}

#[test]
fn the_setups_files_come_in_and_what_cant_is_named() {
    let office = Office::new();
    fs::write(office.shop().join(".env"), "PORT=1\n").unwrap();
    let copy = vec![".env".into(), "missing.json".into()];
    let wanted = Wanted { copy, ..office.wants("feat/env") };
    let mut steps = Vec::new();
    let made = make(&office.git, None, &wanted, |it| steps.push(it)).unwrap();
    assert_eq!(steps, [Step::Worktree, Step::Copy]);
    assert_eq!(fs::read_to_string(made.worktree.join(".env")).unwrap(), "PORT=1\n");
    let lacks = made.lacks().unwrap();
    assert_eq!(lacks, "missing.json wasn’t copied: it isn't in the repository.");
}

/// Where the disk can clone they are there; where it can't, it is said and nothing copied.
#[test]
fn the_dependencies_are_cloned_or_it_is_said() {
    let office = Office::new();
    let package = office.shop().join("node_modules/left-pad");
    fs::create_dir_all(&package).unwrap();
    fs::write(package.join("index.js"), "module.exports = 1\n").unwrap();
    let wanted = Wanted { clones: true, ..office.wants("feat/deps") };
    let mut steps = Vec::new();
    let made = make(&office.git, Some(&office.disk), &wanted, |it| steps.push(it)).unwrap();
    assert_eq!(steps, [Step::Worktree, Step::Clone]);
    let is_there = made.worktree.join("node_modules/left-pad/index.js").is_file();
    assert_eq!(is_there, made.cloned.cloned == ["node_modules"], "{made:?}");
    assert_eq!(is_there, made.lacks().is_none(), "{made:?}");
    if cfg!(target_os = "macos") {
        assert!(is_there, "{made:?}");
    }
}

#[test]
fn how_far_a_branch_is_behind_is_said_of_the_last_fetch() {
    let behind_by = |count| Behind { upstream: "up/dev".into(), remote: "up".into(), count };
    assert_eq!(behind_by(0).note(), None);
    assert_eq!(behind_by(1).note().unwrap(), "1 commit behind up/dev, as of the last fetch.");
    assert_eq!(behind_by(12).note().unwrap(), "12 commits behind up/dev, as of the last fetch.");
    let office = Office::new();
    office.run(".", &["clone", "-q", "--bare", "shop", "origin.git"]);
    office.run(".", &["clone", "-q", "origin.git", "here"]);
    office.run(".", &["clone", "-q", "origin.git", "other"]);
    office.commits("other", "one");
    office.commits("other", "two");
    office.run("other", &["push", "-q", "origin", "main"]);
    let here = office.root.join("here");
    let before = behind(&office.git, &here, "main").unwrap();
    assert_eq!((before.upstream.as_str(), before.count), ("origin/main", 0), "nothing fetched yet");
    fetch(&office.git, &here, &before).unwrap();
    assert_eq!(behind(&office.git, &here, "main").unwrap().count, 2);
    for none in ["origin/main", "-x", ""] {
        assert_eq!(behind(&office.git, &here, none), None, "{none}");
    }
    let branches = Branches::read(&office.git, &here);
    assert_eq!(branches.local, ["main"]);
    assert!(branches.remote.contains(&"origin/main".to_owned()), "{branches:?}");
    for known in ["main", "origin/main", "HEAD", ""] {
        assert!(resolves(&office.git, &here, known), "{known}");
    }
    assert!(!resolves(&office.git, &here, "-x") && !resolves(&office.git, &here, "mian"));
    fs::rename(office.root.join("origin.git"), office.root.join("gone")).unwrap();
    let why = fetch(&office.git, &here, &before).unwrap_err();
    assert!(why.starts_with("Couldn’t fetch origin: "), "{why}");
}

#[test]
fn words_wait_until_the_agent_does() {
    const MOMENT: Duration = Duration::from_millis(400);
    let start = Instant::now();
    let look = Look { runs: true, asks: false, takes_a_paste: true, typed: 3, screen: "> " };
    let mut waits = Waits::new(start);
    let mut at = start;
    let mut see = |waits: &mut Waits, look: Look<'_>, after: Duration| {
        at += after;
        waits.look(look, at)
    };
    assert_eq!(see(&mut waits, Look { runs: false, ..look }, MOMENT), Sends::Wait);
    assert_eq!(see(&mut waits, Look { screen: " \n ", ..look }, SETTLES * 2), Sends::Wait);
    assert_eq!(see(&mut waits, Look { screen: "Loading", ..look }, MOMENT), Sends::Wait);
    assert_eq!(see(&mut waits, look, SETTLES * 2), Sends::Wait, "it changed just now");
    assert_eq!(see(&mut waits, look, MOMENT), Sends::Wait);
    assert_eq!(see(&mut waits, look, SETTLES), Sends::Deliver);
    // Whether the folder is trusted: that has all the time, and his Return is no word.
    let asks = Look { asks: true, ..look };
    assert_eq!(see(&mut waits, asks, Duration::from_secs(600)), Sends::Wait);
    let answered = Look { typed: 4, ..look };
    assert_eq!(see(&mut waits, answered, MOMENT), Sends::Wait);
    assert_eq!(see(&mut waits, answered, SETTLES), Sends::Deliver);
    // He was first.
    assert_eq!(see(&mut waits, Look { typed: 5, ..look }, MOMENT), Sends::Typed);
    // One whose own screen isn't up: a question of its may be about to come.
    let slow = Look { takes_a_paste: false, screen: "$ claude", ..look };
    let mut waits = Waits::new(start);
    for (after, step) in [(0, Sends::Wait), (9, Sends::Wait), (10, Sends::Deliver)] {
        assert_eq!(waits.look(slow, start + Duration::from_secs(after)), step, "{after}");
    }
    let mut waits = Waits::new(start);
    let shell = Look { runs: false, ..look };
    assert_eq!(waits.look(shell, start + Duration::from_secs(61)), Sends::Late);
    assert_eq!(typed(" fix it \n\n"), Some(" fix it"));
    assert_eq!(typed(" \n"), None);
}
