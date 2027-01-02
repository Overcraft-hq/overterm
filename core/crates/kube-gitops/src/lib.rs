//! What Argo CD and Flux say of what they deploy: their objects as a cluster has
//! them, how each is, and where it comes from.
//!
//! No request leaves from here and no program is run: what is to be asked for is
//! handed out. An answer comes in as bytes and the time as a number, and what
//! comes out says what a page shows.
//!
//! These objects have secrets in odd places: values given to a chart, parameters,
//! patches, whole manifests quoted in an error. So what is read is a list of
//! fields, beside what reads them (`wire`, `marked`, `workload`), and what isn't
//! on it is passed over before it is ever held. A message is cut where a manifest
//! begins, an address loses what signs in to it, and characters that nobody sees
//! are kept of nothing.
//!
//! A cluster's text is data. What ends as an argument for git is a type that only
//! a checked text becomes: [`git::Commit`], [`git::Ref`], [`path::Inside`].
//!
//! - [`object`]: one object, read; [`detail`]: what its own page has besides.
//! - [`ladder`]: how it is, by rules of which the first that holds counts.
//! - [`summary`]: all of them together, and those of a namespace.
//! - [`revision`], [`source`], [`repository`]: what is deployed, and from where.
//! - [`tracking`], [`owner`]: who deploys any object, by the marks on it.
//! - [`binding`]: what a person said that a checkout deploys; [`checkout`]: who deploys
//!   that, and why it is said.
//! - [`reach`]: whether what is checked out has got there, by the checkout's own git.
//!
//! Where a cluster has no Application to read, because it is deployed to from
//! another one:
//!
//! - [`marked`]: what an object says of the Argo CD that deploys it, from its row
//!   or from itself.
//! - [`health`], [`workload`]: how it is by Argo CD's rules, from its row's cells
//!   and from itself.
//! - [`apps`], [`app`]: the apps they make together, and how each is.
//! - [`beside`]: whether any of that is needed, and which app has no Application
//!   here.
//! - [`lists`], [`reading`]: in which lists the marks are looked for, and what of
//!   them couldn't be read.
//! - [`reads`], [`minute`]: which objects are asked for one by one, and when.
//!
//! And as a page has it:
//!
//! - [`section`]: all of it as rows; [`filter`], [`groups`]: some of them, put
//!   together by what they have in common.
//! - [`above`], [`hover`]: what is said over them, and of each at length.
//! - [`tree`], [`about`]: the page of an app that only marks tell of; [`opened`],
//!   [`children`]: what is asked for while it is open.
//! - [`command`]: the line that asks Argo CD's or Flux's own program.

pub mod about;
pub mod above;
pub mod app;
pub mod apps;
pub mod beside;
pub mod binding;
pub mod brief;
pub mod checkout;
pub mod children;
pub mod command;
pub mod controllers;
pub mod deployed;
pub mod detail;
pub mod events;
pub mod facts;
pub mod filter;
pub mod git;
pub mod groups;
pub mod health;
pub mod hover;
mod image;
pub mod ladder;
pub mod lands;
pub mod lists;
pub mod manifests;
pub mod marked;
pub mod message;
pub mod minute;
pub mod object;
pub mod objects;
pub mod opened;
pub mod owner;
pub mod path;
mod plain;
pub mod reach;
mod read;
pub mod reading;
pub mod reads;
pub mod repository;
pub mod revision;
pub mod section;
pub mod source;
pub mod suggested;
pub mod summary;
pub mod time;
pub mod tracking;
pub mod tree;
pub mod watching;
mod wire;
pub mod workload;

#[cfg(test)]
mod crds;
