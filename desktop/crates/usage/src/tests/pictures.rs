//! The page and the gauge drawn by the system's own renderer, without a window on the
//! screen. `OVERTERM_PICTURES=<folder>` keeps them for a person to look at.

use std::sync::Arc;

use gpui::{AppContext as _, HeadlessAppContext};
use overterm_window::ChromeTheme;

use super::*;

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

fn picture(dark: bool, name: &str) {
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
    let home = home();
    home.codex(83.0);
    let replies = |days: i64, output: u64| (-days * 24 * 60, "claude-opus-5", output);
    let lines = [replies(5, 90_000), replies(3, 40_000), replies(2, 160_000), replies(0, 70_000)];
    home.replies("a1b2c3d4", "/work/shop/api", &lines);
    home.replies("e5f60718", "/work/site", &[replies(1, 52_000), (0, "a-new-one", 9_000)]);
    let made = Rc::new(Made { options: Cell::new(all()), asked: Cell::new(0) });
    let folder = home.0.path().to_owned();
    let usage = cx.update(|cx| Usage::new(Asked(made), folder.clone(), |_| None, cx));
    let view = RefCell::default();
    let host = Rc::new(Scripted { usage: usage.clone(), home: folder, view });
    let made = host.clone();
    let opened = cx.open_window(size(px(1_300.), px(960.)), |window, cx| {
        window.activate_window();
        cx.new(|cx| Workspace::new(made, settings, true, window, cx))
    });
    let window = opened.unwrap();
    let opens = |root: gpui::AnyView, window: &mut Window, cx: &mut App| {
        let root = root.downcast::<Workspace>().unwrap();
        root.update(cx, |it, cx| {
            it.new_tab(window, cx);
            it.show_panel(USAGE.id, window, cx);
        });
    };
    cx.update_window(window.into(), opens).unwrap();
    usage_is(&mut cx, &usage, Period::Today);
    let view = host.view.borrow().clone().unwrap();
    cx.update(|cx| {
        view.update(cx, |it, cx| {
            it.set_period(Period::Week, cx);
            it.set_cut(Cut::Day, cx);
        });
    });
    usage_is(&mut cx, &usage, Period::Week);
    for _ in 0..3 {
        let draw = |_, window: &mut Window, cx: &mut App| {
            window.refresh();
            window.draw(cx).clear(cx);
        };
        cx.update_window(window.into(), draw).unwrap();
        cx.run_until_parked();
    }
    let picture = cx.capture_screenshot(window.into()).unwrap();
    if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
        std::fs::create_dir_all(&folder).unwrap();
        picture.save(Path::new(&folder).join(name)).unwrap();
    }
    let accent = gpui::Rgba::from(theme.accent);
    let wanted = [accent.r, accent.g, accent.b].map(|part| (part * 255.0).round() as i32);
    let is_it = |point: &image::Rgba<u8>| {
        wanted.iter().zip(point.0).all(|(wanted, part)| (wanted - i32::from(part)).abs() <= 3)
    };
    assert!(picture.pixels().filter(|it| is_it(it)).count() > 500, "no day has a bar");
}

fn usage_is(cx: &mut HeadlessAppContext, usage: &Entity<Usage>, period: Period) {
    let begun = std::time::Instant::now();
    loop {
        cx.run_until_parked();
        let is_read = cx.update(|cx| {
            let it = usage.read(cx);
            it.limits.is_some() && it.spent.as_ref().is_some_and(|it| it.period == period)
        });
        if is_read {
            return;
        }
        assert!(begun.elapsed().as_secs() < 20, "never read");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn it_looks_right_in_the_dark() {
    picture(true, "usage-dark.png");
}

#[test]
fn and_in_the_light() {
    picture(false, "usage-light.png");
}
