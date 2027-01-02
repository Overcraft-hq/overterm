//! A worktree taken away, put away and made again, in a repository of the test's own.

use std::fs;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use overterm_git::program::Git;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Folder, Platform, real_path};
use overterm_tasks::compare::Changed;
use overterm_tasks::fields::Location;
use overterm_tasks::making::{Wanted, have_room, settled};
use overterm_tasks::removing::{Losses, Removed, remove};
use overterm_tasks::{Task, archive};

const APP: App = App { id: "overterm.test.removing", name: "Test", folder: "test-removing" };

struct Office {
    _platform: Platform,
    root: PathBuf,
    git: Git,
}

impl Office {
    /// A repository with one commit on `main`, and a worktree `shop-fix` on `fix`.
    fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        // As git says it: through no link, and by no short name of Windows'.
        let home = real_path(platform.folders().path(Folder::Home)).unwrap();
        let root = home.join("work");
        fs::create_dir_all(root.join("shop")).unwrap();
        let mut environment = platform.environment();
        environment.set("GIT_CONFIG_NOSYSTEM", "1");
        for who in ["AUTHOR", "COMMITTER"] {
            environment.set(format!("GIT_{who}_NAME"), "Somebody");
            environment.set(format!("GIT_{who}_EMAIL"), "somebody@example.test");
        }
        let processes = Processes::new(Guard::Nobody).unwrap();
        let git = Git::new(&processes, &environment).unwrap();
        let office = Self { _platform: platform, root, git };
        office.run("shop", &["init", "-q", "-b", "main"]);
        office.write("shop", ".gitignore", ".env\n");
        office.write("shop", "a.txt", "one\n");
        office.commit("shop", "first");
        office.run("shop", &["worktree", "add", "-q", "-b", "fix", "../shop-fix"]);
        office
    }

    fn run(&self, checkout: &str, arguments: &[&str]) -> String {
        let said = self.git.run(&self.root.join(checkout), arguments, &Cancel::new());
        said.unwrap().text.trim().to_owned()
    }

    fn write(&self, checkout: &str, file: &str, text: &str) {
        fs::write(self.root.join(checkout).join(file), text).unwrap();
    }

    fn commit(&self, checkout: &str, message: &str) {
        self.run(checkout, &["add", "-A"]);
        self.run(checkout, &["commit", "-q", "-m", message]);
    }

    fn shop(&self) -> PathBuf {
        self.root.join("shop")
    }

    fn fix(&self) -> PathBuf {
        self.root.join("shop-fix")
    }

    fn losses(&self) -> Losses {
        Losses::read(&self.git, &self.shop(), &self.fix()).unwrap()
    }

    fn has_branch(&self, name: &str) -> bool {
        !self.run("shop", &["branch", "--list", name]).is_empty()
    }
}

fn names(all: &[overterm_tasks::removing::Lost]) -> Vec<&str> {
    all.iter().map(|it| it.path.as_str()).collect()
}

#[test]
fn a_clean_one_goes_and_its_branch_stays() {
    let office = Office::new();
    office.write("shop-fix", ".env", "A=1\n");
    office.write("shop-fix", "b.txt", "two\n");
    office.commit("shop-fix", "second");
    let losses = office.losses();
    assert!(losses.is_empty());
    assert_eq!((losses.title().as_str(), losses.verb()), ("Remove worktree “fix”?", "Remove"));
    let detail = losses.detail();
    assert!(detail.contains("The branch fix is kept, and with it 1 commit that is on no other"));
    assert!(detail.ends_with("What git ignores there goes too."), "{detail}");
    assert_eq!(remove(&office.git, &losses), Ok(Removed::Gone));
    assert!(!office.fix().exists() && office.has_branch("fix"));
}

#[test]
fn what_is_nowhere_else_is_named() {
    let office = Office::new();
    office.write("shop-fix", "a.txt", "two\n");
    for name in ["n1", "n2", "n3", "n4", "n5", "n6"] {
        office.write("shop-fix", name, name);
    }
    let losses = office.losses();
    assert_eq!(names(&losses.changed), ["a.txt"]);
    assert_eq!(losses.untracked.len(), 6);
    assert_eq!((losses.title().as_str(), losses.verb()), ("Force-remove “fix”?", "Force Remove"));
    let detail = losses.detail();
    assert!(detail.contains("• 1 file changed and not committed: a.txt"), "{detail}");
    let new = "• 6 files that git doesn’t know: n1, n2, n3, n4, n5 and 1 more";
    assert!(detail.contains(new), "{detail}");
    assert_eq!(remove(&office.git, &losses), Ok(Removed::Gone));
    assert!(!office.fix().exists());
}

#[test]
fn commits_on_no_branch_are_lost_too() {
    let office = Office::new();
    office.run("shop-fix", &["checkout", "-q", "--detach"]);
    assert!(office.losses().is_empty(), "main has its commit");
    office.write("shop-fix", "a.txt", "two\n");
    office.commit("shop-fix", "on nothing");
    let losses = office.losses();
    assert_eq!(losses.commits.len(), 1);
    let detail = losses.detail();
    assert!(detail.contains("It is on no branch.") && detail.contains("• 1 commit: "), "{detail}");
    assert!(detail.contains("on nothing"), "{detail}");
    // Another commit isn't the one that was told of.
    office.write("shop-fix", "a.txt", "three\n");
    office.commit("shop-fix", "after the question");
    let Ok(Removed::Another(more)) = remove(&office.git, &losses) else { panic!("it went") };
    assert_eq!(more.commits.len(), 2);
    office.run("shop-fix", &["tag", "kept"]);
    assert!(office.losses().is_empty(), "a tag has them");
}

