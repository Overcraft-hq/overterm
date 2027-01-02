//! Windows' side: job objects, `ConPTY`, and one event object for each thing
//! that is waited for.
//!
//! | Module | What |
//! |---|---|
//! | `sys` | handles, events, waiting, errors |
//! | `line` | the command line and the environment, as the system takes them |
//! | `pipes` | pipes whose reads and writes can be waited for beside other things |
//! | `job` | what holds a child and everything it starts |
//! | `script` | what is started for a `.cmd` |
//! | `spawn` | `CreateProcessW` |
//! | `container` | what a confined child is put in |
//! | `windowed` | what stays when its terminal closes |
//! | `front` | what a terminal has in front |
//! | `leader` | one child: its end, its job, its Ctrl-Break |
//! | `processes`, `run`, `child`, `pty`, `detached`, `launcher`, `reader` | as on the Unix side |

mod child;
mod console;
mod container;
mod detached;
mod front;
mod id;
mod job;
mod launcher;
mod leader;
pub(super) mod line;
mod pipes;
mod processes;
mod pty;
mod reader;
mod run;
mod script;
mod spawn;
pub mod warden;
mod windowed;

pub use child::Child;
pub use detached::{Detached, Held};
pub use processes::Processes;
pub use pty::{Pty, PtyReader, PtyWriter};
