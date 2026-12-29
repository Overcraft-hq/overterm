//! The page over a home of a test's own, with a repository and a worktree in it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext, WeakEntity, px, size};
use overterm_activity::made::Computer;
use overterm_activity::sampler::Sampler;
use overterm_disk::space::{Space, Volume};
use overterm_layout::TabId;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::{App, Folder, Platform};
use overterm_window::{ChromeTheme, Tone};

use crate::known::{OfTab, Tabs};
use crate::making::{At, Row};
use crate::page::{DiskPage, Scope, Wishes};
use crate::reads::Reads;
use crate::rows::Section;

mod doing;
mod folders;
mod lists;
mod more;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

pub fn theme(dark: bool) -> ChromeTheme {
    let (ground, text) = (Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
    if dark { ChromeTheme::of(ground, text) } else { ChromeTheme::of(Tone::WHITE, ground) }
}

/// A home with a repository, `shop`, and a worktree of it, `prices`.
pub struct Home {
    pub platform: Platform,
    pub processes: Processes,
}

pub const APP: App = App { id: "overterm.test.disk-page", name: "Test", folder: "test-disk-page" };

impl Home {
    pub fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let it = Self { platform, processes };
        let shop = it.path("code/shop");
        it.write("code/shop/.gitignore", b"node_modules/\ntarget/\n");
        it.write("code/shop/package.json", b"{}");
        it.write("code/shop/Cargo.toml", b"[package]\nname = \"shop\"\n");
        it.write("code/shop/src/main.rs", b"fn main() {}\n");
        it.write("code/shop/src/picture", &[4; 1_100_000]);
        it.git(&shop, &["init", "--quiet", "--initial-branch=main"]);
        it.git(&shop, &["add", "--all"]);
        let who = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
        it.git(&shop, &[&who[..], &["commit", "--quiet", "--message=one"]].concat());
        let prices = it.path("code/prices");
        let prices = prices.to_str().unwrap();
        it.git(&shop, &["worktree", "add", "--quiet", "-b", "fix/prices", prices]);
        // Under a mebibyte a folder isn’t told apart from its parent.
        it.write("code/shop/node_modules/left/index.js", &[7; 1_300_000]);
        it.write("code/shop/target/debug/shop", &[1; 2_400_000]);
        it.write("code/prices/target/debug/shop", &[2; 1_200_000]);
        it
    }

    pub fn path(&self, path: &str) -> PathBuf {
        self.platform.folders().path(Folder::Home).join(path)
    }

    /// As the page knows it: without a link on the way.
    pub fn real(&self, path: &str) -> PathBuf {
        use overterm_disk::system::Files as _;
        overterm_disk::system::Computer.real(&self.path(path)).unwrap()
    }

    pub fn write(&self, path: &str, bytes: &[u8]) {
        let path = self.path(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn git(&self, folder: &Path, arguments: &[&str]) {
        let nothing = self.path("no-config");
        let goes = || {
            let ended = Command::new("git")
                .args(arguments)
                .current_dir(folder)
                .env("GIT_CONFIG_GLOBAL", &nothing)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("HOME", self.platform.folders().path(Folder::Home))
                .status();
            ended.unwrap().success()
        };
        // On Windows whatever scans a new file keeps git from it for a moment.
        let again = || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            goes()
        };
        let is_done = goes() || (cfg!(windows) && arguments[0] == "add" && (again() || again()));
        assert!(is_done, "git {arguments:?}");
    }

    pub fn reads(&self, cx: &mut gpui::App) -> Reads {
        let sampler = Sampler::made(&Computer::new(overterm_activity::process::Os::HERE), || {});
        let reads = Reads::new(&self.platform, &self.processes, sampler, |_| false, cx);
        reads.guard.make_up(vec![volume(210)]);
        reads
    }

    pub fn tab(&self, title: &str, path: &str, branch: &str) -> OfTab {
        OfTab {
            id: TabId::new(),
            title: title.into(),
            group: None,
            top: self.path(path),
            branch: Some(branch.into()),
            agent: None,
            is_running: false,
        }
    }
}

pub fn volume(gigabytes: u64) -> Volume {
    let gb = 1_000_000_000;
    let space = Space { available: gigabytes * gb, total: 500 * gb, plain: None };
    Volume { id: 1, name: Some("Disk".into()), space, patient: None }
}

pub fn wishes() -> Rc<dyn Fn(&gpui::App) -> Wishes> {
    Rc::new(|_| Wishes::default())
}

pub struct Stage<'a> {
    pub page: Entity<DiskPage>,
    pub home: Home,
    pub cx: &'a mut VisualTestContext,
}

