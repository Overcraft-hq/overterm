//! What it looks like, drawn by the system's own renderer without a window on the
//! screen. `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::path::Path;
use std::sync::Arc;

use gpui::{HeadlessAppContext, px, size};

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

#[test]
fn the_sheet() {
    for is_dark in [true, false] {
        let Some(mut cx) = headless() else {
            eprintln!("no pictures: nothing here can draw");
            return;
        };
        cx.update(|cx| {
            overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
        });
        let (ground, text) = (Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
        let theme = if is_dark {
            ChromeTheme::of(ground, text)
        } else {
            ChromeTheme::of(Tone::WHITE, ground)
        };
        let opened = cx.open_window(size(px(640.), px(620.)), |_, cx| {
            let targets = vec![target(false), target(true)];
            let sheet = cx.new(|cx| AskAgent::new(brief(), targets, Agent::Claude, theme, cx));
            sheet.update(cx, |it, _| it.shows = true);
            cx.new(|_| Under(sheet))
        });
        let window = opened.unwrap();
        for _ in 0..3 {
            cx.update_window(window.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        let picture = cx.capture_screenshot(window.into()).unwrap();
        if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
            std::fs::create_dir_all(&folder).unwrap();
            let shade = if is_dark { "dark" } else { "light" };
            picture.save(Path::new(&folder).join(format!("ask-agent-{shade}.png"))).unwrap();
        }
        let (middle, corner) = (picture.width() / 2, 4);
        let row = picture.height() / 2;
        assert_ne!(picture.get_pixel(middle, row), picture.get_pixel(corner, corner));
    }
}
