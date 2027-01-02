//! The rows of a list as a watch keeps changing them.
//!
//! A row keeps its *slot*, a small number, for as long as its object is in the
//! list. What is sorted and filtered is therefore a list of numbers
//! ([`View`](crate::view::View)), and a change to one row moves numbers and
//! never rows. The order of all rows, by namespace and name, is such a list
//! too, and it is also the index: a row is found in it by halving, so its name
//! is not kept a second time in a map.
//!
//! What changed is written into a journal with an end: each view reads on from
//! where it was, however many views there are and however seldom each is drawn.
//! One that comes too late, for the journal forgets, is made anew.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::health::{self, Pod, Rollout, Tone};
use crate::kind::{Kind, Known};
use crate::row::{Changed, Id, Row, RowId};
use crate::shown::ColumnId;
use crate::table::{Columns, Table};
use crate::time;

/// A change to one row.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// It is new, or no longer what it was: a watch may say either of a row
    /// that is known or not.
    Put(Row),
    Gone(RowId),
}

impl Change {
    pub fn id(&self) -> Id<'_> {
        match self {
            Self::Put(row) => row.id(),
            Self::Gone(id) => id.as_ref(),
        }
    }
}

/// How much is kept at most. A list beyond it is cut, and says so.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub rows: usize,
    pub bytes: usize,
}

impl Default for Limits {
    /// Far more than a cluster has: Kubernetes itself is made for 150,000 pods.
    fn default() -> Self {
        Self { rows: 1_000_000, bytes: 512 * 1024 * 1024 }
    }
}

/// The rows of one kind, in the order of their namespaces and names.
#[derive(Debug)]
pub struct Rows {
    kind: Kind,
    known: Known,
    columns: Arc<Columns>,
    slots: Vec<Slot>,
    /// Slots of rows that are gone, for those to come.
    free: Vec<u32>,
    order: Vec<u32>,
    wrong: usize,
    bytes: usize,
    limits: Limits,
    cut: bool,
    /// Another one each time the journal means nothing any more.
    pub(crate) life: u64,
    /// How many entries the journal ever had.
    pub(crate) clock: u64,
    journal: VecDeque<Entry>,
}

#[derive(Debug)]
struct Slot {
    row: Option<Row>,
    /// Where the row's age is counted from, or `NO_TIME`.
    born: i64,
    wrong: bool,
    /// Whether a list that comes row by row has said it is there.
    seen: bool,
}

const NO_TIME: i64 = i64::MIN;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry {
    pub(crate) slot: u32,
    /// `None`: another object is in the slot now, or none.
    pub(crate) changed: Option<Changed>,
}

fn next_life() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed)
}

impl Rows {
    pub fn new(kind: Kind) -> Self {
        Self::within(kind, Limits::default())
    }

    pub fn within(kind: Kind, limits: Limits) -> Self {
        Self {
            known: kind.known(),
            kind,
            columns: Arc::default(),
            slots: Vec::new(),
            free: Vec::new(),
            order: Vec::new(),
            wrong: 0,
            bytes: 0,
            limits,
            cut: false,
            life: next_life(),
            clock: 0,
            journal: VecDeque::new(),
        }
    }

    pub fn kind(&self) -> &Kind {
        &self.kind
    }

