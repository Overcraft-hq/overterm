//! What Terraform says, and what its files say of a root, read without running it.
//! Nothing is run here and nothing is asked of anybody. Bytes come in; only
//! [`disk`] opens files, and only inside a checkout.
//!
//! A plan and a state hold every secret of what they describe, in the clear, and a
//! configuration may hold one too, so three things hold for all that comes out:
//!
//! - **What is read is named** ([`plan`], [`state`], [`stream`], [`diagnostic`],
//!   [`backend`], [`config`]), and the rest is passed over: a key that a later
//!   Terraform adds shows nothing by itself.
//! - **A plan's and a state's value is masked as it is read**: where Terraform marks
//!   it sensitive, where its attribute's name says so ([`names`]), and wherever else
//!   a value stands that is marked in one place ([`hidden`]). No type that holds a
//!   value before that has a `Debug`, and an error quotes nothing.
//! - **An agent gets less than a person**, as a type of its own
//!   ([`agent::ForAgent`]): what is written for an agent takes no other.
//!
//! Nothing here calls a root production by what it is named: only a person's mark
//! does.

pub mod address;
pub mod agent;
pub mod apply;
pub mod backend;
pub mod card;
pub mod carried;
pub mod cause;
mod chosen;
pub mod closing;
pub mod command;
pub mod compare;
pub mod config;
pub mod diagnostic;
pub mod difference;
pub mod disk;
pub mod drift;
pub mod fetch;
mod hcl;
pub mod hidden;
pub mod imports;
mod json;
pub mod list;
pub mod lock;
pub mod marked;
pub mod moved;
pub mod names;
pub mod opens;
pub mod plan;
mod read;
pub mod review;
pub mod risks;
pub mod roots;
pub mod rows;
pub mod running;
pub mod said;
pub mod schema;
pub mod state;
pub mod stream;
pub mod testing;
pub mod used_by;
pub mod value;
pub mod version;
