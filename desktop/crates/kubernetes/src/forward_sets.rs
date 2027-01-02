//! The forwards a checkout needs, kept as a set and started together. Each worktree has its
//! own, so one whose near end another forward or program has goes to a free one. It is kept
//! in Overterm's folder, never in the repository, and says no pod.
//!
//! Nothing starts by itself. On production each is asked about on the page first: a set only
//! starts those that a person said yes to since the app began.

use std::collections::BTreeMap;
use std::path::Path;

use gpui::{Context as Cx, EntityId, Task};
use overterm_kube::forward::{free_port, unusable};
use serde_json::{Map, Value};

use crate::clusters::Clusters;
use crate::forwards::{Forward, Kept, Wanted};
use crate::remembered;

#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub name: String,
    pub entries: Vec<Kept>,
    /// What the Swift app says of it besides.
    pub others: Map<String, Value>,
}

/// By the checkout.
pub type Sets = BTreeMap<String, Set>;

#[derive(Default)]
pub struct All {
    all: Sets,
    /// What the last start said of each checkout's.
    notes: BTreeMap<String, Vec<String>>,
    pub unkept: Option<String>,
    is_unreadable: bool,
    starting: Option<Task<()>>,
}

/// A checkout's set beside what runs.
pub struct Stands<'a> {
    pub set: Option<&'a Set>,
    pub notes: &'a [String],
    /// How many of the set run.
    pub up: usize,
    /// Whether something runs here that isn't in the set.
    pub is_more: bool,
}

impl Kept {
    /// The checkout it was started for.
    pub fn checkout(&self) -> Option<&str> {
        self.others.get("checkout")?.as_str()
    }

    fn is_same(&self, other: &Self) -> bool {
        let of = |it: &Self| (it.context.clone(), it.goes.target.clone(), it.goes.remote);
        of(self) == of(other)
    }

    /// `svc/web:80`.
    fn said(&self) -> String {
        format!("{}:{}", self.goes.target, self.goes.remote)
    }
}

/// It goes, and isn't another checkout's.
fn is_here(it: &Forward, checkout: &str) -> bool {
    !it.state.is_stopped() && it.kept.checkout().is_none_or(|it| it == checkout)
}

fn called(checkout: &str) -> &str {
    Path::new(checkout).file_name().and_then(|it| it.to_str()).unwrap_or(checkout)
}

impl Clusters {
    pub(crate) fn forward_sets_come_back(&mut self, read: Result<Sets, String>) {
        self.sets.is_unreadable = read.is_err();
        match read {
            Ok(all) => (self.sets.all, self.sets.unkept) = (all, None),
            Err(why) => {
                self.sets.unkept = Some(format!(
                    "The checkouts' sets of forwards couldn't be read: {why}. Their file is laid \
                     aside once you keep one."
                ));
            }
        }
    }

    pub fn unkept_sets(&self) -> Option<&str> {
        self.sets.unkept.as_deref()
    }

