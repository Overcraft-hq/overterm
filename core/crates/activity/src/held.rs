//! What Activity stopped or put in the background, and holds until the person
//! lets it go on: nobody else can say of a process who stopped it.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::process::{Id, Process};
use crate::signal::{Aim, Answer};
use crate::table::Table;
use crate::text::{count, displayed};

/// One Suspend: a process and what was stopped with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suspension {
    pub root: Id,
    /// In the order they were stopped: parents first. The root is the first.
    pub members: Vec<(Aim, String)>,
    /// When, on the clock of the processes' starts.
    pub at: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Held {
    suspensions: Vec<Suspension>,
    background: HashMap<Id, u64>,
    resumed: HashMap<Id, u64>,
}

/// What is asked when Overterm quits: a title, what is below it, and the
/// buttons, the first of which Return presses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtQuit {
    pub title: String,
    pub detail: String,
    pub buttons: &'static [&'static str],
}

impl Held {
    /// A reading begun this shortly after a change may not have it yet.
    pub const SETTLES: Duration = Duration::from_secs(2);

    pub fn suspensions(&self) -> &[Suspension] {
        &self.suspensions
    }

    pub fn stopped(&self) -> HashSet<Id> {
        self.members().map(|(aim, _)| aim.id).collect()
    }

    pub fn background(&self) -> HashSet<Id> {
        self.background.keys().copied().collect()
    }

    fn members(&self) -> impl Iterator<Item = &(Aim, String)> {
        self.suspensions.iter().flat_map(|suspension| &suspension.members)
    }

    /// Those that were sent a stop.
    pub fn suspended(&mut self, members: Vec<(Aim, String)>, now: u64) {
        let Some((root, _)) = members.first() else { return };
        let ids: HashSet<Id> = members.iter().map(|(aim, _)| aim.id).collect();
        let root = root.id;
        self.let_go(|id| ids.contains(&id));
        self.suspensions.push(Suspension { root, members, at: now });
    }

    /// Whom a Resume of `id` continues, parents first: everything that was
    /// stopped with it when it was the one asked about.
    pub fn to_resume(&self, id: Id) -> Vec<(Aim, String)> {
        let whole = self.suspensions.iter().find(|suspension| suspension.root == id);
        match whole {
            Some(whole) => whole.members.clone(),
            None => self.members().filter(|(aim, _)| aim.id == id).cloned().collect(),
        }
    }

    /// Of those that a question listed, the ones that are held still. One
    /// that went on meanwhile and was stopped again is its shell's.
    pub fn still_held(&self, listed: &[Aim]) -> Vec<Aim> {
        let held = self.stopped();
        listed.iter().filter(|aim| held.contains(&aim.id)).cloned().collect()
    }

    /// They go on, or have ended.
    pub fn resumed(&mut self, ids: &HashSet<Id>, now: u64) {
        self.resumed.retain(|_, at| !is_settled(*at, now));
        self.resumed.extend(ids.iter().map(|id| (*id, now)));
        self.let_go(|id| ids.contains(&id));
    }

    /// Went on a moment ago: a reading that has it stopped is an old one.
    pub fn went_on(&self, id: Id, now: u64) -> bool {
        self.resumed.get(&id).is_some_and(|at| !is_settled(*at, now))
    }

    /// Takes the answers to a Resume. One that was refused or failed is held
    /// still, and is returned with why.
    pub fn answered(&mut self, answers: &[(Aim, Answer)], now: u64) -> Vec<(Aim, Answer)> {
        let is_kept = |answer: &Answer| matches!(answer, Answer::Refused(_) | Answer::Failed(_));
        let gone = answers.iter().filter(|(_, answer)| !is_kept(answer)).map(|(aim, _)| aim.id);
        self.resumed(&gone.collect(), now);
        answers.iter().filter(|(_, answer)| is_kept(answer)).cloned().collect()
    }

    pub fn put_in_background(&mut self, id: Id, now: u64) {
        self.background.insert(id, now);
    }

    pub fn runs_normally(&mut self, id: Id) {
        self.background.remove(&id);
    }

    /// Lets go of what a reading, begun at `now`, has ended or running again.
    pub fn observe(&mut self, table: &Table, now: u64) {
        let live = |id: Id| table.get(id).filter(|process| !process.is_zombie());
        for suspension in &mut self.suspensions {
            if is_settled(suspension.at, now) {
                suspension.members.retain(|(aim, _)| live(aim.id).is_some_and(Process::is_stopped));
            }
        }
        self.suspensions.retain(|suspension| !suspension.members.is_empty());
        self.background.retain(|id, at| !is_settled(*at, now) || live(*id).is_some());
    }

    fn let_go(&mut self, goes: impl Fn(Id) -> bool) {
        for suspension in &mut self.suspensions {
            suspension.members.retain(|(aim, _)| !goes(aim.id));
        }
        self.suspensions.retain(|suspension| !suspension.members.is_empty());
    }

    /// `still`: how many are stopped now, read again.
    pub fn at_quit(still: usize) -> Option<AtQuit> {
        let (are, them, stay, their) = match still {
            0 => return None,
            1 => ("A process you suspended from Activity is".to_owned(), "it", "it stays", "its"),
            _ => (
                format!("{still} processes you suspended from Activity are"),
                "them",
                "they stay",
                "their",
            ),
        };
        Some(AtQuit {
            title: format!("{are} still stopped"),
            detail: format!(
                "Nothing continues {them} once Overterm is gone: {stay} stopped, holding {their} \
                 memory and ports. Resume and Quit continues each first, by the process it was \
                 stopped as."
            ),
            buttons: &["Resume and Quit", "Quit", "Cancel"],
        })
    }

    /// Some couldn't be continued: quitting is asked again. Each with its
    /// name and why.
    pub fn not_resumed(failed: &[(u32, String, String)]) -> Option<AtQuit> {
        if failed.is_empty() {
            return None;
        }
        let mut lines: Vec<String> = failed
            .iter()
            .map(|(pid, name, why)| format!("pid {pid} {}: {why}", displayed(name)))
            .collect();
        let stay = if failed.len() == 1 { "It stays" } else { "They stay" };
        lines.push(format!(
            "{stay} stopped once Overterm is gone. Resume All on the Activity page tries again."
        ));
        let what = match failed.len() {
            1 => "A process".to_owned(),
            more => count(more, "process", "processes"),
        };
        Some(AtQuit {
            title: format!("{what} you suspended couldn’t be resumed"),
            detail: lines.join("\n"),
            buttons: &["Don’t Quit", "Quit Anyway"],
        })
    }
}

fn is_settled(at: u64, now: u64) -> bool {
    now.saturating_sub(at) > Held::SETTLES.as_micros() as u64
}

#[cfg(test)]
mod tests;
