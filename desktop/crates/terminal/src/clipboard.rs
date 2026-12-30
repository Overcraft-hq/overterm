//! The clipboards of a pane. An isolated run has its own: it never reads what
//! the person copied, nor writes over it. A copy from a pane whose copies the app
//! says are secret is written by the app, marked as one of Overterm's own
//! ([`mark_secret_copies`]): its clipboard history never keeps it.

use std::rc::Rc;

use ghostty_vt::Clipboard;
use gpui::{App, ClipboardEntry, ClipboardItem, EntityId, Global};

/// Writes a pane's copy marked as one of Overterm's secrets where the app says its
/// copies are (a pod's, a pinned tab's, one that printed Terraform's secrets); true
/// when it did, and the pane writes nothing itself.
pub type SecretCopies = Rc<dyn Fn(EntityId, &str, &App) -> bool>;

struct Marking(SecretCopies);

impl Global for Marking {}

/// What every pane asks before it writes a copy to the system's clipboard.
pub fn mark_secret_copies(marks: SecretCopies, cx: &mut App) {
    cx.set_global(Marking(marks));
}

#[derive(Debug, Default)]
pub struct Clipboards {
    /// Where nothing of the system's is touched.
    private: bool,
    /// The pane they are of: whose copies may be secret.
    owner: Option<EntityId>,
    standard: Option<ClipboardItem>,
    /// What is selected, for the middle button. Only Linux has one of its own.
    primary: Option<String>,
}

const SYSTEM_PRIMARY: bool = cfg!(any(target_os = "linux", target_os = "freebsd"));

impl Clipboards {
    pub fn new(private: bool) -> Self {
        Self { private, ..Self::default() }
    }

    /// Of this pane.
    pub fn of(mut self, owner: EntityId) -> Self {
        self.owner = Some(owner);
        self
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
            Clipboard::Standard => {
                let marking = cx.try_global::<Marking>().map(|it| it.0.clone());
                let marked =
                    self.owner.zip(marking).is_some_and(|(owner, marks)| marks(owner, &text, cx));
                if !marked {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            _ if self.private || !SYSTEM_PRIMARY => self.primary = Some(text),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            _ => cx.write_to_primary(ClipboardItem::new_string(text)),
            #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use ghostty_vt::Clipboard;
    use gpui::{AppContext as _, TestAppContext};

    use super::{Clipboards, mark_secret_copies};

    #[gpui::test]
    fn a_copy_the_app_says_is_secret_is_written_by_the_app(cx: &mut TestAppContext) {
        let (secret, plain) =
            cx.update(|cx| (cx.new(|_| 0_u8).entity_id(), cx.new(|_| 0_u8).entity_id()));
        let marked = Rc::new(RefCell::new(Vec::new()));
        let kept = marked.clone();
        cx.update(|cx| {
            let marks = Rc::new(move |owner, text: &str, _: &gpui::App| {
                let is_it = owner == secret;
                if is_it {
                    kept.borrow_mut().push(text.to_owned());
                }
                is_it
            });
            mark_secret_copies(marks, cx);
            Clipboards::new(false).of(secret).write(Clipboard::Standard, "a value".into(), cx);
        });
        assert_eq!(*marked.borrow(), ["a value"]);
        assert!(cx.read_from_clipboard().is_none(), "the pane wrote nothing itself");
        cx.update(|cx| {
            Clipboards::new(false).of(plain).write(Clipboard::Standard, "words".into(), cx);
        });
        assert_eq!(cx.read_from_clipboard().and_then(|it| it.text()).as_deref(), Some("words"));
    }
}
