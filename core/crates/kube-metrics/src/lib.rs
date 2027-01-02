//! What a cluster's pods and nodes use: read from metrics-server while somebody looks, kept
//! for as long as that is of use, and never written down.
//!
//! metrics-server says what is used now and forgets it at the next sample. So what is seen
//! is kept here ([`ring`]), for a chart that goes back as far as somebody has looked. A
//! stretch in which nobody did is a gap, never a line through it and never a nought.
//!
//! 1. [`asked`] is what to ask for: a scope's pods, the nodes, one of them.
//! 2. [`samples`] reads the answers, [`quantity`] the numbers in them, and [`usage`] is two
//!    of those: CPU and memory.
//! 3. [`polls`] says when to ask, of whom, and what became of it. It speaks with whoever
//!    holds the connection in the words of [`wire`](overterm_kube_rows::wire).
//!    [`shares`] says them of a pod's containers.
//! 4. [`cell`] is a row's number, or a dash and why there is none.
//!
//! Beside usage stand the numbers that an object says of itself ([`objects`]): replicas, a
//! node's requests, a namespace's pods by phase. They are kept too ([`history`]). When a
//! container began again is only known by reading its pod twice ([`restarts`]).
//!
//! What a cluster says may be wrong or hostile. A number that is none is left out, and
//! everything kept has an end.

pub mod asked;
pub mod cell;
pub mod history;
mod loose;
pub mod objects;
pub mod polls;
pub mod quantity;
pub mod restarts;
pub mod ring;
pub mod samples;
pub mod shares;
pub mod usage;
