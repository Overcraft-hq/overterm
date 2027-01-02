//! Pictures of the window, drawn by the system's own renderer without one on
//! the screen. A test looks at what must be on them;
//! `OVERTERM_PICTURES=<folder>` keeps them for a person to look at.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ghostty_config::{Action, Config, NewSplit};
use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, HeadlessAppContext, Hsla,
    Pixels, Rgba, Window, px, size,
};
use image::RgbaImage;
use overterm_layout::{PaneId, TabColor, TabId, trimmed};
use overterm_terminal::TerminalSettings;

use super::support::{RIGHT, Scripted, note, settings};
use crate::strip::Part;
use crate::theme::{ChromeTheme, color, status};
use crate::{
    Checkout, Corner, Entry, LINES, MenuItem, Recalled, Says, Shade, TAB_LIST, Word, WordIs,
    Workspace,
};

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
    pub fn new(size: (f32, f32), dark: bool) -> Option<Self> {
        Self::with(Scripted::colored(dark), size, dark)
    }

    fn with(host: Scripted, (width, height): (f32, f32), dark: bool) -> Option<Self> {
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
                cx.new(|cx| Workspace::new(Rc::new(host), settings(dark), true, window, cx))
            })
            .unwrap();
        let root = window.root(&mut cx).unwrap();
        Some(Self { cx, handle: window.into(), window: root })
    }

    /// Does something in another window of the same app, which has nothing in
    /// it yet. Nobody takes a picture of that one.
    fn elsewhere(&mut self, does: impl FnOnce(&mut Self)) {
        let window = self
            .cx
            .open_window(size(px(600.0), px(400.0)), |window, cx| {
                let host = Rc::new(Scripted::colored(true));
                cx.new(|cx| Workspace::new(host, settings(true), true, window, cx))
            })
            .unwrap();
        let root = window.root(&mut self.cx).unwrap();
        let own = (self.handle, std::mem::replace(&mut self.window, root));
        self.handle = window.into();
        does(self);
        (self.handle, self.window) = own;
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

    pub fn draw(&mut self) {
        let draw = |window: &mut Window, cx: &mut App| {
            window.refresh();
            window.draw(cx).clear(cx);
        };
        self.cx.update_window(self.handle, |_, window, cx| draw(window, cx)).unwrap();
        self.cx.run_until_parked();
    }

    pub fn picture(&mut self, name: &str) -> RgbaImage {
        (0..3).for_each(|_| self.draw());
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
        it.go_to(plain, window, cx);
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
        // Longer than a menu is wide.
        let folder = "work/shop/services/payments/internal/providers/bank-transfers/reconciliation";
        let root = if cfg!(windows) { "/C:/" } else { "/" };
        let tab = shot.tab(&format!("\x1b]7;file://localhost{root}{folder}\x07{PROMPT}"));
        let place = shot.place(tab);
        shot.update(|it, window, cx| it.tab_menu(tab, place.center(), window, cx));
        shot.cx
            .update_window(shot.handle, |_, window, cx| {
                for key in ["up", "up", "up", "up", "up", "up", "enter", "down"] {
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

/// Longer than the window is high: it scrolls to what is chosen, and one inside it is
/// still seen whole beside it.
#[test]
fn a_menu_that_is_long() {
    for dark in [true, false] {
        let Some(mut shot) = Shot::new((900.0, 360.0), dark) else { return };
        shot.tab(PROMPT);
        let line = |it: usize| {
            let detail = "vite build --mode production && node scripts/after-the-build.mjs --all";
            let detail = (it % 3 > 0).then(|| detail[..it * 2 + 10].to_owned().into());
            MenuItem::new(format!("build:{it}"), |_, _| {}).detail(detail).into()
        };
        let mut entries: Vec<Entry> = vec![MenuItem::path("web/package.json").into()];
        entries.extend((0..30).map(line));
        entries.push(MenuItem::open("More", (0..4).map(line).collect()).into());
        shot.update(|it, window, cx| {
            it.open_menu(entries, gpui::point(px(120.), px(200.)), window, cx);
        });
        // The scrolling takes a frame.
        shot.draw();
        shot.cx
            .update_window(shot.handle, |_, window, cx| {
                for key in ["up", "enter", "down"] {
                    window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                }
            })
            .unwrap();
        shot.draw();
        let picture = shot.picture(if dark { "long-menu-dark" } else { "long-menu-light" });
        let accent = ChromeTheme::of_terminal(&settings(dark)).accent;
        let half = |x: f32| Bounds::new(gpui::point(px(x), px(0.)), size(px(380.), px(360.)));
        assert!(count(&picture, half(120.), 900.0, accent) > 1000, "its last line is chosen");
        assert!(count(&picture, half(520.), 900.0, accent) > 1000, "and one beside it");
    }
}

/// A tab that is suspended, before and after somebody typed over it.
/// The ports in a pane's bar, and in a bar that has no room for them.
#[test]
fn the_ports_in_a_bar() {
    for dark in [true, false] {
        let word = |word: &'static str, is| Word { word: word.into(), says: "node".into(), is };
        let host = Scripted::colored(dark);
        let bar = vec![
            word(":3000", WordIs::Pill(Shade::Good)),
            word(":5173 still held — pid 4021", WordIs::Pill(Shade::Waits)),
            word("+2", WordIs::Pill(Shade::Quiet)),
            word(":8080 is free", WordIs::Told(Shade::Good)),
        ];
        host.says.replace(Says { bar, card: None });
        let Some(mut shot) = Shot::with(host, (1_300.0, 300.0), dark) else { return };
        shot.tab("$ npm run dev\r\n");
        shot.update(|it, window, cx| {
            it.perform(&Action::NewSplit(NewSplit::Right), window, cx);
            it.perform(&Action::NewSplit(NewSplit::Right), window, cx);
        });
        let picture = shot.picture(if dark { "ports-dark" } else { "ports-light" });
        let theme = ChromeTheme::of_terminal(&settings(dark));
        let bars = Bounds::new(gpui::point(px(0.), px(40.)), size(px(1_300.), px(60.)));
        for ink in [theme.green_text, theme.orange_text] {
            assert!(count(&picture, bars, 1_300.0, ink) > 50, "a port isn't to be seen");
        }
    }
}

#[test]
fn a_tab_that_is_suspended() {
    for dark in [true, false] {
        let Some(mut shot) = Shot::new((900.0, 520.0), dark) else { return };
        let suffix = if dark { "dark" } else { "light" };
        let lines = (0..20).map(|it| format!("just some words, line {it}\r\n")).collect::<String>();
        shot.tab(PROMPT);
        let tab = shot.tab(&(lines + PROMPT));
        shot.draw();
        shot.update(|it, window, cx| it.suspend(tab, window, cx));
        let picture = shot.picture(&format!("suspended-{suffix}"));
        let whole = Bounds::new(gpui::point(px(0.), px(0.)), size(px(900.), px(520.)));
        let theme = ChromeTheme::of_terminal(&settings(dark));
        assert!(count(&picture, whole, 900.0, theme.accent) > 500, "no way back is shown");
        let press = |window: &mut Window, cx: &mut App| {
            window.dispatch_keystroke(gpui::Keystroke::parse("l->l").unwrap(), cx);
        };
        shot.cx.update_window(shot.handle, |_, window, cx| press(window, cx)).unwrap();
        let picture = shot.picture(&format!("suspended-typed-{suffix}"));
        assert!(count(&picture, whole, 900.0, theme.orange_text) > 50, "nothing is said of it");
    }
}

/// Selected with the mouse, in the middle of a screen and in its first row.
#[test]
fn the_strip_over_a_selection() {
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point};
    for (dark, row) in [(true, 0.0), (false, 8.0)] {
        let Some(mut shot) = Shot::new((900.0, 420.0), dark) else { return };
        let lines: String =
            (0..12).map(|it| format!("error: line {it} does not compile\r\n")).collect();
        let tab = shot.tab(&(lines + "\x1b[H"));
        shot.draw();
        let first = shot.update(|it, _, cx| {
            let pane = it.panes[&it.tabs.get(tab).unwrap().focused].terminal().unwrap();
            pane.read(cx).typing_places(cx)[0]
        });
        let high = first.size.height;
        let from = point(first.left() + px(60.0), first.center().y + high * row);
        let to = point(first.left() + px(200.0), from.y + high * 2.0);
        shot.cx
            .update_window(shot.handle, |_, window, cx| {
                let (button, modifiers) = (MouseButton::Left, Modifiers::none());
                let down = MouseDownEvent {
                    button,
                    position: from,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                };
                window.dispatch_event(gpui::PlatformInput::MouseDown(down), cx);
                let drag = MouseMoveEvent { position: to, pressed_button: Some(button), modifiers };
                window.dispatch_event(gpui::PlatformInput::MouseMove(drag), cx);
                let up = MouseUpEvent { button, position: to, modifiers, click_count: 1 };
                window.dispatch_event(gpui::PlatformInput::MouseUp(up), cx);
            })
            .unwrap();
        shot.cx.run_until_parked();
        let picture = shot.picture(&format!("selection-{}", if dark { "dark" } else { "light" }));
        let theme = ChromeTheme::of_terminal(&settings(dark));
        let whole = Bounds::new(point(px(0.), px(0.)), size(px(900.), px(420.)));
        assert!(count(&picture, whole, 900.0, theme.menu) > 2000, "no strip is drawn");
    }
}

/// Seven tabs, one of them in two panes, one that waits and one that is a file.
#[test]
fn every_tab_at_once() {
    for dark in [true, false] {
        let Some(mut shot) = Shot::new((1200.0, 760.0), dark) else { return };
        let folder = if cfg!(windows) { "/C:/work" } else { "/work" };
        let at = |name: &str| format!("\x1b]7;file://localhost{folder}/{name}\x07{PROMPT}");
        let log = |name: &str| {
            let line = |it: usize| {
                let tone = 31 + it % 6;
                format!(
                    "\x1b[{tone}m{name}\x1b[0m line {it}: \x1b[4mjust\x1b[0m some words of it\r\n"
                )
            };
            (0..60).map(line).collect::<String>() + PROMPT
        };
        let names = ["shop", "site", "api", "docs", "infra"];
        let ids = names.map(|name| shot.tab(&(at(name) + "\r\n" + &log(name))));
        for id in ids {
            // Each has had the window for itself.
            shot.update(|it, window, cx| it.go_to(id, window, cx));
            shot.draw();
        }
        shot.runs(ids[1], "claude");
        // What it asks, on a screen of its own.
        let across = "─".repeat(shot.update(|it, _, cx| {
            let pane = &it.panes[&it.tabs.get(ids[1]).unwrap().focused];
            pane.terminal().unwrap().read(cx).grid().cols.into()
        }));
        shot.feed(
            ids[1],
            &format!(
                "\x1b[2J\x1b[H{across}\r\n Bash command\r\n\r\n   make test && git push\r\n   \
                 Run the tests and push\r\n\r\n Do you want to proceed?\r\n ❯ 1. Yes\r\n   2. \
                 Yes, and don't ask again for this\r\n   3. No, tell Claude what to do\r\n\r\n \
                 Esc to cancel\x1b]9;Claude needs your permission to use Bash\x07"
            ),
        );
        shot.update(|it, window, cx| {
            it.open_file(Path::new("/work/shop/main.rs"), window, cx);
            it.go_to(ids[2], window, cx);
            let pane = it.tabs.get(ids[2]).unwrap().focused;
            it.split(pane, Some(overterm_layout::Direction::Right), window, cx);
        });
        shot.draw();
        shot.update(|it, window, cx| {
            it.go_to(ids[3], window, cx);
            it.toggle_peek(window, cx);
        });
        // Its question is read, and seen to fit.
        for _ in 0..5 {
            shot.cx.advance_clock(Duration::from_millis(100));
            shot.cx.run_until_parked();
            shot.draw();
        }
        let picture = shot.picture(if dark { "peek-dark" } else { "peek-light" });
        let whole = Bounds::new(gpui::point(px(0.), px(0.)), size(px(1200.), px(760.)));
        let theme = ChromeTheme::of_terminal(&settings(dark));
        assert!(count(&picture, whole, 1200.0, theme.accent) > 1500, "no card is chosen");
        assert!(count(&picture, whole, 1200.0, theme.term) > 100_000, "no terminal is shown");
    }
}

/// Of a tab in two, one of them an agent that asks something.
#[test]
fn the_card_under_a_tab() {
    for dark in [true, false] {
        let Some(mut shot) = Shot::new((900.0, 480.0), dark) else { return };
        let folder = if cfg!(windows) { "/C:/work" } else { "/work" };
        let at = |name: &str| format!("\x1b]7;file://localhost{folder}/{name}\x07{PROMPT}");
        let tab = shot.tab(&at("shop"));
        shot.tab(&at("site"));
        shot.runs(tab, "claude");
        shot.update(|it, window, cx| {
            let pane = it.tabs.get(tab).unwrap().focused;
            it.split(pane, Some(overterm_layout::Direction::Right), window, cx);
            it.change(tab, |tab| tab.muted = true, window, cx);
            it.tabs.get_mut(tab).unwrap().go_to(pane);
        });
        let asks = "Do you want to make this edit to prices.rs, and to the two that read it?";
        shot.feed(tab, &format!("\x1b]777;notify;Claude Code;{asks}\x07"));
        let shop = PathBuf::from(if cfg!(windows) { "C:/work/shop" } else { "/work/shop" });
        let strip = shot.update(|it, _, _| it.strip.clone());
        shot.cx.update(|cx| {
            strip.update(cx, |it, cx| {
                it.hovered(tab, true, cx);
                it.show_card(cx);
                it.hover.as_mut().unwrap().branches.insert(shop, "fix/prices".into());
            });
        });
        let picture = shot.picture(if dark { "hover-dark" } else { "hover-light" });
        let whole = Bounds::new(gpui::point(px(0.), px(0.)), size(px(900.), px(480.)));
        let theme = ChromeTheme::of_terminal(&settings(dark));
        assert!(
            count(&picture, whole, 900.0, theme.orange_text) > 200,
            "it doesn't say what it asks"
        );
    }
}

/// Over the right one of two panes, at its foot.
#[test]
fn a_tab_over_the_panes() {
    for dark in [true, false] {
        let Some(mut shot) = Shot::new((900.0, 520.0), dark) else { return };
        let dragged = shot.tab(&format!("\x1b]2;server\x07{PROMPT}"));
        let front = shot.tab(PROMPT);
        shot.update(|it, window, cx| {
            let pane = it.tabs.get(front).unwrap().focused;
            it.split(pane, Some(overterm_layout::Direction::Right), window, cx);
        });
        shot.picture("dropping-before");
        shot.update(|it, window, cx| {
            let at = gpui::point(px(640.0), px(440.0));
            assert!(it.drag_over(dragged, Some(front), at, window, cx));
        });
        let picture = shot.picture(if dark { "dropping-dark" } else { "dropping-light" });
        let whole = Bounds::new(gpui::point(px(0.), px(0.)), size(px(900.), px(520.)));
        let works = color(status::WORKING);
        assert!(count(&picture, whole, 900.0, works) > 1000, "no place is chosen");
    }
}

/// Elsewhere than on a Mac: at the strip's end, and its lists to the left.
#[test]
fn the_menus_at_the_strips_end() {
    for dark in [true, false] {
        let host = Scripted::colored(dark);
        host.menus.set(super::commands::menus);
        let Some(mut shot) = Shot::with(host, (900.0, 480.0), dark) else { return };
        shot.tab(PROMPT);
        shot.update(|it, window, cx| {
            it.menus_menu(gpui::point(px(880.0), px(34.0)), window, cx);
        });
        let press = |window: &mut Window, cx: &mut App| {
            for key in ["down", "down", "down", "enter", "up", "enter"] {
                window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
            }
        };
        shot.cx.update_window(shot.handle, |_, window, cx| press(window, cx)).unwrap();
        let picture = shot.picture(if dark { "menus-dark" } else { "menus-light" });
        let left = Bounds::new(gpui::point(px(0.), px(0.)), size(px(650.), px(480.)));
        let accent = ChromeTheme::of_terminal(&settings(dark)).accent;
        assert!(count(&picture, left, 900.0, accent) > 2000, "no list opened to the left");
    }
}

/// Under the pane's bar, and under the find bar while that is open.
#[test]
fn a_notice_in_the_corner() {
    for dark in [true, false] {
        let Some(mut shot) = Shot::new((900.0, 480.0), dark) else { return };
        let tab = shot.tab(&format!("{}{PROMPT}", "a line that was printed\r\n".repeat(30)));
        let say = |shot: &mut Shot, words: &'static str, open: Option<&'static str>| {
            shot.update(|it, window, cx| {
                let (title, open) = ("web — Claude".into(), open.map(Into::into));
                let corner = Corner { title, words: words.into(), open };
                it.show_corner(corner, |_, _, _| (), window, cx);
            });
        };
        let suffix = if dark { "dark" } else { "light" };
        say(&mut shot, "Do you want to proceed?", Some("Open"));
        let picture = shot.picture(&format!("corner-{suffix}"));
        let whole = Bounds::new(gpui::point(px(0.), px(0.)), size(px(900.), px(480.)));
        let ground = ChromeTheme::of_terminal(&settings(dark)).menu;
        assert!(count(&picture, whole, 900.0, ground) > 20_000, "there is no notice");
        shot.update(|it, window, cx| {
            let pane = it.tabs.get(tab).unwrap().focused;
            let pane = it.panes[&pane].terminal().unwrap().clone();
            pane.update(cx, |pane, cx| pane.find(window, cx));
        });
        let long = "Notices are switched off for this app. Your system decides that: allow them \
                    under Notifications in its settings, and you hear of a tab that waits while \
                    you are somewhere else. Until then only the strip says it.";
        say(&mut shot, long, None);
        shot.picture(&format!("corner-under-{suffix}"));
    }
}

/// Over the window, with a name to type.
#[test]
fn a_question_over_the_window() {
    for (suffix, dark, typed) in [("dark", true, ""), ("light", false, "57")] {
        let Some(mut shot) = Shot::new((900.0, 480.0), dark) else { return };
        shot.tab(PROMPT);
        shot.update(|it, window, cx| {
            let lines = "acme-server (pid 4242)\nworker (pid 4243)\n…and 55 more\n\n\
                         Left alone:\n  terraform (pid 4300): a terraform write";
            let asks = crate::Confirmation {
                title: "Stop 57 processes?".into(),
                scope: Some("Tab “web” · shop".into()),
                is_grave: true,
                lines: lines.lines().map(|it| it.to_owned().into()).collect(),
                typed: Some("57".into()),
                button: "Stop 57 Processes".into(),
                is_destructive: true,
                ..Default::default()
            };
            it.confirm(asks, |_, _, _| (), window, cx);
            let view = it.confirming.as_ref().unwrap().view.clone();
            view.update(cx, |it, cx| it.write(typed, cx));
        });
        shot.picture(&format!("confirmation-{suffix}"));
    }
}

/// With every line of it, and room for its answers.
#[test]
fn a_question_in_the_corner() {
    for dark in [true, false] {
        let Some(mut shot) = Shot::new((900.0, 480.0), dark) else { return };
        shot.tab(PROMPT);
        shot.update(|it, window, cx| {
            let words = "Until you say so, what was set before holds.\n\
                         kubernetes.contexts: \"acme-prod\": class \"production\" → unset\n\
                         terraform.productionPattern: now \"\" (was \"prod\")\n\
                         agents.denyForcePush: now false (was true)";
            let title = "Security settings were changed outside Overterm";
            let answers = vec!["Keep".into(), "Take Back".into()];
            let question = crate::Question { title: title.into(), words: words.into(), answers };
            it.ask_corner(question, |_, _, _, _| (), window, cx);
            let corner = Corner {
                title: "web — Claude".into(),
                words: "Do you want to proceed?".into(),
                open: Some("Open".into()),
            };
            it.show_corner(corner, |_, _, _| (), window, cx);
        });
        let suffix = if dark { "dark" } else { "light" };
        shot.picture(&format!("question-first-{suffix}"));
        let picture = shot.picture(&format!("question-{suffix}"));
        let whole = Bounds::new(gpui::point(px(0.), px(0.)), size(px(900.), px(480.)));
        let ground = ChromeTheme::of_terminal(&settings(dark)).menu;
        assert!(count(&picture, whole, 900.0, ground) > 40_000, "there is no question");
    }
}

/// Where a tab may go, and why it can't.
#[test]
fn a_tab_that_may_go_elsewhere() {
    for dark in [true, false] {
        let Some(mut shot) = Shot::new((900.0, 480.0), dark) else { return };
        shot.elsewhere(|other| {
            other.tab("\x1b]2;server\x07");
        });
        let file = PathBuf::from("/work/shop/notes.md");
        let there = file.clone();
        shot.elsewhere(|other| {
            other.update(|it, window, cx| drop(it.open_file(&there, window, cx)));
        });
        shot.tab(PROMPT);
        let item = shot.update(|it, window, cx| it.open_file(&file, window, cx));
        let menu = |shot: &mut Shot, keys: &[&'static str]| {
            shot.update(|it, window, cx| {
                let at = gpui::point(px(300.0), px(30.0));
                it.tab_menu(it.tabs.selected_id().unwrap(), at, window, cx);
            });
            let press = |window: &mut Window, cx: &mut App| {
                for key in keys {
                    window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                }
            };
            shot.cx.update_window(shot.handle, |_, window, cx| press(window, cx)).unwrap();
        };
        let suffix = if dark { "dark" } else { "light" };
        menu(&mut shot, &["up", "up", "up", "up", "enter"]);
        let picture = shot.picture(&format!("move-menu-{suffix}"));
        let whole = Bounds::new(gpui::point(px(0.), px(0.)), size(px(900.), px(480.)));
        let accent = ChromeTheme::of_terminal(&settings(dark)).accent;
        assert!(count(&picture, whole, 900.0, accent) > 2000, "no list beside the line");
        note(&item).stays.set(Some("is being saved"));
        menu(&mut shot, &["down"]);
        shot.picture(&format!("move-held-{suffix}"));
    }
}

/// The branch beside a name that leaves it room, some of it, or none.
#[test]
fn the_selected_tabs_branch() {
    let folder = if cfg!(windows) { "/C:/work/shop" } else { "/work/shop" };
    let top = PathBuf::from(folder.trim_start_matches(if cfg!(windows) { "/" } else { "" }));
    for dark in [true, false] {
        for (what, title, branch) in [
            ("short", "zsh", "main"),
            ("long", "server", "feature/checkout-with-saved-cards"),
            ("crowded", "a title as long as a tab is wide", "feature/cart"),
        ] {
            let Some(mut shot) = Shot::new((640.0, 160.0), dark) else { return };
            let ids = [title, "other"].map(|title| {
                let place = format!("\x1b]7;file://localhost{folder}\x07\x1b]2;{title}\x07");
                shot.tab(&format!("{place}{PROMPT}"))
            });
            shot.update(|it, window, cx| {
                for id in ids {
                    let branch = Some(branch.into());
                    let checkout = Checkout { top: top.clone(), branch, repository: None };
                    it.checkouts.insert(id, Some(checkout));
                }
                it.go_to(ids[0], window, cx);
            });
            let look = if dark { "dark" } else { "light" };
            let picture = shot.picture(&format!("branch-{what}-{look}"));
            let theme = shot.update(|it, _, _| it.theme);
            // Where a branch ends, before the ×: letters, or nothing.
            let tab = shot.place(ids[0]);
            let end = gpui::point(tab.right() - px(42.0), tab.top() + px(8.0));
            let end = Bounds::new(end, size(px(20.0), px(20.0)));
            let side = 20 * picture.width() as usize / 640;
            let empty = count(&picture, end, 640.0, theme.tab) == side * side;
            assert_eq!(empty, what == "crowded", "{what}");
        }
    }
}

#[test]
fn a_name_asked_under_a_pinned_tab() {
    for dark in [true, false] {
        let Some(mut shot) = Shot::new((700.0, 400.0), dark) else { return };
        let ids = ["shop", "site"].map(|it| {
            let id = shot.tab(PROMPT);
            shot.runs(id, if it == "shop" { "htop" } else { "vim" });
            id
        });
        shot.update(|it, window, cx| {
            it.tabs.set_pinned(ids[0], true);
            it.begin_rename(ids[0], window, cx);
        });
        let picture = shot.picture(if dark { "pinned-name-dark" } else { "pinned-name-light" });
        let theme = shot.update(|it, _, _| it.theme);
        let tab = shot.place(ids[0]);
        let under = Bounds::new(tab.bottom_left(), size(px(224.0), px(90.0)));
        assert!(count(&picture, under, 700.0, theme.menu) > 4000, "nothing is asked under it");
    }
}

/// The place at the right, beside a terminal with its columns and beside a narrow one.
#[test]
fn a_view_at_the_right() {
    for dark in [true, false] {
        for (width, how) in [(1_280.0, "beside"), (860.0, "narrow")] {
            let host = Scripted::colored(dark);
            host.boards.set(&RIGHT);
            host.sidebar.borrow_mut().is_open = false;
            let Some(mut shot) = Shot::with(host, (width, 560.0), dark) else { return };
            let lines =
                |it: u32| format!("line {it} {}\r\n", "of some words that go on ".repeat(4));
            shot.tab(&((0..24).map(lines).collect::<String>() + PROMPT));
            shot.draw();
            shot.update(|it, window, cx| it.show_aside("inbox", window, cx));
            shot.draw();
            let suffix = if dark { "dark" } else { "light" };
            let picture = shot.picture(&format!("aside-{how}-{suffix}"));
            let theme = ChromeTheme::of_terminal(&settings(dark));
            // Its card, from the strip down to the gap: narrower beside a narrow
            // terminal, which it never covers.
            let place =
                Bounds::new(gpui::point(px(width - 330.0), px(80.0)), size(px(300.0), px(440.0)));
            let all = (picture.width() as f32 / width).powi(2) * 300.0 * 440.0;
            let ground = count(&picture, place, width, theme.card) as f32;
            assert!(ground > all * 0.98, "{how}: {ground} of {all}");
        }
    }
}

/// Islands of tabs, what stands under one, and the list of them all beside.
fn islands(dark: bool) {
    let host = Scripted::colored(dark);
    host.boards.set(std::slice::from_ref(&TAB_LIST));
    host.sidebar.borrow_mut().is_open = true;
    let (width, height) = (1280.0, 700.0);
    let Some(mut shot) = Shot::with(host, (width, height), dark) else { return };
    let folder = if cfg!(windows) { "/C:/work" } else { "/work" };
    let at = |name: &str| format!("\x1b]7;file://localhost{folder}/{name}\x07{PROMPT}");
    let names = ["home", "shop", "shop", "shop", "site", "site", "site", "api"];
    let ids = names.map(|name| shot.tab(&at(name)));
    shot.runs(ids[1], "claude");
    shot.runs(ids[2], "npm run dev");
    shot.runs(ids[4], "codex");
    shot.runs(ids[5], "cargo test");
    shot.feed(ids[1], "\x1b]9;Claude needs your permission to use Bash\x07");
    shot.feed(ids[2], "\x1b]9;4;3;0\x07");
    shot.feed(ids[5], "\x1b]9;4;2;0\x07");
    let (shop, site) = shot.update(|it, window, cx| {
        let shop = it.tabs.add_to_new_group(&ids[1..4], Some("shop".into()), None).unwrap();
        let site = it.tabs.add_to_new_group(&ids[4..7], Some("site".into()), None).unwrap();
        it.show_panel(TAB_LIST.id, window, cx);
        it.fold(site, window, cx);
        it.go_to(ids[3], window, cx);
        (shop, site)
    });
    let picture = |shot: &mut Shot, name: &str| {
        shot.picture(&format!("{name}-{}", if dark { "dark" } else { "light" }))
    };
    let first = picture(&mut shot, "islands");
    let tone =
        |shot: &mut Shot, id| shot.update(|it, _, _| color(it.tabs.group(id).unwrap().color.rgb()));
    let chip = shot.update(|it, _, _| it.places.get(Part::Group(shop))).unwrap();
    let filled = tone(&mut shot, shop);
    assert!(count(&first, chip, width, filled) > 300, "the island one is in isn't marked");
    let folded = shot.update(|it, _, _| it.places.get(Part::Group(site))).unwrap();
    let failed = count(&first, folded, width, color(status::FAILED));
    assert!(failed > 10, "a folded island doesn't say how its tabs are");

    shot.update(|it, window, cx| {
        it.begin_rename(shop, window, cx);
        it.open_settings(shop, false, cx);
    });
    picture(&mut shot, "island-settings");
    shot.update(|it, window, cx| {
        it.end_under(window, cx);
        it.toggle_focus(shop, window, cx);
        it.begin_broadcast(shop, window, cx);
    });
    let bars = picture(&mut shot, "island-bars");
    let whole = Bounds::new(gpui::point(px(0.), px(0.)), size(px(width), px(height)));
    let signal = count(&bars, whole, width, color(status::SIGNAL));
    assert!(signal > 20, "nothing says that all are typed to");
    shot.update(|it, window, cx| {
        it.toggle_focus(shop, window, cx);
        it.toggle_switcher(window, cx);
    });
    picture(&mut shot, "switcher");
    shot.update(|it, window, cx| {
        it.toggle_switcher(window, cx);
        it.stash(site, window, cx);
        it.shelf_menu(gpui::point(px(width - 100.0), px(40.0)), window, cx);
    });
    picture(&mut shot, "stashed");
}

#[test]
fn islands_on_a_dark_theme() {
    islands(true);
}

#[test]
fn islands_on_a_light_theme() {
    islands(false);
}

/// A tab in three, one of them with something to say, and one of them alone.
fn splits(dark: bool) {
    let (width, height) = (1280.0, 720.0);
    let Some(mut shot) = Shot::new((width, height), dark) else { return };
    // Ghostty's keys, as the app has them, beside the lines of the menu.
    let config = Config { keybinds: TerminalSettings::keys(), ..Config::default() };
    let performs = |it: &Action| crate::performs(it) || overterm_terminal::performs(it);
    let keybinds = TerminalSettings::of(&config, "", performs).keybinds;
    let settings = TerminalSettings { keybinds, ..settings(dark) };
    shot.update(|it, window, cx| it.apply(&settings, window, cx));
    let folder = if cfg!(windows) { "/C:/work" } else { "/work" };
    let at = |name: &str| format!("\x1b]7;file://localhost{folder}/{name}\x07{PROMPT}");
    let site = shot.tab(&at("site"));
    let tab = shot.tab(&at("shop"));
    shot.runs(tab, "claude");
    shot.feed(tab, "\x1b]2;claude\x07");
    let first = shot.update(|it, _, _| it.tabs.get(tab).unwrap().focused);
    let does = |shot: &mut Shot, action: Action| {
        assert!(shot.update(|it, window, cx| it.perform(&action, window, cx)));
    };
    does(&mut shot, Action::NewSplit(NewSplit::Right));
    shot.feed(tab, &at("shop"));
    shot.runs(tab, "npm run dev");
    shot.feed(tab, "\x1b]2;npm run dev\x07");
    does(&mut shot, Action::NewSplit(NewSplit::Down));
    shot.feed(tab, &at("api"));
    // While you look at another tab: the one in front isn't marked.
    shot.update(|it, window, cx| it.go_to(site, window, cx));
    shot.update(|it, window, cx| {
        let pane = it.panes[&first].terminal().unwrap().clone();
        let says = b"\x1b]9;Claude needs your permission to use Bash\x07";
        pane.update(cx, |pane, cx| pane.feed(says, window, cx));
    });
    shot.update(|it, window, cx| {
        let last = it.tabs.get(tab).unwrap().focused;
        it.panes.get_mut(&last).unwrap().name = Some("server logs".into());
        // As it is the moment one comes to it, before its mark is put away.
        let activity = it.tabs.get(tab).unwrap().activity.clone();
        it.go_to(tab, window, cx);
        it.tabs.get_mut(tab).unwrap().activity = activity;
        cx.notify();
    });
    let picture = |shot: &mut Shot, name: &str| {
        shot.picture(&format!("{name}-{}", if dark { "dark" } else { "light" }))
    };
    let all = picture(&mut shot, "splits");
    let (theme, area) = shot.update(|it, _, _| (it.theme, it.area.get()));
    let ground = |picture: &RgbaImage| count(picture, area, width, theme.card);
    assert!(ground(&all) > 10_000, "the panes have no bars");
    let asks = theme.card.blend(color(status::WAITING).opacity(0.18));
    let asks = asks.blend(theme.term.opacity(crate::Wishes::default().dim));
    let left = Bounds::new(area.origin, size(area.size.width / 2.0, px(38.0)));
    assert!(count(&all, left, width, asks) > 1000, "the pane doesn't say that it asks");
    does(&mut shot, Action::ToggleSplitZoom);
    let alone = picture(&mut shot, "split-zoomed");
    assert!(ground(&alone) < ground(&all), "more than one pane is there");
    does(&mut shot, Action::ToggleSplitZoom);
    shot.update(|it, window, cx| {
        it.pane_menu(first, area.origin + gpui::point(px(60.0), px(90.0)), window, cx);
    });
    picture(&mut shot, "split-menu");
}

#[test]
fn splits_on_a_dark_theme() {
    splits(true);
}

#[test]
fn splits_on_a_light_theme() {
    splits(false);
}

/// With one island for a strip: where a new tab belongs.
#[test]
fn a_question_under_a_chip() {
    let Some(mut shot) = Shot::new((900.0, 420.0), true) else { return };
    let ids = [shot.tab(PROMPT), shot.tab(PROMPT)];
    shot.update(|it, window, cx| {
        it.tabs.add_to_new_group(&ids, Some("shop".into()), None);
        it.settle(window, cx);
    });
    shot.tab(PROMPT);
    assert!(shot.update(|it, _, _| it.under.is_some()));
    shot.picture("island-question-dark");
}

/// A window that was killed, opened again.
fn comes_back(dark: bool) {
    let (width, height) = (1100.0, 560.0);
    let Some(mut shot) = Shot::new((width, height), dark) else { return };
    let folder = if cfg!(windows) { "/C:/work" } else { "/work" };
    let at = |name: &str| format!("\x1b]7;file://localhost{folder}/{name}\x07{PROMPT}");
    let ids = ["shop", "shop", "site"].map(|name| shot.tab(&at(name)));
    shot.feed(ids[1], "make test\r\n\x1b[48;2;12;120;200m 118 \x1b[0m passed\r\n");
    shot.feed(ids[1], PROMPT);
    shot.update(|it, window, cx| {
        it.tabs.add_to_new_group(&ids[..2], Some("shop".into()), None).unwrap();
        it.go_to(ids[1], window, cx);
        assert!(it.perform(&Action::NewSplit(NewSplit::Right), window, cx));
    });
    shot.feed(ids[1], &at("shop"));
    shot.feed(ids[1], "tail -f log\r\nlistening on 3000\r\n");
    let (session, texts) = shot.update(|it, _, cx| {
        let name = |pane: PaneId| pane.number().to_string();
        let texts = it.shells().map(|(id, it)| (name(id), it.read(cx).printed(LINES)().unwrap()));
        let texts: HashMap<_, _> = texts.collect();
        (it.session(|pane| Some(name(pane)), |_| None, |_| None, cx), texts)
    });

    let Some(mut shot) = Shot::new((width, height), dark) else { return };
    shot.update(|it, window, cx| {
        let note = "restored from 14:32: Overterm didn't quit cleanly, anything printed after \
                    that is lost";
        let recalled = |_: PaneId, name: &str, _: &mut App| {
            let text = trimmed(texts.get(name)?, LINES);
            Some(Recalled { text, note: note.to_owned() })
        };
        it.restore(&session, recalled, window, cx);
    });
    let tab = shot.update(|it, _, _| it.tabs.selected_id()).unwrap();
    // The new shell, under what was there.
    shot.feed(tab, &at("shop"));
    let picture = shot.picture(if dark { "restored-dark" } else { "restored-light" });
    let area = shot.update(|it, _, _| it.area.get());
    // Its pane isn't the one with the keyboard.
    let under = Hsla::from(gpui::rgb(0x0c78c8));
    let theme = shot.update(|it, _, _| it.theme);
    let dimmed = under.blend(theme.term.opacity(crate::Wishes::default().dim));
    assert!(count(&picture, area, width, dimmed) > 100, "what was printed isn't there");
}

#[test]
fn what_comes_back_on_a_dark_theme() {
    comes_back(true);
}

#[test]
fn what_comes_back_on_a_light_theme() {
    comes_back(false);
}

/// The app waits for its agents: the chip while they work, and while one asks.
#[test]
fn a_quit_that_waits() {
    for dark in [true, false] {
        let Some(mut shot) = Shot::new((900.0, 420.0), dark) else { return };
        let works = shot.tab(PROMPT);
        let asks = shot.tab(PROMPT);
        shot.tab(PROMPT);
        shot.runs(works, "claude");
        shot.runs(asks, "codex");
        shot.feed(works, "\x1b]9;4;3;0\x07");
        shot.cx.update(crate::quit_when_done);
        shot.cx.run_until_parked();
        let shade = if dark { "dark" } else { "light" };
        shot.picture(&format!("quitting-{shade}"));
        let waits = |shot: &mut Shot| shot.cx.update(|cx| Workspace::waits_to_quit(cx).unwrap());
        assert_eq!(waits(&mut shot).0, "Quits when 1 agent finishes");
        shot.feed(works, "\x1b]9;4;0;0\x07");
        shot.feed(asks, super::attending::ASKS);
        for _ in 0..12 {
            shot.cx.advance_clock(Duration::from_millis(500));
            shot.cx.run_until_parked();
        }
        let (words, is_held) = waits(&mut shot);
        assert!(is_held, "{words}");
        shot.update(|it, window, cx| {
            it.quitting_menu(gpui::point(px(560.0), px(40.0)), window, cx);
        });
        let picture = shot.picture(&format!("quitting-held-{shade}"));
        let theme = shot.update(|it, _, _| it.theme);
        let bar = Bounds::new(gpui::point(px(0.), px(0.)), size(px(900.0), px(44.0)));
        assert!(count(&picture, bar, 900.0, theme.orange_text) > 20, "nothing says that it holds");
        shot.cx.update(crate::quitting::stay);
    }
}
