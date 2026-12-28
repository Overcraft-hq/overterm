//! Whether something comes to a checkout that terraform-ls would start: heard of as long as
//! a server may run there, so that one can be ended before it does.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures::channel::mpsc::{self, UnboundedSender};
use futures::{FutureExt as _, StreamExt as _};
use gpui::Context;
use overterm_platform::checkout_of;
use overterm_platform::watch::{Change, Detail, Watch, Watcher};
use overterm_terraform::carried::Carried;

use super::Terraforms;
use crate::checkouts::own_folder;

/// A folder that can't be followed, or not all of it, is looked at so often.
const DEAF: Duration = Duration::from_secs(60);

/// A server without a text goes on for 5 minutes (`overterm_lsp::Limits`): what comes
/// is heard as long.
const IDLE: Duration = Duration::from_secs(6 * 60);

/// Clones are the same one.
#[derive(Clone)]
pub(super) struct Follows {
    watchers: Arc<Mutex<HashMap<PathBuf, Option<Watcher>>>>,
    known: Arc<Mutex<HashMap<PathBuf, Known>>>,
    tells: UnboundedSender<PathBuf>,
    home: PathBuf,
}

#[derive(Default)]
struct Known {
    carried: Option<Carried>,
    /// Not all that changes is told.
    is_deaf: bool,
}

impl Follows {
    pub fn new(home: &Path, cx: &mut Context<Terraforms>) -> Self {
        let (tells, mut told) = mpsc::unbounded::<PathBuf>();
        let home = home.canonicalize().unwrap_or_else(|_| home.to_owned());
        let follows = Self { watchers: Arc::default(), known: Arc::default(), tells, home };
        let known = follows.known.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let mut roots = BTreeSet::new();
                futures::select_biased! {
                    root = told.next() => match root {
                        Some(root) => _ = roots.insert(root),
                        None => return,
                    },
                    () = cx.background_executor().timer(DEAF).fuse() => {
                        let known = lock(&known);
                        roots.extend(known.iter().filter(|it| it.1.is_deaf).map(|it| it.0.clone()));
                    }
                }
                roots.extend(std::iter::from_fn(|| told.try_recv().ok()));
                let looks = this.update(cx, |it, cx| {
                    roots.into_iter().for_each(|root| it.look_again(root, None, cx));
                });
                if looks.is_err() {
                    return;
                }
            }
        })
        .detach();
        follows
    }

    /// From when this returns. It goes through every folder on Linux: not for the
    /// interface's thread.
    pub fn follow(&self, root: &Path) {
        let mut watchers = lock(&self.watchers);
        if watchers.contains_key(root) {
            return;
        }
        // Never all that the person has.
        let is_the_persons = root.canonicalize().is_ok_and(|it| self.home.starts_with(it));
        let watcher = if is_the_persons { None } else { self.watcher(root) };
        lock(&self.known).entry(root.to_owned()).or_default().is_deaf = watcher.is_none();
        watchers.insert(root.to_owned(), watcher);
    }

    fn watcher(&self, root: &Path) -> Option<Watcher> {
        let mut watch = Watch::new(root, Detail::Files).skipping(is_skipped);
        // What git has is in its index, which may be elsewhere.
        if let Some(own) = own_folder(&checkout_of(root, None)) {
            watch = watch.and(own);
        }
        let (known, tells, root) = (self.known.clone(), self.tells.clone(), root.to_owned());
        let hear = move |changes: Vec<Change>| {
            let is_new = {
                let mut known = lock(&known);
                let known = known.entry(root.clone()).or_default();
                known.is_deaf |= changes
                    .iter()
                    .any(|it| matches!(it, Change::Unwatched { .. } | Change::RootGone(_)));
                changes.iter().any(|it| match it {
                    Change::Item(item) => matters(&item.path, known.carried.as_ref()),
                    _ => true,
                })
            };
            if is_new {
                let _ = tells.unbounded_send(root.clone());
            }
        };
        Watcher::start(watch, hear).ok()
    }

    /// What was found there last, wherever its files are.
    pub fn knows(&self, root: &Path, carried: Option<&Carried>) {
        lock(&self.known).entry(root.to_owned()).or_default().carried = carried.cloned();
    }

    /// All but `kept`. It may wait for one that is being started.
    fn let_go(&self, kept: &BTreeSet<PathBuf>) {
        let mut watchers = lock(&self.watchers);
        let gone: Vec<_> = watchers.extract_if(|root, _| !kept.contains(root)).collect();
        gone.iter().for_each(|it| _ = lock(&self.known).remove(&it.0));
    }
}

