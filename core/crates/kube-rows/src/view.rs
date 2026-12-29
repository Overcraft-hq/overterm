//! A list as it is looked at: filtered, sorted, and kept so.
//!
//! A view is the slots of the rows it shows, in its order. After a change only
//! the rows that changed are asked of the filter again and find their place
//! anew; the others are passed over as the numbers they are, not read. What
//! comes out is the same as if all had been filtered and sorted again, which is
//! what the tests hold it to.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::HashMap;

use crate::filter::{self, Filter};
use crate::health;
use crate::row::{CellKind, Changed, Id, RowId};
use crate::rows::{Listed, Rows};
use crate::shown::ColumnId;
use crate::table::Column;
use crate::time;

/// What a list is sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub column: ColumnId,
    pub descending: bool,
}

/// A view of one [`Rows`].
#[derive(Clone, Debug, Default)]
pub struct View {
    filter: Filter,
    sort: Option<Sort>,
    /// What the rows use, where they are sorted by that.
    numbers: HashMap<RowId, f64>,
    order: Vec<u32>,
    /// Which rows, and how far their journal was read.
    seen: Option<(u64, u64)>,
}

/// What a refresh changed, for whoever draws. Places are rows of the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drawn {
    /// Nothing: there is nothing to draw but the ages.
    Same,
    /// Too much to say: all of it is to be drawn again.
    All,
    Some(Steps),
}

/// From the view before to the one now: take out what is `gone` and what
/// `moved` from where it was; then put in, from the first place to the last,
/// what `came` and what `moved` where it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Steps {
    /// Places in the view before.
    pub gone: Vec<usize>,
    /// Places in the view now.
    pub came: Vec<usize>,
    /// From where in the view before, to where in the view now.
    pub moved: Vec<(usize, usize)>,
    /// The rows that stayed, wherever they are now, but say something else.
    pub changed: Vec<(usize, Changed)>,
}

/// A slot of which the journal says something.
#[derive(Clone, Copy)]
struct Touched {
    slot: u32,
    /// What changed in its row; `None` where it is another object's now.
    changed: Option<Changed>,
}

const NOWHERE: u32 = u32::MAX;

impl View {
    pub fn new(filter: Filter, sort: Option<Sort>) -> Self {
        Self { filter, sort, ..Self::default() }
    }

    pub fn filter(&self) -> &Filter {
        &self.filter
    }

    pub fn sort(&self) -> Option<Sort> {
        self.sort
    }

    /// The next refresh shows only what `filter` holds.
    pub fn set_filter(&mut self, filter: Filter) {
        if self.filter != filter {
            self.filter = filter;
            self.seen = None;
        }
    }

    /// The next refresh sorts by `sort`; by namespace and name without one.
    pub fn set_sort(&mut self, sort: Option<Sort>) {
        if self.sort != sort {
            self.sort = sort;
            self.seen = None;
        }
    }

