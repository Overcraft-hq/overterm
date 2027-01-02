//! The iOS simulator in the browser's column, on a Mac (Swift's
//! `OvertermSimulator` and `OvertermCore/Simulator`): live and clickable
//! where Xcode's own frameworks can be reached, `simctl` screenshots where
//! they can't.
//!
//! What is here is the part that needs no Xcode, and so builds and is tested
//! on every system:
//!
//! - [`list`]: what `simctl list devices --json` says there is, read
//!   defensively, and which device the column shows;
//! - [`verbs`] and [`setting`]: what `simctl` is asked, each one argv, and
//!   what a person typed checked before it becomes an argument; [`push`]: a
//!   `.apns` payload read before it is pushed;
//! - [`agent`]: what an agent hands the tools, checked before anything
//!   reaches `simctl` or the device — the keys that type a text among it;
//! - [`geometry`]: where a click in the pane lands on the device, how the
//!   device sits in the pane, which CoreSimulator still takes the legacy
//!   input; [`hid`]: the numbers SimulatorKit's message builders are given;
//! - [`mirror`]: the screenshots' fallback, and what the pane says;
//! - [`ocr`]: a picture's secrets boxed by what is read in it (the reader
//!   is the desktop's);
//! - [`shots`]: the camera's pictures, named and kept as files;
//! - [`tools`]: the agents' `sim_` tools as the bridge lists them, and their
//!   calls over a `simctl` and a pane handed in;
//! - [`simctl`]: `xcrun simctl` run through `overterm-platform`, bounded in
//!   time, its screenshots written to a folder of the run's own and deleted.
//!
//! Every answer that Swift gives is held to it (`Tests/Answers/simulator`).
//! The Disk page's rows of simulators are `overterm-disk`'s (`simulators`).

pub mod agent;
pub mod geometry;
pub mod hid;
pub mod list;
pub mod mirror;
pub mod ocr;
pub mod push;
pub mod setting;
pub mod shots;
pub mod simctl;
pub mod tools;
pub mod verbs;

mod text;
