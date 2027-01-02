//! A terminal without a screen: Ghostty's core (libghostty-vt 1.4.0) behind an
//! interface of our own. It parses a program's output, keeps the lines, says
//! what to draw and what happened, and turns keys, the mouse and pastes into
//! the bytes a program expects. Drawing, fonts, the pty and the clipboard are
//! the pane's.
//!
//! [`SharedTerminal`] is the one a pane uses: the thread that reads the pty
//! feeds it, the interface takes a [`Frame`] and asks the rest through
//! [`with`](SharedTerminal::with), and neither waits long on the other.
//! [`Terminal`] is the same thing on one thread.
#![allow(unsafe_code)] // Calls into libghostty-vt.

mod click;
mod dump;
mod event;
mod frame;
mod image;
mod input;
mod key;
mod keys;
mod line;
mod marks;
mod pointer;
mod raw;
mod search;
mod shared;
mod terminal;
mod text;

pub use event::{
    Clipboard, CommandMark, CommandStep, Directory, Event, Modes, MouseTracking, Need, Output,
    Progress, PromptKind, Status, StatusState,
};
pub use frame::{
    Cell, CellWidth, Cursor, CursorShape, Frame, Row, RowContent, ScrollPosition, Style, Underline,
};
pub use image::{Image, Layer, Pixels, Placement};
pub use input::{
    KeyAction, KeyPress, Modifiers, MouseAction, MouseButton, MouseEvent, OptionAsAlt, UnsafePaste,
};
pub use key::Key;
pub use line::{Letter, Run, Written};
pub use marks::Mark;
pub use pointer::PointerShape;
pub use raw::Error;
pub use search::Matches;
pub use shared::SharedTerminal;
pub use terminal::{Memory, Options, Scroll, Terminal};
pub use text::{Adjust, Link, Selection, TextFormat};

use ghostty_vt_sys as sys;

/// The size of the grid, and of a cell in the pixels images are measured in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
    pub cell_width: u32,
    pub cell_height: u32,
}

impl Default for Size {
    fn default() -> Self {
        Self { cols: 80, rows: 24, cell_width: 8, cell_height: 16 }
    }
}

impl Size {
    /// A size the library takes: at least a cell, and no more than a screen
    /// could have. (A side of 65,535 is gigabytes.)
    fn sane(self) -> Self {
        Self {
            cols: self.cols.clamp(1, 4096),
            rows: self.rows.clamp(1, 4096),
            cell_width: self.cell_width.clamp(1, 4096),
            cell_height: self.cell_height.clamp(1, 4096),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    fn raw(self) -> sys::GhosttyColorRgb {
        sys::GhosttyColorRgb { r: self.r, g: self.g, b: self.b }
    }
}

impl From<sys::GhosttyColorRgb> for Rgb {
    fn from(color: sys::GhosttyColorRgb) -> Self {
        Self { r: color.r, g: color.g, b: color.b }
    }
}

/// The colours a program's own stand on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Colors {
    pub foreground: Rgb,
    pub background: Rgb,
    /// None leaves it to the pane.
    pub cursor: Option<Rgb>,
    pub palette: [Rgb; 256],
}

impl Default for Colors {
    /// Ghostty's own, on black.
    fn default() -> Self {
        let mut palette = [sys::GhosttyColorRgb::default(); 256];
        // SAFETY: writes 256 colours.
        unsafe { sys::ghostty_color_palette_default(palette.as_mut_ptr()) };
        Self {
            foreground: Rgb::new(255, 255, 255),
            background: Rgb::new(0, 0, 0),
            cursor: None,
            palette: palette.map(Rgb::from),
        }
    }
}

/// A cell among all the lines held on the present screen: row 0 is the oldest.
/// Output that pushes lines out of a full scrollback moves the rows, so a
/// point is good until the next bytes; a [`Mark`] stays with its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Point {
    // In this order, so that points compare as they are read.
    pub row: u32,
    pub col: u16,
}

impl Point {
    pub const fn new(col: u16, row: u32) -> Self {
        Self { row, col }
    }

    fn raw(self, tag: sys::GhosttyPointTag) -> sys::GhosttyPoint {
        let coordinate = sys::GhosttyPointCoordinate { x: self.col, y: self.row };
        sys::GhosttyPoint { tag, value: sys::GhosttyPointValue { coordinate } }
    }
}