impl Terraforms {
    /// A file is closed: where it was the last, nothing is followed once its server is gone.
    pub(super) fn let_go_later(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(IDLE).await;
            let Ok((kept, follows)) = this.update(cx, |it, cx| {
                it.panes.retain(|it| it.upgrade().is_some());
                (it.open_roots(cx), it.follows.clone())
            }) else {
                return;
            };
            cx.background_executor().spawn(async move { follows.let_go(&kept) }).await;
            // One may have been opened there in between.
            let _ = this.update(cx, |it, cx| {
                for root in it.open_roots(cx) {
                    let follows = it.follows.clone();
                    let of = root.clone();
                    let begins = cx.background_executor().spawn(async move {
                        let is_new = !lock(&follows.watchers).contains_key(&of);
                        follows.follow(&of);
                        is_new
                    });
                    cx.spawn(async move |this, cx| {
                        if begins.await {
                            let _ = this.update(cx, |it, cx| it.look_again(root, None, cx));
                        }
                    })
                    .detach();
                }
            });
        })
        .detach();
    }

    /// The folders that the servers of open files are started for.
    fn open_roots(&self, cx: &gpui::App) -> BTreeSet<PathBuf> {
        let of = |pane: gpui::Entity<overterm_editor::EditorPane>| {
            self.served.get(pane.read(cx).file()?.parent()?)?.root.clone()
        };
        self.panes.iter().filter_map(gpui::WeakEntity::upgrade).filter_map(of).collect()
    }
}

/// Git's own store, and other people's packages: a provider is in neither.
fn is_skipped(folder: &Path) -> bool {
    let name = folder.file_name().unwrap_or_default();
    let is_gits = folder.parent().and_then(Path::file_name).is_some_and(|it| it == ".git");
    name == "node_modules" || is_gits && ["objects", "logs", "lfs"].iter().any(|it| name == *it)
}

/// Whether it may be of a provider that git has: by its name, by git's list of its files, or
/// as one of those that were found, wherever a link leads.
fn matters(path: &Path, carried: Option<&Carried>) -> bool {
    let names = || path.components().map(|it| it.as_os_str().to_string_lossy().to_lowercase());
    let is_named = |it: String| it.starts_with(".terraform") || it.starts_with("terraform.d");
    let is_index =
        path.file_name().is_some_and(|it| it == "index") && names().any(|it| it == ".git");
    let whole = path.display().to_string();
    let is_known = carried.is_some_and(|it| it.files.iter().any(|it| it.starts_with(&whole)));
    is_index || is_known || names().any(is_named)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_may_be_a_provider_is_looked_at_again_for() {
        for path in [
            "/shop/live/.terraform/providers/x/provider",
            "/shop/live/.Terraform",
            "/shop/terraform.d/plugins/x",
            "/shop/.git/index",
            "/shop/.git/worktrees/new/index",
        ] {
            assert!(matters(path.as_ref(), None), "{path}");
        }
        for path in ["/shop/live/main.tf", "/shop/index", "/shop/.git/HEAD"] {
            assert!(!matters(path.as_ref(), None), "{path}");
        }
        let mut carried = Carried::default();
        carried.files.insert("/shop/bin/provider 100755 (3, None)".to_owned());
        assert!(matters("/shop/bin/provider".as_ref(), Some(&carried)), "a link leads to it");
        assert!(matters("/shop/bin".as_ref(), Some(&carried)), "its folder was moved");
        assert!(!matters("/shop/docs".as_ref(), Some(&carried)));
        assert!(is_skipped("/shop/.git/objects".as_ref()) && !is_skipped("/shop/objects".as_ref()));
    }
}
