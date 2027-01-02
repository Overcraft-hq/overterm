//! Terraform found, started, read and ended, with a stand-in for it: no real one is run
//! and none is looked for, but where `OVERTERM_TF_TESTS=1` asks for that (`real.rs`).

mod apply;
mod desk;
mod elsewhere;
mod long;
#[cfg(unix)]
mod real;
mod session;
mod short;
mod state;
#[cfg(unix)]
mod stops;
mod testing;
mod unlock;

const STAND_IN: &str = env!("CARGO_BIN_EXE_overterm-terraform-stand-in");
