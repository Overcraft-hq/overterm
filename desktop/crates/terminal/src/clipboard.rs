//! The clipboards of a pane. An isolated run has its own: it never reads what
//! the person copied, nor writes over it.

use ghostty_vt::Clipboard;
use gpui::{App, ClipboardItem};

#[derive(Debug, Default)]
pub struct Clipboards {
    /// Where nothing of the system's is touched.
    private: bool,
    standard: Option<String>,
    /// What is selected, for the middle button. Only Linux has one of its own.
    primary: Option<String>,
}

const SYSTEM_PRIMARY: bool = cfg!(any(target_os = "linux", target_os = "freebsd"));

impl Clipboards {
    pub fn new(private: bool) -> Self {
        Self { private, ..Self::default() }
    }

    pub fn read(&self, which: Clipboard, cx: &App) -> Option<String> {
        let text = match which {
            Clipboard::Standard if self.private => self.standard.clone(),
            Clipboard::Standard => cx.read_from_clipboard().and_then(|item| item.text()),
            _ if self.private || !SYSTEM_PRIMARY => self.primary.clone(),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            _ => cx.read_from_primary().and_then(|item| item.text()),
            #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
            _ => None,
        };
        text.filter(|text| !text.is_empty())
    }

    pub fn write(&mut self, which: Clipboard, text: String, cx: &App) {
        match which {
            Clipboard::Standard if self.private => self.standard = Some(text),
            Clipboard::Standard => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            _ if self.private || !SYSTEM_PRIMARY => self.primary = Some(text),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            _ => cx.write_to_primary(ClipboardItem::new_string(text)),
            #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
            _ => {}
        }
    }
}
