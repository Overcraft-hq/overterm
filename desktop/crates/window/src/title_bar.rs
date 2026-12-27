//! What the strip owes the window for lying in its title bar: the empty space
//! moves the window and a double click does what the system does with one; the
//! window's buttons, where the system leaves those to us; its edges and its
//! shadow, where it leaves even them.
//!
//! | | Buttons | Moving, double click | Edges, snapping |
//! |---|---|---|---|
//! | macOS | the system's, over the strip | ours, told to the system | the system's |
//! | Windows | ours, known to the system as its own | the system's: the strip is its caption | the system's |
//! | Linux | ours, where the desktop puts them | ours, told to the desktop | ours |
//! | X11 without a compositor | the system's, in a bar of its own above the strip | both | the system's |

use gpui::{
    AnyElement, App, Bounds, BoxShadow, CursorStyle, Decorations, Div, HitboxBehavior,
    IntoElement as _, MouseButton, ParentElement as _, Pixels, Point, ResizeEdge, SharedString,
    Size, Stateful, Styled as _, TitlebarOptions, Window, WindowButton, WindowControlArea,
    WindowDecorations, WindowOptions, black, canvas, div, point, prelude::*, px, transparent_black,
};

use crate::icons::{Icon, icon};
use crate::theme::ChromeTheme;

/// The strip's, with the window's buttons in it.
pub(crate) const HEIGHT: Pixels = px(52.0);

const MAC: bool = cfg!(target_os = "macos");
const WINDOWS: bool = cfg!(windows);

/// The first of a Mac's three buttons, so that they are in the strip's middle.
const LIGHTS: Point<Pixels> = point(px(19.0), px(19.0));
/// And the room they need.
const LIGHTS_ROOM: Pixels = px(94.0);

/// Around a window whose edges we draw: its shadow, and where it is taken hold
/// of to size it.
const EDGE: Pixels = px(10.0);
const CORNER: Pixels = px(10.0);

/// What a window needs to be opened with for the strip to be its title bar.
pub fn options(name: impl Into<SharedString>, options: WindowOptions) -> WindowOptions {
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(name.into()),
            appears_transparent: true,
            traffic_light_position: Some(LIGHTS),
        }),
        app_owns_titlebar_drag: true,
        window_decorations: Some(WindowDecorations::Client),
        ..options
    }
}

/// Whether the window's edges are ours to draw: on Linux, unless what draws the
/// windows there can't have it.
fn tiling(window: &Window) -> Option<gpui::Tiling> {
    match window.window_decorations() {
        Decorations::Client { tiling } if !MAC && !WINDOWS => Some(tiling),
        _ => None,
    }
}

/// Room at the strip's left end for buttons that are the system's.
pub(crate) fn lead(window: &Window) -> Pixels {
    if MAC && !window.is_fullscreen() { LIGHTS_ROOM } else { px(8.0) }
}

/// The empty space of the title bar.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Space {
    /// Pressed, and not moved yet.
    pressed: bool,
}

impl Space {
    /// A press where no tab and no button is.
    pub fn press(&mut self, clicks: usize, window: &Window) {
        if WINDOWS {
            return;
        }
        // The second press of two, as every title bar has it.
        self.pressed = clicks < 2;
        if clicks == 2 {
            if MAC { window.titlebar_double_click() } else { window.zoom_window() }
        }
    }

    /// The window is given to the pointer once that moves: at the press the
    /// system would take the double click's second one with it.
    pub fn moved(&mut self, window: &Window) {
        if std::mem::take(&mut self.pressed) {
            window.start_window_move();
        }
    }

    pub fn release(&mut self) {
        self.pressed = false;
    }

    /// The window's own menu, where the system doesn't open it by itself.
    pub fn menu(at: Point<Pixels>, window: &Window) {
        if !MAC && !WINDOWS && window.window_controls().window_menu {
            window.show_window_menu(at);
        }
    }
}

