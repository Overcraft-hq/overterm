//! Obsidian's bases: a `.base` file, or a `base` block in a note, run over
//! the vault. They are read, never written.
//!
//! - [`Base`]: what the file says: filters, formulas, views.
//! - [`Expression`] and [`Value`]: the language of filters and formulas.
//! - [`Table`]: a view's rows, what its columns and groups say, and what of it
//!   couldn't be run: said, never guessed.
//!
//! ```
//! # use overterm_notes::{base::{Base, Run}, index::Index};
//! # let index = Index::default();
//! let base = Base::parse("views:\n  - type: table\n    order: [file.name]\n")?;
//! let run = Run { index: &index, this: Some("Reading.base"), now: jiff::ZonedDateTime::now(), shows: &|_| true };
//! let table = run.view(&base, &base.views[0]);
//! # Ok::<(), String>(())
//! ```

mod evaluator;
mod expression;
mod file;
mod table;
mod value;

pub use evaluator::{Evaluator, Failure, Row};
pub use expression::{Expression, Operator};
pub use file::{Base, Filter, Sort, View, blocks};
pub use table::{Cell, Column, Cover, Drawn, Group, MOST_ROWS, Part, Run, State, Table, TableRow};
pub use value::{Duration, Value};
