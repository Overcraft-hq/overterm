//! A list's columns: which are shown, how wide each is, and which one the rows
//! are sorted by.

use std::ops::Range;

use gpui::SharedString;
use serde::{Deserialize, Serialize};

/// One that is dragged narrower than this can't be taken hold of again.
const NARROWEST: f32 = 32.0;
const WIDEST: f32 = 2000.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Column<C> {
    pub id: C,
    pub title: SharedString,
    /// What it is, for who rests on its title.
    pub help: Option<SharedString>,
    width: f32,
    least: f32,
    is_number: bool,
    sorts: bool,
    is_shown: bool,
}

impl<C> Column<C> {
    pub fn new(id: C, title: impl Into<SharedString>, width: f32) -> Self {
        let least = NARROWEST.min(width);
        let (is_number, sorts, is_shown) = (false, true, true);
        Self { id, title: title.into(), help: None, width, least, is_number, sorts, is_shown }
    }

    #[must_use]
    pub fn help(mut self, help: impl Into<SharedString>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// No narrower than this, however it is dragged.
    #[must_use]
    pub fn least(mut self, least: f32) -> Self {
        self.least = least;
        self
    }

    /// Written from the right, and sorted with the most first.
    #[must_use]
    pub fn number(mut self) -> Self {
        self.is_number = true;
        self
    }

    /// A press on its title does nothing.
    #[must_use]
    pub fn unsorted(mut self) -> Self {
        self.sorts = false;
        self
    }

    /// Not shown until the person asks for it.
    #[must_use]
    pub fn hidden(mut self) -> Self {
        self.is_shown = false;
        self
    }

    pub fn is_number(&self) -> bool {
        self.is_number
    }

    pub fn sorts(&self) -> bool {
        self.sorts
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sort<C> {
    pub column: C,
    pub is_descending: bool,
}

/// What the person made of the columns, for who keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept<C> {
    pub widths: Vec<(C, f32)>,
    /// Those that were shown or hidden by hand.
    pub shown: Vec<(C, bool)>,
}

impl<C> Default for Kept<C> {
    fn default() -> Self {
        Self { widths: Vec::new(), shown: Vec::new() }
    }
}

/// How a list looks, for a page that remembers it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Arranged<C> {
    pub columns: Kept<C>,
    pub sort: Option<Sort<C>>,
}

/// The first is the rows' name: it is always there, stays while the others go
/// sideways, and takes the room that they leave.
#[derive(Debug, Clone)]
pub struct Columns<C> {
    all: Vec<Column<C>>,
    kept: Kept<C>,
    /// Places in `all`, in order.
    shown: Vec<usize>,
    /// Where each of `shown` but the first begins, from where the second does,
    /// and where the last ends.
    starts: Vec<f32>,
}

fn of<C: Eq, V: Copy>(list: &[(C, V)], id: &C) -> Option<V> {
    list.iter().find(|it| it.0 == *id).map(|it| it.1)
}

fn put<C: Eq + Clone, V>(list: &mut Vec<(C, V)>, id: &C, value: V) {
    list.retain(|it| it.0 != *id);
    list.push((id.clone(), value));
}

impl<C: Clone + Eq> Columns<C> {
    pub fn new(all: Vec<Column<C>>) -> Self {
        let mut columns =
            Self { all, kept: Kept::default(), shown: Vec::new(), starts: Vec::new() };
        columns.lay();
        columns
    }

    /// Others in place of these. What the person made of one stays for when
    /// one of that name is there again.
    pub fn set(&mut self, all: Vec<Column<C>>) {
        self.all = all;
        self.lay();
    }

    pub fn kept(&self) -> &Kept<C> {
        &self.kept
    }

    pub fn restore(&mut self, kept: Kept<C>) {
        self.kept = kept;
        self.lay();
    }

    fn lay(&mut self) {
        let shown = self.all.iter().enumerate();
        let shown = shown.filter(|(at, it)| *at == 0 || self.shows(it));
        self.shown = shown.map(|(at, _)| at).collect();
        let mut start = 0.0;
        let mut starts = vec![start];
        for at in self.shown.iter().skip(1) {
            start += self.width_of(&self.all[*at]);
            starts.push(start);
        }
        self.starts = starts;
    }

    fn shows(&self, column: &Column<C>) -> bool {
        of(&self.kept.shown, &column.id).unwrap_or(column.is_shown)
    }

    fn width_of(&self, column: &Column<C>) -> f32 {
        // What was kept may be of a file that somebody wrote in.
        let kept = of(&self.kept.widths, &column.id).filter(|it| it.is_finite());
        kept.unwrap_or(column.width).clamp(column.least.min(WIDEST), WIDEST)
    }

