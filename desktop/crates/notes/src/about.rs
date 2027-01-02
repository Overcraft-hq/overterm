//! What is asked about the note in front: an agent, by the window's own way to ask, git, for
//! its history, and the system, to print it.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{App, Context, Window};
use overterm_agents::brief::Brief;
use overterm_git::program::{Git, GitError};
use overterm_git::review::Source;
use overterm_notes::drawing;
use overterm_notes::vault::{Kind, title};
use overterm_platform::Folder;
use overterm_platform::process::Cancel;
use overterm_webview::WebView;

use crate::drawn::{Format, Picture};
use crate::panel::{Shown, Written};

const NO_NOTE: &str = "Open a note first: it is about the one in front.";

const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// So many of its commits are shown together.
const COMMITS: &str = "5";

/// Shows what changed in a checkout: the review page.
pub type Reviews = Rc<dyn Fn(PathBuf, Source, &mut Window, &mut App)>;

impl Shown {
    /// The note in front, by its vault's path: of the person's vault, or of a checkout's
    /// docs that are open as one. A file outside them isn't a note.
    pub(crate) fn front_note(&self, cx: &Context<Self>) -> Option<String> {
        let file = self.front.file.as_ref()?;
        self.hub.read(cx).book_of(file, cx)?.read(cx).path_of(file)
    }

    pub fn turn_live(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.front_note(cx).is_none_or(|it| Kind::of(&it) != Kind::Note) {
            return self.tell(NO_NOTE.to_owned(), window, cx);
        }
        let turns = self.files.turns_live.clone();
        self.ask(window, cx, move |it, window, cx| turns(it, window, cx));
    }

    /// The note in front, where there is a page to print it from.
    fn printable(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<String> {
        let why = match self.front_note(cx).filter(|it| Kind::of(it) == Kind::Note) {
            Some(path) if WebView::is_supported() => return Some(path),
            Some(_) => "A note is printed from its reading view, which is on a Mac only, for now.",
            None => NO_NOTE,
        };
        self.tell(why.to_owned(), window, cx);
        None
    }

    pub fn print(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.printable(window, cx).is_some() {
            let prints = self.files.prints.clone();
            self.ask(window, cx, move |it, window, cx| prints(it, None, window, cx));
        }
    }

    /// The same, as a PDF where the person says.
    pub fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.printable(window, cx) else { return };
        let name = format!("{}.pdf", title(&path));
        let folder = self.hub.read(cx).platform.folders().path(Folder::Home).join("Downloads");
        let asked = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(to))) = asked.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                // Another may have come in front while it was asked.
                if this.front_note(cx).as_ref() == Some(&path) {
                    let prints = this.files.prints.clone();
                    this.ask(window, cx, move |it, window, cx| prints(it, Some(to), window, cx));
                }
            });
        })
        .detach();
    }

    /// The drawing in front, by what its text says as it is open.
    fn front_drawing(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<String> {
        let written = self.window.upgrade().and_then(|it| (self.files.reads)(it.read(cx), cx));
        let path = self.front_note(cx).zip(written);
        let path = path.filter(|(path, it)| drawing::is_drawn(path, &it.text)).map(|it| it.0);
        let why = match path {
            Some(path) if WebView::is_supported() => return Some(path),
            Some(_) => "A drawing is made into a picture on a Mac only, for now.",
            None => "Open a drawing first: it is about the one in front.",
        };
        self.tell(why.to_owned(), window, cx);
        None
    }

    pub fn copy_drawing(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        if self.front_drawing(window, cx).is_some() {
            self.picture(Picture::Clipboard(format), window, cx);
        }
    }

    fn picture(&self, to: Picture, window: &mut Window, cx: &mut Context<Self>) {
        let pictures = self.files.pictures.clone();
        self.ask(window, cx, move |it, window, cx| pictures(it, to, window, cx));
    }

    /// As the file that the person says: an SVG by its name's ending, else a PNG.
    pub fn export_drawing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.front_drawing(window, cx) else { return };
        let name = format!("{}.png", title(&path));
        let folder = self.hub.read(cx).platform.folders().path(Folder::Home).join("Downloads");
        let asked = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(to))) = asked.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                // Another may have come in front while it was asked.
                if this.front_note(cx).as_ref() == Some(&path) {
                    this.picture(Picture::File(to), window, cx);
                }
            });
        })
        .detach();
    }

    /// What the last commits changed in the note in front, on the review page. What isn't
    /// committed isn't in it. Git is only read.
    pub fn show_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let note = self.front_note(cx).zip(self.front.file.clone());
        let Some((path, file)) = note else {
            return self.tell(NO_NOTE.to_owned(), window, cx);
        };
        let Some(git) = self.hub.read(cx).git.clone() else {
            return self.tell("There is no git here to ask.".to_owned(), window, cx);
        };
        let read = cx.background_executor().spawn(async move { history(&git, &file) });
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| match read {
                Ok((root, source)) => {
                    if let Some(reviews) = this.reviews.clone() {
                        window.defer(cx, move |window, cx| reviews(root, source, window, cx));
                    }
                }
                Err(why) => this.tell(why.about(title(&path)), window, cx),
            });
        })
        .detach();
    }

    /// Hands the note in front to an agent, as it is on screen: what is selected of it, else
    /// all. Which agent and with what question is asked by the window, and shown before
    /// anything goes. The folders that agents may read themselves don't matter here: it is
    /// the person who presses, for this note alone.
    pub fn ask_about_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A drawing's text is mostly its scene, packed: it would tell an agent nothing.
        let path = self.front_note(cx).filter(|it| Kind::of(it) != Kind::Drawing);
        let Some(path) = path else {
            return self.tell(NO_NOTE.to_owned(), window, cx);
        };
        let workspace = self.window.upgrade();
        let written = workspace.and_then(|it| (self.files.reads)(it.read(cx), cx));
        let Some(written) = written else {
            return self.tell(format!("“{}” is still being read.", title(&path)), window, cx);
        };
        let Some(brief) = brief(&path, &written) else {
            return self.tell(format!("“{}” is empty.", title(&path)), window, cx);
        };
        self.ask(window, cx, move |it, window, cx| it.ask_agent(brief, window, cx));
    }
}

