//! The texts that are open, as their server is told of them.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use overterm_text::{Rope, Selection, Splice};
use serde_json::Value;

use crate::answers::{About, Diagnostic, list};
use crate::place::{Encoding, has_old_line_ends};
use crate::sync::{self, Step};

/// Called, on a thread of ours, when there is something new to look at.
pub(crate) type Wake = Arc<dyn Fn() + Send + std::marker::Sync>;

/// A larger text is given to no server: it would be read there again at every
/// pause in the typing.
const LARGEST: usize = 20 << 20;
/// Versions kept to place what a server says of an older one.
const VERSIONS: usize = 64;
/// More than this in one text is noise, and each is moved at every key.
const MOST_DIAGNOSTICS: usize = 5_000;

/// An editor a text is open in.
pub(crate) struct Owner {
    pub(crate) id: u64,
    wake: Wake,
    /// It was woken and hasn't looked yet.
    is_woken: bool,
}

pub(crate) struct Document {
    pub(crate) path: PathBuf,
    pub(crate) real: PathBuf,
    pub(crate) uri: Arc<str>,
    pub(crate) language: &'static str,
    pub(crate) text: Rope,
    pub(crate) version: i32,
    /// The server has it open.
    pub(crate) is_told: bool,
    /// The last version it was sent.
    pub(crate) sent: i32,
    owners: Vec<Owner>,
    /// Whose splices the next ones follow.
    last_owner: u64,
    has_old_ends: bool,
    /// Texts before this one, the newest last, each with the edits that made
    /// the next of it.
    past: VecDeque<(i32, Rope, Vec<Splice>)>,
    diagnostics: Arc<[Diagnostic]>,
}

/// How a text changed.
pub(crate) enum Edited {
    Not,
    By(Step),
    /// All of it may be another.
    Whole,
}

impl Document {
    pub(crate) fn new(
        path: PathBuf,
        real: PathBuf,
        uri: Arc<str>,
        language: &'static str,
        text: &Rope,
        owner: (u64, Wake),
    ) -> Self {
        Self {
            path,
            real,
            uri,
            language,
            has_old_ends: has_old_line_ends(text),
            text: text.clone(),
            version: 1,
            is_told: false,
            sent: 0,
            last_owner: owner.0,
            owners: vec![Owner { id: owner.0, wake: owner.1, is_woken: false }],
            past: VecDeque::new(),
            diagnostics: Arc::new([]),
        }
    }

    pub(crate) fn own(&mut self, id: u64, wake: Wake) {
        self.owners.push(Owner { id, wake, is_woken: false });
    }

    /// Whether anyone still has it.
    pub(crate) fn disown(&mut self, id: u64) -> bool {
        self.owners.retain(|owner| owner.id != id);
        !self.owners.is_empty()
    }

    /// Whether a server is to have it at all.
    pub(crate) fn is_fit(&self) -> bool {
        !self.has_old_ends && self.text.len() <= LARGEST
    }

    /// The text is now `text`, made of the last by `splices` if it was this
    /// owner's.
    pub(crate) fn edit(&mut self, owner: u64, splices: &[Splice], text: &Rope) -> Edited {
        let is_next = std::mem::replace(&mut self.last_owner, owner) == owner;
        let step = (is_next && !splices.is_empty())
            .then(|| Step::new(&self.text, splices, text))
            .flatten();
        // Another editor of the same buffer, or one that only makes sure.
        if step.is_none() && self.text == *text {
            return Edited::Not;
        }
        let before = std::mem::replace(&mut self.text, text.clone());
        let version = self.version;
        self.version = version.saturating_add(1);
        let Some(step) = step else {
            self.has_old_ends = has_old_line_ends(text);
            self.past.clear();
            self.diagnostics = Arc::new([]);
            return Edited::Whole;
        };
        self.has_old_ends = match self.has_old_ends {
            false => sync::leaves_old_line_end(&step),
            true => has_old_line_ends(text),
        };
        if self.past.len() == VERSIONS {
            self.past.pop_front();
        }
        self.past.push_back((version, before, step.splices.clone()));
        if !self.diagnostics.is_empty() {
            let old = self.diagnostics.iter();
            self.diagnostics = old.filter_map(|one| moved(one, &step.splices)).collect();
        }
        Edited::By(step)
    }

    pub(crate) fn diagnostics(&mut self, owner: u64) -> Arc<[Diagnostic]> {
        self.looked(owner);
        self.diagnostics.clone()
    }

    /// The text that version was, and nothing once that is long ago.
    pub(crate) fn text_of(&self, version: i32) -> Option<Rope> {
        if version == self.version {
            return Some(self.text.clone());
        }
        let mut past = self.past.iter();
        past.find(|(past, ..)| *past == version).map(|(_, text, _)| text.clone())
    }

    /// What was found in the text as it was at `version`, put where that is
    /// now.
    pub(crate) fn found(&mut self, version: i32, found: Vec<Diagnostic>) -> bool {
        let mut found = found;
        if version != self.version {
            let Some(at) = self.past.iter().position(|(past, ..)| *past == version) else {
                return false;
            };
            for (_, _, splices) in self.past.range(at..) {
                found = found.iter().filter_map(|one| moved(one, splices)).collect();
            }
        }
        if *found == *self.diagnostics {
            return false;
        }
        self.diagnostics = found.into();
        true
    }

    /// The server is gone, and what it said with it.
    pub(crate) fn forget(&mut self) {
        self.is_told = false;
        self.past.clear();
        self.diagnostics = Arc::new([]);
    }

