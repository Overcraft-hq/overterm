//! The system's clipboard as the clipboard history reads it: how many times it
//! changed, what kinds of thing a copy holds — the marks a password manager
//! puts on its own among them —, its text or picture, and which app was in front.
//!
//! - **macOS**: the general `NSPasteboard`; a TIFF made PNG.
//! - **Windows**: the clipboard's sequence number and its text. Its own marks
//!   (`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`)
//!   are said by nspasteboard.org's names, which the history reads. No pictures yet.
//! - **Linux** has no change count to ask: [`Platform::pasteboard`](crate::Platform::pasteboard)
//!   answers none.
//!
//! An isolated run gets none: it never reads what the person copied, nor writes
//! over it. Used on the interface's thread, as a copy is made: each call is short.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::collections::BTreeSet;

/// A copy of a password manager's: not kept as history (nspasteboard.org).
pub const CONCEALED: &str = "org.nspasteboard.ConcealedType";
/// A passing copy.
pub const TRANSIENT: &str = "org.nspasteboard.TransientType";

/// The app in front.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrontApp {
    /// Its bundle identifier on a Mac, its program's file name on Windows.
    pub id: String,
    pub name: String,
}

/// The system's clipboard.
pub struct Pasteboard {
    #[cfg(target_os = "macos")]
    inner: macos::Board,
}

impl Pasteboard {
    /// The general one, where the system has one the history can watch.
    pub(crate) fn system() -> Option<Pasteboard> {
        #[cfg(target_os = "macos")]
        return Some(Pasteboard { inner: macos::Board::general() });
        #[cfg(windows)]
        return Some(Pasteboard {});
        #[cfg(not(any(target_os = "macos", windows)))]
        None
    }

    /// One nobody else uses, gone with it: a test's.
    #[cfg(all(test, target_os = "macos"))]
    pub(crate) fn private() -> Pasteboard {
        Pasteboard { inner: macos::Board::unique() }
    }

    /// A number that moves with every copy, by any app.
    pub fn change_count(&self) -> i64 {
        #[cfg(target_os = "macos")]
        return self.inner.change_count();
        #[cfg(windows)]
        return windows::change_count();
        #[cfg(not(any(target_os = "macos", windows)))]
        0
    }

    /// What kinds of thing the copy holds, by the system's names; a mark is one.
    pub fn types(&self) -> BTreeSet<String> {
        #[cfg(target_os = "macos")]
        return self.inner.types();
        #[cfg(windows)]
        return windows::types();
        #[cfg(not(any(target_os = "macos", windows)))]
        BTreeSet::new()
    }

    pub fn text(&self) -> Option<String> {
        #[cfg(target_os = "macos")]
        return self.inner.text();
        #[cfg(windows)]
        return windows::text();
        #[cfg(not(any(target_os = "macos", windows)))]
        None
    }

    /// A picture's bytes as PNG: a TIFF made PNG.
    pub fn png(&self) -> Option<Vec<u8>> {
        #[cfg(target_os = "macos")]
        return self.inner.png();
        #[cfg(not(target_os = "macos"))]
        None
    }

    /// `text` copied, with `marks` (empty, said as kinds of their own) beside it.
    /// The change count after it.
    pub fn write_text(&self, text: &str, marks: &[&str]) -> i64 {
        #[cfg(target_os = "macos")]
        return self.inner.write_text(text, marks);
        #[cfg(windows)]
        return windows::write_text(text, marks);
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = (text, marks);
            0
        }
    }

    /// A picture copied, from its PNG. The change count after it.
    pub fn write_png(&self, png: &[u8]) -> i64 {
        #[cfg(target_os = "macos")]
        return self.inner.write_png(png);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = png;
            self.change_count()
        }
    }

    /// The app in front now, where the system says.
    pub fn front_app(&self) -> Option<FrontApp> {
        #[cfg(target_os = "macos")]
        return macos::front_app();
        #[cfg(windows)]
        return windows::front_app();
        #[cfg(not(any(target_os = "macos", windows)))]
        None
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// A pasteboard of the test's own: the person's is never read nor written.
    #[test]
    fn a_copy_is_read_with_its_marks() {
        let board = Pasteboard::private();
        let before = board.change_count();
        let after = board.write_text("hello", &[CONCEALED, "io.example.mark"]);
        assert!(after > before);
        assert_eq!(board.change_count(), after);
        assert_eq!(board.text().as_deref(), Some("hello"));
        let types = board.types();
        assert!(types.contains(CONCEALED), "{types:?}");
        assert!(types.contains("io.example.mark"), "{types:?}");
        assert!(types.contains("public.utf8-plain-text"), "{types:?}");
        assert_eq!(board.png(), None);
    }

    #[test]
    fn a_picture_is_read_as_png() {
        let board = Pasteboard::private();
        // One white pixel.
        let png = [
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xD7, 0x63, 0xF8, 0xFF, 0xFF, 0x3F, 0x00, 0x05, 0xFE, 0x02, 0xFE, 0xDC, 0xCC, 0x59,
            0xE7, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        board.write_png(&png);
        assert_eq!(board.text(), None);
        let read = board.png().expect("a picture");
        assert_eq!(&read[..8], &png[..8]);
    }
}
