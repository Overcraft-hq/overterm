//! How the review is laid out (Swift's `ReviewModel.layout`, `listWidth`, `splitFraction`):
//! side by side or unified, the file list's width and where the sides part — each dragged
//! or picked once, and kept for every review after, in the window's looks.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, CursorStyle, DispatchPhase, Div, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Stateful, canvas, div, prelude::*, px,
};
use overterm_window::{forget_look, keep_look, look};

use crate::page::ReviewPage;

const PAGE: &str = "review";
const LAYOUT: &str = "layout";
const LIST_WIDTH: &str = "listWidth";
const SPLIT: &str = "split";

/// The file list's width, until the person drags it, and how far they may.
pub const LIST: f32 = 290.0;
pub const LIST_LEAST: f32 = 180.0;
pub const LIST_MOST: f32 = 640.0;
/// How much of the width the old side takes, at most and at least.
pub const SPLIT_LEAST: f32 = 0.15;
pub const SPLIT_MOST: f32 = 0.85;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// The old side at the left, the new at the right.
    #[default]
    Split,
    /// One column, the removed lines over the added, as `git diff` says it.
    Unified,
}

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Self::Split => "split",
            Self::Unified => "unified",
        }
    }

    pub fn of(name: &str) -> Option<Self> {
        [Self::Split, Self::Unified].into_iter().find(|it| it.name() == name)
    }
}

/// What a press on a divider drags.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    /// The file list's edge: where the pointer went down, and the width then.
    List(Pixels, f32),
    /// Between the sides: where the pointer went down, and the old side's share then.
    Split(Pixels, f32),
}

/// The review's layout, as it was last chosen.
#[derive(Clone, Debug, Default)]
pub struct Laying {
    pub layout: Layout,
    /// `None`: as it comes, [`LIST`].
    pub list_width: Option<f32>,
    /// `None`: half each.
    pub split: Option<f32>,
    pub drag: Option<Drag>,
    /// The diff's width, as it was drawn last: what a share of it is.
    pub diff_width: Rc<Cell<f32>>,
}

impl Laying {
    /// As it was kept; as it comes where nothing was.
    pub fn recalled(cx: &App) -> Self {
        let layout = look::<String>(PAGE, LAYOUT, cx).and_then(|it| Layout::of(&it));
        let list_width = look::<f32>(PAGE, LIST_WIDTH, cx).filter(|it| it.is_finite());
        let split = look::<f32>(PAGE, SPLIT, cx).filter(|it| it.is_finite());
        Self {
            layout: layout.unwrap_or_default(),
            list_width: list_width.map(list_width_clamped),
            split: split.map(split_clamped),
            ..Self::default()
        }
    }

    pub fn list_width(&self) -> f32 {
        self.list_width.unwrap_or(LIST)
    }

    pub fn split(&self) -> f32 {
        self.split.unwrap_or(0.5)
    }
}

pub fn list_width_clamped(width: f32) -> f32 {
    width.clamp(LIST_LEAST, LIST_MOST)
}

pub fn split_clamped(share: f32) -> f32 {
    share.clamp(SPLIT_LEAST, SPLIT_MOST)
}

fn keep(name: &str, value: Option<f32>, cx: &mut App) {
    match value {
        Some(value) => keep_look(PAGE, name, &value, cx),
        None => forget_look(PAGE, name, cx),
    }
}

impl ReviewPage {
    /// Split or Unified, for this review and every one after.
    pub fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        if self.laying.layout == layout {
            return;
        }
        self.laying.layout = layout;
        match layout {
            Layout::Split => forget_look(PAGE, LAYOUT, cx),
            Layout::Unified => keep_look(PAGE, LAYOUT, &layout.name(), cx),
        }
        self.change = None;
        self.relay();
        cx.notify();
    }

    /// The file list's edge: dragged, or twice pressed for its usual width.
    pub(crate) fn list_edge(&self, cx: &Context<Self>) -> Stateful<Div> {
        edge("the file list’s edge", cx).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if event.click_count == 2 {
                    this.laying.list_width = None;
                    keep(LIST_WIDTH, None, cx);
                } else {
                    this.laying.drag = Some(Drag::List(event.position.x, this.laying.list_width()));
                }
                cx.notify();
            }),
        )
    }

    /// Between the sides: dragged, or twice pressed for half each.
    pub(crate) fn split_edge(&self, cx: &Context<Self>) -> Stateful<Div> {
        edge("between the sides", cx).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if event.click_count == 2 {
                    this.laying.split = None;
                    keep(SPLIT, None, cx);
                } else {
                    this.laying.drag = Some(Drag::Split(event.position.x, this.laying.split()));
                }
                cx.notify();
            }),
        )
    }

    /// While a divider is dragged: the pointer followed wherever it goes, and the width kept
    /// where it is let go.
    pub(crate) fn follow_drag(&self, cx: &Context<Self>) -> Option<AnyElement> {
        self.laying.drag?;
        let view = cx.entity();
        let follow = move |window: &mut gpui::Window| {
            let own = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    own.update(cx, |page, cx| page.dragged_to(event.position.x, cx));
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    view.update(cx, |page, cx| page.end_drag(cx));
                }
            });
        };
        let follow = canvas(|_, _, _| {}, move |_, (), window, _| follow(window));
        Some(follow.absolute().size_0().into_any_element())
    }

    pub(crate) fn dragged_to(&mut self, at: Pixels, cx: &mut Context<Self>) {
        match self.laying.drag {
            Some(Drag::List(from, before)) => {
                self.laying.list_width = Some(list_width_clamped(before + f32::from(at - from)));
            }
            Some(Drag::Split(from, before)) => {
                let width = self.laying.diff_width.get().max(1.0);
                self.laying.split = Some(split_clamped(before + f32::from(at - from) / width));
            }
            None => return,
        }
        cx.notify();
    }

    pub(crate) fn end_drag(&mut self, cx: &mut Context<Self>) {
        match self.laying.drag.take() {
            Some(Drag::List(..)) => keep(LIST_WIDTH, self.laying.list_width, cx),
            Some(Drag::Split(..)) => keep(SPLIT, self.laying.split, cx),
            None => return,
        }
        cx.notify();
    }

    /// What measures the diff's width as it is drawn.
    pub(crate) fn measure_diff(&self, cx: &Context<Self>) -> AnyElement {
        let (width, view) = (self.laying.diff_width.clone(), cx.entity());
        canvas(
            move |bounds, _, cx| {
                let now = f32::from(bounds.size.width);
                if width.replace(now) != now {
                    view.update(cx, |_, cx| cx.notify());
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
        .into_any_element()
    }
}

fn edge(id: &'static str, _: &Context<ReviewPage>) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .absolute()
        .top_0()
        .w(px(8.0))
        .h_full()
        .occlude()
        .cursor(CursorStyle::ResizeLeftRight)
}
