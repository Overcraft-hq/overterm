//! One vault: its tree and its index, read off the interface's thread and kept
//! as the disk has them while somebody shows it. While nobody does, nothing is
//! read and nothing followed.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui::{Context, Entity, EntityId, Task};
use overterm_notes::index::{Index, Update};
use overterm_notes::vault::{Tree, Vault};
use overterm_platform::Platform;
use overterm_platform::watch::{Change, Following, Reach, Watchers};

/// A program that writes a file writes several times.
const MOMENT: Duration = Duration::from_millis(150);
/// Between two readings of a vault that goes on changing, at least this many
/// times as long as one takes.
const REST: u32 = 5;
const LONGEST: Duration = Duration::from_secs(5);

/// What the watcher's thread says.
enum News {
    Changed,
    Lost(String),
}

struct Hearing {
    /// None until it follows.
    following: Option<Following>,
    _starting: Task<()>,
    _hearing: Task<()>,
}

/// What came of a reading.
struct Found {
    vault: Vault,
    tree: Tree,
    update: Update,
}

pub struct Book {
    root: PathBuf,
    /// The checkout whose `docs/` it is; none for the person's own vault.
    checkout: Option<PathBuf>,
    platform: Platform,
    /// As they were at the last reading; none before the first.
    pub vault: Option<Arc<Vault>>,
    pub tree: Option<Tree>,
    /// Shared with whoever reads it off this thread.
    pub index: Arc<Index>,
    /// Why there is nothing to show.
    pub problem: Option<String>,
    /// Why changes aren't heard of.
    pub deaf: Option<String>,
    pub(crate) shown: HashSet<EntityId>,
    reading: Option<Task<()>>,
    /// Who waits for the reading that goes on.
    awaited: Vec<oneshot::Sender<()>>,
    /// Something changed while it was read, or since.
    is_stale: bool,
    hearing: Option<Hearing>,
    /// How often the vault was walked.
    #[cfg(test)]
    pub reads: usize,
}

/// One that goes away on screen, with its tab or its window, is shown no more: its vault
/// would be read on for nobody.
pub(crate) fn lets_go<T: 'static>(cx: &mut Context<T>, book: fn(&T) -> Option<Entity<Book>>) {
    let id = cx.entity_id();
    cx.on_release(move |it, cx| {
        if let Some(book) = book(it) {
            book.update(cx, |it, cx| it.show(id, false, cx));
        }
    })
    .detach();
}

