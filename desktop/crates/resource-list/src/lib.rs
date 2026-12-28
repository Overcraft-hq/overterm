//! A list of resources, for the pages that show many of one kind: processes,
//! pods, containers. The page has the rows and says what each cell shows; the
//! list has the columns, the selection, the keys and the scrolling, and draws
//! only what is seen.
//!
//! A page keeps a [`Listing`], says what its rows are by [`Lists`], puts
//! [`list`] where it wants it and gives [`key`] the keys that it has no use for
//! itself. [`Bar`] is the `:` of a page with several sections.

use std::hash::Hash;
use std::ops::Range;

use gpui::{
    AnyElement, Context, FocusHandle, Hsla, IntoElement, Pixels, Point, Render, ScrollStrategy,
    SharedString, UniformListScrollHandle, Window, px,
};
use overterm_window::{ChromeTheme, Entry, Icon};

mod bar;
mod chosen;
mod columns;
mod detail;
mod filter;
mod hold;
mod keys;
mod parts;
mod side;
#[cfg(test)]
mod tests;
mod view;

pub use bar::{Bar, BarEvent, Command, Place};
pub use chosen::Chosen;
pub use columns::{Arranged, Column, Columns, Kept, Sort};
pub use detail::{Detail, with_detail};
pub use filter::filter_box;
pub use hold::{Hold, held};
pub use keys::{below_lead, key, typed};
pub use parts::{Sheet, at_side, beside_side, caption, choice, head, side_number, side_row, words};
pub use view::list;

/// Every row's.
pub const ROW: Pixels = px(26.0);

/// A page with a list on it.
pub trait Lists: Render + Sized {
    /// What a row is told by, wherever it moves to.
    type Name: Clone + Eq + Hash + 'static;
    type Column: Clone + Eq + 'static;

    fn listing(&self) -> &Listing<Self::Name, Self::Column>;
    fn listing_mut(&mut self) -> &mut Listing<Self::Name, Self::Column>;
    fn theme(&self) -> &ChromeTheme;
    /// Of what the list's keys come to.
    fn focus(&self) -> &FocusHandle;

    fn count(&self) -> usize;
    /// `None`: a heading, which isn't chosen. One that has a name is, by the keys
    /// too, and a press on it folds it either way.
    fn name(&self, at: usize) -> Option<Self::Name>;
    fn place(&self, name: &Self::Name) -> Option<usize>;
    fn look(&self, at: usize, cx: &Context<Self>) -> Look;
    fn cell(&self, at: usize, column: &Self::Column, cx: &Context<Self>) -> Cell;

    // What the person does. The listing has it already.

