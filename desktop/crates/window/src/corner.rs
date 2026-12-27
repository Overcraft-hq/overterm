//! A notice in the window's corner: one at a time, for a moment. It is about
//! something that isn't on the screen, or can't be said where it belongs. It
//! never has the keyboard, and lies over nothing that somebody types into.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::accesskit::Role;
use gpui::{
    BoxShadow, Context, Div, FontWeight, IntoElement, MouseButton, SharedString, Task, Window,
    anchored, black, deferred, div, point, prelude::*, px,
};
use overterm_layout::{Rect, corner};

use crate::card::{GAP, button};
use crate::icons::{Icon, icon};
use crate::splits::rect;
use crate::theme::{color, status};
use crate::workspace::Workspace;

/// How long it is there.
const STAYS: Duration = Duration::from_secs(12);
/// And once the pointer has left it, at least.
const AFTER: Duration = Duration::from_secs(3);
const WIDE: f32 = 340.0;
/// With as many words as it shows.
const HIGH: f32 = 96.0;
const LINES: usize = 3;

type Opened = Box<dyn FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Corner {
    /// Who says it: `api — Claude`.
    pub title: SharedString,
    pub words: SharedString,
    /// What the button is called; none without one.
    pub open: Option<SharedString>,
}

/// Which one is meant: no other has it, in any window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CornerId(u64);

/// The one that is there.
pub(crate) struct Shown {
    id: CornerId,
    corner: Corner,
    opened: Opened,
    until: Instant,
    /// Where it lies, in the window.
    place: Option<Rect>,
    /// None while the pointer is on it.
    going: Option<Task<()>>,
}

impl Workspace {
    /// Says something in the corner, in the place of what was said there.
    /// `opened` is what its button does.
    pub fn show_corner(
        &mut self,
        corner: Corner,
        opened: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> CornerId {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let id = CornerId(LAST.fetch_add(1, Ordering::Relaxed));
        let until = cx.background_executor().now() + STAYS;
        // Where the one before it lay: it is the pointer's, if that is there.
        let place = self.corner.take().and_then(|it| it.place);
        let opened = Box::new(opened);
        self.corner = Some(Shown { id, corner, opened, until, place, going: None });
        self.corner_goes(cx);
        cx.notify();
        id
    }

    /// Not one that somebody else has said since.
    pub fn hide_corner(&mut self, id: CornerId, _: &mut Window, cx: &mut Context<Self>) {
        if self.corner.take_if(|it| it.id == id).is_some() {
            cx.notify();
        }
    }

    /// Gone when its time is out.
    fn corner_goes(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(shown) = &mut self.corner else { return };
        let left = shown.until.saturating_duration_since(now);
        shown.going = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            let _ = this.update(cx, |this, cx| {
                this.corner = None;
                cx.notify();
            });
        }));
    }

    fn corner_held(&mut self, held: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(shown) = &mut self.corner else { return };
        if held {
            shown.going = None;
        } else if shown.going.is_none() {
            shown.until = shown.until.max(now + AFTER);
            self.corner_goes(cx);
        }
    }

    pub fn open_corner(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(shown) = self.corner.take() {
            (shown.opened)(self, window, cx);
            cx.notify();
        }
    }

    /// Where somebody types or is asked, of all that is in front.
    pub(crate) fn typing_places(&self, cx: &gpui::App) -> Vec<Rect> {
        let mut all = Vec::new();
        if self.page.is_none()
            && let Some(tab) = self.tabs.selected()
        {
            all.extend(tab.shown().iter().filter_map(|it| self.over_place(*it)));
            for pane in tab.shown().iter().filter_map(|it| self.panes.get(it)) {
                if let Some(terminal) = pane.terminal() {
                    all.extend(terminal.read(cx).typing_places(cx));
                }
                all.extend(pane.item().map(|it| it.typing_places(cx)).unwrap_or_default());
            }
        }
        let fields = self.broadcast.as_ref().map(|it| &it.field);
        let fields = fields.into_iter().chain(self.renaming.as_ref().map(|it| &it.field));
        all.extend(fields.filter_map(|it| it.read(cx).bounds()));
        all.into_iter().map(rect).collect()
    }

    #[cfg(test)]
    pub(crate) fn corner_place(&self) -> Option<Rect> {
        self.corner.as_ref()?.place
    }

    /// What is said there now.
    pub fn corner_words(&self) -> Option<SharedString> {
        Some(self.corner.as_ref()?.corner.words.clone())
    }

    /// Where something may lie in the corner: not over a view at the right, which has
    /// buttons there.
    pub(crate) fn corner_area(&self, window: &Window, cx: &gpui::App) -> Rect {
        let mut area = rect(self.body.get());
        if let Some((_, lies)) = self.aside_lies(window, cx) {
            area.width -= lies.width + f32::from(GAP);
        }
        area
    }

    pub(crate) fn corner_shown(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        self.corner.as_ref()?;
        let area = self.corner_area(window, cx);
        let mut typed = self.typing_places(cx);
        typed.extend(self.asked.as_ref().and_then(|it| it.place()));
        let shown = self.corner.as_mut()?;
        let place = corner(area, crate::splits::BAR.into(), [WIDE, HIGH], &typed, shown.place);
        shown.place = Some(place);
        let theme = self.theme;
        let Corner { title, words, open } = shown.corner.clone();
        let id = shown.id;
        let signal = color(status::SIGNAL);
        let shadow = BoxShadow::new(px(0.), px(4.), black().opacity(0.3)).blur_radius(px(12.));
        let said = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text2)
                    .line_height(px(17.0))
                    .text_ellipsis()
                    .line_clamp(LINES)
                    .child(words.clone()),
            );
        let open = open.map(|name| {
            let hovered = theme.row_hovered;
            div()
                .id("open what the notice is about")
                .role(Role::Button)
                .aria_label(name.clone())
                .flex_none()
                .px(px(9.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.tab)
                .hover(move |it| it.bg(hovered))
                .child(name)
                .on_click(cx.listener(|this, _, window, cx| this.open_corner(window, cx)))
        });
        let close = button("dismiss the notice", Icon::CLOSE, px(18.0), "Dismiss", &theme)
            .on_click(cx.listener(move |this, _, window, cx| this.hide_corner(id, window, cx)));
        let ground = if theme.is_dark { signal } else { theme.orange_text };
        let notice = div()
            .id("notice")
            .role(Role::Alert)
            .aria_label(format!("{title}. {words}"))
            .occlude()
            .w(px(place.width))
            .flex()
            .items_start()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(signal.opacity(0.6))
            .bg(theme.menu)
            .shadow(vec![shadow])
            .text_size(crate::card::TEXT)
            .text_color(theme.text)
            .on_hover(cx.listener(|this, held: &bool, _, cx| this.corner_held(*held, cx)))
            .map(deaf)
            .child(div().pt(px(1.0)).child(icon(Icon::BELL, px(14.0), ground)))
            .child(said)
            .children(open)
            .child(close);
        let at = point(px(place.x), px(place.y));
        Some(deferred(anchored().position(at).child(notice)).with_priority(1))
    }
}

/// A press on it is no press on what lies under it, and takes the keyboard from
/// nobody.
pub(crate) fn deaf(notice: gpui::Stateful<Div>) -> gpui::Stateful<Div> {
    [MouseButton::Left, MouseButton::Right, MouseButton::Middle].into_iter().fold(
        notice,
        |notice, button| {
            notice.on_mouse_down(button, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
        },
    )
}