    /// What each row uses, while that is what they are sorted by: one that isn't named is one
    /// of which nothing is known, and comes last.
    pub fn set_numbers(&mut self, numbers: HashMap<RowId, f64>) {
        if self.numbers != numbers {
            self.numbers = numbers;
            self.seen = None;
        }
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// The row at `place`; `None` past the end, and for one that is gone from
    /// `rows` since the last refresh.
    pub fn row<'a>(&self, rows: &'a Rows, place: usize) -> Option<Listed<'a>> {
        rows.listed(*self.order.get(place)?)
    }

    /// Where `id` is now: what is selected, and what is at the top, is kept by
    /// its id.
    pub fn place_of(&self, rows: &Rows, id: Id<'_>) -> Option<usize> {
        self.order.iter().position(|slot| rows.listed(*slot).is_some_and(|row| row.id() == id))
    }

    /// Brings the view up to `rows` as they are at `now` (milliseconds since
    /// 1970), and says what that changed.
    pub fn refresh(&mut self, rows: &Rows, now: i64) -> Drawn {
        let journal = self
            .seen
            .filter(|(life, _)| *life == rows.life)
            .and_then(|(_, clock)| rows.since(clock));
        let touched = journal.map(|journal| {
            Touched::all(journal.map(|entry| (entry.slot, entry.changed)), rows.slots())
        });
        self.seen = Some((rows.life, rows.clock));
        let Some((touched, marks)) = touched else {
            self.order = self.made(rows, now);
            return Drawn::All;
        };
        let aged = self.filter.asks_age();
        if touched.is_empty() && !aged {
            return Drawn::Same;
        }
        // A row comes into a filter by its age, or leaves it, with no change
        // of its own.
        let order =
            if aged { self.made(rows, now) } else { self.merged(rows, &touched, &marks, now) };
        let steps = steps(&self.order, &order, &touched, &marks);
        self.order = order;
        if steps == Steps::default() { Drawn::Same } else { Drawn::Some(steps) }
    }

    fn key<'a>(&self, row: Listed<'a>, column: ColumnId) -> Option<Key<'a>> {
        match column {
            ColumnId::Used(_) => self.numbers.get(&row.id().to_owned()).copied().map(Key::Number),
            _ => Key::of(row, column),
        }
    }

    /// The whole order from nothing.
    fn made(&self, rows: &Rows, now: i64) -> Vec<u32> {
        let held = rows.order().iter().filter_map(|slot| Some((*slot, rows.listed(*slot)?)));
        let held = held.filter(|(_, row)| self.filter.holds(*row, now));
        let Some(sort) = self.sort else { return held.map(|(slot, _)| slot).collect() };
        // Keys read once, and equal ones left as they are, by namespace and
        // name.
        let mut keyed: Vec<_> =
            held.map(|(slot, row)| (self.key(row, sort.column), slot)).collect();
        keyed.sort_by(|(a, _), (b, _)| sort.compare(a, b));
        keyed.into_iter().map(|(_, slot)| slot).collect()
    }

    /// The order with only the touched rows looked at again.
    fn merged(&self, rows: &Rows, touched: &[Touched], marks: &[u32], now: i64) -> Vec<u32> {
        let kept: Vec<u32> =
            self.order.iter().copied().filter(|slot| marks[*slot as usize] == 0).collect();
        let again =
            touched.iter().filter_map(|touched| Some((touched.slot, rows.listed(touched.slot)?)));
        let again = again.filter(|(_, row)| self.filter.holds(*row, now));
        let mut again: Vec<_> = again
            .map(|(slot, row)| (self.sort.and_then(|sort| self.key(row, sort.column)), row, slot))
            .collect();
        let compare = |a: &(Option<Key>, Listed, u32), b: &(Option<Key>, Listed, u32)| {
            let by_key = self.sort.map_or(Ordering::Equal, |sort| sort.compare(&a.0, &b.0));
            by_key.then_with(|| a.1.id().cmp(&b.1.id()))
        };
        again.sort_by(compare);
        let mut order = Vec::with_capacity(kept.len() + again.len());
        let mut at = 0;
        for put in &again {
            let before = |slot: &u32| {
                let Some(row) = rows.listed(*slot) else { return true };
                compare(&(self.sort.and_then(|sort| self.key(row, sort.column)), row, *slot), put)
                    .is_lt()
            };
            let end = at + kept[at..].partition_point(before);
            order.extend_from_slice(&kept[at..end]);
            order.push(put.2);
            at = end;
        }
        order.extend_from_slice(&kept[at..]);
        order
    }
}

impl Touched {
    /// Each slot of the journal once; and for every slot, the number of its
    /// entry among them, from 1.
    fn all(
        journal: impl Iterator<Item = (u32, Option<Changed>)>,
        slots: usize,
    ) -> (Vec<Self>, Vec<u32>) {
        let (mut all, mut marks) = (Vec::<Self>::new(), Vec::new());
        for (slot, changed) in journal {
            if marks.is_empty() {
                marks = vec![0; slots];
            }
            let mark = &mut marks[slot as usize];
            if *mark == 0 {
                all.push(Self { slot, changed });
                *mark = all.len() as u32;
            } else {
                let known = &mut all[*mark as usize - 1].changed;
                *known = known.zip(changed).map(|(a, b)| a.and(b));
            }
        }
        if marks.is_empty() {
            marks = vec![0; slots];
        }
        (all, marks)
    }
}

