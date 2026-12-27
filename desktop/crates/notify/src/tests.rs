//! What the person is told, and what a press comes to. No system is asked anything.

mod asking;
mod telling;

use std::time::Instant;

use overterm_agents::attention::{Attention, Mark, Source};
use overterm_agents::question::Asks;
use overterm_agents::screen::Screen;
use overterm_layout::TabId;

use crate::{Notice, Notices, Order, Place, Settings};

fn settings() -> Settings {
    Settings::read(|_| None)
}

/// Overterm is behind another program.
const AWAY: Place = Place {
    is_app_in_front: false,
    is_on_screen: false,
    is_muted: false,
    is_closing: false,
    is_outside_focus: false,
};

fn attention(from: Source, mark: Mark, words: &str) -> Attention {
    let mut attention = Attention::default();
    assert!(attention.tell(from, mark, words, false, Instant::now()));
    attention
}

/// Under the line that Claude Code draws across the pane: a question begins there.
fn asks(screen: &str) -> Asks {
    Screen::new(&format!("{}\n{screen}", "─".repeat(80)), 80).asks()
}

/// The one notice that is to be shown.
#[track_caller]
fn shown(orders: Vec<Order>) -> Notice {
    match &orders[..] {
        [Order::Show(notice)] => (**notice).clone(),
        other => panic!("{other:?}"),
    }
}

#[track_caller]
fn taken_back(orders: Vec<Order>) -> Vec<String> {
    match &orders[..] {
        [Order::TakeBack(tags)] => tags.clone(),
        other => panic!("{other:?}"),
    }
}

fn desk() -> (Notices, TabId) {
    (Notices::new("today"), TabId::new())
}
