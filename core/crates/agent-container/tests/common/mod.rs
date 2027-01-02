//! A repository with a worktree beside it, made by the git of this computer and read by
//! no settings but its own.
#![allow(dead_code, reason = "each test of it uses a part")]

use std::path::{Path, PathBuf};

use overterm_agent_container::network::Network;
use overterm_agent_container::spec::{Limits, Spec};
use overterm_agent_container::{Checkout, IMAGE, NAME, Store};
use overterm_git::program::Git;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Folder, Platform};

const APP: App = App { id: "overterm.test.container", name: "Test", folder: "test-container" };

pub struct Place {
    _platform: Platform,
    pub root: PathBuf,
    pub repository: PathBuf,
    pub worktree: PathBuf,
    pub git: Git,
}

pub fn place() -> Place {
    let platform = Platform::isolated(APP).unwrap();
    let root = platform.folders().path(Folder::Home).join("code");
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let (repository, worktree) = (root.join("shop"), root.join("shop-x"));
    std::fs::create_dir(&repository).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let git = Git::new(&processes, &platform.environment()).expect("git is here");
    let place = Place { _platform: platform, root, repository, worktree, git };
    place.run(&place.repository, &["init", "-q", "-b", "main"]);
    std::fs::write(place.repository.join("a"), "1").unwrap();
    place.run(&place.repository, &["add", "."]);
    place.run(&place.repository, &["commit", "-q", "-m", "one"]);
    let to = place.worktree.to_str().unwrap();
    place.run(&place.repository, &["worktree", "add", "-q", "-b", "feat/x", to]);
    place
}

impl Place {
    pub fn run(&self, folder: &Path, words: &[&str]) -> String {
        let who =
            ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
        let all: Vec<&str> = who.iter().chain(words).copied().collect();
        let said = self.git.run(folder, &all, &Cancel::new());
        said.unwrap_or_else(|why| panic!("{words:?}: {why}")).text
    }

    pub fn support(&self) -> PathBuf {
        self.root.join("support")
    }

    pub fn store(&self) -> Store {
        Store::new(&self.support())
    }

    pub fn checkout(&self) -> Checkout {
        Checkout::read(&self.git, &self.worktree).unwrap()
    }

    pub fn spec(&self, network: Network) -> Spec {
        let name = format!("{NAME}-shop-feat-x");
        let text = |it: &Path| it.to_str().unwrap().to_owned();
        Spec {
            image: IMAGE.into(),
            checkout: self.checkout(),
            task: "feat/x".into(),
            identity: None,
            tools: text(&self.store().tools(&name).unwrap()),
            limits: Limits::of(None, None),
            ports: vec![3000],
            network,
            owner: overterm_agent_container::store::owner(&self.support()),
            home: text(&self.root.join("home")),
            name,
        }
    }
}
