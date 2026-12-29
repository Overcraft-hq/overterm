//! The app's notes: the person's one vault, as the settings name it, and beside
//! it the `docs/` of a checkout for whoever opens that. Nothing is read before
//! a panel shows one, and a vault that nobody chose isn't looked for.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, SharedString, Task, WeakEntity, WindowId,
};
use overterm_git::program::Git;
use overterm_net::Net;
use overterm_notes::drawing;
use overterm_notes::live::To;
use overterm_notes::mention::{self, Mention};
use overterm_notes::obsidian;
use overterm_notes::undo::Kept;
use overterm_notes::vault::{Kind, Vault};
use overterm_notes::work;
use overterm_notes::yaml::Value;
use overterm_platform::{Folder, Platform};
use overterm_webview::WebView;
use overterm_window::BranchNote;

use crate::book::Book;
use crate::links::{self, Goes, Looking};
use crate::reviewed::Asks;

/// Where the texts from before a change are kept, in Overterm's own folder.
const CHANGES: &str = "NoteChanges";

/// The folder the person chose becomes the setting's.
pub type Chooses = Rc<dyn Fn(&Path, &mut App)>;

/// The folders of the checkouts that tabs are in.
pub type Checkouts = Rc<dyn Fn(&App) -> Vec<PathBuf>>;
pub type Open = Rc<dyn Fn(&Path, &App) -> Option<String>>;

/// What the app's notes are made from.
#[derive(Clone)]
pub struct Ground {
    pub platform: Platform,
    pub chooses: Chooses,
    /// Asked which branch a tab is on; none where there is no git.
    pub git: Option<Git>,
    /// GitHub, for a pull request's review note; none where there is no `gh`.
    pub asks: Option<Asks>,
    /// The checkouts that are open, the nearest to what is in front first.
    pub checkouts: Checkouts,
    /// A file's text where it is open, saved or not.
    pub open: Open,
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
    /// `notes.remoteImages`.
    pub loads: bool,
    /// `notes.branchTemplate`.
    pub branch_template: String,
    /// `appearance.stripBranchNote`.
    pub in_strip: bool,
}

/// A window's panel is to show a tag's notes.
pub(crate) struct TagAsked {
    pub window: WindowId,
    pub tag: String,
}

impl EventEmitter<TagAsked> for Notes {}

pub struct Notes {
    pub(crate) platform: Platform,
    chooses: Chooses,
    pub(crate) git: Option<Git>,
    pub(crate) asks: Option<Asks>,
    checkouts: Checkouts,
    pub(crate) open: Open,
    pub(crate) wishes: Wishes,
    vault: Option<Entity<Book>>,
    /// The notes of its branches, which are read also while no panel shows the vault.
    branches: Option<Entity<Book>>,
    /// Gone with the last panel that shows them.
    docs: Vec<WeakEntity<Book>>,
    /// Made with the first remote image.
    net: Option<Net>,
}

impl Notes {
    pub fn new(ground: Ground, cx: &mut App) -> Entity<Self> {
        let Ground { platform, chooses, git, asks, checkouts, open } = ground;
        let (wishes, vault, docs) = (Wishes::default(), None, Vec::new());
        let (branches, net) = (None, None);
        cx.new(|_| Self {
            platform,
            chooses,
            git,
            asks,
            checkouts,
            open,
            wishes,
            vault,
            branches,
            docs,
            net,
        })
    }

