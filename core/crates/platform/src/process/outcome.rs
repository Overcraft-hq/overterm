use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::{Command, Exit, ProcessError, ProcessId};

/// How a program ended that was started with
/// [`hold_launched`](super::Processes::hold_launched), as its launcher wrote it
/// down. Nothing of the program's is in there: not its name, no argument, no
/// variable, no output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Ended(Exit),
    /// It never ran, for this reason, by the system's number.
    NotStarted(i32),
    /// It never ran: it was to be interrupted before it began.
    Interrupted,
}

impl Outcome {
    /// `None` while it runs, and for good where the launcher was killed or the
    /// computer went down. So the launcher is looked for first
    /// ([`ProcessId::is_running`](super::ProcessId::is_running)) and this read
    /// after. Once it is there, the program's helpers have ended too.
    pub fn read(file: &Path) -> io::Result<Option<Self>> {
        Ok(Self::read_all(file)?.map(|(outcome, _)| outcome))
    }

    /// What the program had started and left running, besides its helpers. They
    /// may have ended since.
    pub fn left(file: &Path) -> io::Result<Vec<ProcessId>> {
        Ok(Self::read_all(file)?.map(|(_, left)| left).unwrap_or_default())
    }

    fn read_all(file: &Path) -> io::Result<Option<(Self, Vec<ProcessId>)>> {
        let Some(text) = read(file)? else { return Ok(None) };
        let parsed = text.strip_suffix('\n').and_then(|text| {
            let mut lines = text.split('\n');
            let outcome = Self::parse(lines.next()?)?;
            let left = lines.map(|line| line.strip_prefix("left ")?.parse().ok());
            Some((outcome, left.collect::<Option<Vec<_>>>()?))
        });
        parsed.map(Some).ok_or_else(|| odd("it says no outcome"))
    }

    fn parse(line: &str) -> Option<Self> {
        let (word, number) = line
            .split_once(' ')
            .map_or((line, None), |(word, number)| (word, Some(number.parse().ok())));
        match (word, number) {
            ("code", Some(Some(code))) => Some(Self::Ended(Exit::Code(code))),
            ("signal", Some(Some(signal))) => Some(Self::Ended(Exit::Signal(signal))),
            ("ended", None) => Some(Self::Ended(Exit::Unknown)),
            ("error", Some(Some(error))) => Some(Self::NotStarted(error)),
            ("interrupted", None) => Some(Self::Interrupted),
            _ => None,
        }
    }

    fn text(self) -> String {
        match self {
            Self::Ended(Exit::Code(code)) => format!("code {code}\n"),
            Self::Ended(Exit::Signal(signal)) => format!("signal {signal}\n"),
            Self::Ended(Exit::Unknown) => "ended\n".to_owned(),
            Self::NotStarted(error) => format!("error {error}\n"),
            Self::Interrupted => "interrupted\n".to_owned(),
        }
    }

    /// Once this is there nobody needs what was written at the beginning.
    pub(crate) fn write(self, file: &Path, left: &[ProcessId]) -> io::Result<()> {
        let left = left.iter().map(|id| format!("left {id}\n"));
        write(file, &(self.text() + &left.collect::<String>()))?;
        let _ = std::fs::remove_file(beginning(file));
        Ok(())
    }

    /// Whether it is what a script ends with that an interrupt ends: the signal, what a
    /// shell says of it, or what the system does. macOS's own shell says 129 where its
    /// `wait` was broken off.
    fn is_by_an_interrupt(self) -> bool {
        const OF_THE_SYSTEM: i32 = match cfg!(windows) {
            true => 0xC000_013A_u32.cast_signed(),
            false => 129,
        };
        matches!(self, Self::Ended(Exit::Signal(2) | Exit::Code(130 | OF_THE_SYSTEM)))
    }

    /// What the launcher ends with, as a shell says it.
    pub(crate) fn code(self) -> i32 {
        match self {
            Self::Ended(exit) => exit.shell_code().unwrap_or(125),
            Self::NotStarted(_) => 127,
            Self::Interrupted => 130,
        }
    }
}

