//! What Terraform's tools and its guard (`overterm-terraform-agents`) ask the app: where the
//! agent of a pane works, and what the person has marked there.
//!
//! They ask on threads of their own, so nothing here waits for a window: what the
//! settings say was written down when they last changed.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;

use overterm_platform::checkout_of;
use overterm_terraform_agents::{About, Host, Mark, Marks};

use super::Known;
use crate::settings;

/// The marks as they were read last.
pub(super) struct Marked {
    said: settings::Marks,
    pub(super) marks: Marks,
}

impl PartialEq for Marked {
    fn eq(&self, other: &Self) -> bool {
        self.said == other.said
    }
}

impl Marked {
    pub(super) fn of(said: settings::Marks) -> Self {
        let marks = match &said {
            settings::Marks::NotRead => Marks::NotRead,
            settings::Marks::Read(it) => {
                let roots = it.of_roots();
                match () {
                    () if roots.misread().is_some() => Marks::NotRead,
                    () if roots.is_nothing() => Marks::Nothing,
                    // The same marks are the same number: what was read under them still
                    // holds when they are set back.
                    () => Marks::These(number(it)),
                }
            }
        };
        Self { said, marks }
    }

    /// Whether the settings say which contexts are production: that none is, too.
    pub(super) fn are_read(&self) -> bool {
        matches!(self.said, settings::Marks::Read(_))
    }

    /// Whether a cluster that the person marked can be reached from here, as far as
    /// anybody knows: which one `kubectl` talks to isn't read yet.
    pub(super) fn may_reach_a_cluster(&self) -> bool {
        match &self.said {
            settings::Marks::NotRead => true,
            settings::Marks::Read(it) => !it.production_contexts().is_empty(),
        }
    }
}

fn number(marked: &settings::Marked) -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{marked:?}").hash(&mut hasher);
    hasher.finish()
}

impl Host for Known {
    fn checkout(&self, pane: &str) -> Option<PathBuf> {
        let directory = self.panes().get(pane)?.directory.clone()?;
        Some(checkout_of(&directory, Some(&self.home)))
    }

    fn mark(&self, root: &About<'_>) -> Mark {
        self.judge.judge(root).mark()
    }

    fn marks(&self) -> Marks {
        // The panel's word: where it doesn't know, an agent isn't told that it is known.
        if self.judge.marked().is_none() { Marks::NotRead } else { self.set().marked.marks }
    }

    fn program(&self) -> Option<PathBuf> {
        self.set().terraform.clone()
    }
}
