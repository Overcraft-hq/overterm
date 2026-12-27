//! The terraforms that run on this computer, as whoever lists its processes tells of them.

use std::path::PathBuf;

use crate::command::Command;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Running {
    /// This user's, whoever started them. Overterm's own are among them.
    pub own: Vec<Process>,
    /// Other users', by their numbers. Nothing else of them is read, so nobody can say
    /// what they are on.
    pub of_others: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub number: u32,
    /// What it was started with ([`of_process`](crate::command::of_process)).
    pub command: Command,
    /// Where it works, `None` where the system doesn't tell.
    pub folder: Option<PathBuf>,
    /// `None` where its environment can't be read.
    pub selects: Option<Selects>,
}

/// What its environment says of the state it is on, and all that is read of that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selects {
    /// `TF_WORKSPACE`.
    pub workspace: Option<String>,
    /// `TF_DATA_DIR`, which stands in for `.terraform`.
    pub data_dir: Option<String>,
}
