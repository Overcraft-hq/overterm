//! What Terraform says of a plan and of a state, read from its JSON. Nothing is
//! run here, no file is opened and nothing is asked of anybody: bytes come in.
//!
//! A plan and a state hold every secret of what they describe, in the clear, so
//! three things hold for all that comes out:
//!
//! - **What is read is named** ([`plan`], [`state`]), and the rest is passed
//!   over: a key that a later Terraform adds shows nothing by itself.
//! - **A value is masked as it is read**: where Terraform marks it sensitive,
//!   where its attribute's name says so ([`names`]), and wherever else a value
//!   stands that is marked in one place ([`hidden`]). No type that holds a value
//!   before that has a `Debug`, and an error quotes nothing.
//! - **An agent gets less than a person**, as a type of its own
//!   ([`agent::ForAgent`]): what is written for an agent takes no other.

pub mod address;
pub mod agent;
pub mod hidden;
mod json;
pub mod names;
pub mod plan;
mod read;
pub mod said;
pub mod state;
pub mod value;
