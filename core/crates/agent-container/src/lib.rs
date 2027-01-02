//! An agent in a container: a Linux container of its worktree on Docker Desktop, in
//! which its program runs, with its commands and all that they start. It sees the
//! worktree, the repository's git as far as a commit needs it, a folder for its login
//! that is the repository's own, and the network that was chosen for it. It never sees
//! the home folder, a key, a token, the Docker socket.
//!
//! What it is given is made by [`spec`] and checked there each time ([`Spec::refusal`]);
//! [`egress`] is the container in front of it where the network isn't open; [`store`]
//! keeps which containers there are, and [`running`] makes, wakes, stops, removes and
//! sweeps them. [`inside`] is the line that brings an agent into one.
//!
//! Every name, label and folder is this app's own ([`NAME`]): the Swift app keeps
//! containers of its own on the same engine, and neither may touch the other's.
//!
//! Only on a Mac ([`offer::refusal`]): there Docker Desktop shows the person's files to
//! the container as its user's, at the paths that they have here.

pub mod checkout;
pub mod egress;
pub mod image;
pub mod inside;
pub mod network;
pub mod offer;
pub mod running;
pub mod spec;
pub mod store;

use std::fmt;

pub use checkout::Checkout;
pub use egress::Egress;
pub use network::Network;
pub use spec::Spec;
pub use store::{Record, Store};

/// What begins the name of each container, network and volume, and each label's. The
/// Swift app's begin with `overterm-` and `overterm.` alone.
pub const NAME: &str = "overterm-preview";

/// The image that the agent's container and the egress are made from, built on the
/// person's own engine and pulled from nowhere.
pub const IMAGE: &str = "overterm-preview/agent:3";

/// Why a container isn't made, entered or removed, for the person to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl Error {
    pub fn new(why: impl Into<String>) -> Self {
        Self(why.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<overterm_docker::engine::DockerError> for Error {
    fn from(why: overterm_docker::engine::DockerError) -> Self {
        Self(why.message)
    }
}

impl From<std::io::Error> for Error {
    fn from(why: std::io::Error) -> Self {
        Self(why.to_string())
    }
}
