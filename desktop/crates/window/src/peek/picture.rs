//! What a terminal shows, small. A view of its own, so that GPUI keeps what it
//! drew: of forty cards only the one that printed something is drawn anew.

use std::collections::HashMap;

use gpui::{AppContext as _, Context, Entity, Render, StyleRefinement, Window, prelude::*};
use overterm_layout::PaneId;
use overterm_terminal::{TerminalPane, TerminalSketch};

use super::Peek;

pub(crate) struct Picture {
    pane: Entity<TerminalPane>,
    part: f32,
    /// How often it was drawn, for the tests.
    #[cfg(test)]
    pub drawn: usize,
}

impl Render for Picture {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.drawn += 1;
        }
        TerminalSketch { pane: self.pane.clone(), part: self.part }
    }
}

#[derive(Default)]
pub(crate) struct Pictures(HashMap<PaneId, Entity<Picture>>);

impl Pictures {
    /// Of these and no others, each as large as they are now.
    pub fn follow(
        &mut self,
        panes: Vec<(PaneId, Entity<TerminalPane>)>,
        part: f32,
        cx: &mut Context<Peek>,
    ) {
        self.0.retain(|id, _| panes.iter().any(|it| it.0 == *id));
        for (id, pane) in panes {
            let picture = self.0.entry(id).or_insert_with(|| {
                cx.new(|_| Picture {
                    pane,
                    part,
                    #[cfg(test)]
                    drawn: 0,
                })
            });
            if picture.read(cx).part != part {
                picture.update(cx, |it, _| it.part = part);
            }
        }
    }

    /// Those whose terminal shows something else by now are drawn anew.
    pub fn look(&self, cx: &mut Context<Peek>) {
        for picture in self.0.values() {
            if picture.read(cx).pane.read(cx).is_other() {
                picture.update(cx, |_, cx| cx.notify());
            }
        }
    }

    /// As it was drawn, where nothing has changed since.
    pub fn of(&self, pane: PaneId) -> Option<impl IntoElement + use<>> {
        let whole = StyleRefinement::default().size_full();
        self.0.get(&pane).map(|it| it.clone().cached(whole))
    }

    #[cfg(test)]
    pub fn drawn(&self, pane: PaneId, cx: &gpui::App) -> usize {
        self.0[&pane].read(cx).drawn
    }
}