enum NoHistory {
    NoRepository,
    NotCommitted,
    Failed(GitError),
}

impl NoHistory {
    fn about(&self, name: &str) -> String {
        match self {
            Self::NoRepository => format!(
                "“{name}” isn’t in a git repository, so it has no history here. Undo Overterm’s Last Note Change… puts back what Overterm wrote."
            ),
            Self::NotCommitted => {
                format!("“{name}” isn’t committed yet: it has no history in git.")
            }
            Self::Failed(why) => why.to_string(),
        }
    }
}

/// From before the oldest of a file's last commits to the newest: its checkout, and what to
/// show of it.
fn history(git: &Git, file: &Path) -> Result<(PathBuf, Source), NoHistory> {
    let (folder, name) = file.parent().zip(file.file_name()).ok_or(NoHistory::NoRepository)?;
    let ask = |folder: &Path, asked: &[&str]| {
        let said = git.run(folder, asked, &Cancel::new())?;
        Ok::<_, GitError>(said.text.trim_end_matches(['\n', '\r']).to_owned())
    };
    let root = ask(folder, &["rev-parse", "--path-format=absolute", "--show-toplevel"]);
    let root = PathBuf::from(root.map_err(|_| NoHistory::NoRepository)?);
    // Its folder as git has it, which may be reached here through a link.
    let within = ask(folder, &["rev-parse", "--show-prefix"]).map_err(NoHistory::Failed)?;
    let path = format!("{within}{}", name.to_string_lossy());
    let commit = |name: &str| ask(&root, &["rev-parse", "--verify", "--quiet", name]).ok();
    if commit("HEAD").is_none() {
        return Err(NoHistory::NotCommitted);
    }
    let log = ["--literal-pathspecs", "log", "--no-show-signature", "-n", COMMITS, "--format=%H"];
    let log = ask(&root, &[&log[..], &["--", &path]].concat()).map_err(NoHistory::Failed)?;
    let mut commits = log.lines();
    let head = commits.next().ok_or(NoHistory::NotCommitted)?.to_owned();
    let oldest = commits.next_back().unwrap_or(&head);
    let base = commit(&format!("{oldest}^1")).unwrap_or_else(|| EMPTY_TREE.to_owned());
    Ok((root, Source::Paths { base, head, paths: vec![path] }))
}

/// None of a note that says nothing.
fn brief(path: &str, written: &Written) -> Option<Brief> {
    let is_all = written.selected.trim().is_empty();
    let text = if is_all { &written.text } else { &written.selected };
    let text = text.trim_matches('\n').trim_end();
    if text.trim().is_empty() {
        return None;
    }
    let name = title(path);
    let lines = text.lines().count();
    let subject = match (is_all, lines) {
        (true, _) => format!("the note “{name}”"),
        (false, 1) => format!("1 selected line of “{name}”"),
        (false, _) => format!("{lines} selected lines of “{name}”"),
    };
    // Of a note longer than what is sent at once the start goes, with whose it is: a page's
    // brief is cut so, one of selected words from the other end.
    let text = format!("From my note “{path}”:\n\n{text}");
    Some(Brief { subject, text, is_made: true, ..Brief::default() })
}
