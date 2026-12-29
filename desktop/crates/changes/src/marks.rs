//! What git says of the files' rows (Swift's `FileTreeMarks`): each changed
//! file's mark, each folder above one with the worst under it, and what is
//! ignored drawn faintly. Made from what was read for the changes — never a git
//! run of its own.

use std::collections::BTreeMap;
use std::path::Path;

use gpui::Hsla;
use overterm_files::{Mark, Marks};
use overterm_git::status::{ChangedFile, Kind};
use overterm_window::{ChromeTheme, color, status as tones};

/// In the order a folder shows the worst of what is under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileMark {
    Untracked,
    Added,
    Modified,
    Conflicted,
}

impl FileMark {
    /// A changed file's; none for a deleted one, which has no row.
    pub fn of(kind: Kind) -> Option<Self> {
        match kind {
            Kind::Modified | Kind::TypeChanged | Kind::Renamed => Some(Self::Modified),
            Kind::Added => Some(Self::Added),
            Kind::Untracked => Some(Self::Untracked),
            Kind::Conflicted => Some(Self::Conflicted),
            Kind::Deleted => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Untracked => "untracked",
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Conflicted => "conflicted",
        }
    }

    fn color(self) -> fn(&ChromeTheme) -> Hsla {
        match self {
            Self::Untracked | Self::Added => |theme| theme.green_text,
            Self::Modified => |theme| theme.orange_text,
            Self::Conflicted => |_| color(tones::FAILED),
        }
    }
}

/// By paths relative to the checkout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeMarks {
    pub files: BTreeMap<String, FileMark>,
    pub folders: BTreeMap<String, FileMark>,
}

impl TreeMarks {
    pub fn of(changed: &[ChangedFile]) -> Self {
        let mut marks = Self::default();
        for file in changed {
            let path = file.path.strip_suffix('/').unwrap_or(&file.path);
            if path.is_empty() {
                continue;
            }
            let mark = FileMark::of(file.kind);
            if let Some(mark) = mark {
                let it = marks.files.entry(path.to_owned()).or_insert(mark);
                *it = (*it).max(mark);
            }
            // A deleted file's folders say something changed in there.
            let folder_mark = mark.unwrap_or(FileMark::Modified);
            // Bounded by the path's own parts: never above it.
            let parts: Vec<&str> = path.split('/').filter(|it| !it.is_empty()).collect();
            for end in (1..parts.len()).rev() {
                let it = marks.folders.entry(parts[..end].join("/")).or_insert(folder_mark);
                *it = (*it).max(folder_mark);
            }
        }
        marks
    }

    /// As the files' panel takes them: by whole paths under `root`, what is
    /// ignored faint.
    pub fn marks(&self, root: &Path, ignored: &[String]) -> Marks {
        let mut all = Marks::new();
        for path in ignored {
            let path = path.strip_suffix('/').unwrap_or(path);
            let mark = Mark { color: None, is_faint: true, says: "ignored".into() };
            all.insert(root.join(path), mark);
        }
        for (path, mark) in &self.files {
            let says = mark.name().into();
            all.insert(root.join(path), Mark { color: Some(mark.color()), is_faint: false, says });
        }
        for (path, mark) in &self.folders {
            let says = "has changes".into();
            all.insert(root.join(path), Mark { color: Some(mark.color()), is_faint: false, says });
        }
        all
    }
}