/// How far the start of a [launched](super::Processes::hold_launched) program has
/// come, as its launcher writes it down beside the outcome. It is gone once there is
/// that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Began {
    /// The program was never started: this is written before it is.
    No,
    /// It may have been.
    Starting,
    /// It runs its own code, or did. So it hears an interrupt from here on, and it is
    /// known whether it still runs when its launcher was killed.
    As(ProcessId),
}

impl Began {
    pub fn read(outcome: &Path) -> io::Result<Self> {
        match read(&beginning(outcome))?.as_deref() {
            None => Ok(Self::No),
            Some("starting\n") => Ok(Self::Starting),
            Some(text) => {
                let id = text.strip_suffix('\n').and_then(|id| id.parse().ok());
                id.map(Self::As).ok_or_else(|| odd("it says no beginning"))
            }
        }
    }

    pub(crate) fn write(self, outcome: &Path) -> io::Result<()> {
        let text = match self {
            Self::No => return Ok(()),
            Self::Starting => "starting\n".to_owned(),
            Self::As(id) => format!("{id}\n"),
        };
        write(&beginning(outcome), &text)
    }
}

fn beginning(outcome: &Path) -> PathBuf {
    let mut name = outcome.as_os_str().to_owned();
    name.push(".began");
    name.into()
}

fn read(file: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// How long somebody may have the file open that is to be replaced.
const PATIENCE: Duration = Duration::from_secs(2);

/// Windows refuses to replace a file while it is read: by the app, which looks again and
/// again, or by what looks at each new one.
fn is_in_use(error: &io::Error) -> bool {
    // Access denied, and a sharing violation.
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32))
}

/// There whole or not at all, also when the computer goes down.
fn write(file: &Path, text: &str) -> io::Result<()> {
    let folder = file.parent().unwrap_or(file);
    let mut part = tempfile::Builder::new().prefix(".outcome-").tempfile_in(folder)?;
    part.write_all(text.as_bytes())?;
    part.as_file().sync_all()?;
    let until = Instant::now() + PATIENCE;
    while let Err(error) = part.persist(file) {
        if !is_in_use(&error.error) || Instant::now() > until {
            return Err(error.error);
        }
        part = error.file;
        std::thread::sleep(Duration::from_millis(2));
    }
    // Its name is the folder's, which is written by itself. Windows opens no folder to
    // write it, and keeps a journal of its names.
    #[cfg(unix)]
    std::fs::File::open(folder)?.sync_all()?;
    Ok(())
}