    /// Those shown, the first one among them.
    pub fn len(&self) -> usize {
        self.shown.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    /// Of those shown.
    pub fn get(&self, at: usize) -> Option<&Column<C>> {
        self.shown.get(at).map(|at| &self.all[*at])
    }

    pub fn find(&self, id: &C) -> Option<&Column<C>> {
        self.all.iter().find(|it| it.id == *id)
    }

    /// All but the first, and whether each is shown.
    pub fn choices(&self) -> impl Iterator<Item = (&Column<C>, bool)> {
        self.all.iter().skip(1).map(|it| (it, self.shows(it)))
    }

    /// Shows a column or hides it. The first one stays.
    pub fn show(&mut self, id: &C, is_shown: bool) {
        put(&mut self.kept.shown, id, is_shown);
        self.lay();
    }

    pub fn width(&self, id: &C) -> f32 {
        self.find(id).map_or(0.0, |it| self.width_of(it))
    }

    /// By hand.
    pub fn set_width(&mut self, id: &C, width: f32) {
        let Some(column) = self.find(id) else { return };
        let width = width.clamp(column.least.min(WIDEST), WIDEST);
        put(&mut self.kept.widths, id, width);
        self.lay();
    }

    /// As wide as it was made.
    pub fn reset_width(&mut self, id: &C) {
        self.kept.widths.retain(|it| it.0 != *id);
        self.lay();
    }

    pub fn reset(&mut self) {
        self.restore(Kept::default());
    }

    pub fn is_changed(&self) -> bool {
        !self.kept.widths.is_empty() || !self.kept.shown.is_empty()
    }

    /// Whether the first takes what room is left. Not one with a width that
    /// the person gave it.
    pub(crate) fn fills(&self) -> bool {
        self.get(0).is_some_and(|it| of(&self.kept.widths, &it.id).is_none())
    }

    /// How wide the first may at least be.
    pub(crate) fn least(&self) -> f32 {
        self.get(0).map_or(0.0, |it| it.least)
    }

    /// All but the first, side by side.
    pub(crate) fn others(&self) -> f32 {
        self.starts.last().copied().unwrap_or(0.0)
    }

    /// Where one of those shown is among the others; the first isn't.
    pub(crate) fn range(&self, at: usize) -> Range<f32> {
        self.starts[at - 1]..self.starts[at]
    }

    /// Those of the others that are seen between these.
    pub(crate) fn between(&self, left: f32, right: f32) -> Range<usize> {
        let end = self.len().max(1);
        let first = self.starts.partition_point(|start| *start <= left).clamp(1, end);
        let last = self.starts[..end - 1].partition_point(|start| *start < right) + 1;
        first..last.max(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Column<&'static str>> {
        vec![
            Column::new("name", "Name", 300.0).least(140.0),
            Column::new("cpu", "CPU", 60.0).number(),
            Column::new("user", "User", 90.0).hidden(),
            Column::new("path", "Path", 240.0).least(80.0),
        ]
    }

    fn shown(columns: &Columns<&'static str>) -> Vec<&'static str> {
        (0..columns.len()).map(|at| columns.get(at).unwrap().id).collect()
    }

    #[test]
    fn they_are_shown_and_hidden() {
        let mut columns = Columns::new(all());
        assert_eq!(shown(&columns), ["name", "cpu", "path"]);
        columns.show(&"user", true);
        columns.show(&"cpu", false);
        assert_eq!(shown(&columns), ["name", "user", "path"]);
        // The rows' name stays.
        columns.show(&"name", false);
        assert_eq!(shown(&columns)[0], "name");
        let choices: Vec<_> = columns.choices().map(|(it, is_shown)| (it.id, is_shown)).collect();
        assert_eq!(choices, [("cpu", false), ("user", true), ("path", true)]);
        columns.reset();
        assert!(shown(&columns) == ["name", "cpu", "path"] && !columns.is_changed());
    }

    #[test]
    fn which_are_seen() {
        let columns = Columns::new(all());
        assert_eq!(columns.others(), 300.0);
        assert_eq!((columns.range(1), columns.range(2)), (0.0..60.0, 60.0..300.0));
        assert_eq!(columns.between(0.0, 300.0), 1..3);
        assert_eq!(columns.between(0.0, 60.0), 1..2);
        assert_eq!(columns.between(60.0, 100.0), 2..3);
        assert_eq!(columns.between(59.0, 61.0), 1..3);
        assert!(columns.between(0.0, 0.0).is_empty() && columns.between(400.0, 500.0).is_empty());
        let one = Columns::new(vec![Column::new("name", "Name", 300.0)]);
        assert!(one.between(0.0, 100.0).is_empty() && one.others() == 0.0);
        let none = Columns::<u8>::new(Vec::new());
        assert!(none.is_empty() && none.between(0.0, 100.0).is_empty());
    }

    #[test]
    fn a_width_by_hand_outlives_its_column() {
        let mut columns = Columns::new(all());
        assert!(columns.fills());
        columns.set_width(&"path", 10.0);
        assert_eq!(columns.width(&"path"), 80.0);
        columns.set_width(&"path", 400.0);
        columns.set_width(&"name", 200.0);
        assert!(!columns.fills());
        // Another kind of resource, and this one again.
        columns.set(vec![Column::new("name", "Name", 300.0), Column::new("age", "Age", 60.0)]);
        assert_eq!((shown(&columns), columns.width(&"path")), (vec!["name", "age"], 0.0));
        columns.set(all());
        assert_eq!((columns.width(&"path"), columns.width(&"name")), (400.0, 200.0));
        let kept = columns.kept().clone();
        columns.reset_width(&"path");
        assert_eq!(columns.width(&"path"), 240.0);
        columns.restore(kept);
        assert_eq!(columns.width(&"path"), 400.0);
        columns.restore(Kept { widths: vec![("path", f32::NAN), ("cpu", 1e9)], shown: vec![] });
        assert_eq!((columns.width(&"path"), columns.width(&"cpu")), (240.0, WIDEST));
    }
}