    /// The rows are to be put in the order of [`Listing::sort`].
    fn sorted(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// Others are chosen.
    fn chose(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// One press on a row and nothing held with it, after `chose`: for a page
    /// that shows the row's detail by it. The first of two presses is one too.
    fn pressed(&mut self, _at: usize, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// Return, or two presses.
    fn opened(&mut self, _at: usize, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// Space.
    fn peeked(&mut self, _at: usize, _window: &mut Window, _cx: &mut Context<Self>) {}
    fn folded(&mut self, _at: usize, _is_open: bool, _cx: &mut Context<Self>) {}
    /// Other columns are shown, or one is of another width.
    fn arranged(&mut self, _cx: &mut Context<Self>) {}
    /// What there is to do to the rows that are chosen, in their order.
    fn menu(&self, _chosen: &[Self::Name], _cx: &Context<Self>) -> Vec<Entry> {
        Vec::new()
    }
    fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
}

/// How a whole row looks.
#[derive(Default)]
pub struct Look {
    pub depth: usize,
    /// Whether what is under it is shown; `None` where nothing is.
    pub is_open: Option<bool>,
    /// It is over, or not what was looked for.
    pub is_dim: bool,
    /// Behind it: one that came just now.
    pub tint: Option<Hsla>,
    /// What is said of it to who can't see it.
    pub spoken: SharedString,
    /// In place of the cells: a heading, as wide as the list.
    pub across: Option<AnyElement>,
}

enum Shows {
    Words(SharedString),
    Drawn(AnyElement),
}

/// What a row shows in a column.
pub struct Cell {
    shows: Shows,
    icon: Option<Icon>,
    color: Option<Hsla>,
    help: Option<SharedString>,
}

impl Cell {
    pub fn words(words: impl Into<SharedString>) -> Self {
        Self::of(Shows::Words(words.into()))
    }

    pub fn drawn(element: impl IntoElement) -> Self {
        Self::of(Shows::Drawn(element.into_any_element()))
    }

    fn of(shows: Shows) -> Self {
        Self { shows, icon: None, color: None, help: None }
    }

    /// Before the words.
    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Of the words and the icon.
    #[must_use]
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// For who rests on it.
    #[must_use]
    pub fn help(mut self, help: impl Into<SharedString>) -> Self {
        self.help = Some(help.into());
        self
    }
}

/// A list as it is on the page: what the person made of it.
pub struct Listing<K, C> {
    pub columns: Columns<C>,
    pub sort: Option<Sort<C>>,
    pub chosen: Chosen<K>,
    pub hold: Hold,
    /// Room is left before each name for what folds.
    pub has_folds: bool,
    scroll: UniformListScrollHandle,
    side: side::Side,
    /// A column that is made wider: which, from where, and how wide it was.
    drag: Option<(C, Pixels, f32)>,
}

impl<K: Clone + Eq + Hash, C: Clone + Eq> Listing<K, C> {
    pub fn new(columns: Vec<Column<C>>) -> Self {
        Self {
            columns: Columns::new(columns),
            sort: None,
            chosen: Chosen::default(),
            hold: Hold::default(),
            has_folds: false,
            scroll: UniformListScrollHandle::new(),
            side: side::Side::default(),
            drag: None,
        }
    }

    /// Others in place of these: widths by hand stay for those of the same
    /// name, and so does the sort where its column is still there.
    pub fn set_columns(&mut self, columns: Vec<Column<C>>) {
        self.columns.set(columns);
        self.sort = self.sort.take().filter(|it| self.columns.find(&it.column).is_some());
        self.drag = None;
    }

    /// For who [remembers](overterm_window::keep_look) it. `None` while a column is
    /// being dragged: that isn't how it will be.
    pub fn arranged(&self) -> Option<Arranged<C>> {
        let now = Arranged { columns: self.columns.kept().clone(), sort: self.sort.clone() };
        self.drag.is_none().then_some(now)
    }

    /// As it was. A column that is sorted by stays as it comes where that one is gone.
    pub fn arrange(&mut self, by: Arranged<C>) {
        self.columns.restore(by.columns);
        let sorts = |it: &Sort<C>| self.columns.find(&it.column).is_some_and(Column::sorts);
        if let Some(sort) = by.sort.filter(sorts) {
            self.sort = Some(sort);
        }
    }

    /// Scrolls no further than it takes to see the row.
    pub fn show(&self, at: usize) {
        self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
    }

    /// The rows in sight, for who reads only what is seen.
    pub fn seen(&self, count: usize) -> Range<usize> {
        let list = self.scroll.0.borrow().base_handle.clone();
        let (top, height) = (-list.offset().y, list.bounds().size.height);
        let first = ((top / ROW).floor().max(0.0) as usize).min(count);
        let last = ((top + height) / ROW).ceil().max(0.0) as usize;
        first..last.clamp(first, count)
    }

    /// Rows on a page, less the one that stays in sight.
    fn page(&self) -> usize {
        let height = self.scroll.0.borrow().base_handle.bounds().size.height;
        ((height / ROW) as usize).max(2) - 1
    }
}

/// Those that are chosen, in the order of the rows.
pub fn chosen_names<T: Lists>(page: &T) -> Vec<T::Name> {
    let chosen = &page.listing().chosen;
    let mut names: Vec<_> =
        chosen.iter().filter_map(|it| Some((page.place(it)?, it.clone()))).collect();
    names.sort_by_key(|it| it.0);
    names.into_iter().map(|it| it.1).collect()
}