fn odd(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// How long what is killed may take to be gone, and what is ending by itself. It is,
/// within moments, or it is stuck in the kernel for good.
const MOST: Duration = Duration::from_secs(1);

/// Those that a program which has ended left behind, as they are listed at one moment.
pub(crate) struct Listed {
    pub(crate) all: Vec<One>,
    /// Otherwise there may be more.
    pub(crate) is_whole: bool,
}

pub(crate) struct One {
    id: ProcessId,
    /// Its program's file. The system tells none of a process that is just ending.
    program: Option<PathBuf>,
    /// While that still runs.
    parent: Option<ProcessId>,
}

impl One {
    pub(crate) fn of(id: ProcessId) -> Self {
        Self { id, program: id.program(), parent: id.parent() }
    }
}

/// What becomes of each of them.
#[derive(Debug, Default, PartialEq)]
struct Rest {
    /// The program itself, behind a script by the same name.
    program: Option<ProcessId>,
    /// Its helpers that serve nobody any more.
    helpers: Vec<ProcessId>,
    others: Vec<ProcessId>,
    /// Those that nobody can tell yet: they are gone in a moment, or are told then.
    untold: Vec<ProcessId>,
}

impl Rest {
    /// `program` where that may be there still. `helpers` is how the names of those
    /// begin, `""` for whatever there is.
    fn of(all: &[One], program: Option<&Path>, helpers: &str) -> Self {
        let mut rest = Self::default();
        if helpers.is_empty() {
            rest.helpers = all.iter().map(|one| one.id).collect();
            return rest;
        }
        if let Some(program) = program {
            let is_it =
                |one: &&One| one.program.as_ref().is_some_and(|it| is_called_as(program, it));
            // What it has started itself is younger.
            let first = all.iter().filter(is_it).min_by_key(|one| one.id.start);
            if let Some(one) = first {
                return Self { program: Some(one.id), ..Self::default() };
            }
        }
        for one in all {
            let Some(file) = &one.program else {
                rest.untold.push(one.id);
                continue;
            };
            // One whose parent goes on is of use to that.
            let is_needed =
                one.parent.is_some_and(|parent| all.iter().any(|other| other.id == parent));
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let is_helper = name.starts_with(helpers) && !is_needed;
            if is_helper { &mut rest.helpers } else { &mut rest.others }.push(one.id);
        }
        rest
    }
}

/// Whether what runs `file` may be what `program` starts. On Windows nobody tells cases
/// apart, and a script has an ending of its own: `acme.cmd` starts `acme.exe`.
fn is_called_as(program: &Path, file: &Path) -> bool {
    if cfg!(windows) {
        let [program, file] = [program, file].map(Path::file_stem);
        program.zip(file).is_some_and(|(program, file)| program.eq_ignore_ascii_case(file))
    } else {
        program.file_name() == file.file_name()
    }
}

/// Ends the helpers that the program left behind, wherever their parents are, and says
/// what else it did. `look` lists who is there. It takes [`MOST`] at most: what goes on is
/// named.
///
/// How it ended is what its own process ended with, whoever else has its name. Only where
/// there was an interrupt and has ended it, it may have been a script before the program,
/// which tidies up after the interrupt: that one is the program then, is written down so
/// and waited for, and how it ends nobody can know. An interrupt meanwhile is for that one:
/// `pass_on` is called again and again as long as it runs.
pub(crate) fn end_the_rest(
    mut outcome: Outcome,
    was_interrupted: bool,
    file: &Path,
    program: &Path,
    helpers: &str,
    mut pass_on: impl FnMut(&ProcessId),
    mut look: impl FnMut() -> Listed,
) -> (Outcome, Vec<ProcessId>) {
    let mut behind = (was_interrupted && outcome.is_by_an_interrupt()).then_some(program);
    let mut killed = Vec::new();
    let mut until = Instant::now() + MOST;
    loop {
        // Each time those it hasn't seen yet, too.
        let Listed { all, is_whole } = look();
        let mut rest = Rest::of(&all, behind, helpers);
        if let Some(id) = rest.program {
            outcome = Outcome::Ended(Exit::Unknown);
            let _ = Began::As(id).write(file);
            while id.is_running() {
                pass_on(&id);
                std::thread::sleep(Duration::from_millis(50));
            }
            // It has ended now. Who else has its name was started by it.
            behind = None;
            until = Instant::now() + MOST;
            continue;
        }
        let is_done = is_whole && rest.helpers.is_empty() && rest.untold.is_empty();
        if is_done || Instant::now() > until {
            // Of what was killed here nobody has to hear, however long it takes to go.
            rest.untold.retain(|id| !killed.contains(id));
            rest.others.append(&mut rest.untold);
            return (outcome, rest.others);
        }
        for id in rest.helpers {
            id.kill();
            killed.push(id);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What the launcher could only say in the file is said before it is started.
pub(crate) fn check(command: &Command, outcome: &Path) -> Result<(), ProcessError> {
    if !outcome.is_absolute() {
        return Err(ProcessError::Refused("the file for the outcome is named by its full path"));
    }
    // It would be taken for this program's.
    if outcome.symlink_metadata().is_ok() {
        return Err(ProcessError::Refused("the file for the outcome is there already"));
    }
    let program = &command.program;
    if !program.is_absolute() {
        return Err(ProcessError::Refused("a program is named by its full path"));
    }
    if let Some(folder) = command.directory.as_ref().filter(|folder| !folder.is_dir()) {
        let (program, folder) = (program.clone(), folder.clone());
        return Err(ProcessError::NoFolder { program, folder });
    }
    match program.metadata() {
        Ok(_) => Ok(()),
        Err(source) => Err(ProcessError::Start { program: program.clone(), source }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outcome_is_read_back() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("outcome");
        assert_eq!(Outcome::read(&file).unwrap(), None);
        for outcome in [
            Outcome::Ended(Exit::Code(0)),
            Outcome::Ended(Exit::Code(-1_073_741_510)),
            Outcome::Ended(Exit::Signal(9)),
            Outcome::Ended(Exit::Unknown),
            Outcome::NotStarted(13),
            Outcome::Interrupted,
        ] {
            for left in [&[][..], &[ProcessId::current(), ProcessId::current()]] {
                Began::Starting.write(&file).unwrap();
                outcome.write(&file, left).unwrap();
                assert_eq!(Outcome::read(&file).unwrap(), Some(outcome));
                assert_eq!(Outcome::left(&file).unwrap(), left);
            }
        }
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_beginning_is_read_back() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("outcome");
        for began in [Began::No, Began::Starting, Began::As(ProcessId::current())] {
            began.write(&file).unwrap();
            assert_eq!(Began::read(&file).unwrap(), began);
        }
        std::fs::write(beginning(&file), "4711\n").unwrap();
        assert!(Began::read(&file).is_err());
    }

    /// The app looks while the launcher writes, and a word that is lost is never written again.
    #[test]
    fn a_word_is_written_while_somebody_reads_the_last() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("outcome");
        let is_over = std::sync::atomic::AtomicBool::new(false);
        let over = std::sync::atomic::Ordering::Relaxed;
        std::thread::scope(|scope| {
            let reads = || {
                let mut failed = Vec::new();
                while !is_over.load(over) {
                    failed.extend(Began::read(&file).err());
                    std::thread::sleep(Duration::from_millis(1));
                }
                failed
            };
            let readers = [scope.spawn(reads), scope.spawn(reads)];
            let own = Began::As(ProcessId::current());
            let unwritten: Vec<_> = (0..200)
                .filter_map(|at| [Began::Starting, own][at % 2].write(&file).err())
                .collect();
            is_over.store(true, over);
            let unread: Vec<_> = readers.into_iter().flat_map(|it| it.join().unwrap()).collect();
            let many = (unwritten.len(), unread.len());
            assert!(many == (0, 0), "{many:?} {:?} {:?}", unwritten.first(), unread.first());
        });
    }

    fn id(pid: u32) -> ProcessId {
        // Of no process: none of this number was ever started then.
        ProcessId { pid, start: u64::from(pid), boot: 1 }
    }

    fn one(pid: u32, program: &str, parent: u32) -> One {
        let program = (!program.is_empty()).then(|| Path::new("/opt/bin").join(program));
        One { id: id(pid), program, parent: (parent != 0).then(|| id(parent)) }
    }

    /// What `end_the_rest` makes of `lists`, one after the other, the last for good, and
    /// how often it looked.
    fn ends(exit: Exit, lists: &[Listed]) -> (Outcome, Vec<ProcessId>, usize) {
        ends_after(false, exit, lists)
    }

    /// The same, and whether there was an interrupt.
    fn ends_after(
        was_interrupted: bool,
        exit: Exit,
        lists: &[Listed],
    ) -> (Outcome, Vec<ProcessId>, usize) {
        let folder = tempfile::tempdir().unwrap();
        let (file, program) = (folder.path().join("outcome"), Path::new("/usr/bin/acme"));
        let mut looked = 0;
        let look = || {
            let Listed { all, is_whole } = &lists[looked.min(lists.len() - 1)];
            looked += 1;
            let again = |one: &One| One { program: one.program.clone(), ..*one };
            Listed { all: all.iter().map(again).collect(), is_whole: *is_whole }
        };
        let ended = Outcome::Ended(exit);
        let (outcome, left) =
            end_the_rest(ended, was_interrupted, &file, program, "acme-provider-", |_| {}, look);
        (outcome, left, looked)
    }

    fn whole(all: Vec<One>) -> Listed {
        Listed { all, is_whole: true }
    }

    const WELL: Exit = Exit::Code(0);

    /// The system tells no program of one that is just ending, and lists fewer than there
    /// are while others come and go.
    #[test]
    fn nobody_is_named_who_is_just_ending_and_nobody_is_left_out() {
        let tunnel = || one(7, "acme-tunnel", 0);
        let lists = [
            whole(vec![one(5, "acme-provider-net_v1", 0), one(6, "", 0), tunnel()]),
            whole(vec![one(5, "", 0), tunnel()]),
            Listed { all: Vec::new(), is_whole: false },
            whole(vec![tunnel()]),
        ];
        let ended = (Outcome::Ended(WELL), vec![id(7)], lists.len());
        assert_eq!(ends(WELL, &lists), ended);
    }

    /// One that was killed here is no news, and one that nobody can ask about is.
    #[test]
    fn who_does_not_go_is_waited_for_so_long_and_no_longer() {
        let lists = [
            whole(vec![one(5, "acme-provider-net_v1", 0), one(6, "", 0)]),
            whole(vec![one(5, "", 0), one(6, "", 0)]),
        ];
        let (outcome, left, _) = ends(WELL, &lists);
        assert_eq!((outcome, left), (Outcome::Ended(WELL), vec![id(6)]));
    }

    #[test]
    fn a_helper_goes_once_its_parent_has() {
        let helper = |parent| one(6, "acme-provider-net_v1", parent);
        let lists =
            [whole(vec![one(5, "", 0), helper(5)]), whole(vec![helper(0)]), whole(Vec::new())];
        assert_eq!(ends(WELL, &lists), (Outcome::Ended(WELL), Vec::new(), 3));
        // Another program's: left with it.
        let lists = [whole(vec![one(5, "make", 0), helper(5)])];
        assert_eq!(ends(WELL, &lists), (Outcome::Ended(WELL), vec![id(5), id(6)], 1));
    }

    /// A name takes no exit code away, and holds nobody up.
    #[test]
    fn another_by_the_programs_name_is_one_more_that_it_has_left() {
        let lists = [whole(vec![one(5, "acme", 0)])];
        for exit in [WELL, Exit::Code(1), Exit::Signal(9), Exit::Unknown] {
            let ended = (Outcome::Ended(exit), vec![id(5)], 1);
            assert_eq!(ends(exit, &lists), ended);
            assert_eq!(ends_after(true, exit, &lists), ended);
        }
    }

    /// The one that a script has left when an interrupt ended it. It ends, and what it
    /// leaves by its own name is not waited for.
    #[test]
    fn one_behind_a_script_that_an_interrupt_has_ended_is_the_program() {
        let lists = [
            whole(vec![one(9, "acme", 5), one(5, "acme", 0), one(6, "acme-provider-net_v1", 5)]),
            whole(vec![one(9, "acme", 0), one(6, "acme-provider-net_v1", 0)]),
            whole(vec![one(9, "acme", 0)]),
        ];
        let not_known = (Outcome::Ended(Exit::Unknown), vec![id(9)], 3);
        let of_the_system = if cfg!(windows) { 0xC000_013A_u32.cast_signed() } else { 129 };
        for exit in [Exit::Signal(2), Exit::Code(130), Exit::Code(of_the_system)] {
            assert_eq!(ends_after(true, exit, &lists), not_known);
            // Nobody has interrupted anything: that is what it ends with.
            assert_eq!(ends(exit, &lists).0, Outcome::Ended(exit));
        }
        // It was the program.
        let alone = [whole(vec![one(7, "acme-tunnel", 0)])];
        let itself = (Outcome::Ended(Exit::Signal(2)), vec![id(7)], 1);
        assert_eq!(ends_after(true, Exit::Signal(2), &alone), itself);
    }

    #[test]
    fn a_script_is_called_as_its_program_by_the_systems_rules() {
        let is = |program, file| is_called_as(Path::new(program), Path::new(file));
        assert!(is("/opt/shims/acme", "/opt/acme-1.5/acme"));
        assert!(!is("/opt/shims/acme", "/opt/acme-provider"));
        assert_eq!(is("/opt/shims/acme.cmd", "/opt/acme-1.5/ACME.exe"), cfg!(windows));
        assert_eq!(is("/opt/acme-1.5", "/opt/acme-1.6"), cfg!(windows));
    }

    /// Success is said by one text alone.
    #[test]
    fn what_says_no_outcome_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("outcome");
        for text in [
            "",
            "code 0",
            "code\n",
            "code \n",
            "code 0 0\n",
            "ended 0\n",
            "0\n",
            "code 0\nleft\n",
            "code 0\nleft 1\n",
            "code 0\n\n",
        ] {
            std::fs::write(&file, text).unwrap();
            assert!(Outcome::read(&file).is_err(), "{text:?}");
        }
    }
}
