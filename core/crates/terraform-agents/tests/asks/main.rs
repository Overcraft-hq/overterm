//! What an agent asks and what it is told, over a checkout of the test's own and a stand-in
//! for terraform. The bridge's own trial carries the calls: no server, and a person who is
//! a closure.

mod checks;
#[path = "../../../terraform-run/tests/runs/desk.rs"]
#[allow(dead_code, reason = "the tests that run terraform use the rest")]
mod desk;
mod guard;
mod locks;
mod office;
mod plans;
mod states;
mod tests;

const STAND_IN: &str = env!("CARGO_BIN_EXE_overterm-terraform-agents-stand-in");