/// The person said yes to what he read, and an agent went on meanwhile.
#[test]
fn what_came_after_the_question_is_asked_about() {
    let office = Office::new();
    let clean = office.losses();
    office.write("shop-fix", "new.txt", "written since");
    let Ok(Removed::Another(told)) = remove(&office.git, &clean) else { panic!("it went") };
    assert_eq!(names(&told.untracked), ["new.txt"]);
    // The same file with more in it is more than was told.
    office.write("shop-fix", "new.txt", "written since, and again");
    let Ok(Removed::Another(more)) = remove(&office.git, &told) else { panic!("it went") };
    assert!(office.fix().join("new.txt").exists());
    // Less than was told is nothing to ask about.
    office.write("shop-fix", "other.txt", "1");
    let both = office.losses();
    fs::remove_file(office.fix().join("other.txt")).unwrap();
    assert_eq!(names(&more.untracked), ["new.txt"]);
    assert_eq!(remove(&office.git, &both), Ok(Removed::Gone));
}

#[test]
fn what_is_never_removed() {
    let office = Office::new();
    let read = |path: &Path| Losses::read(&office.git, &office.shop(), path).unwrap_err();
    assert!(read(&office.shop()).contains("never removed"));
    assert!(read(&office.root.join("else")).contains("isn’t one of"));
    office.run("shop", &["worktree", "lock", "../shop-fix"]);
    assert!(read(&office.fix()).contains("It is locked"));
    office.run("shop", &["worktree", "unlock", "../shop-fix"]);
    // Without its own `.git` nothing can be told of it.
    let link = fs::read(office.fix().join(".git")).unwrap();
    fs::remove_file(office.fix().join(".git")).unwrap();
    read(&office.fix());
    fs::write(office.fix().join(".git"), link).unwrap();
    // One that isn't there has nothing that could be told of either.
    fs::rename(office.fix(), office.root.join("away")).unwrap();
    let why = read(&office.fix());
    assert!(why.contains("deleted already") || why.contains("can’t be reached"), "{why}");
    assert!(office.has_branch("fix") && office.root.join("away").exists());
}

#[test]
fn a_task_is_put_away_and_made_again() {
    let office = Office::new();
    let (shop, fix) = (office.shop(), office.fix());
    office.write("shop-fix", "a.txt", "two\n");
    let why = archive::commit(&office.git, &shop, &fix, false, "x").unwrap_err();
    assert!(why.contains("1 file not committed"), "{why}");
    assert!(archive::clear(&office.git, &shop, &fix).is_err() && fix.exists());
    let (head, is_new) = archive::commit(&office.git, &shop, &fix, true, "Work\n\nMore").unwrap();
    assert!(is_new);
    assert_eq!(office.run("shop", &["rev-parse", "fix"]), head);
    let again = archive::commit(&office.git, &shop, &fix, false, "x").unwrap();
    assert_eq!(again, (head, false));
    archive::clear(&office.git, &shop, &fix).unwrap();
    assert!(!fix.exists());
    let task = Task::new(&fix, &shop, "fix", Timestamp::UNIX_EPOCH);
    // Something else is where it was.
    fs::create_dir(&fix).unwrap();
    let place = archive::restore(&office.git, &task).unwrap();
    assert_eq!(place, office.root.join("shop-fix-2"));
    assert_eq!(fs::read_to_string(place.join("a.txt")).unwrap().trim(), "two");
    let gone = Task::new(&fix, &shop, "nowhere", Timestamp::UNIX_EPOCH);
    assert!(archive::restore(&office.git, &gone).unwrap_err().contains("isn’t in shop"));
}

#[test]
fn what_each_changed_since_its_base() {
    let office = Office::new();
    let read = |base: &str| Changed::read(&office.git, &office.fix(), base);
    assert_eq!(read("main"), Some(Changed::default()));
    office.write("shop-fix", "a.txt", "one\ntwo\n");
    office.commit("shop-fix", "second");
    office.write("shop-fix", "a.txt", "two\n");
    office.write("shop-fix", "new.txt", "1\n2\n3");
    assert_eq!(read("main"), Some(Changed { files: 2, added: 4, removed: 1 }));
    assert_eq!((read("nothing"), read("--all"), read("")), (None, None, None));
}

#[test]
fn several_begin_at_one_place_or_not_at_all() {
    let office = Office::new();
    let wanted = |branch: &str| Wanted {
        repository: office.shop(),
        branch: branch.into(),
        base: "main".into(),
        location: Location::Beside,
        copy: Vec::new(),
        clones: false,
    };
    assert_eq!(have_room(&office.git, &[wanted("x-claude"), wanted("x-codex")]), Ok(()));
    let why = have_room(&office.git, &[wanted("x-claude"), wanted("fix")]).unwrap_err();
    // Its folder is there too: whichever is said, nothing was made.
    assert!(why.words().contains("already exists"), "{}", why.words());
    office.run("shop", &["branch", "x-codex"]);
    let why = have_room(&office.git, &[wanted("x-claude"), wanted("x-codex")]).unwrap_err();
    assert!(why.words().contains("Try with… makes new branches"), "{}", why.words());
    assert!(!office.has_branch("x-claude"));
    let head = office.run("shop", &["rev-parse", "HEAD"]);
    assert_eq!(settled(&office.git, &office.shop(), ""), head);
    assert_eq!(settled(&office.git, &office.shop(), "HEAD"), head);
    assert_eq!(settled(&office.git, &office.shop(), "main"), "main");
}