/// How `new` comes from `old`. Rows that nothing touched are in the same order
/// in both; a touched one stayed if it is still between the same two of them.
fn steps(old: &[u32], new: &[u32], touched: &[Touched], marks: &[u32]) -> Steps {
    let changed =
        |slot: u32| (marks[slot as usize] as usize).checked_sub(1).map(|at| touched[at].changed);
    let mut was = vec![NOWHERE; marks.len()];
    for (place, slot) in old.iter().enumerate() {
        if changed(*slot) != Some(None) {
            was[*slot as usize] = place as u32;
        }
    }
    let mut steps = Steps::default();
    let mut stayed = vec![false; old.len()];
    // The first place a row can have come from and still have stayed, and the
    // next row that nothing touched.
    let (mut from, mut next) = (0, 0);
    for (place, slot) in new.iter().enumerate() {
        let before = was[*slot as usize];
        if before == NOWHERE {
            steps.came.push(place);
            continue;
        }
        stayed[before as usize] = true;
        if let Some(changed) = changed(*slot) {
            steps.changed.extend(changed.map(|changed| (place, changed)));
            let untouched =
                |slot: &u32| marks[*slot as usize] == 0 && was[*slot as usize] != NOWHERE;
            next = next.max(place + 1);
            next += new[next.min(new.len())..].iter().take_while(|slot| !untouched(slot)).count();
            let until = new.get(next).map_or(NOWHERE, |slot| was[*slot as usize]);
            if before < from || before >= until {
                steps.moved.push((before as usize, place));
                continue;
            }
        }
        from = before + 1;
    }
    steps.gone = (0..old.len()).filter(|place| !stayed[*place]).collect();
    steps
}

/// What a row is sorted by in one column. Numbers come before texts.
enum Key<'a> {
    Number(f64),
    Text(Cow<'a, str>),
}

impl<'a> Key<'a> {
    fn of(row: Listed<'a>, column: ColumnId) -> Option<Self> {
        let at = match column {
            ColumnId::Namespace => {
                return row.id().namespace.map(|namespace| Self::Text(namespace.into()));
            }
            ColumnId::Status => {
                return row.rollout().map(|rollout| Self::Text(rollout.to_string().into()));
            }
            // The view's to know.
            ColumnId::Used(_) => return None,
            ColumnId::Cell(at) => at,
        };
        let columns = row.list().columns();
        // By when it was made, the other way round: ages all grow alike, so
        // the order stays while time goes by.
        if Some(at) == columns.age || Some(at) == columns.created {
            return row.born().map(|born| Self::Number(-(born as f64)));
        }
        let cell = row.row().cell(at);
        if cell.kind == CellKind::None {
            return None;
        }
        // `5 (2m ago)`.
        let restarts = (Some(at) == columns.restarts)
            .then(|| health::count(cell.text))
            .flatten()
            .map(|n| n as f64);
        let number = restarts.or_else(|| cell.number());
        let is_time = || columns.get(at).is_some_and(is_time);
        let number = number.or_else(|| {
            is_time().then(|| time::duration(cell.text))?.map(|seconds| seconds as f64)
        });
        Some(number.map_or(Self::Text(cell.text.into()), Self::Number))
    }
}

/// Whether a column says how long something took, or how long ago it was.
fn is_time(column: &Column) -> bool {
    column.kind == "date"
        || ["Duration", "Last Schedule", "Last Seen"]
            .iter()
            .any(|name| column.name.eq_ignore_ascii_case(name))
}

impl Sort {
    /// Rows that say nothing come last, whichever way it is sorted.
    fn compare(self, a: &Option<Key>, b: &Option<Key>) -> Ordering {
        let order = match (a, b) {
            (Some(Key::Number(a)), Some(Key::Number(b))) => a.total_cmp(b),
            (Some(Key::Text(a)), Some(Key::Text(b))) => filter::folded(a, b),
            (Some(Key::Number(_)), Some(Key::Text(_))) => Ordering::Less,
            (Some(Key::Text(_)), Some(Key::Number(_))) => Ordering::Greater,
            (a, b) => return b.is_some().cmp(&a.is_some()),
        };
        if self.descending { order.reverse() } else { order }
    }
}