    /// How `checkout`'s stands. `context`: the one that it is bound to.
    pub fn forward_set(&self, checkout: &str, context: &str) -> Stands<'_> {
        let set = self.sets.all.get(checkout);
        let entries = set.map(|it| &*it.entries).unwrap_or_default();
        let runs = |entry: &&Kept| {
            self.forwards().iter().any(|it| is_here(it, checkout) && it.kept.is_same(entry))
        };
        let is_more = self.forwards_for(checkout, context).any(|it| {
            let is_it = |entry: &Kept| entry.is_same(&it.kept);
            !entries.iter().any(is_it)
        });
        let up = entries.iter().filter(runs).count();
        let notes = self.sets.notes.get(checkout).map(|it| &**it).unwrap_or_default();
        Stands { set, notes, up, is_more }
    }

    /// The one that runs for an entry of `checkout`'s set.
    pub fn forward_of(&self, checkout: &str, entry: &Kept) -> Option<&Forward> {
        self.forwards().iter().find(|it| is_here(it, checkout) && it.kept.is_same(entry))
    }

    fn forwards_for(&self, checkout: &str, context: &str) -> impl Iterator<Item = &Forward> {
        let is_its = move |it: &&Forward| is_here(it, checkout) && it.kept.context == context;
        self.forwards().iter().filter(is_its)
    }

    /// What runs of `context` and no other checkout started is the set now, with what it had
    /// of that.
    pub fn keep_forward_set(&mut self, checkout: &str, context: &str, cx: &mut Cx<Self>) {
        let known = self.sets.all.get(checkout);
        let mut set = known.cloned().unwrap_or_else(|| Set {
            name: format!("{} forwards", called(checkout)),
            entries: Vec::new(),
            others: Map::new(),
        });
        let mut ids = Vec::new();
        for it in self.forwards_for(checkout, context) {
            ids.push(it.id);
            if !set.entries.iter().any(|entry| entry.is_same(&it.kept)) {
                let mut entry = it.kept.clone();
                // Whose it is and which tab asked for it is the forward's.
                entry.others.retain(|key, _| !matches!(&**key, "checkout" | "tab"));
                set.entries.push(entry);
            }
        }
        if set.entries.is_empty() {
            return;
        }
        self.forwards_are_of(&ids, checkout, cx);
        self.sets.all.insert(checkout.to_owned(), set);
        self.sets.notes.remove(checkout);
        self.keep_forward_sets(cx);
    }

    /// Nothing typed leaves it as it is called.
    pub fn rename_forward_set(&mut self, checkout: &str, name: &str, cx: &mut Cx<Self>) {
        let name = name.trim();
        let set = self.sets.all.get_mut(checkout);
        let Some(set) = set.filter(|it| !name.is_empty() && it.name != name) else { return };
        name.clone_into(&mut set.name);
        self.keep_forward_sets(cx);
    }

    /// Its forwards stop.
    pub fn forget_forward_set(&mut self, checkout: &str, cx: &mut Cx<Self>) {
        self.stop_forward_set(checkout, cx);
        if self.sets.all.remove(checkout).is_some() {
            self.keep_forward_sets(cx);
        }
    }

    pub fn stop_forward_set(&mut self, checkout: &str, cx: &mut Cx<Self>) {
        self.sets.starting = None;
        self.sets.notes.remove(checkout);
        self.stop_those(|it| it.kept.checkout() == Some(checkout), cx);
        cx.notify();
    }

    /// Starts those that don't run, each at its own near end or, where that is somebody
    /// else's, at a free one. What isn't started is noted, and why. `from`: the terminal in
    /// front.
    pub fn start_forward_set(&mut self, checkout: &str, from: Option<EntityId>, cx: &mut Cx<Self>) {
        let Some(set) = self.sets.all.get(checkout) else { return };
        let left = set.entries.iter().filter(|it| self.forward_of(checkout, it).is_none());
        let steps: Vec<_> = left.map(|it| (it.clone(), self.wants(it))).collect();
        let mut taken = self.taken_ports();
        // Whose a port is, for the note.
        let whose: BTreeMap<u16, String> = self
            .forwards()
            .iter()
            .filter(|it| !it.state.is_stopped())
            .map(|it| {
                let theirs = it.kept.checkout().filter(|it| *it != checkout);
                let by = theirs.map(|it| format!("{} has it", called(it)));
                let by = by.unwrap_or_else(|| format!("the forward to {} has it", it.kept.said()));
                (it.kept.goes.local, by)
            })
            .collect();
        let chosen = cx.background_executor().spawn(async move {
            let mut notes = Vec::new();
            let mut starts = Vec::new();
            for (kept, wanted) in steps {
                let mut wanted = match wanted {
                    Ok(wanted) => wanted,
                    Err(why) => {
                        notes.push(format!("{}: {why}", kept.said()));
                        continue;
                    }
                };
                let near = wanted.goes.local;
                let why = unusable(near, &taken);
                let Some(local) = free_port(Some(near), &taken) else {
                    notes.push(format!("{}: no free port was found on this computer", kept.said()));
                    continue;
                };
                if let Some(why) = why {
                    let by = whose.get(&near).cloned();
                    let by = by.unwrap_or_else(|| why.trim_end_matches('.').to_owned());
                    notes.push(format!("{} is on {local}, not {near}: {by}", kept.said()));
                }
                taken.insert(local);
                wanted.goes.local = local;
                starts.push((wanted, kept));
            }
            (notes, starts)
        });
        let checkout = checkout.to_owned();
        self.sets.starting = Some(cx.spawn(async move |this, cx| {
            let (notes, starts) = chosen.await;
            let _ = this.update(cx, |this, cx| {
                this.sets.starting = None;
                this.sets.notes.insert(checkout.clone(), notes);
                for (wanted, kept) in starts {
                    // One that stopped gives way to the new one.
                    this.stop_those(
                        |it| {
                            let is_its = it.kept.checkout() == Some(&checkout);
                            is_its && it.state.is_stopped() && it.kept.is_same(&kept)
                        },
                        cx,
                    );
                    let mut others = kept.others;
                    others.insert("checkout".into(), checkout.clone().into());
                    let id = this.start_forward_of(wanted, others, cx);
                    if let Some(from) = from {
                        this.began_from(id, from);
                    }
                }
                cx.notify();
            });
        }));
    }

    /// What it begins with, or why it doesn't.
    fn wants(&self, kept: &Kept) -> Result<Wanted, String> {
        let (name, goes) = (&kept.context, &kept.goes);
        let Some(context) = self.contexts.get(name).cloned() else {
            return Err(format!("{name} is no longer in the kubeconfig"));
        };
        if kept.way.as_ref().is_some_and(|it| *it != context.way()) {
            return Err(format!("{name} is another cluster or user in the kubeconfig now"));
        }
        if context.is_as_production() && !self.has_agreed(&context, &goes.target) {
            return Err(format!(
                "{name} is production: forward it from the page, where you're asked"
            ));
        }
        match self.ways().map(|it| it.refused_forward(&context, &goes.target)) {
            None => Err("Kubernetes is off".into()),
            Some(Some(why)) => Err(why),
            Some(None) => Ok(Wanted { context, goes: goes.clone() }),
        }
    }

    fn keep_forward_sets(&mut self, cx: &mut Cx<Self>) {
        let all = self.sets.all.clone();
        let sets_aside = std::mem::take(&mut self.sets.is_unreadable);
        self.sets.unkept = None;
        let failed = move |this: &mut Self, why| {
            this.sets.unkept = Some(format!("The set of forwards couldn't be kept: {why}"));
            this.sets.is_unreadable = sets_aside;
        };
        self.writes(move |it| remembered::keep_forward_sets(it, &all, sets_aside), failed, cx);
        cx.notify();
    }
}
