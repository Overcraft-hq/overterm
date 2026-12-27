//! What it looks like, drawn by the system's own renderer without a window on the screen.
//! `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use gpui::{AppContext as _, HeadlessAppContext};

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

fn theme(is_dark: bool) -> overterm_window::ChromeTheme {
    use overterm_window::Tone;
    let (dark, light) = (Tone(0.086, 0.090, 0.102), Tone(1.0, 1.0, 1.0));
    let ground = if is_dark { dark } else { light };
    overterm_window::ChromeTheme::of(ground, if is_dark { light } else { Tone(0.11, 0.11, 0.12) })
}

#[test]
fn the_page() {
    for (name, is_dark, context, over) in [
        ("page-dark", true, "fake-dev", ""),
        ("page-light", false, "fake-prod", ""),
        ("page-picker", true, "fake-dev", "n"),
        ("page-keys", true, "fake-dev", "?"),
    ] {
        let Some(mut cx) = headless() else {
            eprintln!("no pictures: nothing here can draw");
            return;
        };
        cx.background_executor().allow_parking();
        cx.update(|cx| {
            overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
        });
        let fake = server();
        let (clusters, _) = cx.update(|cx| made(&fake, options(), cx));
        let page = Rc::new(RefCell::new(None));
        let theirs = page.clone();
        let opened = cx.open_window(size(px(1_200.), px(760.)), move |window, cx| {
            let types: crate::Types = Rc::new(|_, _, _, _| {});
            let made = cx
                .new(|cx| Page::new(clusters, gpui::WeakEntity::new_invalid(), types, window, cx));
            made.update(cx, |it, cx| {
                it.apply(&theme(is_dark), cx);
                it.set_shown(true, cx);
            });
            theirs.replace(Some(made.clone()));
            made
        });
        let window = opened.unwrap();
        let page = page.borrow().clone().unwrap();
        let start = Instant::now();
        let mut is_picked = false;
        loop {
            cx.background_executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
            let rows = cx.update(|cx| page.read(cx).view.len());
            let has = cx.update(|cx| page.read(cx).clusters.read(cx).is_read);
            if has && !is_picked {
                is_picked = true;
                cx.update(|cx| page.update(cx, |it, cx| it.pick_context(context, cx)));
            } else if is_picked && rows > 0 {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "no rows came");
            std::thread::sleep(Duration::from_millis(2));
        }
        for at in 0..6 {
            cx.update_window(window.into(), |_, window, cx| {
                if at == 0 && !over.is_empty() {
                    page.update(cx, |it, cx| it.press(over, window, cx));
                }
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .unwrap();
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
            cx.background_executor().advance_clock(Duration::from_millis(100));
        }
        let picture = cx.capture_screenshot(window.into()).unwrap();
        if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
            std::fs::create_dir_all(&folder).unwrap();
            picture.save(Path::new(&folder).join(format!("{name}.png"))).unwrap();
        }
        let points: std::collections::HashSet<_> = picture.pixels().map(|it| it.0).collect();
        assert!(points.len() > 20, "{name} is empty");
    }
}
