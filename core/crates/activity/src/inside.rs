//! What runs in a folder that is about to go: the processes that work in it,
//! and those that have a file open in it, as a database started elsewhere
//! with its data there. They would go on in a folder that isn't there any
//! more.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

use crate::command::is_terraform;
use crate::left_behind::is_kept;
use crate::owner::Place;
use crate::page::Census;
use crate::process::{Id, Os};
use crate::row::Row;
use crate::system::{Holds, System};
use crate::text::is_inside;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum How {
    /// It works in it.
    Works,
    /// It has a file open in it.
    HasOpen,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Inside {
    pub row: Arc<Row>,
    pub how: How,
    /// Why "stop them and remove" doesn't stop it.
    pub stays: Option<&'static str>,
}

impl Inside {
    /// `acme-db (pid 4242) — a file open inside`.
    pub fn line(&self) -> String {
        let how = match self.how {
            How::Works => "runs in it",
            How::HasOpen => "a file open inside",
        };
        let line = format!("{} (pid {}) — {how}", self.row.name(), self.row.id().pid);
        match self.stays {
            Some(why) => format!("{line}; not stopped: {why}"),
            None => line,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Found {
    pub inside: Vec<Inside>,
    /// Else the time was up, or the system doesn't say where its processes
    /// work, and there may be more.
    pub is_whole: bool,
}

/// What is asked.
#[derive(Debug, Clone, Default)]
pub struct Wanted {
    /// The folder as it is called and as it really is.
    pub folders: Vec<String>,
    /// What runs in Overterm's own tabs too: removing a worktree closes its
    /// tabs by itself.
    pub with_tabs: bool,
    /// A test run knows of its own processes alone.
    pub is_isolated: bool,
}

/// The most files of one process that are looked at.
const FILES: usize = 4_096;

/// `census`: a full reading of now. This waits for as long as it takes, but
/// not longer than `longest`: not for a thread that draws.
pub fn read(
    system: &Arc<dyn System>,
    census: &Census,
    wanted: &Wanted,
    longest: Duration,
) -> Found {
    let candidates: Vec<Id> = census
        .rows
        .iter()
        .filter(|row| is_asked(row, census, wanted))
        .map(|row| row.id())
        .collect();
    let (send, found) = channel();
    let (system, folders) = (system.clone(), wanted.folders.clone());
    let knows = system.tells_who_is_inside();
    let read = move || {
        let is_windows = system.os() == Os::Windows;
        let folders: Vec<_> = folders.iter().map(|it| spelled(it, is_windows)).collect();
        let is_in = |path: &str| {
            let path = spelled(path, is_windows);
            folders.iter().any(|folder| is_inside(&path, folder))
        };
        for id in candidates {
            let Some(how) = how(&*system, id, is_in) else { continue };
            // Its number may be another's by now.
            let is_it = system.process(id.pid).is_some_and(|process| process.id == id);
            if is_it && send.send(Some((id, how))).is_err() {
                return;
            }
        }
        let _ = send.send(None);
    };
    // The disk may not answer: then the thread is left to wait alone.
    let _ = thread::Builder::new().name("activity inside".to_owned()).spawn(read);
    let until = Instant::now() + longest;
    let mut all = Found::default();
    while let Ok(one) = found.recv_timeout(until.saturating_duration_since(Instant::now())) {
        let Some((id, how)) = one else {
            all.is_whole = knows;
            break;
        };
        if let Some(row) = census.row(id) {
            all.inside.push(Inside { row: row.clone(), how, stays: stays(row, census) });
        }
    }
    all
}

fn is_asked(row: &Row, census: &Census, wanted: &Wanted) -> bool {
    let (snapshot, app) = (&census.snapshot, census.context.app);
    let table = &snapshot.table;
    let is_apps = || {
        let app = table.with_pid(app).map(|app| app.id);
        app.is_some_and(|app| table.descends(row.id(), app))
    };
    row.is_own
        && row.id().pid > 1
        && row.id().pid != app
        && !row.process.is_zombie()
        && !snapshot.helpers.contains(&row.id())
        && (!wanted.is_isolated || Census::is_of_this_run(row))
        && (wanted.with_tabs || !is_apps())
}

/// As a path is compared: on Windows one folder has a name in small and in large letters,
/// with either stroke, and with a mark before it that says it is taken to the letter.
fn spelled(path: &str, is_windows: bool) -> Cow<'_, str> {
    if !is_windows {
        return path.into();
    }
    let path = path.replace('\\', "/").to_lowercase();
    let share = path.strip_prefix("//?/unc/").map(|it| format!("//{it}"));
    share.unwrap_or_else(|| path.strip_prefix("//?/").unwrap_or(&path).to_owned()).into()
}

fn how(system: &dyn System, id: Id, is_in: impl Fn(&str) -> bool) -> Option<How> {
    if system.folder(id).is_some_and(|folder| is_in(&folder)) {
        return Some(How::Works);
    }
    // A program that was built there is in use, wherever it works.
    if system.identity(id).path.is_some_and(|program| is_in(&program)) {
        return Some(How::Works);
    }
    let files = system.open(id, false)?.into_iter().filter(|open| open.holds == Holds::File);
    let mut files = files.take(FILES);
    files
        .any(|file| system.open_path(id, file.number).is_some_and(|path| is_in(&path)))
        .then_some(How::HasOpen)
}

/// What a stop of many never takes, in this order.
fn stays(row: &Row, census: &Census) -> Option<&'static str> {
    let table = &census.snapshot.table;
    let owner = row.owner.as_ref();
    let program = row.facts.as_ref().map(|facts| &facts.program);
    let name = program.map_or(row.name(), |program| program.executable());
    Some(match () {
        () if is_kept(row.id(), &census.context.kept, table) => "you kept it",
        () if is_terraform(name) => "terraform: Interrupt it alone, from Activity",
        () if row.process.ignores_hang_up => "it ignores SIGHUP",
        () if program.is_some_and(|program| program.words.is_detached) => "detached on purpose",
        () if program.is_some_and(|program| program.words.bundle.is_some()) => "an app",
        () if row.process.terminal.is_some() => "in a terminal",
        () if owner.is_some_and(|owner| owner.place == Place::AnotherOverterm) => {
            "another Overterm’s"
        }
        () => return None,
    })
}

/// The processes that a stop of all of them takes.
pub fn to_stop(found: &[Inside]) -> HashSet<Id> {
    found.iter().filter(|one| one.stays.is_none()).map(|one| one.row.id()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Computer, Program, one_pane};
    use crate::page::tests::Shown;

    const WORKTREE: &str = "/work/acme-shop/.worktrees/feature-x";
    const REAL: &str = "/private/work/acme-shop/.worktrees/feature-x";

    fn found(shown: &mut Shown, change: impl FnOnce(&mut Wanted), longest: Duration) -> Found {
        shown.census = None;
        shown.next();
        let system: Arc<dyn System> = Arc::new(shown.computer.clone());
        let mut wanted =
            Wanted { folders: vec![WORKTREE.into(), REAL.into()], ..Wanted::default() };
        change(&mut wanted);
        read(&system, shown.census.as_ref().unwrap(), &wanted, longest)
    }

    fn pids(found: &Found) -> Vec<u32> {
        let mut pids: Vec<u32> = found.inside.iter().map(|one| one.row.id().pid).collect();
        pids.sort();
        pids
    }

    fn work(computer: &Computer, pid: u32, name: &str, folder: &str) -> Program {
        let program = Program::new(pid, 1, name).folder(folder);
        computer.add(program.clone());
        program
    }

    #[test]
    fn what_works_in_a_folder_or_has_a_file_open_there_is_found() {
        let mut shown = Shown::new(one_pane(Os::Mac));
        let computer = shown.computer.clone();
        work(&computer, 1_700, "acme-server", &format!("{WORKTREE}/web"));
        let database = Program::new(1_710, 1, "acme-db").folder("/work").opens("/work/notes.txt");
        computer.add(database.opens(&format!("{REAL}/data/pg.pid")));
        computer.add(work(&computer, 1_720, "acme-watch", WORKTREE).nohup());
        work(&computer, 1_730, "tmux", WORKTREE);
        // Its name only begins the same.
        work(&computer, 1_740, "acme-other", &format!("{WORKTREE}-old"));
        // Overterm's own, and what runs in a tab.
        computer.add(Program::new(1_750, 1_000, "git").folder(WORKTREE));
        computer.add(Program::new(1_760, 1_101, "node").folder(WORKTREE).on(3));
        let second = Duration::from_secs(10);
        let all = found(&mut shown, |_| {}, second);
        assert!(all.is_whole);
        assert_eq!(pids(&all), [1_700, 1_710, 1_720, 1_730]);
        let lines: Vec<String> = all.inside.iter().map(Inside::line).collect();
        let expected = [
            "acme-server (pid 1700) — runs in it",
            "acme-db (pid 1710) — a file open inside",
            "acme-watch (pid 1720) — runs in it; not stopped: it ignores SIGHUP",
            "tmux (pid 1730) — runs in it; not stopped: detached on purpose",
        ];
        assert_eq!(lines, expected);
        assert_eq!(to_stop(&all.inside).len(), 2);

        let all = found(&mut shown, |wanted| wanted.with_tabs = true, second);
        assert_eq!(pids(&all), [1_700, 1_710, 1_720, 1_730, 1_760]);
        assert_eq!(all.inside.last().unwrap().stays, Some("in a terminal"));
        let own = |wanted: &mut Wanted| (wanted.with_tabs, wanted.is_isolated) = (true, true);
        assert_eq!(pids(&found(&mut shown, own, second)), [1_760]);
    }

    #[test]
    fn a_folder_has_many_spellings_on_windows() {
        let same = |a: &str, b: &str, is_windows| spelled(a, is_windows) == spelled(b, is_windows);
        assert!(same(r"\\?\C:\Work\Shop", "c:/work/shop", true));
        assert!(same(r"\\?\UNC\nas\Work", r"\\NAS\work", true));
        assert!(!same(r"C:\work\shop", r"D:\work\shop", true));
        assert!(!same("/work/Shop", "/work/shop", false));
    }

    #[test]
    fn a_program_that_was_built_there_is_in_use() {
        let mut shown = Shown::new(one_pane(Os::Mac));
        let program = format!("{REAL}/target/debug/shop");
        shown.computer.add(Program::new(1_700, 1, "shop").folder("/work").path(&program));
        shown.computer.add(Program::new(1_710, 1, "other").folder("/work").path("/work/shop"));
        assert_eq!(pids(&found(&mut shown, |_| {}, Duration::from_secs(10))), [1_700]);
    }

    #[test]
    fn what_is_kept_and_what_changes_a_cloud_isnt_stopped_with_it() {
        let mut shown = Shown::new(one_pane(Os::Mac));
        let computer = shown.computer.clone();
        let kept = work(&computer, 1_700, "acme-server", WORKTREE).id();
        computer.add(Program::new(1_701, 1_700, "acme-worker").folder(&format!("{REAL}/web")));
        computer.add(work(&computer, 1_710, "terraform", WORKTREE).words("terraform apply"));
        work(&computer, 1_720, "acme-watch", WORKTREE);
        shown.context.kept = [kept].into();
        let all = found(&mut shown, |_| {}, Duration::from_secs(10));
        let stays: Vec<_> = all.inside.iter().map(|one| one.stays).collect();
        let terraform = "terraform: Interrupt it alone, from Activity";
        let expected = [Some("you kept it"), Some("you kept it"), Some(terraform), None];
        assert_eq!(stays, expected);
    }

    #[test]
    fn a_disk_that_doesnt_answer_leaves_it_unfinished() {
        let mut shown = Shown::new(one_pane(Os::Mac));
        work(&shown.computer.clone(), 1_700, "acme-server", WORKTREE);
        shown.next();
        shown.computer.hold_folders(true);
        let system: Arc<dyn System> = Arc::new(shown.computer.clone());
        let wanted = Wanted { folders: vec![WORKTREE.into()], ..Wanted::default() };
        let census = shown.census.as_ref().unwrap();
        let found = read(&system, census, &wanted, Duration::from_millis(20));
        assert!(!found.is_whole && found.inside.is_empty());
        shown.computer.hold_folders(false);
    }
}
