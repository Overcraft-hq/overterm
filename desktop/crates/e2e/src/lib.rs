//! The app tried end to end, from inside (issue-tracker#188).
//!
//! A scenario drives the app through [`Drive`], which the app gives it: the
//! window read as text ([`View`]), a command by its id as a menu or a key
//! would do it, an element pressed, text typed through the app's own input,
//! time to settle. Never the desktop's input: nothing here posts a key or a
//! click to the system, so it can't type into anything else on the screen.
//!
//! ```text
//!   areas/<area>/<name>.rs ──scenarios![]──► areas::all() ──► runner::select ──► runner::run
//!                                                                                 │
//!                                         the app: a fresh isolated window ◄──Drive┘
//! ```
//!
//! **A scenario is a file in its area's folder** (`src/areas/window/tabs.rs`),
//! named once in that folder's `mod.rs` by [`scenarios!`]. Its name is
//! `area::file`. No other file changes: the areas are declared once, an issue
//! each (`areas.rs`), and nobody shares a list. A Rust module has to be named
//! by its parent anyway, so the one line that does that registers it too; a
//! link-time registry (inventory, linkme) would save nothing, and a build
//! script that finds the files would hide them from rustfmt and the editor.
//!
//! **Most run without a screen** ([`Needs::Headless`]): GPUI's test window,
//! seconds each. Those that need what only a real window shows (a picture, the
//! system's drag, full screen) say [`Needs::Window`].
//!
//! **What the window has to give** for any of it to run is [`Drive`]: the app
//! implements it over GPUI's test window (`overterm-app`'s `e2e.rs`) and over a
//! real one (its `e2e_window.rs`, a process a scenario). The runner alone is
//! tried here against a stand-in (`tests/`).
//!
//! **What it needs before the app opens** — a fake Docker engine, a settings
//! file — is its [`Scenario::given`]: the runner makes the run's folder, the
//! scenario starts its fakes there and hands the app where they are
//! ([`Given`]), and only then is the app opened, in that folder.
//!
//! No scenario reaches the person's folders, Docker, clusters, keychain or the
//! network: the app it drives is an isolated run ([`Drive::platform`]), and a
//! server it needs is a fake (`overterm-fakes`).

pub mod areas;
mod given;
mod run;
pub mod runner;
mod scenario;
mod view;

pub use given::Given;
pub use run::{Drive, Run};
pub use scenario::{Ground, Needs, Scenario, System};
pub use view::{Node, View};

/// Names an area's scenarios, each a file beside its `mod.rs`, and makes the
/// area's `scenarios()`: `crate::scenarios![tabs, rename];` in
/// `src/areas/window/mod.rs` is `window::tabs` and `window::rename`. Each file
/// has `pub fn scenario() -> Scenario`.
#[macro_export]
macro_rules! scenarios {
    ($($name:ident),* $(,)?) => {
        $(mod $name;)*

        /// This area's scenarios.
        pub fn scenarios() -> Vec<$crate::Scenario> {
            vec![$($name::scenario().placed(module_path!(), stringify!($name))),*]
        }
    };
}
