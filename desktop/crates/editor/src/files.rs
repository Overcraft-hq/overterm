//! Go to File: any file of the checkout, by some letters of its name. Git
//! says which there are, each time it is asked: those it tracks and those it
//! would, not what it is told to ignore. Those that were shown last come
//! first, and are remembered between runs.

use std::cmp::Reverse;
use std::ffi::OsString;
use std::io::{self, Read as _};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{Context, SharedString, Window};
use overterm_git::program::Git;
use overterm_git::refs;
use overterm_platform::process::{Command, Environment, Finished, Keep, Processes, Run, Runner};
use overterm_platform::{Folder, Platform};
use overterm_text::{Encoding, Fingerprint, MARK_SIZE, MAX_BYTES, Rope};
use serde_json::{Value, json};

use crate::commit_card::{Page, Told};
use crate::matching::Matcher;
use crate::pane::EditorPane;
use crate::picker::{Goes, Order, Row};
use crate::places::Target;
use crate::problems::on_a_line;
use crate::{blame, keys};

/// As many are listed; who doesn't see theirs types another letter.
const ROWS: usize = 50;
/// A repository of a million files has names of 60 MB.
const NAMES_AT_MOST: usize = 128 << 20;
const TIMEOUT: Duration = Duration::from_secs(60);
/// So many are remembered of a checkout, and of so many checkouts.
const FILES: usize = 50;
const CHECKOUTS: usize = 100;
const REMEMBERED_AT_MOST: u64 = 16 << 20;
/// The checkouts' files, for all the panes of an app.
#[derive(Clone)]
pub struct Files(Arc<Inner>);

struct Inner {
    /// Git runs on its threads.
    runner: Runner,
    processes: Processes,
    environment: Environment,
    platform: Platform,
    /// None until it is read.
    recent: Mutex<Option<Recent>>,
}

impl std::fmt::Debug for Files {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Files")
    }
}

/// Each checkout's files that were shown last, the last one first; the
/// checkouts too. As the Swift app keeps them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Recent(Vec<(String, Vec<String>)>);

/// A checkout's files, by their paths in it with `/` on every system.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Listing {
    root: PathBuf,
    files: Vec<String>,
    /// The last one first, without the one that is asked from.
    recent: Vec<String>,
}

/// A file as the last commit has it.
#[derive(Clone)]
pub(crate) struct Committed {
    /// That commit's name.
    pub commit: String,
    /// Git's name for what is in it.
    pub id: String,
    pub lines: Arc<Fingerprint>,
}

#[derive(Default)]
pub(crate) struct Answer {
    /// Where git keeps what it knows of the checkout.
    pub folder: Option<PathBuf>,
    pub file: Option<Committed>,
}

/// What was typed: a name, and the line and the character after a colon.
#[derive(Debug, Default, PartialEq, Eq)]
struct Asked {
    name: String,
    line: Option<usize>,
    column: Option<usize>,
}

/// A row, and which letters of its text were typed.
pub(crate) type Found = (Row, Vec<Range<usize>>);

/// A file's folder and its name there: what a link leads to is what is seen.
fn place_of(file: &Path) -> Option<(PathBuf, OsString)> {
    let is_link = file.symlink_metadata().is_ok_and(|about| about.is_symlink());
    let file = if is_link { file.canonicalize().ok()? } else { file.to_owned() };
    Some((file.parent()?.to_owned(), file.file_name()?.to_owned()))
}

impl Files {
    /// `environment` is what git is started with, and is found by.
    pub fn new(platform: &Platform, processes: &Processes, mut environment: Environment) -> Self {
        // What a partial clone hasn't got stays where it is.
        environment.set("GIT_NO_LAZY_FETCH", "1");
        Self(Arc::new(Inner {
            runner: Runner::new(processes, 2),
            processes: processes.clone(),
            environment,
            platform: platform.clone(),
            recent: Mutex::default(),
        }))
    }

