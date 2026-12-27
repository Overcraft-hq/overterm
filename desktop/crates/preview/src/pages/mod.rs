//! A PDF: its pages one below the other, with the words in them to be found,
//! chosen and copied. Nothing in a file does anything: no link is followed, no
//! script run, nothing fetched.

mod choosing;
mod finding;
mod lock;
mod place;
mod search;
mod sheet;
mod tiles;
mod tools;
mod view;
mod words;
mod work;

pub(crate) use lock::{Lock, Unlock};
pub(crate) use view::PagesView;
#[cfg(test)]
pub(crate) use {place::Fit, view::Seen};