    pub fn set(&mut self, wishes: Wishes, cx: &mut Context<Self>) {
        if self.wishes == wishes {
            return;
        }
        if wishes.vault != self.wishes.vault {
            let root = obsidian::root(&self.platform, &wishes.vault);
            let mut book = |root| {
                let platform = self.platform.clone();
                cx.new(|_| Book::new(root, None, platform))
            };
            self.branches = root.as_ref().map(|it| book(it.join(work::BRANCHES)));
            self.vault = root.map(book);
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

    /// Whether the person has notes on, a vault or none yet.
    pub fn is_on(&self) -> bool {
        self.wishes.is_on
    }

    /// Whether they are on and a vault is chosen.
    pub fn has_vault(&self) -> bool {
        self.vault().is_some()
    }

    pub(crate) fn kept(&self) -> Kept {
        Kept::new(&self.platform.folders().path(Folder::Support).join(CHANGES))
    }

    /// The person's vault; none until one is chosen.
    pub(crate) fn vault(&self) -> Option<Entity<Book>> {
        self.vault.clone().filter(|_| self.wishes.is_on)
    }

    /// Its folder of the branches' notes: a small part of it, for what a window says of the
    /// branch in front.
    pub(crate) fn branches(&self) -> Option<Entity<Book>> {
        self.branches.clone().filter(|_| self.wishes.is_on)
    }

    /// The note of a repository's branch, as it was last read, while a window has it read.
    pub fn branch_note(&self, repository: &str, branch: &str, cx: &App) -> Option<BranchNote> {
        let book = self.branches()?;
        let book = book.read(cx);
        let path = work::branch_path(repository, branch);
        let path = path.strip_prefix(work::BRANCHES)?.trim_start_matches('/');
        let open = work::open_tasks(book.index.note(path)?);
        let open: Vec<_> = open.map(|it| SharedString::from(it.to_owned())).collect();
        Some(BranchNote {
            file: book.root().join(path),
            says: work::branch_mark(open.len()).into(),
            open,
            in_strip: self.wishes.in_strip,
        })
    }

    /// What a branch's note says to an agent that begins on it: what is under its heading
    /// "Brief", else all of it. As it is open, or on the disk; none where there is no note.
    pub fn brief(&self, repository: &str, branch: &str, cx: &App) -> Task<Option<String>> {
        let Some(book) = self.vault() else { return Task::ready(None) };
        let (root, path) = (book.read(cx).root().to_owned(), work::branch_path(repository, branch));
        let open = (self.open)(&root.join(&path), cx);
        cx.background_executor().spawn(async move {
            let text = open.or_else(|| Vault::new(root).read(&path).ok())?;
            Some(work::brief(&text).to_owned()).filter(|it| !it.is_empty())
        })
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
        // A file open already may be a note of it.
        cx.notify();
        book
    }

    /// The vault that a note, a base, a canvas or a drawing is of: the person's, or a
    /// checkout's docs that are open as one.
    pub(crate) fn book_of(&self, file: &Path, cx: &App) -> Option<Entity<Book>> {
        let kind = Kind::of(&file.to_string_lossy());
        let is_shown = matches!(kind, Kind::Note | Kind::Base | Kind::Canvas | Kind::Drawing);
        if !self.wishes.is_on || !is_shown {
            return None;
        }
        let docs = self.docs.iter().filter_map(WeakEntity::upgrade);
        self.vault().into_iter().chain(docs).find(|it| it.read(cx).path_of(file).is_some())
    }

    /// Whether a file is one of a vault's bases, canvases or drawings, which is what it
    /// shows first and its text after. A drawing's text comes first where nothing can draw
    /// it: that says more of it than that it can't.
    pub fn is_drawn_first(&self, file: &Path, cx: &App) -> bool {
        let is_first = match Kind::of(&file.to_string_lossy()) {
            Kind::Note => false,
            Kind::Drawing => WebView::is_supported(),
            _ => true,
        };
        is_first && self.is_note(file, cx)
    }

    /// Whether a file of a vault is a drawing: by its name, or a note by its text, as
    /// Excalidraw's plugin makes them where it is told to give them no name of their own.
    pub fn is_drawing(&self, file: &Path, text: &str, cx: &App) -> bool {
        self.is_note(file, cx) && drawing::is_drawn(&file.to_string_lossy(), text)
    }

    /// Whether a file is a note, a base, a canvas or a drawing of a vault, which can be seen
    /// as Obsidian shows it.
    pub fn is_note(&self, file: &Path, cx: &App) -> bool {
        self.book_of(file, cx).is_some()
    }

    /// Where a link in the text of an open note goes. Its vault is read for that
    /// where nothing has it read.
    pub fn follow(&mut self, file: &Path, to: &To, cx: &mut Context<Self>) -> Task<Goes> {
        let book = match (to, self.book_of(file, cx)) {
            (To::Address(address), _) => return Task::ready(links::out(address)),
            (To::Code(mention), _) => return self.go_to_code(file, mention, cx),
            (_, None) => return Task::ready(Goes::Nowhere("Its vault is closed.".into())),
            (_, Some(book)) => book,
        };
        let looking = Looking::new(book.clone(), cx);
        let known = book.update(cx, |it, cx| it.is_known(looking.entity_id(), cx));
        let (file, to) = (file.to_owned(), to.clone());
        cx.spawn(async move |_, cx| {
            // Or nobody told: then it says itself what it knows.
            let _ = known.await;
            let goes = cx.update(|cx| links::goes(&book, &file, &to, cx)).await;
            drop(looking);
            goes
        })
    }

    fn go_to_code(&self, file: &Path, mention: &Mention, cx: &mut Context<Self>) -> Task<Goes> {
        let (found, mention) = (self.code(file, mention, cx), mention.clone());
        cx.spawn(async move |_, _| match found.await {
            Ok(file) => Goes::Code { file, line: mention.line, column: mention.column },
            Err(why) => Goes::Nowhere(why),
        })
    }

    /// The file of a checkout that the note at `file` names: of the one its own `checkout`
    /// property says where that is open, or else of those that are, the one the note itself
    /// is in first. Why there is none, where none has it.
    pub(crate) fn code(
        &self,
        file: &Path,
        mention: &Mention,
        cx: &mut Context<Self>,
    ) -> Task<Result<PathBuf, String>> {
        let mention = mention.clone();
        let home = self.platform.folders().path(Folder::Home).to_owned();
        let checkouts = self.checkouts_of(file, cx);
        cx.spawn(async move |_, cx| {
            let open = checkouts.await;
            let found = cx.background_executor().spawn(async move {
                let found = open.iter().find_map(|it| mention.file(it));
                found.ok_or_else(|| match &open[..] {
                    [] => format!(
                        "“{mention}” names a file of a checkout, and no tab is in one: open a \
                         tab in it first."
                    ),
                    [one] => {
                        let one = match one.strip_prefix(&home) {
                            Ok(below) => Path::new("~").join(below),
                            Err(_) => one.to_path_buf(),
                        };
                        format!("There is no file “{}” in {}.", mention.path, one.display())
                    }
                    _ => {
                        format!(
                            "There is no file “{}” in the checkouts that are open.",
                            mention.path
                        )
                    }
                })
            });
            found.await
        })
    }

    /// The checkout that the note at `file` is about, where one is open.
    pub fn checkout_of(&self, file: &Path, cx: &mut Context<Self>) -> Task<Option<PathBuf>> {
        let checkouts = self.checkouts_of(file, cx);
        cx.background_executor().spawn(async move { checkouts.await.into_iter().next() })
    }

    /// The one that the note's `checkout` property says, where that is open, or else those
    /// that are, the one the note itself is in first.
    fn checkouts_of(&self, file: &Path, cx: &mut Context<Self>) -> Task<Vec<PathBuf>> {
        let file = file.to_owned();
        // Its property is known once its vault is read.
        let reading = self.book_of(&file, cx).map(|book| {
            let looking = Looking::new(book.clone(), cx);
            let known = book.update(cx, |it, cx| it.is_known(looking.entity_id(), cx));
            (book, looking, known)
        });
        let home = self.platform.folders().path(Folder::Home).to_owned();
        cx.spawn(async move |this, cx| {
            let mut said = None;
            if let Some((book, looking, known)) = reading {
                let _ = known.await;
                said = cx.update(|cx| {
                    let (_, index, path) = links::known(&book, &file, cx)?;
                    match index.note(&path)?.property("checkout")? {
                        Value::Text(said) => Some(said.clone()),
                        _ => None,
                    }
                });
                drop(looking);
            }
            // Not while a window is being told of a press: it couldn't be read.
            let open = this.read_with(cx, |it, cx| (it.checkouts)(cx)).unwrap_or_default();
            let sorted = cx.background_executor().spawn(async move {
                if let Some(own) = said.and_then(|it| mention::checkout(&it, &home, &open)) {
                    return vec![own.to_owned()];
                }
                let mut open = open;
                open.sort_by_key(|it| !file.starts_with(it));
                open
            });
            sorted.await
        })
    }

    /// Has a window's panel show a tag's notes.
    pub fn show_tag(&self, tag: String, window: WindowId, cx: &mut Context<Self>) {
        cx.emit(TagAsked { window, tag });
    }

    pub(crate) fn net(&mut self) -> Option<Net> {
        if self.net.is_none() {
            self.net = Net::new().ok();
        }
        self.net.clone()
    }

    /// Has the settings name `root`: what follows is told of like any change of
    /// theirs.
    pub fn choose(&self, root: &Path, cx: &mut Context<Self>) {
        let (chooses, root) = (self.chooses.clone(), root.to_owned());
        cx.defer(move |cx| chooses(&root, cx));
    }
}