    /// Not on the interface's thread: it looks for the program.
    fn git(&self, folder: &Path, words: &[&str]) -> Option<Command> {
        Some(Git::new(&self.0.processes, &self.0.environment)?.command(folder, words))
    }

    /// What the last commit has where `file` is, unless that is what is
    /// `known`. None of it is an error: a file may be in no repository.
    pub(crate) async fn committed(self, file: &Path, known: Option<Committed>) -> Answer {
        let Some((folder, name)) = place_of(file) else { return Answer::default() };
        let mut named = OsString::from("HEAD:./");
        named.push(name);
        // The folder is said also when there is no such file.
        let command = self
            .git(&folder, &["rev-parse", "--absolute-git-dir", "HEAD"])
            .map(|git| git.args([named]));
        let Some(said) = self.run(command, 1 << 16).await else { return Answer::default() };
        let words = String::from_utf8_lossy(&said.stdout);
        let mut words = words.lines();
        let folder_of_git = words.next().filter(|one| !one.is_empty()).map(PathBuf::from);
        let commit = words.next().unwrap_or_default().to_owned();
        let id = words.next().filter(|_| said.succeeded()).map(str::to_owned);
        let file = match (id, known) {
            (None, _) => None,
            (Some(id), Some(known)) if known.id == id => Some(Committed { commit, ..known }),
            (Some(id), _) => self.text_in(&folder, &id).await.map(|text| {
                let lines = Arc::new(Fingerprint::of(&text));
                Committed { commit, id, lines }
            }),
        };
        Answer { folder: folder_of_git, file }
    }

    /// How many signs a merge's marks have in `file`: `.gitattributes` may say
    /// it. None where git says nothing at all.
    pub(crate) async fn mark_size(self, file: &Path) -> Option<usize> {
        let (folder, name) = place_of(file)?;
        let mut named = OsString::from("./");
        named.push(name);
        let command = self
            .git(&folder, &["check-attr", "-z", "conflict-marker-size", "--"])
            .map(|git| git.args([named]));
        let said = self.run(command, 1 << 16).await.filter(Finished::succeeded)?;
        Some(size_said(&said.stdout))
    }

    /// Who last changed these lines, from 0, of what `commit` has where `file`
    /// is.
    pub(crate) async fn blame(
        self,
        file: &Path,
        commit: &str,
        lines: Range<usize>,
    ) -> Option<Vec<blame::Line>> {
        let (folder, name) = place_of(file)?;
        let lines = format!("{},{}", lines.start + 1, lines.end);
        // As the text is in the repository, without a program that would show
        // it otherwise.
        let words = ["blame", "--porcelain", "--encoding=UTF-8", "--no-textconv"];
        let words = [&words[..], &["-L", &lines, commit, "--"]].concat();
        let command = self.git(&folder, &words).map(|git| git.args([name]));
        let said = self.run(command, 1 << 20).await.filter(Finished::succeeded)?;
        Some(blame::read(&String::from_utf8_lossy(&said.stdout)))
    }

    /// All that a commit says, in `file`'s repository.
    pub(crate) async fn commit(self, file: &Path, id: &str) -> Option<Told> {
        let (folder, _) = place_of(file)?;
        // The author's time as this computer has it.
        let date = "--date=format-local:%Y-%m-%d %H:%M";
        let words =
            ["show", "--no-patch", "--no-show-signature", "--encoding=UTF-8", date, Told::FORMAT];
        let command = self.git(&folder, &[&words[..], &["--end-of-options", id]].concat());
        let said = self.run(command, 1 << 20).await.filter(Finished::succeeded)?;
        Told::read(&String::from_utf8_lossy(&said.stdout))
    }

