//! What the app lays into every window beside its own parts, one of each at a time: a
//! card at the foot of the sidebar's panel (Getting Started) and a line under the strip
//! (a tip). The app sets them for every window; each draws itself from the window it is
//! drawn in, says itself for the scenarios, and takes their presses.

use std::rc::Rc;

use gpui::{AnyElement, App, Global, Window};
use overterm_e2e::Node;

use crate::workspace::Workspace;

/// Where one lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Under the panel beside the rail, while one shows.
    SidebarFoot,
    /// Between the strip and the cards.
    UnderStrip,
}

/// What a slot is drawn as in this window, none when it has nothing to show here.
pub type Draw = Rc<dyn Fn(&Workspace, &mut Window, &mut App) -> Option<AnyElement>>;
/// What it says in this window, for who reads the window as text.
pub type Say = Rc<dyn Fn(&Workspace, &App) -> Vec<Node>>;
/// One of its nodes pressed by a scenario, as a click on it would: none when none of its
/// own has that id. Not the window: what changes it is deferred.
pub type SlotPress =
    Rc<dyn Fn(&Workspace, &str, &mut Window, &mut App) -> Option<Result<(), String>>>;

#[derive(Clone)]
pub struct Slot {
    pub draw: Draw,
    pub say: Say,
    pub press: SlotPress,
}

#[derive(Default)]
struct Slots {
    foot: Option<Slot>,
    under: Option<Slot>,
}

impl Global for Slots {}

/// The slot at `place` in every window from now on, or none.
pub fn set_slot(place: Place, slot: Option<Slot>, cx: &mut App) {
    let slots = cx.default_global::<Slots>();
    match place {
        Place::SidebarFoot => slots.foot = slot,
        Place::UnderStrip => slots.under = slot,
    }
    cx.refresh_windows();
}

pub(crate) fn slot(place: Place, cx: &App) -> Option<Slot> {
    let slots = cx.try_global::<Slots>()?;
    match place {
        Place::SidebarFoot => slots.foot.clone(),
        Place::UnderStrip => slots.under.clone(),
    }
}

impl Workspace {
    /// What the slot at `place` draws in this window.
    pub(crate) fn slot_drawn(
        &self,
        place: Place,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let slot = slot(place, cx)?;
        (slot.draw)(self, window, cx)
    }

    /// What both say here: the foot's only while there is a panel for it to be under.
    pub(crate) fn slot_nodes(&self, cx: &App) -> Vec<Node> {
        let mut nodes = Vec::new();
        if self.shown_panel().is_some() && self.has_sidebar().1 {
            nodes.extend(
                slot(Place::SidebarFoot, cx).map(|it| (it.say)(self, cx)).unwrap_or_default(),
            );
        }
        nodes.extend(slot(Place::UnderStrip, cx).map(|it| (it.say)(self, cx)).unwrap_or_default());
        nodes
    }

    pub(crate) fn slot_press(
        &self,
        id: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<(), String>> {
        let slots: Vec<Slot> = [Place::SidebarFoot, Place::UnderStrip]
            .into_iter()
            .filter_map(|it| slot(it, cx))
            .collect();
        slots.into_iter().find_map(|it| (it.press)(self, id, window, cx))
    }
}