/// The strip as the window's caption: on Windows the system does with it what
/// it does with any, snapping and its menu among it; where the window's corners
/// are ours, two of them are the strip's.
pub(crate) fn caption(strip: Stateful<Div>, window: &Window) -> Stateful<Div> {
    if WINDOWS {
        return strip.window_control_area(WindowControlArea::Drag);
    }
    let Some(tiling) = tiling(window) else { return strip };
    strip.rounded_tl(rounded(tiling.top, tiling.left)).rounded_tr(rounded(tiling.top, tiling.right))
}

/// A corner, unless the window stands against something on one of its sides.
fn rounded(one: bool, other: bool) -> Pixels {
    if one || other { px(0.0) } else { CORNER }
}

/// One end of the strip.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    Left,
    Right,
}

/// The window's buttons at one end, if they are ours to draw there.
pub(crate) fn buttons(
    end: End,
    theme: &ChromeTheme,
    close: impl Fn(&mut Window, &mut App) + Clone + 'static,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    use WindowButton::{Close, Maximize, Minimize};
    if MAC || window.is_fullscreen() || (!WINDOWS && tiling(window).is_none()) {
        return None;
    }
    let usual = ([None; 3], [Some(Minimize), Some(Maximize), Some(Close)]);
    let (left, right) = cx.button_layout().map_or(usual, |it| (it.left, it.right));
    let controls = window.window_controls();
    let shown = if end == End::Left { left } else { right }.into_iter().flatten();
    let shown = shown.filter(|it| match it {
        Minimize => controls.minimize,
        Maximize => controls.maximize,
        Close => true,
    });
    let shown: Vec<WindowButton> = shown.collect();
    if shown.is_empty() {
        return None;
    }
    let is_maximized = window.is_maximized();
    let one = |which: WindowButton| {
        let (picture, name, area) = match which {
            Minimize => (Icon::MINIMIZE, "Minimize", WindowControlArea::Min),
            Maximize if is_maximized => (Icon::RESTORE, "Restore", WindowControlArea::Max),
            Maximize => (Icon::MAXIMIZE, "Maximize", WindowControlArea::Max),
            Close => (Icon::CLOSE_WINDOW, "Close", WindowControlArea::Close),
        };
        let button = div()
            .id(which.id())
            .role(gpui::accesskit::Role::Button)
            .aria_label(name)
            .flex()
            .items_center()
            .justify_center()
            // Over the strip, which is the caption: a press on it is a
            // button's.
            .occlude();
        if WINDOWS {
            let hovered = if which == Close { gpui::rgb(0x00c4_2b1c).into() } else { theme.icon };
            return button
                .w(px(46.0))
                .h(HEIGHT)
                .hover(move |style| style.bg(hovered))
                .window_control_area(area)
                .child(icon(picture, px(18.0), theme.text));
        }
        let (ground, hovered, close) = (theme.icon, theme.row_selected, close.clone());
        button
            .size(px(24.0))
            .rounded_full()
            .bg(ground)
            .hover(move |style| style.bg(hovered))
            .child(icon(picture, px(16.0), theme.text))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| match which {
                Minimize => window.minimize_window(),
                Maximize => window.zoom_window(),
                Close => close(window, cx),
            })
    };
    let row = div().flex().flex_none().items_center().h_full();
    let row = if WINDOWS { row } else { row.gap(px(10.0)).px(px(12.0)) };
    Some(row.children(shown.into_iter().map(one)).into_any_element())
}