    /// Where that commit can be looked at. Nobody is asked but the repository: what
    /// another pushed is known after the next fetch.
    pub(crate) async fn page(self, file: &Path, id: &str) -> Page {
        let Some((folder, _)) = place_of(file) else { return Page::None };
        let said = self.run(self.git(&folder, &["remote", "-v"]), 1 << 16).await;
        let said = said.filter(Finished::succeeded).map(|it| it.stdout).unwrap_or_default();
        // Without what may be secret in their addresses.
        let remotes = refs::remotes(&String::from_utf8_lossy(&said));
        if remotes.is_empty() {
            return Page::None;
        }
        let words = ["for-each-ref", "--count=1", "--format=%(refname:lstrip=2)", "--contains", id];
        let command = self.git(&folder, &[&words[..], &["refs/remotes"]].concat());
        // Not known isn't "not pushed".
        let Some(said) = self.run(command, 1 << 16).await.filter(Finished::succeeded) else {
            return Page::None;
        };
        let there = String::from_utf8_lossy(&said.stdout).trim().to_owned();
        Page::of(id, &remotes, Some(&*there).filter(|it| !it.is_empty()))
    }

    /// The text that git calls `id` in `file`'s repository.
    pub(crate) async fn old_text(self, file: &Path, id: &str) -> Option<Rope> {
        self.text_in(&place_of(file)?.0, id).await
    }

    /// As it is in the repository: no filter is run, which would be a program
    /// that the repository names.
    async fn text_in(&self, folder: &Path, id: &str) -> Option<Rope> {
        let command = self.git(folder, &["cat-file", "blob", id]);
        let had = self.run(command, usize::try_from(MAX_BYTES).unwrap_or(usize::MAX)).await?;
        // The text is kept elsewhere, and this says where.
        let is_elsewhere = had.stdout.starts_with(b"version https://git-lfs.");
        let is_whole = had.succeeded() && !had.stdout_cut && !is_elsewhere;
        is_whole.then(|| Encoding::decode(had.stdout)).flatten().map(|(text, _)| text)
    }

    async fn run(&self, command: Option<Command>, keep: usize) -> Option<Finished> {
        let run = Run::new(command?).keep_stdout(Keep::First(keep)).timeout(Some(TIMEOUT));
        self.0.runner.run(run).await.ok()
    }

    /// Not on the interface's thread: it looks at the disk.
    async fn list(self, root: PathBuf, own: Option<String>) -> Result<Listing, String> {
        let words = ["ls-files", "-z", "--cached", "--others", "--exclude-standard"];
        let Some(command) = self.git(&root, &words) else {
            return Err("git was not found, which knows the checkout's files".to_owned());
        };
        let run = Run::new(command).keep_stdout(Keep::First(NAMES_AT_MOST)).timeout(Some(TIMEOUT));
        let listed = self.0.runner.run(run).await.map_err(|error| error.to_string())?;
        if !listed.succeeded() {
            let said = String::from_utf8_lossy(&listed.stderr);
            let said: String = on_a_line(&said).chars().take(300).collect();
            return Err(match said.as_str() {
                "" => "git could not list the checkout's files".to_owned(),
                said => format!("git could not list the checkout's files: {said}"),
            });
        }
        let files = names(&listed.stdout, listed.stdout_cut);
        let recent = self.existing(&root);
        let recent = recent.into_iter().filter(|one| Some(one) != own.as_ref()).collect();
        Ok(Listing { root, files, recent })
    }

    /// `file`, a path in `root`, was shown.
    fn used(&self, root: &Path, file: &str) {
        self.remember(|recent| recent.used(&key(root), file));
    }

    /// Those of `root` that are still there.
    fn existing(&self, root: &Path) -> Vec<String> {
        let key = key(root);
        let mut files = Vec::new();
        self.remember(|recent| {
            recent.forget(&key, |file| !inside(root, file).exists());
            files = recent.files(&key).to_vec();
        });
        files
    }

