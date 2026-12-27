//! Pictures of the window, drawn by the system's own renderer without one on
//! the screen. A test looks at what must be on them;
//! `OVERTERM_PICTURES=<folder>` keeps them for a person to look at.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyWindowHandle, AppContext as _, Bounds, Context, Entity, HeadlessAppContext, Hsla, Pixels,
    Rgba, Window, px, size,
};
use image::RgbaImage;
use overterm_layout::{TabColor, TabId};

use super::support::{Scripted, note, settings};
use crate::Workspace;
use crate::theme::{ChromeTheme, color, status};

pub(crate) struct Shot {
    pub cx: HeadlessAppContext,
    pub handle: AnyWindowHandle,
    pub window: Entity<Workspace>,
}

#[cfg(target_os = "macos")]
fn headless() -> Option<HeadlessAppContext> {
    use gpui_platform_apple::{AppleTextSystem, metal_renderer::MetalHeadlessRenderer};
    // A machine without a graphics card of any kind (some CI's) has none.
    MetalHeadlessRenderer::new().ok()?;
    let renderer = || Ok(Some(Box::new(MetalHeadlessRenderer::new()?) as Box<_>));
    let text = Arc::new(AppleTextSystem::new());
    Some(HeadlessAppContext::with_platform(text, Arc::new(()), renderer))
}

#[cfg(target_os = "linux")]
fn headless() -> Option<HeadlessAppContext> {
    use gpui_renderer_wgpu::{CosmicTextSystem, WgpuHeadlessRenderer};
    WgpuHeadlessRenderer::new().ok()?;
    let renderer = || Ok(Some(Box::new(WgpuHeadlessRenderer::new()?) as Box<_>));
    let text = Arc::new(CosmicTextSystem::new("DejaVu Sans Mono"));
    Some(HeadlessAppContext::with_platform(text, Arc::new(()), renderer))
}

impl Shot {
    pub fn new((width, height): (f32, f32), dark: bool) -> Option<Self> {
        let Some(mut cx) = headless() else {
            eprintln!("no pictures: nothing here can draw");
            return None;
        };
        cx.allow_parking();
        cx.update(|cx| {
            overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
        });
        let window = cx
            .open_window(size(px(width), px(height)), |window, cx| {
                window.activate_window();
                cx.new(|cx| {
                    let host = Rc::new(Scripted::colored(dark));
                    Workspace::new(host, settings(dark), true, window, cx)
                })
            })
            .unwrap();
        let root = window.root(&mut cx).unwrap();
        Some(Self { cx, handle: window.into(), window: root })
    }

    pub fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        let root = self.window.clone();
        let done = self.cx.update_window(self.handle, |_, window, cx| {
            root.update(cx, |it, cx| update(it, window, cx))
        });
        self.cx.run_until_parked();
        done.unwrap()
    }

    /// A tab whose program printed this.
    pub fn tab(&mut self, printed: &str) -> TabId {
        let id = self.update(|it, window, cx| it.new_tab(window, cx));
        self.feed(id, printed);
        id
    }

    pub fn feed(&mut self, id: TabId, printed: &str) {
        self.update(|it, window, cx| {
            let pane = it.tabs.get(id).unwrap().focused;
            let pane = it.panes[&pane].terminal().unwrap().clone();
            pane.update(cx, |pane, cx| pane.feed(printed.as_bytes(), window, cx));
        });
    }

    /// As a shell tells of a command that goes on running.
    pub fn runs(&mut self, id: TabId, command: &str) {
        let url = command.replace(' ', "%20");
        self.feed(
            id,
            &format!("\x1b]133;A\x07$ \x1b]133;B\x07{command}\r\n\x1b]133;C;cmdline_url={url}\x07"),
        );
        self.cx.advance_clock(std::time::Duration::from_millis(500));
        self.cx.run_until_parked();
    }

    pub fn place(&mut self, id: TabId) -> Bounds<Pixels> {
        self.update(|it, _, _| it.places.get(id)).unwrap()
    }

    pub fn picture(&mut self, name: &str) -> RgbaImage {
        for _ in 0..3 {
            self.cx
                .update_window(self.handle, |_, window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                })
                .unwrap();
            self.cx.run_until_parked();
        }
        let picture = self.cx.capture_screenshot(self.handle).unwrap();
        if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
            std::fs::create_dir_all(&folder).unwrap();
            let mut bytes = std::io::Cursor::new(Vec::new());
            picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            let file = Path::new(&folder).join(name).with_extension("png");
            std::fs::write(file, bytes.into_inner()).unwrap();
        }
        picture
    }
}

