//! The roots of every checkout that a tab of the app is in: for the page that lists them and
//! for the switcher. The disk isn't gone through for others.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, Context, Entity, Task, WeakEntity};
use overterm_platform::checkout_of;
use overterm_terraform::backend::Identity;
use overterm_terraform::marked::Badge;
use overterm_terraform_run::session::Place;
use overterm_window::{Workspace, windows};

use crate::known::{Shared, Terraform};
use crate::reading::{Overview, name};

/// So many are read, those of the window that asks first.
const MOST: usize = 16;

/// A root is told by its checkout and its path there.
pub(crate) type Key = (PathBuf, String);

/// One root of a checkout, as it was a moment ago.
#[derive(Clone)]
pub(crate) struct OneRoot {
    pub overview: Arc<Overview>,
    /// The checkout's folder, as the panel knows it, and what it is called.
    pub top: PathBuf,
    pub checkout: String,
    /// The folders of the tabs that are in the checkout.
    pub folders: Arc<[PathBuf]>,
    pub path: String,
    pub place: Place,
    /// Where its state is.
    pub state: String,
    pub badge: Option<Badge>,
    identity: Option<Identity>,
    /// The other checkouts of these with a root on the same state.
    pub shares: Vec<String>,
}

impl OneRoot {
    pub fn key(&self) -> Key {
        (self.top.clone(), self.path.clone())
    }

    pub fn name(&self) -> String {
        name(&self.path)
    }

    pub fn workspace(&self) -> String {
        if self.place.workspace.is_empty() { "?".into() } else { name(&self.place.workspace) }
    }

    /// Whether all of what was typed is somewhere in what is said of it.
    pub fn is_meant(&self, typed: &str) -> bool {
        let badge = self.badge.map(|it| it.to_string()).unwrap_or_default();
        let said = [&self.checkout, &self.name(), &self.workspace(), &self.state, &badge];
        let said = said.map(|it| it.to_lowercase()).join(" ");
        typed.split_whitespace().all(|it| said.contains(&it.to_lowercase()))
    }
}

/// A checkout that was read. Of one that nobody can list there is no overview.
#[derive(Clone)]
struct One {
    top: PathBuf,
    overview: Option<Arc<Overview>>,
    roots: Vec<OneRoot>,
}

impl One {
    fn read(shared: &Shared, top: PathBuf, folders: Vec<PathBuf>) -> Self {
        let overview = Overview::read(shared, &top).map(Arc::new);
        let folders: Arc<[PathBuf]> = folders.into();
        let of = |overview: &Arc<Overview>, path: &str| {
            let root = overview.checkout.root(path).unwrap_or_default();
            let (backend, workspace) = (root.backend(), root.workspace.name());
            let both = backend.as_ref().zip(workspace);
            OneRoot {
                top: top.clone(),
                checkout: String::new(),
                folders: folders.clone(),
                path: path.to_owned(),
                place: overview.place(path, &root),
                state: match &backend {
                    Some(it) => it.summary(workspace.unwrap_or("default")),
                    None => "?".to_owned(),
                },
                badge: overview.badges.get(path).copied(),
                identity: both.and_then(|(it, name)| it.identity(name, &overview.folder(path))),
                shares: Vec::new(),
                overview: overview.clone(),
            }
        };
        let roots = overview.iter().flat_map(|it| it.list.roots().map(|row| of(it, &row.path)));
        let roots = roots.collect();
        Self { top, overview, roots }
    }
}

/// What checkouts are called: by their folder, and those that have the same name by what that
/// is in, too.
fn names(tops: &[&Path]) -> Vec<String> {
    let last = |it: &Path| it.file_name().map(|it| it.to_string_lossy().into_owned());
    let short: Vec<String> = tops.iter().map(|it| last(it).unwrap_or_default()).collect();
    let is_double = |name: &String| short.iter().filter(|it| *it == name).count() > 1;
    let name = |(top, short): (&&Path, &String)| match top.parent().and_then(last) {
        Some(above) if is_double(short) => format!("{above}/{short}"),
        _ => short.clone(),
    };
    tops.iter().zip(&short).map(name).map(|it| crate::reading::name(&it)).collect()
}

/// The roots of all, each with its checkout's name and with who else is on its state.
fn together(all: &[One]) -> Vec<OneRoot> {
    let tops: Vec<&Path> = all.iter().map(|it| &*it.top).collect();
    let names = names(&tops);
    let mut on: BTreeMap<&Identity, Vec<usize>> = BTreeMap::new();
    for (at, one) in all.iter().enumerate() {
        for identity in one.roots.iter().filter_map(|it| it.identity.as_ref()) {
            let who = on.entry(identity).or_default();
            if !who.contains(&at) {
                who.push(at);
            }
        }
    }
    let of = |at: usize, root: &OneRoot| {
        let who = root.identity.as_ref().and_then(|it| on.get(it));
        let others = who.into_iter().flatten().filter(|it| **it != at);
        let shares = others.map(|it| names[*it].clone()).collect();
        OneRoot { checkout: names[at].clone(), shares, ..root.clone() }
    };
    let all = all.iter().enumerate();
    all.flat_map(|(at, one)| one.roots.iter().map(move |it| (at, it)))
        .map(|(at, it)| of(at, it))
        .collect()
}