    /// Those to wake who aren't on their way already; not under a lock.
    pub(crate) fn wakes(&mut self) -> Vec<Wake> {
        let asleep = self.owners.iter_mut().filter(|owner| !owner.is_woken);
        let wake = |owner: &mut Owner| {
            owner.is_woken = true;
            owner.wake.clone()
        };
        asleep.map(wake).collect()
    }

    pub(crate) fn looked(&mut self, owner: u64) {
        for owner in self.owners.iter_mut().filter(|other| other.id == owner) {
            owner.is_woken = false;
        }
    }
}

fn moved(diagnostic: &Diagnostic, splices: &[Splice]) -> Option<Diagnostic> {
    let range: Selection = sync::carried(&diagnostic.range, splices)?;
    Some(Diagnostic { range, ..diagnostic.clone() })
}

/// `publishDiagnostics`' list, in the text it is about.
pub(crate) fn read_diagnostics(value: &Value, text: &Rope, encoding: Encoding) -> Vec<Diagnostic> {
    let about = About { text, encoding };
    let read = list(value).take(MOST_DIAGNOSTICS);
    read.filter_map(|one| Diagnostic::read(one, &about)).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use overterm_text::{Buffer, Change, Edit, Kind};
    use serde_json::json;

    use super::*;

    fn document(text: &str) -> Document {
        let wake: Wake = Arc::new(|| {});
        let path = PathBuf::from("/acme/a.go");
        Document::new(
            path.clone(),
            path,
            "file:///acme/a.go".into(),
            "go",
            &Rope::from_str(text),
            (1, wake),
        )
    }

    fn typed(buffer: &mut Buffer, at: usize, text: &str) -> Vec<Splice> {
        let edit = Edit { changes: vec![Change::new(at..at, text)], selections: vec![] };
        buffer.edit(edit, Kind::Command, &[]).unwrap().splices
    }

    fn found(document: &Document, version: i32, start: u32, end: u32) -> Vec<Diagnostic> {
        let range = json!({
            "start": {"line": 0, "character": start}, "end": {"line": 0, "character": end},
        });
        let text = document.text_of(version).unwrap();
        read_diagnostics(&json!([{"range": range, "message": "no"}]), &text, Encoding::Utf16)
    }

    #[test]
    fn what_is_said_of_an_older_text_is_put_where_that_is_now() {
        let mut buffer = Buffer::new(Rope::from_str("one two three"));
        let mut document = document("one two three");
        for text in ["é", "ü "] {
            let splices = typed(&mut buffer, 0, text);
            assert!(matches!(document.edit(1, &splices, buffer.text()), Edited::By(_)));
        }
        assert_eq!(document.version, 3);
        let of_first = found(&document, 1, 4, 7);
        assert!(document.found(1, of_first.clone()));
        let word = |document: &mut Document| {
            let range = document.diagnostics(1)[0].range.clone();
            document.text.slice(range).to_string()
        };
        assert_eq!(word(&mut document), "two");
        let splices = typed(&mut buffer, 0, "x");
        document.edit(1, &splices, buffer.text());
        assert_eq!(word(&mut document), "two");
        assert!(!document.found(1, of_first), "nothing new");
        assert!(document.text_of(9).is_none());
        assert!(document.found(4, vec![]));
    }

    #[test]
    fn edits_that_dont_follow_make_it_all_another() {
        let mut buffer = Buffer::new(Rope::from_str("abc"));
        let mut document = document("abc");
        document.own(2, Arc::new(|| {}));
        let splices = typed(&mut buffer, 1, "x");
        assert!(matches!(document.edit(1, &splices, buffer.text()), Edited::By(_)));
        // The second editor shows the same buffer, and says the same.
        assert!(matches!(document.edit(2, &splices, buffer.text()), Edited::Not));
        assert_eq!(document.version, 2);
        // Its own text, which the splices don't make.
        assert!(matches!(document.edit(2, &splices, &Rope::from_str("else")), Edited::Whole));
        assert!(matches!(document.edit(1, &[], &Rope::from_str("abc")), Edited::Whole));
        assert_eq!(document.version, 4);
        assert!(document.disown(1));
        assert!(!document.disown(2));
    }

    #[test]
    fn a_text_with_a_line_that_ends_as_macs_did_is_kept_until_it_has_none() {
        let mut buffer = Buffer::new(Rope::from_str("a\nb"));
        let mut document = document("a\nb");
        assert!(document.is_fit());
        let splices = typed(&mut buffer, 1, "\r\r");
        document.edit(1, &splices, buffer.text());
        assert!(!document.is_fit());
        let undone = buffer.undo().unwrap().splices;
        document.edit(1, &undone, buffer.text());
        assert!(document.is_fit());
    }

    #[test]
    fn an_owner_is_woken_once_until_it_looks() {
        let count = Arc::new(AtomicUsize::new(0));
        let wake: Wake = {
            let count = count.clone();
            Arc::new(move || {
                count.fetch_add(1, Ordering::Relaxed);
            })
        };
        let text = Rope::from_str("a");
        let mut document = Document::new(
            "/a.go".into(),
            "/a.go".into(),
            "file:///a.go".into(),
            "go",
            &text,
            (1, wake),
        );
        let ring = |document: &mut Document| {
            for wake in document.wakes() {
                wake();
            }
            count.load(Ordering::Relaxed)
        };
        assert_eq!(ring(&mut document), 1);
        assert_eq!(ring(&mut document), 1);
        document.diagnostics(1);
        assert_eq!(ring(&mut document), 2);
    }
}
