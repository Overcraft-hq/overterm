//! Xcode's own simulator frameworks, reached at runtime on a Mac (Swift's
//! `SimulatorHost`, `SimulatorScreen` and `SimulatorInput`): what
//! Simulator.app itself draws and taps with.
//!
//! There is no public API for either: `simctl` boots a device and takes a
//! screenshot, nothing more. Every tool that puts a simulator inside its own
//! window — Radon IDE, idb, the rest — opens CoreSimulator and SimulatorKit
//! out of the installed Xcode and does what this does. So:
//!
//! - nothing is bundled or linked at build time: the frameworks are the ones
//!   this Mac's Xcode has, opened with `dlopen`, their classes and functions
//!   looked up by name, and a missing one is a `None` here, never a crash;
//! - every step can fail, and one that fails leaves the column on `simctl`
//!   screenshots (`overterm_simulator::mirror`) rather than empty;
//! - the screen is the IOSurface CoreSimulator draws into, set as the
//!   contents of a layer in a view of its own over GPUI's place for it: no
//!   capture, no copy, no Screen Recording grant;
//! - a tap or a key is built by SimulatorKit's own C functions and carried
//!   by its HID client; the wire format is never written here.
//!
//! Off the Mac there is nothing to load: [`load`] answers `None`, and the
//! types it would lead to can't be made.
//!
//! Looking a device up reads the person's device set: nothing here boots,
//! erases or changes a device, and the tests never look one up unless asked
//! to (`tests/live.rs`).

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
mod vision;

use std::path::Path;

pub use overterm_simulator::hid::{Button, Direction, Touch};
use raw_window_handle::HasWindowHandle;

/// Every line of text Vision reads in a PNG, each its readings, best first
/// (`overterm_simulator::ocr`'s reader). Off the Mac there is none: no
/// picture is read, so none is masked, so none leaves.
pub fn recognize(
    png: &[u8],
) -> Result<Vec<Vec<overterm_simulator::ocr::Candidate<'static>>>, overterm_simulator::ocr::Failure>
{
    #[cfg(target_os = "macos")]
    {
        vision::recognize(png)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = png;
        Err(overterm_simulator::ocr::Failure::Recognition(
            "there is no text recognition on this system".to_owned(),
        ))
    }
}

/// A place in the window, in points from its top left corner: GPUI's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What a callback from CoreSimulator's own queue is handed: it only says
/// that the device drew, and is called on any thread.
pub type Drawn = Box<dyn Fn() + Send + Sync>;

/// Both frameworks, opened once for the process.
pub struct Frameworks {
    #[cfg(target_os = "macos")]
    inner: mac::Frameworks,
    #[cfg(not(target_os = "macos"))]
    inner: std::convert::Infallible,
}

/// Opens CoreSimulator and the SimulatorKit of the Xcode at `developer`
/// (`xcode-select -p`). `None`: not a Mac, no Xcode, or one that keeps them
/// somewhere else or has renamed what this looks for.
pub fn load(developer: &Path) -> Option<Frameworks> {
    #[cfg(target_os = "macos")]
    {
        mac::Frameworks::load(developer).map(|inner| Frameworks { inner })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = developer;
        None
    }
}

impl Frameworks {
    /// CoreSimulator's version (`CFBundleShortVersionString`), for
    /// `overterm_simulator::geometry::suppresses_legacy_input`.
    pub fn version(&self) -> Option<&str> {
        #[cfg(target_os = "macos")]
        {
            self.inner.version()
        }
        #[cfg(not(target_os = "macos"))]
        match self.inner {}
    }

    /// The device behind `udid` in the default device set — read, never
    /// changed.
    pub fn device(&self, udid: &str) -> Option<Device> {
        #[cfg(target_os = "macos")]
        {
            self.inner.device(udid).map(|inner| Device { inner })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = udid;
            match self.inner {}
        }
    }
}

/// One simulator, as CoreSimulator has it. Main thread only.
pub struct Device {
    #[cfg(target_os = "macos")]
    inner: mac::Device,
    #[cfg(not(target_os = "macos"))]
    inner: std::convert::Infallible,
}

