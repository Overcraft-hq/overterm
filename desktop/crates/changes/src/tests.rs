//! Repositories of the tests' own, in an isolated run's home: never a person's.

use std::path::{Path, PathBuf};
use std::process::Command;

use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::{App, Folder, Platform};

use crate::read::Reader;

mod card;
mod marks;
mod pane;
mod read;
mod scope;

pub const APP: App = App { id: "overterm.test.changes", name: "Test", folder: "test-changes" };

/// A home with a repository, `shop`, on `main` with one commit.
pub struct Home {
    pub platform: Platform,
    pub processes: Processes,
}

impl Home {
    pub fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let it = Self { platform, processes };
        it.write("shop/README.md", "# Shop\n");
        it.write("shop/src/prices.rs", &numbered(1..=20));
        it.git(&["init", "--quiet", "--initial-branch=main"]);
        // The repository's own: git run by the pane reads no other.
        it.git(&["config", "user.name", "Test"]);
        it.git(&["config", "user.email", "test@example.com"]);
        it.git(&["add", "--all"]);
        it.git(&["commit", "--quiet", "--message=one"]);
        it
    }

    pub fn path(&self, path: &str) -> PathBuf {
        self.platform.folders().path(Folder::Home).join(path)
    }

    pub fn shop(&self) -> PathBuf {
        self.path("shop")
    }

    pub fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    pub fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.path(path)).unwrap()
    }

    pub fn git(&self, arguments: &[&str]) -> String {
        git_in(&self.shop(), &self.platform, arguments)
    }

    pub fn reader(&self) -> Reader {
        Reader::new(&self.processes, &self.platform.environment()).expect("git")
    }
}

pub fn git_in(folder: &Path, platform: &Platform, arguments: &[&str]) -> String {
    std::fs::create_dir_all(folder).unwrap();
    let home = platform.folders().path(Folder::Home);
    let ended = Command::new("git")
        .args(arguments)
        .current_dir(folder)
        .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", home)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ended.stderr);
    assert!(ended.status.success(), "git {arguments:?}: {said}");
    String::from_utf8_lossy(&ended.stdout).into_owned()
}

/// `line 1\n…line n\n`.
pub fn numbered(lines: std::ops::RangeInclusive<usize>) -> String {
    lines.map(|it| format!("line {it}\n")).collect()
}