    /// Written when it changed. What can't be is of no use to say: it is a
    /// convenience.
    fn remember(&self, change: impl FnOnce(&mut Recent)) {
        let folders = self.0.platform.folders();
        let file = folders.path(Folder::Support).join("recent-files.json");
        let mut kept = self.0.recent.lock().unwrap_or_else(PoisonError::into_inner);
        let recent = kept.get_or_insert_with(|| Recent::read(&file).unwrap_or_default());
        let before = recent.clone();
        change(recent);
        if *recent != before {
            let _ = folders.make(Folder::Support).and_then(|folder| recent.write(&folder, &file));
        }
    }
}

/// What `check-attr -z` printed: the name, the attribute, its value. Whatever
/// isn't a number above nothing is as if it weren't there.
fn size_said(printed: &[u8]) -> usize {
    let value = printed.split(|byte| *byte == 0).nth(2).unwrap_or_default();
    let value = std::str::from_utf8(value).unwrap_or_default();
    value.parse().ok().filter(|size| *size > 0).unwrap_or(MARK_SIZE)
}

/// A checkout's name among those that are remembered, however it was come to.
fn key(root: &Path) -> String {
    root.canonicalize().unwrap_or_else(|_| root.to_owned()).to_string_lossy().into_owned()
}

fn inside(root: &Path, file: &str) -> PathBuf {
    file.split('/').fold(root.to_owned(), |path, part| path.join(part))
}

/// What `ls-files -z` printed, each once: one in a conflict is there three
/// times. A name that isn't UTF-8 is left out.
fn names(printed: &[u8], is_cut: bool) -> Vec<String> {
    let end = if is_cut { printed.iter().rposition(|&byte| byte == 0) } else { None };
    let printed = &printed[..end.unwrap_or(printed.len())];
    let names = printed.split(|&byte| byte == 0).filter(|name| !name.is_empty());
    let mut names: Vec<_> =
        names.filter_map(|name| Some(std::str::from_utf8(name).ok()?.to_owned())).collect();
    names.sort_unstable();
    names.dedup();
    names
}

impl Recent {
    fn read(file: &Path) -> Option<Self> {
        let mut text = String::new();
        std::fs::File::open(file).ok()?.take(REMEMBERED_AT_MOST).read_to_string(&mut text).ok()?;
        let kept: Value = serde_json::from_str(&text).ok()?;
        let one = |checkout: &Value| {
            let files = checkout["files"].as_array()?.iter();
            let files = files.filter_map(|file| file.as_str().map(str::to_owned));
            Some((checkout["root"].as_str()?.to_owned(), files.take(FILES).collect()))
        };
        let checkouts = kept["checkouts"].as_array()?.iter();
        Some(Self(checkouts.filter_map(one).take(CHECKOUTS).collect()))
    }

    /// Whole at any time, and for the person alone: it is what they work on.
    fn write(&self, folder: &Path, file: &Path) -> io::Result<()> {
        let checkouts: Vec<_> =
            self.0.iter().map(|(root, files)| json!({"root": root, "files": files})).collect();
        let new = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer_pretty(new.as_file(), &json!({"checkouts": checkouts}))?;
        new.persist(file).map_err(|error| error.error)?;
        Ok(())
    }

    fn used(&mut self, root: &str, file: &str) {
        let at = self.0.iter().position(|(one, _)| one == root);
        let (_, mut files) = at.map(|at| self.0.remove(at)).unwrap_or_default();
        files.retain(|one| one != file);
        files.insert(0, file.to_owned());
        files.truncate(FILES);
        self.0.insert(0, (root.to_owned(), files));
        self.0.truncate(CHECKOUTS);
    }

    fn files(&self, root: &str) -> &[String] {
        self.0.iter().find(|(one, _)| one == root).map_or(&[], |(_, files)| files)
    }

    fn forget(&mut self, root: &str, is_gone: impl Fn(&str) -> bool) {
        if let Some((_, files)) = self.0.iter_mut().find(|(one, _)| one == root) {
            files.retain(|file| !is_gone(file));
        }
    }
}