/// One tab, in `shop`.
pub fn open(cx: &mut TestAppContext) -> Stage<'_> {
    let home = Home::new();
    let tabs = Tabs { all: vec![home.tab("web", "code/shop", "main")], is_waiting: false };
    open_with(home, tabs, Some("code/shop"), wishes(), cx)
}

pub fn open_with<'a>(
    home: Home,
    tabs: Tabs,
    front: Option<&str>,
    wishes: Rc<dyn Fn(&gpui::App) -> Wishes>,
    cx: &'a mut TestAppContext,
) -> Stage<'a> {
    // A reading is a thread's, which a test's clock doesn't know.
    cx.executor().allow_parking();
    let reads = cx.update(|cx| home.reads(cx));
    let front = front.map(|it| home.path(it));
    let (page, cx) = cx.add_window_view(|window, cx| {
        let nowhere = WeakEntity::new_invalid();
        let mut page =
            DiskPage::new(reads, Rc::new(doing::Hand::default()), nowhere, wishes, window, cx);
        page.made_up = Some((tabs, front));
        page.apply(&theme(true), cx);
        page
    });
    cx.simulate_resize(size(px(1_200.0), px(760.0)));
    page.update_in(cx, |it, window, cx| {
        window.focus(&it.focus, cx);
        it.set_shown(true, cx);
    });
    cx.run_until_parked();
    Stage { page, home, cx }
}

impl Stage<'_> {
    pub fn until(&mut self, mut is_so: impl FnMut(&mut Self) -> bool) {
        let begun = Instant::now();
        while !is_so(self) {
            let (is_late, says) = (begun.elapsed().as_secs() >= 30, self.said());
            assert!(
                !is_late,
                "in vain: {says:?} {:?} {:#?}",
                self.cx.pending_prompt(),
                self.names()
            );
            std::thread::sleep(Duration::from_millis(5));
            self.cx.run_until_parked();
        }
    }

    pub fn read<R>(&mut self, read: impl FnOnce(&DiskPage) -> R) -> R {
        self.page.read_with(self.cx, |it, _| read(it))
    }

    pub fn names(&mut self) -> Vec<String> {
        self.read(|it| it.made().map(|it| it.rows.iter().map(name).collect()).unwrap_or_default())
    }

    pub fn press(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    pub fn said(&mut self) -> Option<String> {
        self.read(|it| it.says().cloned())
    }

    /// Every checkout in sight is read.
    pub fn until_read(&mut self) {
        self.until(|it| {
            it.read(|it| {
                let is_read = |row: &Row| match row {
                    Row::Checkout(row) => row.figures.is_some() && !row.is_reading,
                    Row::Tool(_) | Row::Folder(_) | Row::Grew(_) => true,
                };
                it.made().is_some_and(|it| !it.rows.is_empty() && it.rows.iter().all(is_read))
            })
        });
    }

    pub fn choose(&mut self, name: &str) {
        self.page.update(self.cx, |it, cx| {
            let made = it.made().unwrap();
            let row = made.rows.iter().find(|it| self::name(it).trim() == name);
            let at: At = row.unwrap_or_else(|| panic!("no {name}")).at();
            it.part_mut().listing.chosen.one(at);
            cx.notify();
        });
        self.cx.run_until_parked();
    }

    pub fn tell(&mut self, tabs: Tabs, front: Option<&str>) {
        let front = front.map(|it| self.home.path(it));
        self.page.update(self.cx, |it, cx| {
            it.made_up = Some((tabs, front));
            it.gather(cx);
        });
        self.cx.run_until_parked();
    }
}

pub fn name(row: &Row) -> String {
    match row {
        Row::Checkout(row) if row.checkout.is_none() => {
            format!("{} {}", if row.is_folded { "+" } else { "-" }, row.name)
        }
        Row::Checkout(row) => format!("  {}", row.name),
        Row::Tool(row) => row.cache.name.clone(),
        Row::Folder(it) => it.row.name.clone(),
        Row::Grew(line) => line.name.clone(),
    }
}

pub fn section(stage: &mut Stage<'_>) -> Section {
    stage.read(|it| it.section)
}

pub fn scope(stage: &mut Stage<'_>) -> Scope {
    stage.read(|it| it.scope.clone())
}

pub fn wanted(stage: &mut Stage<'_>) -> HashSet<PathBuf> {
    stage.read(DiskPage::wanted)
}
