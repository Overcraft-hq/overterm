//! The tabs down a list, beside the strip: the same order, and room for what
//! the strip has none for.

use crate::activity::Activity;
use crate::groups::Piece;
use crate::ids::{GroupId, TabId};
use crate::tabs::Tabs;
use crate::tile::Agent;

/// An island, or the loose tabs between two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub group: Option<GroupId>,
    pub tabs: Vec<TabId>,
}

impl Tabs {
    /// The strip read from top to bottom. A collapsed island's tabs are among
    /// them, and while one is focused the others' too: this is where they are
    /// found.
    pub fn sections(&self) -> Vec<Section> {
        let mut sections: Vec<Section> = Vec::new();
        for piece in self.strip() {
            match piece {
                Piece::Group(group, tabs) => sections.push(Section { group: Some(group), tabs }),
                Piece::Loose(tab) => match sections.last_mut() {
                    Some(last) if last.group.is_none() => last.tabs.push(tab),
                    _ => sections.push(Section { group: None, tabs: vec![tab] }),
                },
            }
        }
        sections
    }
}

impl Activity {
    /// "Claude · Working 40%": who, and how it is.
    pub fn state(&self, agent: Option<Agent>) -> String {
        let mut words = self.words().to_owned();
        if let Some(percent) = self.percent().filter(|_| !self.needs_attention()) {
            words += &format!(" {percent}%");
        }
        match agent {
            Some(agent) => format!("{} · {words}", agent.name()),
            None => words,
        }
    }

    /// What it last said, on one line and cut.
    pub fn notice(&self) -> Option<String> {
        const MOST: usize = 120;
        let line = self.note()?.split_whitespace().collect::<Vec<_>>().join(" ");
        match line.char_indices().nth(MOST) {
            Some(_) => Some(line.chars().take(MOST - 1).chain(['…']).collect()),
            None => Some(line).filter(|it| !it.is_empty()),
        }
    }
}
