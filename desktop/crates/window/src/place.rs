//! Where the system has the window, for the next time, and where one is opened.

use std::rc::Rc;

use gpui::{
    App, Bounds, Context, Pixels, PlatformDisplay, Point, SharedString, Window, WindowBounds,
    WindowOptions, point, px, size,
};
use overterm_layout::{Rect, Screen, WindowPlace};

use crate::title_bar;
use crate::workspace::Workspace;

/// A window smaller than this has no room for what is in it.
const LEAST: [f32; 2] = [480.0, 300.0];
/// One that has no other to go by.
const FIRST: [f32; 2] = [1200.0, 800.0];

/// Where a window is opened.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Where {
    #[default]
    Middle,
    /// Where it was the last time.
    There(WindowPlace),
    /// A little beside another.
    Beside(WindowPlace),
}

fn name(display: &dyn PlatformDisplay) -> Option<String> {
    display.uuid().ok().map(|it| it.to_string())
}

/// The screens that are there, the main one first.
fn screens(cx: &App) -> (Vec<Rc<dyn PlatformDisplay>>, Vec<Screen>) {
    let main = cx.primary_display().map(|it| it.id());
    let mut displays = cx.displays();
    displays.sort_by_key(|it| Some(it.id()) != main);
    let screens = displays.iter().map(|display| {
        let (corner, usable) = (display.bounds().origin, display.visible_bounds());
        let Point { x, y } = usable.origin - corner;
        let usable =
            Rect::new(x.into(), y.into(), usable.size.width.into(), usable.size.height.into());
        Screen { name: name(&**display), usable }
    });
    let screens = screens.collect();
    (displays, screens)
}

/// What a window of ours is opened with.
pub fn options(name: impl Into<SharedString>, place: &Where, cx: &App) -> WindowOptions {
    let (displays, screens) = screens(cx);
    let found = match place {
        Where::Middle => None,
        Where::There(place) => place.on(&screens, LEAST),
        Where::Beside(place) => place.beside(&screens, LEAST),
    };
    let found = found.and_then(|(at, rect)| Some((displays.get(at)?, rect)));
    let (display, bounds) = match found {
        Some((display, rect)) => {
            let corner = display.bounds().origin;
            let origin = corner + point(px(rect.x), px(rect.y));
            let size = size(px(rect.width), px(rect.height));
            (Some(display.id()), Bounds { origin, size })
        }
        None => (None, Bounds::centered(None, size(px(FIRST[0]), px(FIRST[1])), cx)),
    };
    let bounds = match place {
        Where::There(place) if place.is_full_screen => WindowBounds::Fullscreen(bounds),
        Where::There(place) if place.is_maximized => WindowBounds::Maximized(bounds),
        _ => WindowBounds::Windowed(bounds),
    };
    let options = WindowOptions {
        window_bounds: Some(bounds),
        display_id: display,
        window_min_size: Some(size(px(LEAST[0]), px(LEAST[1]))),
        ..Default::default()
    };
    title_bar::options(name, options)
}

impl Workspace {
    /// Where the window is, as it was last looked at.
    pub fn place(&self) -> Option<&WindowPlace> {
        self.place.as_ref()
    }

    /// Looks where the window is now.
    pub fn look_at_place(&mut self, window: &Window, cx: &App) {
        let bounds = window.window_bounds();
        let Some(display) = window.display(cx) else { return };
        let Bounds { origin, size } = bounds.get_bounds();
        let from: Point<Pixels> = origin - display.bounds().origin;
        let now = WindowPlace {
            screen: name(&*display),
            x: from.x.into(),
            y: from.y.into(),
            width: size.width.into(),
            height: size.height.into(),
            is_maximized: matches!(bounds, WindowBounds::Maximized(_)),
            is_full_screen: window.is_fullscreen(),
        };
        // X11 says how large the window is while it fills the screen, not how
        // large it was.
        let fills = cfg!(target_os = "linux") && (now.is_maximized || now.is_full_screen);
        self.place = Some(match self.place.take().filter(|_| fills) {
            Some(before) => {
                let (is_maximized, is_full_screen) = (now.is_maximized, now.is_full_screen);
                WindowPlace { is_maximized, is_full_screen, ..before }
            }
            None => now,
        });
    }

    pub(crate) fn window_moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.look_at_place(window, cx);
        cx.notify();
    }
}
