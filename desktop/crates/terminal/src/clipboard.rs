//! The clipboards of a pane. An isolated run has its own: it never reads what
//! the person copied, nor writes over it.

use ghostty_vt::Clipboard;
use gpui::{App, ClipboardEntry, ClipboardItem};

#[derive(Debug, Default)]
pub struct Clipboards {
    /// Where nothing of the system's is touched.
    private: bool,
    standard: Option<ClipboardItem>,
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
            Clipboard::Standard => self.standard(cx).and_then(|item| item.text()),
            _ if self.private || !SYSTEM_PRIMARY => self.primary.clone(),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            _ => cx.read_from_primary().and_then(|item| item.text()),
            #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
            _ => None,
        };
        text.filter(|text| !text.is_empty())
    }

    fn standard(&self, cx: &App) -> Option<ClipboardItem> {
        if self.private { self.standard.clone() } else { cx.read_from_clipboard() }
    }

    /// Whether a picture was copied, and nothing that a paste would type: no text, and
    /// no file, which is typed by its path.
    pub fn has_only_a_picture(&self, cx: &App) -> bool {
        let is_picture = |entry: &ClipboardEntry| matches!(entry, ClipboardEntry::Image(_));
        let item = self.standard(cx);
        item.is_some_and(|it| {
            it.text().is_none() && !it.entries.is_empty() && it.entries.iter().all(is_picture)
        })
    }

    /// What was copied elsewhere, where the system's isn't touched.
    #[cfg(any(test, feature = "test-support"))]
    pub fn put(&mut self, item: ClipboardItem) {
        assert!(self.private, "a test doesn't write over what the person copied");
        self.standard = Some(item);
    }

    pub fn write(&mut self, which: Clipboard, text: String, cx: &App) {
        match which {
            Clipboard::Standard if self.private => {
                self.standard = Some(ClipboardItem::new_string(text));
            }
            Clipboard::Standard => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            _ if self.private || !SYSTEM_PRIMARY => self.primary = Some(text),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            _ => cx.write_to_primary(ClipboardItem::new_string(text)),
            #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
            _ => {}
        }
    }
}