/// Where the tabs of all windows are, this one's first and its front tab's before them.
fn folders(window: &WeakEntity<Workspace>, cx: &App) -> Vec<PathBuf> {
    let of = |it: &Workspace| {
        let front = it.tabs().selected().into_iter().chain(it.tabs().iter());
        front.filter_map(|tab| tab.directory.clone()).collect::<Vec<_>>()
    };
    let own = window.upgrade().map(|it| of(it.read(cx))).unwrap_or_default();
    let others = windows(cx).into_iter().filter_map(|it| it.read(cx).ok().map(of));
    let mut seen = HashSet::new();
    let all = own.into_iter().chain(others.flatten());
    all.filter(|it| seen.insert(it.clone())).collect()
}

/// The checkouts that these folders are in, each with those of them that are.
fn checkouts(folders: Vec<PathBuf>, home: &Path) -> Vec<(PathBuf, Vec<PathBuf>)> {
    let mut all: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
    for folder in folders {
        let Some(top) = top_of(&folder, home) else { continue };
        match all.iter_mut().find(|it| it.0 == top) {
            Some(one) => one.1.push(folder),
            None => all.push((top, vec![folder])),
        }
    }
    all
}

/// The checkout that a folder is in. A folder in none is no place to look for roots: it may
/// be a whole disk.
pub(crate) fn top_of(folder: &Path, home: &Path) -> Option<PathBuf> {
    let top = checkout_of(folder, Some(home));
    top.join(".git").symlink_metadata().is_ok().then_some(top)
}

/// All that was read, for who shows it. It reads when it is told to, and never by itself.
pub(crate) struct Every {
    app: Entity<Terraform>,
    window: WeakEntity<Workspace>,
    pub roots: Vec<OneRoot>,
    /// How many checkouts these are of, and the names of those that have none.
    pub checkouts: usize,
    pub bare: Vec<String>,
    /// So many more are open, and weren't read.
    pub left: usize,
    /// Those that have more files than were looked at, and those that nobody can list.
    pub cut: Vec<String>,
    pub unlisted: Vec<String>,
    pub was_read: bool,
    reading: Option<Task<()>>,
    #[cfg(test)]
    pub reads: usize,
}

impl Every {
    pub fn new(app: &Entity<Terraform>, window: &WeakEntity<Workspace>) -> Self {
        Self {
            app: app.clone(),
            window: window.clone(),
            roots: Vec::new(),
            checkouts: 0,
            bare: Vec::new(),
            left: 0,
            cut: Vec::new(),
            unlisted: Vec::new(),
            was_read: false,
            reading: None,
            #[cfg(test)]
            reads: 0,
        }
    }

    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    pub fn stop(&mut self) {
        self.reading = None;
    }

    /// All of it anew. What is there stays until that is whole, and where nothing is, each
    /// checkout is there once it is read.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        if !self.app.read(cx).is_on {
            self.reading = None;
            return;
        }
        #[cfg(test)]
        {
            self.reads += 1;
        }
        let shared = self.app.read(cx).shared.clone();
        self.reading = Some(cx.spawn(async move |this, cx| {
            // By then no window is at work any more, and each says where its tabs are.
            let Ok(folders) = this.read_with(cx, |it, cx| folders(&it.window, cx)) else { return };
            let home = shared.home.clone();
            let background = cx.background_executor().clone();
            let mut found = background.spawn(async move { checkouts(folders, &home) }).await;
            let left = found.len().saturating_sub(MOST);
            found.truncate(MOST);
            let mut all = Vec::new();
            for (top, folders) in found {
                let shared = shared.clone();
                all.push(background.spawn(async move { One::read(&shared, top, folders) }).await);
                let shown = this.update(cx, |this, cx| {
                    if !this.was_read {
                        this.set(&all, left, cx);
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                (this.was_read, this.reading) = (true, None);
                this.set(&all, left, cx);
            });
        }));
        cx.notify();
    }

    fn set(&mut self, all: &[One], left: usize, cx: &mut Context<Self>) {
        let tops: Vec<&Path> = all.iter().map(|it| &*it.top).collect();
        let names = names(&tops);
        let which = |is_one: &dyn Fn(&One) -> bool| {
            let named = all.iter().zip(&names).filter(|it| is_one(it.0));
            named.map(|it| it.1.clone()).collect::<Vec<_>>()
        };
        self.cut = which(&|it| it.overview.as_ref().is_some_and(|it| it.list.is_cut));
        self.unlisted = which(&|it| it.overview.is_none());
        self.bare = which(&|it| it.roots.is_empty());
        (self.roots, self.checkouts, self.left) = (together(all), all.len(), left);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_checkouts_of_one_name_are_told_apart() {
        let tops = ["/work/shop", "/work/old/shop", "/work/net"].map(Path::new);
        assert_eq!(names(&tops), ["work/shop", "old/shop", "net"]);
    }

    #[test]
    fn a_folder_in_no_checkout_is_none() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().canonicalize().unwrap();
        std::fs::create_dir_all(home.join("shop/.git")).unwrap();
        std::fs::create_dir_all(home.join("shop/envs/dev")).unwrap();
        std::fs::create_dir_all(home.join("notes")).unwrap();
        let folders = ["shop/envs/dev", "notes", "shop"].map(|it| home.join(it));
        let found = checkouts(folders.to_vec(), &home);
        assert_eq!(
            found,
            [(home.join("shop"), vec![home.join("shop/envs/dev"), home.join("shop")])]
        );
    }
}