/// The window's content with its edges, where those are ours.
pub(crate) fn framed(content: Div, theme: &ChromeTheme, window: &mut Window) -> AnyElement {
    let Some(tiling) = tiling(window) else { return content.into_any_element() };
    window.set_client_inset(EDGE);
    let edge = |tiled: bool| if tiled { px(0.0) } else { EDGE };
    let shadow = BoxShadow::new(px(0.), px(1.), black().opacity(0.35)).blur_radius(EDGE / 2.);
    let content = content
        .overflow_hidden()
        .rounded_tl(rounded(tiling.top, tiling.left))
        .rounded_tr(rounded(tiling.top, tiling.right))
        .rounded_bl(rounded(tiling.bottom, tiling.left))
        .rounded_br(rounded(tiling.bottom, tiling.right))
        .when(!tiling.is_tiled(), |it| it.shadow(vec![shadow]).border_1())
        .border_color(theme.win_edge);
    div()
        .id("window's edges")
        .size_full()
        .bg(transparent_black())
        .pt(edge(tiling.top))
        .pb(edge(tiling.bottom))
        .pl(edge(tiling.left))
        .pr(edge(tiling.right))
        .child(
            canvas(hold, |_, hitbox, window, _| {
                let Some(edge) = edge_at(window.mouse_position(), window.viewport_size()) else {
                    return;
                };
                let cursor = match edge {
                    ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
                    ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
                    ResizeEdge::TopLeft | ResizeEdge::BottomRight => {
                        CursorStyle::ResizeUpLeftDownRight
                    }
                    ResizeEdge::TopRight | ResizeEdge::BottomLeft => {
                        CursorStyle::ResizeUpRightDownLeft
                    }
                };
                window.set_cursor_style(cursor, &hitbox);
            })
            .absolute()
            .size_full(),
        )
        // The cursor follows it along the edge, and only there.
        .on_mouse_move(|event, window, _| {
            if edge_at(event.position, window.viewport_size()).is_some() {
                window.refresh();
            }
        })
        .on_mouse_down(MouseButton::Left, |event, window, cx| {
            if let Some(edge) = edge_at(event.position, window.viewport_size()) {
                cx.stop_propagation();
                window.start_window_resize(edge);
            }
        })
        .child(content)
        .into_any_element()
}

fn hold(bounds: Bounds<Pixels>, window: &mut Window, _: &mut App) -> gpui::Hitbox {
    window.insert_hitbox(bounds, HitboxBehavior::Normal)
}

/// The edge a point is on. Near a corner it is the corner, from further along
/// either side than the edge is wide.
fn edge_at(at: Point<Pixels>, size: Size<Pixels>) -> Option<ResizeEdge> {
    let near = |distance: Pixels, reach: Pixels| distance < reach;
    let (top, bottom) = (at.y, size.height - at.y);
    let (left, right) = (at.x, size.width - at.x);
    let on_edge = [top, bottom, left, right].into_iter().any(|it| near(it, EDGE));
    if !on_edge {
        return None;
    }
    let corner = EDGE * 2.0;
    let across = (near(left, corner), near(right, corner));
    Some(match (near(top, corner), near(bottom, corner), across) {
        (true, _, (true, _)) => ResizeEdge::TopLeft,
        (true, _, (_, true)) => ResizeEdge::TopRight,
        (_, true, (true, _)) => ResizeEdge::BottomLeft,
        (_, true, (_, true)) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Top,
        (_, true, _) => ResizeEdge::Bottom,
        (.., (true, _)) => ResizeEdge::Left,
        _ => ResizeEdge::Right,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn an_edge_is_taken_hold_of_where_it_is() {
        let edge = |x: f32, y: f32| edge_at(point(px(x), px(y)), size(px(800.), px(600.)));
        assert_eq!(edge(400., 300.), None);
        assert_eq!(edge(400., 11.), None);
        assert_eq!(edge(400., 4.), Some(ResizeEdge::Top));
        assert_eq!(edge(400., 598.), Some(ResizeEdge::Bottom));
        assert_eq!(edge(4., 300.), Some(ResizeEdge::Left));
        assert_eq!(edge(795., 300.), Some(ResizeEdge::Right));
        assert_eq!(edge(15., 4.), Some(ResizeEdge::TopLeft));
        assert_eq!(edge(4., 15.), Some(ResizeEdge::TopLeft));
        assert_eq!(edge(790., 599.), Some(ResizeEdge::BottomRight));
        // Inside the corner, off the edge, is the window's.
        assert_eq!(edge(15., 15.), None);
    }
}
