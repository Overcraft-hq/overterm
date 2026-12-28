//! What runs on the computer, with no interface: what of it belongs to which
//! pane and checkout, what it uses, which ports it holds, what was left
//! behind, and what may be done to it.
//!
//! - [`sampler::Sampler`]: one for the app. It reads the computer for whoever
//!   looks, and not at all when nobody does.
//! - [`snapshot::Snapshot`]: one reading: every [`process`], the panes' trees,
//!   what a [`program`] is by its path and its [`command`] line, what it uses
//!   ([`usage`], [`meters`], over an hour in [`ring`]), its [`sockets`].
//!   [`context::Context`] is what the app adds: its tabs, panes, checkouts.
//! - [`owner`]: whose each process is and why; [`role`], what it is there.
//!   [`left_behind`]: what outlived its tab, its agent or its Overterm, by the
//!   marks that [`origin`] reads.
//! - [`page::Page`]: what the screen shows: [`row`]s in [`list`]s, [columns](mod@column)
//!   to sort by, small words beside a name ([`chips`]), a [`filter`] and those that were [`saved`], the [`ports`] with
//!   what [`beside`] the processes is read for them, [`export`] as text.
//!   [`detail`] and [`open`]: one process, closely. [`ended`]: those that did.
//!   [`switcher`], [`checkout`], [`watch`], [`tab`]: the same said elsewhere.
//! - [`policy`]: what each verb does to each kind of process; [`question`],
//!   what the person is asked before; [`subject`], what both go by.
//!   [`signals::Signals`] is the one way to change a process. [`several`],
//!   [`port_free`], [`pane_set`], [`survivors`], [`inside`]: more than one at
//!   once, a port, a pane, a close, a folder that goes. [`held`] and [`kept`]:
//!   what is remembered of it.
//! - [`terraform`]: which terraforms run, asked for before a state's lock is taken away.
//! - [`tools`] and [`brief`]: what agents may ask and are told; [`agent_stop`],
//!   what they may stop.
//! - [`system`]: what is asked of the computer. [`made`] is one that is made
//!   up, for tests and for measuring.
//!
//! A process is its number and its start together ([`process::Id`]): a number
//! alone may be another's a moment later. What a system doesn't tell is
//! `None` or said to be unknown, never 0. A command line may hold a password:
//! it leaves [`command`] through a [`command::Masker`] or not at all.

pub mod agent;
pub mod agent_stop;
pub mod beside;
pub mod brief;
pub mod checkout;
pub mod chips;
pub mod column;
pub mod command;
pub mod context;
pub mod detail;
pub mod ended;
mod entries;
pub mod export;
mod files;
pub mod filter;
mod folders;
pub mod held;
pub mod inside;
pub mod kept;
pub mod left_behind;
pub mod list;
pub mod made;
pub mod meters;
pub mod open;
pub mod origin;
pub mod owner;
pub mod page;
pub mod pane_set;
pub mod policy;
pub mod port_free;
pub mod ports;
pub mod process;
pub mod program;
pub mod question;
mod reader;
pub mod ring;
pub mod role;
pub mod row;
pub mod sampler;
pub mod saved;
pub mod several;
pub mod signal;
pub mod signals;
pub mod snapshot;
pub mod sockets;
pub mod subject;
pub mod survivors;
pub mod switcher;
pub mod system;
pub mod tab;
pub mod table;
pub mod terraform;
pub mod text;
pub mod tools;
pub mod usage;
pub mod watch;