impl Device {
    /// Booted: a shut-down device must not be sent to.
    pub fn is_booted(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.inner.is_booted()
        }
        #[cfg(not(target_os = "macos"))]
        match self.inner {}
    }

    /// Its display, `drawn` told each time it draws or its surface is
    /// replaced (a rotation); `None` where this CoreSimulator offers none.
    pub fn screen(&self, drawn: Drawn) -> Option<Screen> {
        #[cfg(target_os = "macos")]
        {
            self.inner.screen(drawn).map(|inner| Screen { inner })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = drawn;
            match self.inner {}
        }
    }

    /// The way taps and keys go to it; `None` unless it is booted and this
    /// Xcode has the client and both message builders.
    pub fn input(&self) -> Option<Input> {
        #[cfg(target_os = "macos")]
        {
            self.inner.input().map(|inner| Input { inner })
        }
        #[cfg(not(target_os = "macos"))]
        match self.inner {}
    }
}

/// A device's display: the callbacks are taken back when it is dropped, on
/// whichever thread.
pub struct Screen {
    #[cfg(target_os = "macos")]
    inner: mac::Screen,
    #[cfg(not(target_os = "macos"))]
    inner: std::convert::Infallible,
}

impl Screen {
    /// The size the device draws at, in pixels; none before it has drawn.
    pub fn pixels(&self) -> Option<(u32, u32)> {
        #[cfg(target_os = "macos")]
        {
            self.inner.pixels()
        }
        #[cfg(not(target_os = "macos"))]
        match self.inner {}
    }
}

/// Taps and keys into a device.
pub struct Input {
    #[cfg(target_os = "macos")]
    inner: mac::Input,
    #[cfg(not(target_os = "macos"))]
    inner: std::convert::Infallible,
}

impl Input {
    /// Whether the device is still booted — asked at the start of a gesture,
    /// not at every point of it (each ask is a round trip).
    pub fn is_usable(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.inner.is_usable()
        }
        #[cfg(not(target_os = "macos"))]
        match self.inner {}
    }

    /// A finger at `x`, `y`, ratios of the screen from its top left.
    pub fn touch(&self, touch: Touch, x: f64, y: f64) {
        #[cfg(target_os = "macos")]
        {
            self.inner.touch(touch, x, y);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (touch, x, y);
            match self.inner {}
        }
    }

    /// A key by AppKit's virtual key code (`NSEvent.keyCode`).
    pub fn key(&self, direction: Direction, code: u16) {
        #[cfg(target_os = "macos")]
        {
            self.inner.key(direction, code);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (direction, code);
            match self.inner {}
        }
    }

    /// Whether this Xcode builds the body's buttons: Home goes grey without.
    pub fn has_buttons(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.inner.has_buttons()
        }
        #[cfg(not(target_os = "macos"))]
        match self.inner {}
    }

    /// A button of the device's body, down or up.
    pub fn button(&self, direction: Direction, button: Button) {
        #[cfg(target_os = "macos")]
        {
            self.inner.button(direction, button);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (direction, button);
            match self.inner {}
        }
    }
}

/// The screen in the window: a view of its own over GPUI's, which takes no
/// press — clicks and the keyboard stay GPUI's, which sends them on. It lies
/// over everything in its place, so whoever lays it hides it while
/// something is over it ([`ScreenView::place`] with `None`).
pub struct ScreenView {
    #[cfg(target_os = "macos")]
    inner: mac::ScreenView,
    #[cfg(not(target_os = "macos"))]
    inner: std::convert::Infallible,
}

impl ScreenView {
    /// A hidden view in `window`; `None` off the main thread or off the Mac.
    pub fn new(window: &impl HasWindowHandle) -> Option<Self> {
        #[cfg(target_os = "macos")]
        {
            mac::ScreenView::new(window).map(|inner| ScreenView { inner })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = window;
            None
        }
    }

    /// Lays it at `place` with corners of `radius` points, or hides it.
    pub fn place(&self, place: Option<Place>, radius: f64) {
        #[cfg(target_os = "macos")]
        {
            self.inner.place(place, radius);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (place, radius);
            match self.inner {}
        }
    }

    /// Shows what `screen` drew last: after it was made, and each time it
    /// told it drew.
    pub fn show(&self, screen: &Screen) {
        #[cfg(target_os = "macos")]
        {
            self.inner.show(&screen.inner);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = screen;
            match self.inner {}
        }
    }

    /// Shows nothing: the device went away.
    pub fn clear(&self) {
        #[cfg(target_os = "macos")]
        {
            self.inner.clear();
        }
        #[cfg(not(target_os = "macos"))]
        match self.inner {}
    }
}
