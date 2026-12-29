//! What a close would take of Terraform's: a write that somebody typed in a pane, which
//! dies with it, and with the app its own applies and the tests that make real things.
//! What is asked then is `overterm_terraform::closing`'s.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use gpui::{App, Entity, Task};
use overterm_activity::process::Id;
use overterm_activity::signal::{Aim, Answer, Signal};
use overterm_activity::signals::Signals;
use overterm_activity::system::{self, System};
use overterm_platform::process::ProcessId;
use overterm_platform::{Unanswered, checkout_of};
use overterm_terraform::closing::{
    Button, Closing, InPane, Ours, Words, has_ended, inits_go, plans_go, question,
};
use overterm_window::{Closes, Going, Losing, Losses, Then, ends_with_the_app, would_lose};

use super::Terraforms;
use super::writes::below;
use crate::panes::Panes;

/// How often one that was interrupted is looked at.
const LOOKS: Duration = Duration::from_millis(500);

/// How long the checkouts of all their folders may take. The disk may not answer for
/// minutes, and the person has pressed Quit.
const ANSWERS: Duration = Duration::from_secs(1);

/// A terraform that writes, in a pane.
#[derive(Clone)]
struct Write {
    aim: Aim,
    says: InPane,
}

/// Finds the checkouts that they work in, as far as the disk answers.
#[derive(Clone)]
struct Checkouts {
    asked: Unanswered<PathBuf, PathBuf>,
    reads: Arc<dyn Fn(&Path) -> PathBuf + Send + Sync>,
}

impl Checkouts {
    fn new(reads: impl Fn(&Path) -> PathBuf + Send + Sync + 'static) -> Self {
        Self { asked: Unanswered::default(), reads: Arc::new(reads) }
    }

    /// What each of these folders is called: `envs/prod`, or the checkout's own name at its
    /// top. One whose checkout isn't told in time has its own name.
    fn names(&self, folders: Vec<PathBuf>) -> HashMap<PathBuf, String> {
        let reads = self.reads.clone();
        let tops = self.asked.ask(folders.clone(), ANSWERS, move |it: &PathBuf| reads(it));
        let name = |it: PathBuf| {
            let name = called(&it, tops.get(&it).unwrap_or(&it));
            (it, name)
        };
        folders.into_iter().map(name).collect()
    }
}

/// Asked from now on.
pub fn register(terraforms: &Entity<Terraforms>, panes: &Entity<Panes>, cx: &mut App) {
    let home = terraforms.read(cx).home.clone();
    let checkouts = Checkouts::new(move |it| checkout_of(it, Some(&home)));
    register_with(checkouts, terraforms, panes, cx);
}

fn register_with(
    checkouts: Checkouts,
    terraforms: &Entity<Terraforms>,
    panes: &Entity<Panes>,
    cx: &mut App,
) {
    let session = terraforms.read(cx).session().clone();
    ends_with_the_app(
        move |_| {
            let said = [plans_go(&session.planning()), inits_go(&session.setting_up())];
            let said: Vec<String> = said.into_iter().flatten().collect();
            (!said.is_empty()).then(|| said.join("\n\n"))
        },
        cx,
    );
    let (terraforms, panes) = (terraforms.clone(), panes.clone());
    would_lose(move |going, cx| looks(going, &checkouts, &terraforms, &panes, cx), cx);
}

fn looks(
    going: &Going,
    checkouts: &Checkouts,
    terraforms: &Entity<Terraforms>,
    panes: &Entity<Panes>,
    cx: &mut App,
) -> Task<Option<Losses>> {
    let closing = closing(going.closes);
    let of = terraforms.read(cx);
    // The app's own are asked about though Terraform was turned off since.
    let looks_at = if of.is_on(cx) { going.terminals.as_slice() } else { &[] };
    let roots: Vec<(ProcessId, String)> =
        looks_at.iter().filter_map(|it| Some((it.0.read(cx).root()?, it.1.clone()))).collect();
    let ours = (closing == Closing::App).then(|| of.session().clone());
    let checkouts = checkouts.clone();
    let signals = panes.read(cx).signals().clone();
    let found = cx.background_executor().spawn(async move {
        let mut found =
            Found { writes: writes(&system::here(), &roots, &checkouts), ..Found::default() };
        if let Some(session) = ours {
            let applies = session.applies().into_iter().filter(|it| !it.is_over());
            found.applies = applies.map(|it| (format!("apply:{}", it.id()), it.ours())).collect();
            let test = |it: overterm_terraform_run::session::TestRun| {
                let since = it.began().duration_since(UNIX_EPOCH).unwrap_or_default();
                (format!("test:{}:{}", it.place().name(), since.as_nanos()), it.ours())
            };
            found.tests = session.real_tests().into_iter().map(test).collect();
        }
        found
    });
    cx.spawn(async move |_| {
        let found = found.await;
        let there = found.names();
        let asks = move |new: &BTreeSet<String>| found.asks(new, closing, signals);
        Some(Losses { there, asks: Box::new(asks) })
    })
}

#[derive(Default)]
struct Found {
    writes: Vec<Write>,
    /// By their names.
    applies: Vec<(String, Ours)>,
    tests: Vec<(String, Ours)>,
}

impl Found {
    fn names(&self) -> BTreeMap<String, u64> {
        let writes = self.writes.iter().map(Write::name);
        let ours = self.applies.iter().chain(&self.tests).map(|it| it.0.clone());
        writes.chain(ours).map(|it| (it, 0)).collect()
    }

