//! What Terraform's tools and its guard (`overterm-terraform-agents`) ask the app: where the
//! agent of a pane works, and what the person has marked there.
//!
//! They ask on threads of their own, so nothing here waits for a window: what the
//! settings say was written down when they last changed.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;

use overterm_platform::checkout_of;
use overterm_terraform::marked::{Marked as Roots, States};
use overterm_terraform_agents::{About, Host, Mark, Marks};

use super::Known;
use crate::settings;

/// The marks as they were read last.
pub(super) struct Marked {
    said: settings::Marks,
    pub(super) marks: Marks,
    roots: Roots,
}

impl PartialEq for Marked {
    fn eq(&self, other: &Self) -> bool {
        self.said == other.said
    }
}

impl Marked {
    pub(super) fn of(said: settings::Marks) -> Self {
        let (marks, roots) = match &said {
            settings::Marks::NotRead => (Marks::NotRead, Roots::default()),
            settings::Marks::Read(it) => {
                let roots = it.of_roots();
                let marks = match () {
                    () if roots.misread().is_some() => Marks::NotRead,
                    () if roots.is_nothing() => Marks::Nothing,
                    // The same marks are the same number: what was read under them still
                    // holds when they are set back.
                    () => Marks::These(number(it)),
                };
                (marks, roots)
            }
        };
        Self { said, marks, roots }
    }

    /// Whether a cluster that the person marked can be reached from here, as far as
    /// anybody knows: which one `kubectl` talks to isn't read yet.
    #[expect(dead_code, reason = "for the agents that the app starts, which it doesn't yet")]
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
        let marked = self.set().marked.clone();
        if marked.marks == Marks::NotRead {
            return Mark { is_production: true, is_not_known: true, is_writable: None };
        }
        // The disk is asked with nothing held: one that sleeps would keep the others.
        let mut own = States::default();
        own.learn(&marked.roots, root);
        let states = {
            let mut all = self.states();
            for (state, by) in own.iter() {
                all.keep(state.clone(), by.clone());
            }
            all.under(&marked.roots)
        };
        marked.roots.mark(&About { states: &states, ..*root })
    }

    fn marks(&self) -> Marks {
        self.set().marked.marks
    }

    fn program(&self) -> Option<PathBuf> {
        self.set().terraform.clone()
    }
}
