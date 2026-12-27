//! What a notice is about, and what there is to tell of it.

use overterm_layout::{Mark, TabId};

use crate::settings::Settings;

/// What a notice is about. Of each there is one notice at most: the next takes
/// its place.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum About {
    /// A tab, by the mark it has.
    Tab(TabId),
    /// The same tab, by something else than its mark: a cluster that failed under
    /// an agent that waits. It stands beside the tab's own.
    Beside(TabId),
    /// All of them, by its own name: what was spent, a disk that is nearly full.
    App(String),
    /// A page in the browser that the person lets send notices. Two of one site
    /// with the same tag are one.
    Page { site: String, tag: String },
    /// What waited while one island was all there was to see.
    Held,
}

impl About {
    pub fn tab(&self) -> Option<TabId> {
        match self {
            Self::Tab(tab) | Self::Beside(tab) => Some(*tab),
            Self::App(_) | Self::Page { .. } | Self::Held => None,
        }
    }

    /// Its name for the system, which shows two notices of one name as one. Not
    /// for longer than the app runs: a tab's number is another's the next time.
    pub(crate) fn tag(&self) -> String {
        match self {
            Self::Tab(tab) => format!("tab-{}", tab.number()),
            Self::Beside(tab) => format!("beside-{}", tab.number()),
            Self::App(name) => format!("app-{name}"),
            // A site has no blank in it.
            Self::Page { site, tag } => format!("page-{site} {tag}"),
            Self::Held => "held".into(),
        }
    }
}

/// Where a tab is as something happens in it, as its window knows it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Place {
    /// Overterm is the program in front, with any of its windows.
    pub is_app_in_front: bool,
    /// The tab is what its window shows: selected, no page over it, the window not
    /// put away.
    pub is_on_screen: bool,
    pub is_muted: bool,
    /// It was closed a moment ago, and may still be brought back.
    pub is_closing: bool,
    /// An island is focused, and the tab isn't in it.
    pub is_outside_focus: bool,
}

/// Where something is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// Nobody needs telling, or nobody wants to be told.
    Nowhere,
    /// With all else that waits until the focus ends.
    Held,
    /// By the window itself, which is in front.
    InWindow,
    /// By the system.
    System,
}

/// Where the news of a tab is told.
///
/// Who waits for the person is told at once, whatever he has narrowed his view to:
/// a question costs more by standing than by interrupting.
pub(crate) fn way(mark: Mark, place: Place, settings: &Settings) -> Way {
    let is_seen = place.is_app_in_front && place.is_on_screen;
    if mark == Mark::None || is_seen || place.is_muted || place.is_closing {
        return Way::Nowhere;
    }
    if place.is_outside_focus && mark != Mark::Waiting {
        return if settings.tells(mark) { Way::Held } else { Way::Nowhere };
    }
    match place.is_app_in_front {
        true if settings.in_window && mark == Mark::Waiting => Way::InWindow,
        false if settings.tells(mark) => Way::System,
        _ => Way::Nowhere,
    }
}