    fn asks(
        self,
        new: &BTreeSet<String>,
        closing: Closing,
        signals: Arc<Signals>,
    ) -> Option<Losing> {
        let mut writes = self.writes;
        writes.retain(|it| new.contains(&it.name()));
        let new_of = |all: Vec<(String, Ours)>| -> Vec<Ours> {
            all.into_iter().filter(|it| new.contains(&it.0)).map(|it| it.1).collect()
        };
        let panes: Vec<InPane> = writes.iter().map(|it| it.says.clone()).collect();
        let words = question(closing, &panes, &new_of(self.applies), &new_of(self.tests))?;
        Some(losing(words, closing, |button| match button {
            Button::Interrupt => Then::Ends(Box::new({
                let (writes, signals) = (writes.clone(), signals.clone());
                move |cx| interrupt(writes, closing, signals, cx)
            })),
            Button::CloseAnyway | Button::CloseNow => Then::Goes,
            Button::Cancel => Then::Stays,
        }))
    }
}

fn losing(words: Words, closing: Closing, then: impl Fn(Button) -> Then) -> Losing {
    let answer = |it: Button| (it.word(closing).to_owned(), then(it));
    let answers = words.buttons.into_iter().map(answer).collect();
    Losing { title: words.title, detail: words.detail, answers, is_destructive: false }
}

fn closing(closes: Closes) -> Closing {
    match closes {
        Closes::Pane => Closing::Pane,
        Closes::Tab => Closing::Tab,
        Closes::Window => Closing::Window,
        Closes::App => Closing::App,
    }
}

impl Write {
    fn name(&self) -> String {
        format!("process:{}:{}", self.aim.id.pid, self.aim.id.start)
    }
}

/// Those below the panes' shells, read now: a reading of a second ago may not have the one
/// that matters. Not for the interface's thread.
///
/// Each is among them whatever the disk does: one that doesn't answer costs a second or two
/// and a better name.
fn writes(
    system: &Arc<dyn System>,
    roots: &[(ProcessId, String)],
    checkouts: &Checkouts,
) -> Vec<Write> {
    if roots.is_empty() {
        return Vec::new();
    }
    let shells: Vec<_> = roots.iter().map(|it| it.0).collect();
    let mut found = below(system, &shells).0;
    found.retain(|it| it.2.is_some());
    let names = checkouts.names(found.iter().filter_map(|it| it.1.folder.clone()).collect());
    let write = |(id, it, root): (Id, overterm_terraform::running::Process, Option<usize>)| {
        let (_, title) = &roots[root?];
        let root = it.folder.and_then(|folder| names.get(&folder).cloned());
        let says = InPane { command: it.command, root, place: title.clone() };
        Some(Write { aim: Aim::new(id, system.identity(id).path), says })
    };
    found.into_iter().filter_map(write).collect()
}

fn called(folder: &Path, top: &Path) -> String {
    let below = folder.strip_prefix(top).unwrap_or(folder);
    let last = || folder.file_name().unwrap_or(folder.as_os_str());
    let name = if below.as_os_str().is_empty() { last() } else { below.as_os_str() };
    name.to_string_lossy().into_owned()
}

/// Asks them to end, as Ctrl-C does, and what there is to ask once they have.
fn interrupt(
    writes: Vec<Write>,
    closing: Closing,
    signals: Arc<Signals>,
    cx: &mut App,
) -> Task<Option<Losing>> {
    let aims: Vec<Aim> = writes.iter().map(|it| it.aim.clone()).collect();
    let sends = cx.background_executor().spawn(async move {
        let send = |aim: &Aim| match signals.interrupt_group(aim) {
            // Beside other programs, in a script say, it is the only one that is meant.
            Answer::Refused(_) => signals.send(Signal::Interrupt, aim),
            answer => answer,
        };
        aims.iter().map(send).find_map(|it| match it {
            Answer::Sent { .. } | Answer::Ended { .. } => None,
            Answer::Refused(why) => Some(format!("{why}.")),
            Answer::RunsAnother { .. } => Some("Another program runs in its place now.".into()),
            Answer::Failed(number) => Some(format!("The system refuses it, with {number}.")),
        })
    });
    cx.spawn(async move |cx| {
        if let Some(why) = sends.await {
            let title = "Terraform couldn’t be interrupted.".to_owned();
            let detail = format!("{why} Press Ctrl-C in its pane.");
            let answers = vec![("OK".into(), Then::Stays)];
            return Some(Losing { title, detail, answers, is_destructive: false });
        }
        let ids: Arc<[Id]> = writes.iter().map(|it| it.aim.id).collect();
        loop {
            let ids = ids.clone();
            let looks = async move { ids.iter().any(|it| lives(*it)) };
            if !cx.background_executor().spawn(looks).await {
                break;
            }
            cx.background_executor().timer(LOOKS).await;
        }
        let panes: Vec<InPane> = writes.into_iter().map(|it| it.says).collect();
        let words = has_ended(closing, &panes)?;
        Some(losing(words, closing, |button| match button {
            Button::CloseNow => Then::Goes,
            _ => Then::Stays,
        }))
    })
}

fn lives(id: Id) -> bool {
    system::here().process(id.pid).is_some_and(|it| it.id == id && !it.is_zombie())
}

#[cfg(all(test, unix))]
pub(super) mod tests;
