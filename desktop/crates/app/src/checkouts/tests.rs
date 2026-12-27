//! With the person's git, in repositories of the test's own.

use std::time::{Duration, Instant};

use futures::FutureExt as _;
use futures::channel::mpsc::UnboundedReceiver;
use overterm_git::program::environment_for_git;
use overterm_platform::process::{Cancel, Command, Run};

use super::*;
use crate::isolated;

struct Desk {
    checkouts: Checkouts,
    _platform: Platform,
}

impl Desk {
    fn new() -> Self {
        let launch = isolated();
        let environment = launch.platform.environment();
        let checkouts = Checkouts::new(&launch.platform, &launch.processes, environment);
        Self { checkouts, _platform: launch.platform }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.checkouts.home.join(path)
    }

    fn git(&self, folder: &str, arguments: &str) {
        let person = "-c user.name=T -c user.email=t@example.com -c commit.gpgsign=false";
        let git = Git::new(&self.checkouts.processes, &self.checkouts.environment).unwrap();
        let command = Command::new(git.path(), environment_for_git(&self.checkouts.environment))
            .args(person.split(' ').chain(arguments.split(' ')))
            .directory(self.at(folder));
        let ended = self.checkouts.processes.run(Run::new(command), &Cancel::new()).unwrap();
        let said = String::from_utf8_lossy(&ended.stderr);
        assert!(ended.succeeded(), "git {arguments}: {said}");
    }

    /// `code/shop` on `main` with a commit, and a worktree of it on `fix/cart`.
    fn shop(self) -> Self {
        std::fs::create_dir_all(self.at("code/shop/src/deep")).unwrap();
        self.git("code/shop", "init --quiet --initial-branch=main");
        self.git("code/shop", "commit --quiet --allow-empty -m one");
        self.git("code/shop", "worktree add --quiet -b fix/cart ../cart");
        self
    }

    fn listen(&self, folder: &str) -> Heard {
        let (tell, told) = mpsc::unbounded();
        let telling = self.checkouts.clone().tell(self.at(folder), tell);
        let (stop, stopped) = futures::channel::oneshot::channel::<()>();
        let thread = std::thread::spawn(move || {
            let telling = std::pin::pin!(telling.fuse());
            // Dropped, as a task is.
            futures::executor::block_on(futures::future::select(telling, stopped));
        });
        Heard { told, stop: Some(stop), thread: Some(thread) }
    }
}

struct Heard {
    told: UnboundedReceiver<Option<Checkout>>,
    stop: Option<futures::channel::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// The folder is free then, before it is deleted.
impl Drop for Heard {
    fn drop(&mut self) {
        self.stop = None;
        let _ = self.thread.take().map(std::thread::JoinHandle::join);
    }
}

impl Heard {
    /// What is told next, waited for.
    fn next(&mut self) -> Option<Checkout> {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            match self.told.try_recv() {
                Ok(told) => return told,
                Err(why) if why.is_closed() => panic!("there is more to tell"),
                Err(_) => assert!(Instant::now() < end, "told within 20 s"),
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn branch(&mut self) -> Option<String> {
        self.next().expect("a checkout").branch
    }

    /// Nothing else is told, by itself.
    fn ends(mut self) {
        self.thread.take().unwrap().join().unwrap();
        assert!(self.told.try_recv().is_err_and(|it| it.is_closed()));
    }
}

#[test]
fn a_folder_is_on_its_checkouts_branch_and_on_the_next_one() {
    let desk = Desk::new().shop();
    let mut heard = desk.listen("code/shop/src/deep");
    let on = |branch: &str| Checkout {
        top: desk.at("code/shop"),
        branch: Some(branch.into()),
        repository: Some("shop".into()),
    };
    assert_eq!(heard.next(), Some(on("main")));
    desk.git("code/shop", "switch --quiet -c feature/tabs");
    assert_eq!(heard.next(), Some(on("feature/tabs")));
    // A commit is no other branch, though git writes for it; at one is none.
    desk.git("code/shop", "commit --quiet --allow-empty -m two");
    desk.git("code/shop", "checkout --quiet --detach");
    assert_eq!(heard.branch(), None);
    desk.git("code/shop", "switch --quiet main");
    assert_eq!(heard.branch().as_deref(), Some("main"));
}

#[test]
fn a_worktree_has_a_branch_of_its_own() {
    let desk = Desk::new().shop();
    let mut heard = desk.listen("code/cart");
    let first = heard.next().unwrap();
    let (branch, repository) = (Some("fix/cart".into()), Some("shop".into()));
    assert_eq!(first, Checkout { top: desk.at("code/cart"), branch, repository });
    desk.git("code/shop", "switch --quiet -c other");
    desk.git("code/cart", "switch --quiet -c fix/basket");
    assert_eq!(heard.branch().as_deref(), Some("fix/basket"));
}

#[test]
fn a_repository_without_a_commit_has_a_branch() {
    let desk = Desk::new();
    std::fs::create_dir_all(desk.at("new")).unwrap();
    desk.git("new", "init --quiet --initial-branch=trunk");
    assert_eq!(desk.listen("new").branch().as_deref(), Some("trunk"));
}

#[test]
fn where_there_is_no_checkout_nothing_is_followed() {
    let desk = Desk::new();
    // The dotfiles' own repository makes no checkout of all that is there.
    desk.git("", "init --quiet");
    std::fs::create_dir_all(desk.at("plain")).unwrap();
    for folder in ["plain", "", "gone"] {
        let mut heard = desk.listen(folder);
        assert_eq!(heard.next(), None, "{folder}");
        heard.ends();
    }
}

#[test]
fn a_checkout_that_is_deleted_is_on_nothing() {
    let desk = Desk::new().shop();
    let mut heard = desk.listen("code/cart");
    assert_eq!(heard.branch().as_deref(), Some("fix/cart"));
    desk.git("code/shop", "worktree remove --force ../cart");
    assert_eq!(heard.branch(), None);
}
