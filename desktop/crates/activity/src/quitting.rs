//! Quitting while something is stopped from the page: once the app is gone
//! nobody lets it go on, so the person says first what is to be with it.

use std::collections::{BTreeMap, HashSet};

use gpui::{App, Task};
use overterm_activity::held::{AtQuit, Held};
use overterm_activity::process::Id;
use overterm_window::{Closes, Losing, Losses, Then, on_stay, would_lose};

use crate::Reads;

/// The one name by which a close knows it.
fn name(id: Id) -> String {
    format!("suspended:{}:{}", id.pid, id.start)
}

impl Reads {
    /// Asked from now on, whichever way the app ends.
    pub fn asks_before_a_quit(&self, cx: &mut App) {
        let reads = self.clone();
        let looks = move |going: &overterm_window::Going, cx: &mut App| {
            let is_app = going.closes == Closes::App;
            Task::ready(is_app.then(|| reads.losses(cx)))
        };
        would_lose(looks, cx);
        let reads = self.clone();
        on_stay(move |cx| reads.holding.update(cx, |it, _| it.stays.clear()), cx);
    }

    fn losses(&self, cx: &App) -> Losses {
        let members = self.holding.read(cx).members();
        let ids: Vec<Id> = members.iter().map(|it| it.0.id).collect();
        let there: BTreeMap<String, u64> = ids.iter().map(|it| (name(*it), 0)).collect();
        let reads = self.clone();
        let asks = move |new: &std::collections::BTreeSet<String>| {
            let new: HashSet<Id> = ids.into_iter().filter(|it| new.contains(&name(*it))).collect();
            let asked = Held::at_quit(new.len())?;
            let (leaves, of) = (reads.clone(), new.clone());
            let resumes = Then::GoesAfter(Box::new(move |cx| {
                let goes = reads.let_go(&new, cx);
                cx.spawn(async move |_| not_resumed(&goes.await))
            }));
            let stays = Then::GoesAfter(Box::new(move |cx| {
                leaves.holding.update(cx, |it, _| it.stays.extend(of));
                Task::ready(None)
            }));
            Some(losing(asked, [resumes, stays, Then::Stays]))
        };
        Losses { there, asks: Box::new(asks) }
    }
}

fn losing<const N: usize>(AtQuit { title, detail, buttons }: AtQuit, then: [Then; N]) -> Losing {
    let words = buttons.iter().map(|it| (*it).to_owned());
    Losing { title, detail, answers: words.zip(then).collect(), is_destructive: false }
}

fn not_resumed(failed: &[(u32, String, String)]) -> Option<Losing> {
    let mut asked = losing(Held::not_resumed(failed)?, [Then::Stays, Then::Goes]);
    // In a close's questions the no is the last. Return is a no here too: nobody would let
    // these go on any more.
    asked.answers.reverse();
    asked.is_destructive = true;
    Some(asked)
}
