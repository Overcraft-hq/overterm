//! The app's notes: the person's one vault, as the settings name it, and beside
//! it the `docs/` of a checkout for whoever opens that. Nothing is read before
//! a panel shows one, and a vault that nobody chose isn't looked for.

use std::path::Path;
use std::rc::Rc;

use gpui::{App, AppContext as _, Context, Entity, WeakEntity};
use overterm_notes::obsidian;
use overterm_notes::undo::Kept;
use overterm_platform::{Folder, Platform};

use crate::book::Book;

/// Where the texts from before a change are kept, in Overterm's own folder.
const CHANGES: &str = "NoteChanges";

/// The folder the person chose becomes the setting's.
pub type Chooses = Rc<dyn Fn(&Path, &mut App)>;

/// What the app's notes are made from.
#[derive(Clone)]
pub struct Ground {
    pub platform: Platform,
    pub chooses: Chooses,
}

/// What Settings ▸ Notes says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wishes {
    /// `notes.enabled`.
    pub is_on: bool,
    /// `notes.vaultPath`, as it is written there; nothing: no vault is chosen.
    pub vault: String,
    /// `notes.keepChanges`.
    pub keeps: bool,
}

pub struct Notes {
    pub(crate) platform: Platform,
    chooses: Chooses,
    pub(crate) wishes: Wishes,
    vault: Option<Entity<Book>>,
    /// Gone with the last panel that shows them.
    docs: Vec<WeakEntity<Book>>,
}

impl Notes {
    pub fn new(ground: Ground, cx: &mut App) -> Entity<Self> {
        let Ground { platform, chooses } = ground;
        let (wishes, vault, docs) = (Wishes::default(), None, Vec::new());
        cx.new(|_| Self { platform, chooses, wishes, vault, docs })
    }

    pub fn set(&mut self, wishes: Wishes, cx: &mut Context<Self>) {
        if self.wishes == wishes {
            return;
        }
        if wishes.vault != self.wishes.vault {
            let name = wishes.vault.trim();
            // An empty setting names the folder in iCloud: one that was not
            // chosen is not looked at.
            self.vault = (!name.is_empty()).then(|| {
                let root = obsidian::root(&self.platform, name);
                let platform = self.platform.clone();
                cx.new(|_| Book::new(root, None, platform))
            });
        }
        if self.wishes.keeps && !wishes.keeps {
            // None is left outside the vault once the person wants none.
            let kept = self.kept();
            let forgets = async move {
                let _ = kept.forget_all();
            };
            cx.background_executor().spawn(forgets).detach();
        }
        self.wishes = wishes;
        cx.notify();
    }

    pub(crate) fn kept(&self) -> Kept {
        Kept::new(&self.platform.folders().path(Folder::Support).join(CHANGES))
    }

    /// The person's vault; none until one is chosen.
    pub(crate) fn vault(&self) -> Option<Entity<Book>> {
        self.vault.clone().filter(|_| self.wishes.is_on)
    }

    /// The `docs/` of a checkout, the same one in every window.
    pub(crate) fn docs(&mut self, checkout: &Path, cx: &mut Context<Self>) -> Entity<Book> {
        let root = checkout.join("docs");
        self.docs.retain(|it| it.upgrade().is_some());
        let known = self.docs.iter().filter_map(WeakEntity::upgrade);
        if let Some(known) = known.into_iter().find(|it| it.read(cx).root() == root) {
            return known;
        }
        let (platform, checkout) = (self.platform.clone(), checkout.to_owned());
        let book = cx.new(|_| Book::new(root, Some(checkout), platform));
        self.docs.push(book.downgrade());
        book
    }

    /// Has the settings name `root`: what follows is told of like any change of
    /// theirs.
    pub fn choose(&self, root: &Path, cx: &mut Context<Self>) {
        let (chooses, root) = (self.chooses.clone(), root.to_owned());
        cx.defer(move |cx| chooses(&root, cx));
    }
}