    pub fn columns(&self) -> &Arc<Columns> {
        &self.columns
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// How many are not as they should be: a pod that fails, a workload short
    /// of its replicas, a Job that failed, a node that is not Ready. Always
    /// none for a kind whose rows don't say
    /// ([`says_what_is_wrong`](crate::health::says_what_is_wrong)).
    pub fn wrong(&self) -> usize {
        self.wrong
    }

    /// Whether some rows were left out, for there were too many.
    pub fn is_cut(&self) -> bool {
        self.cut
    }

    /// The bytes of its rows.
    pub fn size(&self) -> usize {
        self.bytes
    }

    pub fn get(&self, id: Id<'_>) -> Option<Listed<'_>> {
        let place = self.order.binary_search_by(|slot| self.id(*slot).cmp(&id)).ok()?;
        self.listed(self.order[place])
    }

    /// All of them, by namespace, then by name.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Listed<'_>> {
        self.order
            .iter()
            .map(|slot| self.listed(*slot).expect("the order has only slots with rows"))
    }

    /// The whole list, or `namespace`'s part of it: what is not in `table` is
    /// gone. `now`, when it came, in milliseconds since 1970.
    pub fn list(&mut self, namespace: Option<&str>, table: Table, now: i64) {
        self.lay_out(&table.columns);
        self.cut &= namespace.is_some();
        // A row that says it is elsewhere has no place in this part.
        let here = table
            .rows
            .into_iter()
            .filter(|row| namespace.is_none() || row.namespace() == namespace);
        self.merge(self.range(namespace), here.map(Change::Put).collect(), true, now);
    }

    /// The list, or `namespace`'s part of it, comes again row by row, as
    /// changes: what is there stays, until [`end`](Self::end) takes away what
    /// no change named.
    pub fn begin(&mut self, namespace: Option<&str>) {
        self.cut &= namespace.is_some();
        for at in self.range(namespace) {
            self.slots[self.order[at] as usize].seen = false;
        }
    }

    /// Every row there is has come since [`begin`](Self::begin).
    pub fn end(&mut self, namespace: Option<&str>) {
        let gone: Vec<usize> =
            self.range(namespace).filter(|at| !self.slots[self.order[*at] as usize].seen).collect();
        self.settle(&[], &gone);
    }

    /// Changes in the order they came.
    pub fn change(&mut self, changes: Vec<Change>, now: i64) {
        self.merge(0..self.order.len(), changes, false, now);
    }

    /// `namespace` is no longer listed.
    pub fn leave(&mut self, namespace: &str) {
        let gone: Vec<usize> = self.range(Some(namespace)).collect();
        self.settle(&[], &gone);
    }

    /// Where a namespace's rows are; all of them for none.
    fn range(&self, namespace: Option<&str>) -> Range<usize> {
        let Some(namespace) = namespace else { return 0..self.order.len() };
        let of = |slot: &u32| self.id(*slot).namespace.unwrap_or_default();
        let start = self.order.partition_point(|slot| of(slot) < namespace);
        let count = self.order[start..].partition_point(|slot| of(slot) == namespace);
        start..start + count
    }

    /// The columns the cells go by, from here on. Others than before make
    /// every row another one; none at all is an answer that didn't say.
    pub fn lay_out(&mut self, columns: &Arc<Columns>) {
        if columns.is_empty() || self.columns == *columns {
            return;
        }
        self.columns = columns.clone();
        self.forget();
        self.wrong = 0;
        for slot in &mut self.slots {
            slot.wrong = slot
                .row
                .as_ref()
                .is_some_and(|row| health::is_well(row, &self.columns, self.known) == Some(false));
            self.wrong += usize::from(slot.wrong);
        }
    }

    /// The one way rows change. The changes are sorted, each finds its place
    /// from the last one's on, and the stretches between them are left alone:
    /// one row of ten thousand, a namespace, and a whole list again differ only
    /// in how many places there are. With `whole`, the rows of `range` that no
    /// change names are gone.
    fn merge(&mut self, range: Range<usize>, mut changes: Vec<Change>, whole: bool, now: i64) {
        changes.sort_by(|a, b| a.id().cmp(&b.id()));
        let mut changes = changes.into_iter().peekable();
        let (mut came, mut gone) = (Vec::new(), Vec::new());
        let mut at = range.start;
        while let Some(change) = changes.next() {
            if changes.peek().is_some_and(|next| next.id() == change.id()) {
                // What came later stands.
                continue;
            }
            if whole {
                // The lists are nearly the same: side by side is quickest.
                while at < range.end && self.id(self.order[at]) < change.id() {
                    gone.push(at);
                    at += 1;
                }
            } else {
                at +=
                    self.order[at..range.end].partition_point(|slot| self.id(*slot) < change.id());
            }
            let slot = self.order[at..range.end]
                .first()
                .copied()
                .filter(|slot| self.id(*slot) == change.id());
            match (change, slot) {
                (Change::Put(row), Some(slot)) if self.has_room(&row, Some(slot)) => {
                    self.replace(slot, row, now)
                }
                (Change::Put(row), None) if self.has_room(&row, None) => {
                    came.push((at, self.take_in(row, now)))
                }
                (Change::Gone(_), None) => {}
                (change, slot) => {
                    self.cut |= matches!(change, Change::Put(_));
                    gone.extend(slot.map(|_| at));
                }
            }
            at += usize::from(slot.is_some());
        }
        if whole {
            gone.extend(at..range.end);
        }
        self.settle(&came, &gone);
    }

    /// Puts the slots of `came` before the places they name and lets go of the
    /// rows at the places in `gone`; both in order.
    fn settle(&mut self, came: &[(usize, u32)], gone: &[usize]) {
        if came.is_empty() && gone.is_empty() {
            return;
        }
        for place in gone {
            self.let_go(self.order[*place]);
        }
        let mut order = Vec::with_capacity(self.order.len() + came.len() - gone.len());
        let mut came = came.iter().peekable();
        let mut at = 0;
        for end in gone.iter().copied().chain([self.order.len()]) {
            while let Some((place, slot)) = came.next_if(|(place, _)| *place <= end) {
                order.extend_from_slice(&self.order[at..*place]);
                order.push(*slot);
                at = *place;
            }
            order.extend_from_slice(&self.order[at..end]);
            at = end + 1;
        }
        self.order = order;
        self.tidy();
    }

    fn has_room(&self, row: &Row, instead_of: Option<u32>) -> bool {
        let old = instead_of.and_then(|slot| self.slots[slot as usize].row.as_ref());
        let rows = self.slots.len() - self.free.len() + usize::from(old.is_none());
        rows <= self.limits.rows
            && self.bytes + row.size() - old.map_or(0, Row::size) <= self.limits.bytes
    }

    fn take_in(&mut self, row: Row, now: i64) -> u32 {
        let wrong = health::is_well(&row, &self.columns, self.known) == Some(false);
        self.bytes += row.size();
        self.wrong += usize::from(wrong);
        let taken = Slot { born: self.born(&row, now), wrong, seen: true, row: Some(row) };
        let slot = match self.free.pop() {
            Some(slot) => {
                self.slots[slot as usize] = taken;
                slot
            }
            None => {
                self.slots.push(taken);
                (self.slots.len() - 1) as u32
            }
        };
        self.note(Entry { slot, changed: None });
        slot
    }

    fn let_go(&mut self, slot: u32) {
        let gone = &mut self.slots[slot as usize];
        self.bytes -= gone.row.take().map_or(0, |row| row.size());
        self.wrong -= usize::from(std::mem::take(&mut gone.wrong));
        self.free.push(slot);
        self.note(Entry { slot, changed: None });
    }

    fn replace(&mut self, slot: u32, row: Row, now: i64) {
        let born = self.born(&row, now);
        let known = &mut self.slots[slot as usize];
        known.seen = true;
        let old = known.row.as_ref().expect("a slot in the order has its row");
        if *old == row && row.created().is_some() {
            return;
        }
        let mut changed = row.changed_from(old);
        if known.born != NO_TIME && born != NO_TIME {
            // An Age cell is what the server said when it answered, rounded
            // down: `5h` is said for an hour. While the age reckoned on from
            // before is said the same way, it is the better known one, and
            // nothing changed: taken from the cell each time, an age would go
            // back whenever its row changes.
            let reckoned = time::said((now - known.born) / 1_000);
            let aged = self.columns.age.filter(|_| row.created().is_none());
            let same = born == known.born || aged.is_some_and(|at| row.cell(at).text == reckoned);
            known.born = if same { known.born } else { born };
            for at in [self.columns.age, self.columns.created].into_iter().flatten() {
                changed = changed.without(at);
                changed = if same { changed } else { changed.and(Changed::cell(at)) };
            }
        } else {
            known.born = born;
        }
        self.bytes = self.bytes + row.size() - old.size();
        self.wrong -= usize::from(known.wrong);
        known.wrong = health::is_well(&row, &self.columns, self.known) == Some(false);
        self.wrong += usize::from(known.wrong);
        known.row = Some(row);
        if !changed.is_nothing() {
            self.note(Entry { slot, changed: Some(changed) });
        }
    }

    /// When the object was made: its metadata's word, a Created At cell's, or
    /// as long ago as its Age cell says. An event, which has none of these, is as old as
    /// it was seen last.
    fn born(&self, row: &Row, now: i64) -> i64 {
        let created = || time::parse(row.cell(self.columns.created?).text);
        let aged = || {
            now.checked_sub(
                time::duration(row.cell(self.columns.age.or(self.columns.seen)?).text)?
                    .checked_mul(1_000)?,
            )
        };
        row.created().or_else(created).or_else(aged).unwrap_or(NO_TIME)
    }

    fn note(&mut self, entry: Entry) {
        if self.journal.len() >= (self.order.len() / 8).max(256) {
            self.journal.pop_front();
        }
        self.journal.push_back(entry);
        self.clock += 1;
    }

    /// What happened since `clock`; `None` where that is forgotten.
    pub(crate) fn since(&self, clock: u64) -> Option<impl Iterator<Item = &Entry>> {
        let entries = usize::try_from(self.clock - clock).ok()?;
        Some(self.journal.range(self.journal.len().checked_sub(entries)?..))
    }

    fn forget(&mut self) {
        self.life = next_life();
        self.journal = VecDeque::new();
    }

    /// A list that was long once doesn't keep its slots for ever.
    fn tidy(&mut self) {
        if self.free.len() < 1_024 || self.free.len() < 3 * self.order.len() {
            return;
        }
        let mut slots = std::mem::take(&mut self.slots);
        let mut taken = |slot: &u32| {
            std::mem::replace(
                &mut slots[*slot as usize],
                Slot { row: None, born: NO_TIME, wrong: false, seen: false },
            )
        };
        self.slots = self.order.iter().map(&mut taken).collect();
        self.order = (0..self.slots.len() as u32).collect();
        self.free = Vec::new();
        self.forget();
    }

    fn id(&self, slot: u32) -> Id<'_> {
        self.slots[slot as usize].row.as_ref().map_or(Id { namespace: None, name: "" }, Row::id)
    }

