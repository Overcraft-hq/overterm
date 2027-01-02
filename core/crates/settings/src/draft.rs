//! The JSON view's draft against its file (Swift's `SettingsPageModel`
//! `reconcile` and `draftQuestion`): untouched, the draft follows the file;
//! edited, a change to the file under it is a conflict, and Save waits for
//! Reload or Keep Mine.

/// A draft and the file's text it began from, against the file as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reconciled {
    pub draft: String,
    pub base: String,
    /// The file moved elsewhere under an edited draft.
    pub conflict: bool,
}

/// No draft, or one untouched: the file's new text. Edited, and the file is
/// what was typed (a save): settled. Edited, and the file unchanged since:
/// the draft kept. Edited, and the file moved elsewhere: a conflict, the
/// draft kept.
pub fn reconcile(draft: Option<&str>, base: Option<&str>, saved: &str) -> Reconciled {
    let settled =
        || Reconciled { draft: saved.to_owned(), base: saved.to_owned(), conflict: false };
    let (Some(draft), Some(base)) = (draft, base) else { return settled() };
    if draft == saved || draft == base {
        return settled();
    }
    let conflict = saved != base;
    Reconciled { draft: draft.to_owned(), base: base.to_owned(), conflict }
}

/// What the question about unsaved edits says: its message and its detail.
pub fn question(file: &str, conflict: bool) -> (String, String) {
    let detail = if conflict {
        format!(
            "{file} changed since you began typing: Save writes yours over that change, Discard keeps the file as it is now."
        )
    } else {
        "Your edits in the JSON view aren't saved. Discard drops them; the file stays as it is."
            .to_owned()
    };
    (format!("Save your changes to {file}?"), detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(draft: &str, base: &str, conflict: bool) -> Reconciled {
        Reconciled { draft: draft.into(), base: base.into(), conflict }
    }

    #[test]
    fn a_draft_follows_its_file_until_it_is_edited() {
        assert_eq!(reconcile(None, None, "a"), of("a", "a", false), "opened: the file");
        assert_eq!(reconcile(Some("a"), Some("a"), "b"), of("b", "b", false), "untouched follows");
        assert_eq!(reconcile(Some("x"), Some("a"), "x"), of("x", "x", false), "saved: settled");
        assert_eq!(reconcile(Some("x"), Some("a"), "a"), of("x", "a", false), "edited: kept");
        assert_eq!(reconcile(Some("x"), Some("a"), "b"), of("x", "a", true), "moved: asks");
    }

    #[test]
    fn the_question_says_what_save_and_discard_do() {
        let (message, detail) = question("settings.json", false);
        assert_eq!(message, "Save your changes to settings.json?");
        assert!(detail.contains("aren't saved"));
        assert!(question("keybindings.json", true).1.starts_with("keybindings.json changed"));
    }
}
