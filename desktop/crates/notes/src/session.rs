//! What an agent's session came to, put into the vault as a note of its own, with a line in
//! the note of its branch. The app says what was asked and what it cost; git says the rest.

use std::path::{Path, PathBuf};

use gpui::{App, Entity, Task};
use jiff::ZonedDateTime;
use overterm_git::program::Git;
use overterm_git::status::{Kind, numstat, porcelain};
use overterm_masking::tokens::mask_tokens;
use overterm_notes::session::{self, COMMITS, Change, File, Session, Work};
use overterm_platform::Folder;
use overterm_platform::process::Cancel;

use crate::checkout::Checkout;
use crate::hub::Notes;
use crate::keeping::{branch_note, no_branch};
use crate::panel::ChangesOpen;

const NO_CHECKOUT: &str =
    "This tab isn’t in a git checkout, so there is no branch whose session could be saved.";

/// What a branch is counted against where nobody says what it began at.
const USUAL: [&str; 4] = ["origin/main", "main", "origin/master", "master"];

/// A session, as the app knows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Told {
    /// Where its tab is.
    pub folder: PathBuf,
    /// What the branch began at.
    pub base: Option<String>,
    /// Of the rest, what git doesn't say.
    pub session: Session,
}

/// `~/code/shop`
pub(crate) fn written(folder: &Path, home: &Path) -> String {
    let shown = match folder.strip_prefix(home) {
        Ok(rest) => Path::new("~").join(rest),
        Err(_) => folder.to_owned(),
    };
    shown.display().to_string()
}

/// It runs git, so not on the interface's thread.
fn done(git: &Git, on: &Checkout, base: Option<&str>) -> Work {
    let ask = |asked: &[&str]| {
        let said = git.run(&on.top, asked, &Cancel::new()).ok()?;
        (!said.cut).then_some(said.text)
    };
    let is_other =
        |it: &&str| !it.is_empty() && !it.starts_with('-') && Some(*it) != on.branch.as_deref();
    let known = base.into_iter().chain(USUAL).filter(is_other).find_map(|base| {
        let since = ask(&["merge-base", "HEAD", base])?.trim().to_owned();
        Some((base.to_owned(), since))
    });
    let (base, since) = known.unzip();
    let mut work = Work { base, ..Work::default() };
    if let Some(since) = &since {
        let range = format!("{since}..HEAD");
        let most = COMMITS.to_string();
        let log = ask(&["log", "--no-color", "--format=%h%x09%s", "-n", &most, &range]);
        let commit = |line: &str| {
            let (name, subject) = line.split_once('\t')?;
            Some((name.to_owned(), subject.to_owned()))
        };
        work.commits = log.unwrap_or_default().lines().filter_map(commit).collect();
        let count = ask(&["rev-list", "--count", &range]).and_then(|it| it.trim().parse().ok());
        work.count = count.unwrap_or(work.commits.len());
    }
    let against = since.as_deref().unwrap_or("HEAD");
    work.files = files(
        ask(&["diff", "--no-color", "--numstat", "-z", "-M", against]),
        ask(&["status", "--porcelain=v1", "-z", "--untracked-files=all"]),
    );
    work
}

/// Every changed file once, those that git doesn't have yet at the end.
fn files(changed: Option<String>, status: Option<String>) -> Option<Vec<File>> {
    let counts = numstat(&changed?);
    let new = porcelain(&status?).into_iter().filter(|it| it.kind == Kind::Untracked);
    let new = new.filter(|it| !counts.contains_key(&it.path)).map(|it| it.path);
    let new: Vec<_> = new.map(|path| File { path, change: Change::New }).collect();
    let lines = |it: Option<i64>| it.and_then(|it| u64::try_from(it).ok());
    let changed = counts.into_iter().map(|(path, (added, removed))| {
        let change = lines(added).zip(lines(removed));
        File { path, change: change.map_or(Change::Binary, |it| Change::Lines(it.0, it.1)) }
    });
    Some(changed.chain(new).collect())
}

impl Notes {
    /// Writes the session's note, always a new one, and its line in the branch's note, which
    /// is made if there is none. Where the note is, or why there is none.
    pub fn save_session(
        notes: &Entity<Self>,
        told: Told,
        changes: ChangesOpen,
        cx: &mut App,
    ) -> Task<Result<PathBuf, String>> {
        let it = notes.read(cx);
        let Some(place) = it.place(changes, cx) else {
            return Task::ready(Err("No vault is chosen.".into()));
        };
        let Some(git) = it.git.clone() else {
            return Task::ready(Err("Git isn’t found.".into()));
        };
        let (place, template) = (place(), it.wishes.branch_template.clone());
        let home = it.platform.folders().path(Folder::Home).to_owned();
        cx.spawn(async move |cx| {
            let vault = place.vault.clone();
            let made = cx.background_executor().spawn(async move {
                let Told { folder, base, mut session } = told;
                let on = Checkout::of(&git, &folder, &Cancel::new()).ok_or(NO_CHECKOUT)?;
                let branch = on.branch.clone().ok_or_else(|| no_branch(&on.top))?;
                (session.repository, session.branch) = (on.repository.clone(), branch);
                session.checkout = written(&on.top, &home);
                session.work = done(&git, &on, base.as_deref());
                let (now, settings) = (ZonedDateTime::now(), vault.settings());
                let (folder, name) = session.place(&now);
                let path = vault.free_name(&name, "md", &folder);
                // A vault may be synced, and is read by others: no token goes into it.
                let text = mask_tokens(&session.text(&now, settings)).0;
                let said = |why: overterm_notes::vault::Problem| why.to_string();
                vault.add(&path, text.as_bytes()).map_err(said)?;
                let file = vault.place(&path).map_err(said)?;
                let line = session.line(&path, &now, settings);
                let note = branch_note(&vault, &on, &session.checkout, &template, &now);
                Ok::<_, String>((file, note, line))
            });
            let (file, note, line) = made.await?;
            // The session's own note is there, and says which branch it is of.
            let linked = match note {
                Ok(note) => place.put(note, move |it| session::linked(it, &line), cx).await,
                Err(why) => Err(why),
            };
            place.read_again(cx);
            linked.map_err(|why| {
                format!("The session is saved, but the branch’s note has no line for it: {why}")
            })?;
            Ok(file)
        })
    }
}
