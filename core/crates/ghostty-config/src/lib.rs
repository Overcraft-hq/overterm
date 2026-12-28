//! A person's Ghostty configuration, read by Ghostty 1.4.0's own rules.
//!
//! [`Reader::read`] gives a [`Loaded`]: the [`Config`], in which a key nobody
//! set is `None`, and [`NotApplied`], every line that has no effect with the
//! reason. A wrong line never stops the others, and nothing in the files is
//! written. Nothing is run either: `command` is only told of.
//!
//! | Module | What |
//! |---|---|
//! | `read` | which files, in which order; `theme` and `config-file` |
//! | `config` | the keys Overterm applies, and their values |
//! | `known` | the keys Ghostty has besides |
//! | `keybind`, `action`, `keys` | `keybind` |
//! | `theme`, `color`, `value` | themes, colours, numbers and escapes |
//!
//! Where it differs from Ghostty on purpose: a line it would stop reading at is
//! passed over, a wrong escape in `text:` is said when it is read rather than
//! when the key is pressed, and no file is made where there is none.

mod action;
mod color;
mod config;
mod keybind;
mod keys;
mod known;
mod read;
mod theme;
mod value;

pub use action::{
    Action, Adjust, CloseTab, CopyFormat, CrashThread, Direction, FileUse, GotoSplit, Inspector,
    Neighbour, NewSplit, OpenConfig, ResizeSplit, Text, TextFormat, WriteFile,
};
pub use color::{CellColor, Rgb};
pub use config::{
    Adjustment, ClipboardAccess, Command, Config, CopyOnSelect, CursorStyle, FontFeature,
    OptionAsAlt, PictureFit, ScrollMultiplier, ShellFeatures, ShellIntegration,
};
pub use keybind::{Binding, BoundKey, Keybinds, Modifiers, Press, Trigger};
pub use keys::PhysicalKey;
pub use read::{Loaded, NotApplied, Places, Reader};
pub use theme::{Appearance, BundledTheme, KEYS, Theme, bundled_theme, bundled_themes};
pub use value::Reason;