impl Asked {
    /// At most two numbers from the end; another colon is the name's own. One
    /// with nothing after it yet is no part of the name either.
    fn read(typed: &str) -> Self {
        let mut name = typed.trim();
        name = name.strip_suffix(':').unwrap_or(name);
        let mut numbers = Vec::new();
        while let Some((before, last)) = name.rsplit_once(':')
            && numbers.len() < 2
            && let Ok(number) = last.trim().parse::<usize>()
        {
            numbers.insert(0, number.max(1));
            name = before;
        }
        let name = name.trim();
        // What a person of Windows types, where git says `/`.
        let name = if cfg!(windows) { name.replace('\\', "/") } else { name.to_owned() };
        let mut numbers = numbers.into_iter();
        Self { name, line: numbers.next(), column: numbers.next() }
    }
}

impl Listing {
    /// The likeliest files for what is typed, their names before their
    /// folders; of two as likely the one that was shown later. Before a name
    /// is typed: those that were shown last, then the others.
    pub fn found(&self, typed: &str) -> Vec<Found> {
        let asked = Asked::read(typed);
        let mut matcher = Matcher::new(&asked.name);
        let files: Vec<&String> = if asked.name.is_empty() {
            let others = self.files.iter().filter(|file| !self.recent.contains(file));
            self.recent.iter().chain(others).take(ROWS).collect()
        } else {
            let score = |(at, file): (usize, &String)| {
                let by_name = matcher.score(name_of(file)).map(|score| (true, score));
                let score = by_name.or_else(|| Some((false, matcher.score(file)?)))?;
                Some((score, at))
            };
            let mut scores: Vec<_> = self.files.iter().enumerate().filter_map(score).collect();
            let age = |at: usize| {
                let recent = &self.recent;
                recent.iter().position(|one| *one == self.files[at]).unwrap_or(recent.len())
            };
            // Only among the best is it asked how old they are.
            scores.sort_unstable_by_key(|&(score, at)| (Reverse(score), at));
            let last = scores.get(ROWS - 1).map(|&(score, _)| score);
            let end = last
                .map_or(scores.len(), |last| scores.partition_point(|&(score, _)| score >= last));
            scores.truncate(end);
            scores.sort_by_cached_key(|&(score, at)| (Reverse(score), age(at), at));
            scores.iter().take(ROWS).map(|&(_, at)| &self.files[at]).collect()
        };
        let row = |file: &String| {
            let name = name_of(file);
            let folder = file[..file.len() - name.len()].trim_end_matches('/');
            let text = on_a_line(name);
            // A name with a line's end in it is shown as another.
            let letters = matcher.matched(name).filter(|_| text == name);
            let path = inside(&self.root, file);
            let target = match asked.line {
                Some(line) => Target::Line { file: path, line, column: asked.column },
                None => Target::File(path),
            };
            let row = Row {
                badge: SharedString::default(),
                color: |look| look.dim,
                text: text.into(),
                detail: on_a_line(folder).into(),
                goes: Goes::There(target),
            };
            (row, letters.map_or(Vec::new(), |(_, letters)| letters))
        };
        files.into_iter().map(row).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

fn name_of(file: &str) -> &str {
    file.rsplit_once('/').map_or(file, |(_, name)| name)
}

impl EditorPane {
    /// The checkout the file is in, and the file's path in it.
    pub(crate) fn place_in_checkout(&self) -> Option<(PathBuf, String)> {
        let top = self.top.as_deref()?;
        let path = self.file()?.strip_prefix(top).ok()?;
        let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
        Some((top.to_owned(), parts.join("/")))
    }

    /// The person looks at this file.
    pub(crate) fn is_used(&self, cx: &mut Context<Self>) {
        if let Some(files) = self.options.files.clone()
            && let Some((top, file)) = self.place_in_checkout()
        {
            cx.background_executor().spawn(async move { files.used(&top, &file) }).detach();
        }
    }

    pub(crate) fn go_to_file(
        &mut self,
        _: &keys::GoToFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((files, top)) = self.options.files.clone().zip(self.top.clone()) else {
            return self.say("This file is in no checkout", cx);
        };
        let own = self.place_in_checkout().map(|(_, file)| file);
        let checkout = top.file_name().unwrap_or(top.as_os_str()).to_string_lossy();
        let title = format!("File in {}, or name:line", on_a_line(&checkout));
        self.choose_from(title, "Looking for files…", Order::Files, Vec::new(), window, cx);
        let listing = cx.background_executor().spawn(files.list(top, own));
        let asking = cx.spawn_in(window, async move |pane, cx| {
            let listing = listing.await;
            let _ = Self::in_window(&pane, cx, |pane, window, cx| {
                let Some(picker) = &mut pane.picker else { return };
                match listing {
                    Ok(listing) => {
                        picker.listing = Some(Arc::new(listing));
                        pane.rank_files(window, cx);
                    }
                    Err(why) => picker.found(Vec::new(), why),
                }
                cx.notify();
            });
        });
        if let Some(picker) = &mut self.picker {
            picker.wait(asking);
        }
    }

    /// Looks through the names for what is typed, on another thread: there
    /// may be as many as in a big repository.
    pub(crate) fn rank_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.picker else { return };
        // Still to come: then what is typed by then is looked for.
        let Some(listing) = picker.listing.clone() else { return };
        let typed = picker.typed(cx);
        let found = cx.background_executor().spawn(async move {
            let empty = if listing.is_empty() { "The checkout has no file" } else { "No results" };
            (listing.found(&typed), empty)
        });
        let asking = cx.spawn_in(window, async move |pane, cx| {
            let (found, empty) = found.await;
            let _ = Self::in_window(&pane, cx, |pane, window, cx| {
                if let Some(picker) = &mut pane.picker {
                    picker.found(found, empty);
                    pane.pick_if_told(window, cx);
                    cx.notify();
                }
            });
        });
        picker.wait(asking);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_and_a_line() {
        let read = |typed: &str| {
            let Asked { name, line, column } = Asked::read(typed);
            (name, line, column)
        };
        assert_eq!(read(" main.rs "), ("main.rs".into(), None, None));
        assert_eq!(read("main.rs:"), ("main.rs".into(), None, None));
        assert_eq!(read("main.rs:12"), ("main.rs".into(), Some(12), None));
        assert_eq!(read("main.rs:12:"), ("main.rs".into(), Some(12), None));
        assert_eq!(read("main.rs: 12 : 0"), ("main.rs".into(), Some(12), Some(1)));
        assert_eq!(read("a:1:2:3"), ("a:1".into(), Some(2), Some(3)));
        assert_eq!(read("a:b"), ("a:b".into(), None, None));
        assert_eq!(read(":7"), (String::new(), Some(7), None));
        assert_eq!(read(""), (String::new(), None, None));
    }

    #[test]
    fn what_git_prints() {
        assert_eq!(names(b"b\0a/c\nd\0b\0\xff\0", false), ["a/c\nd", "b"]);
        assert_eq!(names(b"b\0a\0cut", true), ["a", "b"]);
        assert_eq!(names(b"", false), [""; 0]);
    }

    #[test]
    fn how_long_a_mark_is() {
        let of =
            |value: &str| size_said(format!("./a\0conflict-marker-size\0{value}\0").as_bytes());
        assert_eq!(
            ["12", "1", "unspecified", "set", "0", "-3", ""].map(of),
            [12, 1, 7, 7, 7, 7, 7]
        );
        assert_eq!(size_said(b""), 7);
    }

    fn listing(files: &[&str], recent: &[&str]) -> Listing {
        let of = |files: &[&str]| files.iter().map(|&file| file.to_owned()).collect();
        Listing { root: "root".into(), files: of(files), recent: of(recent) }
    }

    fn found(listing: &Listing, typed: &str) -> Vec<String> {
        let found = listing.found(typed).into_iter();
        found.map(|(row, _)| format!("{}/{}", row.detail, row.text)).collect()
    }

    #[test]
    fn the_likeliest_first() {
        let files = ["a/main.rs", "b/main.rs", "main/z.rs", "x/domain.rs", "ş/İı.rs"];
        let one = listing(&files, &["b/main.rs", "gone.rs"]);
        // A name before a folder's; of two alike the one that was shown.
        assert_eq!(found(&one, "main"), ["b/main.rs", "a/main.rs", "x/domain.rs", "main/z.rs"]);
        assert_eq!(found(&one, "a/main"), ["a/main.rs"]);
        assert_eq!(found(&one, "ş/iı"), ["ş/İı.rs"]);
        assert_eq!(found(&one, "nowhere"), [""; 0]);
        let all = ["b/main.rs", "/gone.rs", "a/main.rs", "main/z.rs", "x/domain.rs", "ş/İı.rs"];
        assert_eq!(found(&one, ""), all);
        let (row, letters) = &one.found("dom:3:4")[0];
        assert_eq!(letters.first(), Some(&(0..3)));
        let file = Path::new("root").join("x").join("domain.rs");
        let Goes::There(target) = &row.goes else { panic!("{:?}", row.goes) };
        assert_eq!(*target, Target::Line { file, line: 3, column: Some(4) });
    }

    #[test]
    fn as_many_as_are_listed() {
        let files: Vec<_> = (0..500).map(|number| format!("src/file{number:03}.rs")).collect();
        let files: Vec<_> = files.iter().map(String::as_str).collect();
        // One that is as likely as fifty before it, but was shown.
        let one = listing(&files, &["src/file499.rs"]);
        for typed in ["file", ""] {
            let found = found(&one, typed);
            assert_eq!((found.len(), &*found[0]), (ROWS, "src/file499.rs"));
            assert_eq!(found[1], "src/file000.rs");
        }
    }

    #[test]
    #[ignore = "run by hand, in release"]
    fn measure_files() {
        let file = |number: usize| {
            let [a, b] = [number / 1000, number / 50];
            format!("packages/part{a}/src/component{b}/some_file_name{number}.rs")
        };
        let listing = Listing { files: (0..200_000).map(file).collect(), ..Listing::default() };
        for typed in ["s", "some", "component77/name3850", "qqq", ""] {
            let begun = std::time::Instant::now();
            let count = listing.found(typed).len();
            println!("{typed:?}: {count} in {:?}", begun.elapsed());
        }
    }

    #[test]
    fn what_was_shown_is_remembered() {
        let mut recent = Recent::default();
        for number in 0..60 {
            recent.used("/a", &format!("{number}"));
        }
        recent.used("/b", "x");
        recent.used("/a", "30");
        assert_eq!(recent.files("/a").len(), FILES);
        assert_eq!(recent.files("/a")[..2], ["30", "59"]);
        recent.forget("/a", |file| file == "59");
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("recent-files.json");
        assert_eq!(Recent::read(&file), None);
        recent.write(folder.path(), &file).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        let read = Recent::read(&file).unwrap();
        assert_eq!(read, recent);
        assert_eq!(read.files("/a")[..2], ["30", "58"]);
        assert_eq!((read.files("/b"), read.files("/c")), (&["x".to_owned()][..], &[][..]));
        std::fs::write(&file, "[1, {\"checkouts\": 3").unwrap();
        assert_eq!(Recent::read(&file), None);
        for number in 0..=CHECKOUTS {
            recent.used(&format!("/{number}"), "x");
        }
        assert_eq!(recent.0.len(), CHECKOUTS);
    }
}
