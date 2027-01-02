//! The Docker engine as Overterm speaks to it, without an interface: what its
//! Engine API answers ([`models`]), its log and JSON streams as they come
//! ([`frames`]), an image's name as the CLI reads it ([`image_reference`]), a
//! container's use from its stats ([`stats`]), sizes as Docker's lists say
//! them ([`bytes`]), what an image is built for ([`platform`]) and a remote
//! engine's socket forwarded by the system's ssh ([`ssh`]); and the app's
//! Docker, its engine watched and its lists kept current ([`model`]).
//!
//! Each reader answers as the Swift app's does, case for case: the shared
//! answers in `Tests/Answers/docker` hold both to it (docs/rust-answers.md).

pub mod apple;
pub mod attention;
pub mod brief;
pub mod briefing;
pub mod builds;
pub mod bytes;
pub mod cli;
pub mod commands;
pub mod commit;
pub mod compose;
pub mod compose_down;
pub mod compose_ports;
pub mod copy_in;
pub mod database;
pub mod detail;
pub mod elsewhere;
pub mod endpoint;
pub mod engine;
pub mod engines;
pub mod events;
pub mod exec;
pub mod facts;
pub mod fake;
pub mod files;
pub mod filter;
pub mod frames;
pub mod graph;
pub mod helpers;
pub mod image_reference;
pub mod image_updates;
pub mod inspect;
pub mod logs;
pub mod model;
pub mod model_runner;
pub mod models;
pub mod platform;
pub mod port_store;
pub mod prune;
pub mod runtime;
pub mod scans;
pub mod scout;
pub mod settings;
pub mod ssh;
pub mod stale;
pub mod stats;
pub mod tar;
pub mod testcontainers;
pub mod tools;
pub mod usage;
pub mod volume_files;
pub mod worktree_stacks;
