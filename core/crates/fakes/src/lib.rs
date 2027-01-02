//! Servers that are made up, for tests: what a test reaches instead of a
//! person's Docker, cluster, database or the network.
//!
//! The shape every fake keeps:
//!
//! - **It listens where the test said, and nowhere else**: on the loopback at a
//!   port the system picks ([`place::on_loopback`]), or on a unix socket in an
//!   isolated run's own folder ([`place::on_socket`], refused for any other).
//! - **It ends with its value**: [`serve::Server`] stops taking connections and
//!   removes its socket when it is dropped, whatever the test did.
//! - **It keeps what it was asked** ([`serve::Log`]), for the test to read back.
//!
//! **An area's own fake is a folder here** (`src/docker/`, `src/kubernetes/`…),
//! declared once below, and changed by that area alone. Two are older than this
//! crate and stay where they are: Docker's engine is `overterm_docker::fake`, a
//! cluster's API server `overterm-kube-fake`.
//!
//! **Until an area has its own**, [`swift`] runs the Swift scenarios' Docker
//! engine or Kubernetes API server on the Mac (docs/scenarios/README.md).

pub mod place;
pub mod serve;
#[cfg(target_os = "macos")]
pub mod swift;

// The areas' own, a folder each.
pub mod api;
pub mod databases;
pub mod docker;
pub mod kubernetes;
pub mod terraform;
pub mod updates;