/// How many points in a place are of this colour, but for what drawing rounds.
pub(crate) fn count(picture: &RgbaImage, place: Bounds<Pixels>, window: f32, color: Hsla) -> usize {
    let scale = picture.width() as f32 / window;
    let color = Rgba::from(color);
    let wanted = [color.r, color.g, color.b].map(|part| (part * 255.0).round() as i32);
    let inside = |x: u32, y: u32| {
        let at = gpui::point(px(x as f32 / scale), px(y as f32 / scale));
        place.contains(&at)
    };
    let is_it = |point: &image::Rgba<u8>| {
        wanted.iter().zip(point.0).all(|(wanted, part)| (wanted - i32::from(part)).abs() <= 3)
    };
    picture.enumerate_pixels().filter(|(x, y, it)| inside(*x, *y) && is_it(it)).count()
}

const PROMPT: &str = "\x1b[32m~/work/shop\x1b[0m \x1b[34mmain\x1b[0m $ ";

fn tabs(dark: bool) {
    let width = 1100.0;
    let Some(mut shot) = Shot::new((width, 600.0), dark) else { return };
    let folder = if cfg!(windows) { "/C:/work" } else { "/work" };
    let at = |name: &str| format!("\x1b]7;file://localhost{folder}/{name}\x07{PROMPT}");
    let pinned = shot.tab(&at("shop"));
    let agent = shot.tab(&at("shop"));
    let works = shot.tab(&at("site"));
    let plain = shot.tab(&at("shop"));
    let failed = shot.tab(&at("api"));
    shot.runs(pinned, "htop");
    shot.runs(agent, "claude");
    shot.runs(works, "docker build .");
    shot.runs(failed, "cargo test");
    shot.feed(agent, "\x1b]9;Claude needs your permission to use Bash\x07");
    shot.feed(works, "\x1b]9;4;1;40\x07");
    shot.feed(failed, "\x1b]9;4;2;0\x07");
    let file =
        shot.update(|it, window, cx| it.open_file(Path::new("/work/shop/main.rs"), window, cx));
    note(&file).unsaved.set(true);
    shot.update(|it, window, cx| {
        it.tabs.set_pinned(pinned, true);
        it.tabs.get_mut(plain).unwrap().color = Some(TabColor::Cyan);
        it.tabs.get_mut(plain).unwrap().custom_title = Some("server".into());
        it.tabs.get_mut(failed).unwrap().muted = true;
        it.item_changed(window, cx);
        it.select(plain, window, cx);
    });
    let picture = shot.picture(if dark { "tabs-dark" } else { "tabs-light" });
    let theme = shot.update(|it, _, _| it.theme);
    let mut has = |id, tone| {
        let place = shot.place(id);
        count(&picture, place, width, tone)
    };
    assert!(has(plain, theme.tab) > 500, "the selected tab isn't raised");
    assert!(has(plain, color(TabColor::Cyan.rgb())) > 50, "its colour isn't on it");
    assert!(has(works, color(status::WORKING)) > 50, "nothing says that it works");
    assert!(has(agent, color(status::WAITING)) > 50, "nothing says that it waits");
    let whole = Bounds::new(gpui::point(px(0.), px(0.)), size(px(width), px(600.0)));
    let ground = count(&picture, whole, width, theme.win);
    assert!(ground > 10_000, "no ground between the cards");
}

#[test]
fn the_strip_on_a_dark_theme() {
    tabs(true);
}

#[test]
fn the_strip_on_a_light_theme() {
    tabs(false);
}

#[test]
fn a_menu_over_the_window() {
    for dark in [true, false] {
        let Some(mut shot) = Shot::new((900.0, 560.0), dark) else { return };
        shot.tab(PROMPT);
        let tab = shot.tab(PROMPT);
        let place = shot.place(tab);
        shot.update(|it, window, cx| it.tab_menu(tab, place.center(), window, cx));
        shot.cx
            .update_window(shot.handle, |_, window, cx| {
                for key in ["up", "up", "up", "up", "enter", "down"] {
                    window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                }
            })
            .unwrap();
        let picture = shot.picture(if dark { "menu-dark" } else { "menu-light" });
        let whole = Bounds::new(gpui::point(px(0.), px(0.)), size(px(900.), px(560.)));
        let accent = ChromeTheme::of_terminal(&settings(dark)).accent;
        assert!(count(&picture, whole, 900.0, accent) > 1000, "nothing in the menu is chosen");
    }
}
