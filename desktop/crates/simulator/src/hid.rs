//! The numbers SimulatorKit's own message builders are handed (Swift's
//! `SimulatorInput`): `IndigoHIDMessageForMouseNSEvent`,
//! `IndigoHIDMessageForKeyboardArbitrary` and `IndigoHIDMessageForButton`,
//! the C functions Simulator.app's window calls when a person clicks in it.
//! The wire format is never written here, only asked for. A key is AppKit's
//! virtual key code (`agent::Stroke`, `NSEvent.keyCode`), which is what the
//! keyboard builder takes; a point is a ratio of the screen
//! (`geometry::ratio`), which the mouse builder takes with a unit size.

use std::time::Duration;

/// A key's or a button's way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Down = 1,
    Up = 2,
}

/// What a touch is to the mouse builder: down, the drag's middle (AppKit's
/// `leftMouseDragged`), up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Down = 1,
    Up = 2,
    Moved = 6,
}

/// The main digitizer, the mouse builder's target.
pub const DIGITIZER: u32 = 0x32;

/// "Not an edge gesture", the mouse builder's last argument.
pub const NO_EDGE: u32 = 0;

/// A button of the device's own body: Indigo's `ButtonEventSource` values —
/// a vocabulary idb published, checked against a booted device (home takes
/// it back to the home screen, from any app and on a body without a home
/// button).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Home = 0x0,
    Lock = 0x1,
    Side = 0xbb8,
    Siri = 0x40_0002,
}

/// The service a button is addressed to (`ButtonEventTargetHardware`).
pub const HARDWARE: i32 = 0x33;

/// How long a tap's finger stays down: a tap with no time in it is dropped
/// by some controls.
pub const TAP: Duration = Duration::from_millis(50);

/// How long a button stays pressed.
pub const PRESS: Duration = Duration::from_millis(60);

/// Between the two presses of a double press: Home's is the app switcher.
pub const DOUBLE_PRESS: Duration = Duration::from_millis(180);

/// Between two keys an agent types, down to up and up to the next.
pub const KEY_GAP: Duration = Duration::from_millis(12);

/// After the last wheel event, the swipe ends.
pub const SCROLL_END: Duration = Duration::from_millis(90);