impl Book {
    pub fn new(root: PathBuf, checkout: Option<PathBuf>, platform: Platform) -> Self {
        Self {
            root,
            checkout,
            platform,
            vault: None,
            tree: None,
            index: Arc::default(),
            problem: None,
            deaf: None,
            shown: HashSet::new(),
            reading: None,
            awaited: Vec::new(),
            is_stale: false,
            hearing: None,
            #[cfg(test)]
            reads: 0,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// What the vault calls a file, when it is in there and Obsidian shows it.
    pub fn path_of(&self, file: &Path) -> Option<String> {
        let inside = match file.strip_prefix(&self.root) {
            Ok(inside) => inside.to_owned(),
            Err(_) => {
                let real = file.canonicalize().ok()?;
                real.strip_prefix(self.root.canonicalize().ok()?).ok()?.to_owned()
            }
        };
        let path = inside.to_str()?.replace('\\', "/");
        let is_plain = inside.components().all(|it| matches!(it, Component::Normal(_)));
        (is_plain && !path.is_empty() && !Vault::is_hidden(&path)).then_some(path)
    }

    pub fn is_docs(&self) -> bool {
        self.checkout.is_some()
    }

    /// The vault's name, or whose docs it is.
    pub fn title(&self) -> String {
        let name = |path: &Path| match path.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => path.to_string_lossy().into_owned(),
        };
        match &self.checkout {
            Some(checkout) => format!("{} docs", name(checkout)),
            None => name(&self.root),
        }
    }

    pub fn show(&mut self, panel: EntityId, is_shown: bool, cx: &mut Context<Self>) {
        if is_shown {
            if self.shown.insert(panel) && self.shown.len() == 1 {
                self.follow(cx);
                self.read(cx);
            }
        } else if self.shown.remove(&panel) && self.shown.is_empty() {
            self.stop_following(cx);
            (self.reading, self.is_stale) = (None, false);
            self.awaited.clear();
        }
    }

    /// Done when what is known of the vault is what is there now: at once while
    /// somebody has it read, or else after the reading that showing it starts.
    pub fn is_known(&mut self, looks: EntityId, cx: &mut Context<Self>) -> oneshot::Receiver<()> {
        let is_known = !self.shown.is_empty() && (self.vault.is_some() || self.problem.is_some());
        self.show(looks, true, cx);
        let (tell, told) = oneshot::channel();
        if !is_known {
            self.awaited.push(tell);
        }
        told
    }

    /// Reads what changed, and once more when something changes meanwhile.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        if self.shown.is_empty() {
            return;
        }
        if self.reading.is_some() {
            self.is_stale = true;
            return;
        }
        #[cfg(test)]
        {
            self.reads += 1;
        }
        self.is_stale = false;
        let (root, known) = (self.root.clone(), self.index.known());
        self.reading = Some(cx.spawn(async move |this, cx| {
            let from = cx.background_executor().now();
            let found = cx.background_executor().spawn(async move {
                if let Err(error) = root.read_dir() {
                    return Err(error.to_string());
                }
                let vault = Vault::new(root);
                let tree = vault.tree();
                let update = Update::of_tree(&vault, &tree.root, &known);
                Ok(Found { vault, tree, update })
            });
            let found = found.await;
            let took = cx.background_executor().now() - from;
            if this.update(cx, |this, cx| this.found(found, cx)).is_err() {
                return;
            }
            cx.background_executor().timer((took * REST).clamp(MOMENT, LONGEST)).await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                if this.is_stale {
                    this.read(cx);
                }
            });
        }));
        cx.notify();
    }

    /// Now, whatever is on its way: what was done here is seen at once.
    pub fn read_again(&mut self, cx: &mut Context<Self>) {
        self.reading = None;
        self.read(cx);
    }

    fn found(&mut self, found: Result<Found, String>, cx: &mut Context<Self>) {
        let awaited = std::mem::take(&mut self.awaited);
        match found {
            Ok(Found { vault, tree, update }) => {
                Arc::make_mut(&mut self.index).take(update);
                (self.vault, self.tree) = (Some(Arc::new(vault)), Some(tree));
                self.problem = None;
                // Its folder came back, or wasn't there to be followed.
                if self.hearing.is_none() {
                    self.follow(cx);
                }
            }
            Err(why) => {
                (self.vault, self.tree) = (None, None);
                self.index = Arc::default();
                self.problem = Some(why);
                self.stop_following(cx);
            }
        }
        for one in awaited {
            let _ = one.send(());
        }
        cx.notify();
    }

    // Hearing of changes.

    fn stop_following(&mut self, cx: &Context<Self>) {
        if let Some(hearing) = self.hearing.take() {
            // It may take the system a moment.
            cx.background_executor().spawn(async move { drop(hearing.following) }).detach();
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        if self.hearing.is_some() {
            return;
        }
        self.deaf = None;
        let (tell, mut told) = mpsc::unbounded();
        let hearing = cx.spawn(async move |this, cx| {
            while let Some(news) = told.next().await {
                if this.update(cx, |this, cx| this.heard(news, cx)).is_err() {
                    return;
                }
            }
        });
        let (root, watchers) = (self.root.clone(), self.platform.watchers().clone());
        let started = cx.background_executor().spawn(async move { follow(&root, &watchers, tell) });
        let starting = cx.spawn(async move |this, cx| {
            let started = started.await;
            let _ = this.update(cx, |this, cx| {
                match started {
                    Ok(following) => {
                        if let Some(hearing) = &mut this.hearing {
                            hearing.following = Some(following);
                        }
                        // What changed before anybody listened.
                        this.read(cx);
                    }
                    // One that isn't there says so itself.
                    Err(why) if this.tree.is_some() => this.deaf = Some(why),
                    Err(_) => {}
                }
                cx.notify();
            });
        });
        self.hearing = Some(Hearing { following: None, _starting: starting, _hearing: hearing });
    }

    fn heard(&mut self, news: News, cx: &mut Context<Self>) {
        match news {
            News::Changed => self.read(cx),
            News::Lost(why) => {
                self.deaf = Some(why);
                cx.notify();
            }
        }
    }
}

/// Blocks. Obsidian's own folder, a trash and a file still being written are no
/// news.
fn follow(
    root: &Path,
    watchers: &Watchers,
    tell: mpsc::UnboundedSender<News>,
) -> Result<Following, String> {
    let real = root.canonicalize().map_err(|error| error.to_string())?;
    let is_ours = move |path: &Path| match path.strip_prefix(&real) {
        Ok(inside) => !Vault::is_hidden(&inside.to_string_lossy().replace('\\', "/")),
        Err(_) => true,
    };
    let hear = move |changes: &[Change]| {
        let mut is_news = false;
        for change in changes {
            is_news |= match change {
                Change::Item(item) => is_ours(&item.path),
                Change::In(folder) => is_ours(folder),
                Change::Rescan(_) | Change::RootGone(_) => true,
                Change::Unwatched { folder, why } => {
                    if is_ours(folder) {
                        let _ = tell.unbounded_send(News::Lost(why.clone()));
                    }
                    true
                }
            };
        }
        if is_news {
            let _ = tell.unbounded_send(News::Changed);
        }
    };
    watchers.follow(root, Reach::All, hear).map_err(|error| error.to_string())
}