    /// How many slots there are, with a row or without.
    pub(crate) fn slots(&self) -> usize {
        self.slots.len()
    }

    pub(crate) fn order(&self) -> &[u32] {
        &self.order
    }

    pub(crate) fn listed(&self, slot: u32) -> Option<Listed<'_>> {
        let at = self.slots.get(slot as usize)?;
        Some(Listed { rows: self, row: at.row.as_ref()?, born: at.born, wrong: at.wrong })
    }
}

/// A row in its list: with the list's columns and its kind, its cells mean
/// something.
#[derive(Clone, Copy, Debug)]
pub struct Listed<'a> {
    rows: &'a Rows,
    row: &'a Row,
    born: i64,
    wrong: bool,
}

impl<'a> Listed<'a> {
    pub fn id(self) -> Id<'a> {
        self.row.id()
    }

    pub fn row(self) -> &'a Row {
        self.row
    }

    /// The list it is in.
    pub fn list(self) -> &'a Rows {
        self.rows
    }

    /// What its cells say of a pod; `None` for another kind.
    pub fn pod(self) -> Option<Pod<'a>> {
        if self.rows.known == Known::Pods { Pod::of(self.row, &self.rows.columns) } else { None }
    }

    /// How a Deployment does, where the server's list has no Status for it.
    pub fn rollout(self) -> Option<Rollout> {
        let applies = self.rows.known == Known::Deployments && self.rows.columns.status.is_none();
        if applies { Rollout::of(self.row, &self.rows.columns) } else { None }
    }

    /// Its Status; a Deployment's, read off its counts; or, for a kind with
    /// none, its Type: a Service's, a Secret's, an event's.
    pub fn status(self) -> Cow<'a, str> {
        let columns = &self.rows.columns;
        match self.rollout() {
            Some(rollout) => rollout.to_string().into(),
            None => columns.status.or(columns.kind).map_or("", |at| self.row.cell(at).text).into(),
        }
    }

    /// How its Status is drawn; `None` for one nobody here knows.
    pub fn tone(self) -> Option<Tone> {
        let of_status =
            || Tone::of_known(self.row.cell(self.rows.columns.status?).text, self.rows.known);
        self.pod()
            .map(|pod| pod.tone())
            .or_else(|| self.rollout().map(Rollout::tone))
            .or_else(of_status)
    }

    pub fn is_wrong(self) -> bool {
        self.wrong
    }

    /// When the object was made, in milliseconds since 1970, as well as it is
    /// known: a list of rows only says ages, rounded down.
    pub fn born(self) -> Option<i64> {
        (self.born != NO_TIME).then_some(self.born)
    }

    /// Its age at `now`, in seconds.
    pub fn age(self, now: i64) -> Option<i64> {
        self.born().map(|born| now.saturating_sub(born).max(0) / 1_000)
    }

    /// What `column` shows of it at `now`. An age goes on from what the server
    /// said, and a failing pod says why.
    pub fn text(self, column: ColumnId, now: i64) -> Cow<'a, str> {
        let columns = &self.rows.columns;
        match column {
            ColumnId::Namespace => self.id().namespace.unwrap_or_default().into(),
            ColumnId::Status => {
                self.rollout().map_or("".into(), |rollout| rollout.to_string().into())
            }
            // Not the row's to know.
            ColumnId::Used(_) => "".into(),
            ColumnId::Cell(at) => {
                let text = self.row.cell(at).text;
                if Some(at) == columns.age || Some(at) == columns.created {
                    return self.age(now).map_or(text.into(), |age| time::said(age).into());
                }
                let failure = || self.pod().and_then(|pod| pod.failure());
                match (Some(at) == columns.status).then(failure).flatten() {
                    Some(failure) if failure.starting => failure.to_string().into(),
                    _ => text.into(),
                }
            }
        }
    }
}
