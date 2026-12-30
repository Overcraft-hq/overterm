//! The list drawn by the system's own renderer, without a window on the screen.
//! `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, HeadlessAppContext, Window, px, size};
use overterm_agents::attention::{Mark, Source};
use overterm_layout::TabId;
use overterm_terminal::TerminalSettings;
use overterm_window::{ChromeTheme, Workspace};

use super::{Scripted, claude_asks};
use crate::list::INBOX;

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

fn picture(dark: bool) {
    let Some(mut cx) = headless() else {
        eprintln!("no pictures: nothing here can draw");
        return;
    };
    cx.update(|cx| overterm_fonts::register(|it| cx.text_system().add_fonts(it)).unwrap());
    let mut settings = TerminalSettings::default();
    if !dark {
        let colors = &mut settings.colors;
        std::mem::swap(&mut colors.background, &mut colors.foreground);
    }
    let theme = ChromeTheme::of_terminal(&settings);
    let host = Rc::new(Scripted {
        settings: settings.clone(),
        list: Default::default(),
        shown: Default::default(),
        asked: Default::default(),
        mended: Default::default(),
    });
    let made = host.clone();
    let opened = cx.open_window(size(px(1_240.), px(1_400.)), |window, cx| {
        window.activate_window();
        gpui::AppContext::new(cx, |cx| Workspace::new(made, settings, true, window, cx))
    });
    let window = opened.unwrap();
    type Tell<'a> = &'a mut dyn FnMut(&mut Workspace, &mut Window, &mut Context<Workspace>);
    let draw = |cx: &mut HeadlessAppContext| {
        for _ in 0..3 {
            cx.update_window(window.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
    };
    let tell = |cx: &mut HeadlessAppContext, tell: Tell| {
        cx.update_window(window.into(), |root, window, cx| {
            let root = root.downcast::<Workspace>().unwrap();
            root.update(cx, |it, cx| tell(it, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
    };
    let mut ids: Vec<TabId> = Vec::new();
    for title in ["shop", "api", "codex", "build", "site", "docs"] {
        tell(&mut cx, &mut |it, window, cx| ids.push(it.new_tab(window, cx)));
        draw(&mut cx);
        let last = *ids.last().unwrap();
        feed(&mut cx, window, last, &format!("\x1b]0;{title}\x07$ "));
    }
    let edit = [
        "src/cart/discount.rs",
        "",
        "  12 - fn total(items: &[Item]) -> u32 {",
        "  12 + fn total(items: &[Item], off: Percent) -> u32 {",
        "  13       items.iter().map(Item::price).sum()",
    ];
    let long: Vec<String> = (1..=17).map(|it| format!("rm -r build/{it} # a line of it")).collect();
    let long: Vec<&str> = long.iter().map(String::as_str).collect();
    let agents = [("claude", &edit[..]), ("claude", &long[..])];
    for (at, (command, about)) in agents.into_iter().enumerate() {
        feed(&mut cx, window, ids[at], &format!("\x1b]133;C;cmdline_url={command}\x07"));
        pass(&mut cx, 1_000);
        let asks = claude_asks(about, 1, columns(&mut cx, window, ids[at]));
        feed(&mut cx, window, ids[at], &(asks + "\x1b]9;Claude needs your permission\x07"));
        pass(&mut cx, 130_000);
    }
    feed(&mut cx, window, ids[2], "\x1b]133;C;cmdline_url=codex\x07");
    pass(&mut cx, 1_000);
    feed(&mut cx, window, ids[2], "Which of the two?\r\n> \x1b]9;Codex: Which of the two?\x07");
    feed(&mut cx, window, ids[3], "\x1b]9;4;2;0\x07");
    tell(&mut cx, &mut |it, window, cx| {
        let pane = it.tabs().get(ids[4]).unwrap().focused;
        let words = "Claude finished — left node :3001 running";
        it.tell(pane, Source::LeftBehind, Mark::Done, words, window, cx);
    });
    tell(&mut cx, &mut |it, window, cx| it.show_panel(INBOX.id, window, cx));
    pass(&mut cx, 500);
    draw(&mut cx);
    let picture = cx.capture_screenshot(window.into()).unwrap();
    if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
        std::fs::create_dir_all(&folder).unwrap();
        let name = if dark { "inbox-dark.png" } else { "inbox-light.png" };
        picture.save(Path::new(&folder).join(name)).unwrap();
    }
    let accent = gpui::Rgba::from(theme.accent);
    let wanted = [accent.r, accent.g, accent.b].map(|part| (part * 255.0).round() as i32);
    let is_it = |point: &image::Rgba<u8>| {
        wanted.iter().zip(point.0).all(|(wanted, part)| (wanted - i32::from(part)).abs() <= 3)
    };
    assert!(picture.pixels().filter(|it| is_it(it)).count() > 4_000, "no choice is offered");
}

type Opened = gpui::WindowHandle<Workspace>;

fn pass(cx: &mut HeadlessAppContext, milliseconds: u64) {
    cx.advance_clock(Duration::from_millis(milliseconds));
    cx.run_until_parked();
}

fn columns(cx: &mut HeadlessAppContext, window: Opened, tab: TabId) -> usize {
    cx.update(|cx| {
        let it = window.read(cx).unwrap();
        it.terminals().find(|it| it.0 == tab).unwrap().1.read(cx).grid().cols.into()
    })
}

fn feed(cx: &mut HeadlessAppContext, window: Opened, tab: TabId, bytes: &str) {
    let terminal = cx.update(|cx| {
        window.read(cx).unwrap().terminals().find(|it| it.0 == tab).unwrap().1.clone()
    });
    cx.update_window(window.into(), |_, window, cx| {
        terminal.update(cx, |it, cx| it.feed(bytes.as_bytes(), window, cx));
    })
    .unwrap();
    cx.run_until_parked();
}

#[test]
fn it_looks_right_in_the_dark() {
    picture(true);
}

#[test]
fn and_in_the_light() {
    picture(false);
}
