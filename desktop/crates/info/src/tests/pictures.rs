//! What it looks like, drawn by the system's own renderer without a window on
//! the screen. `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext as _, Entity, HeadlessAppContext, IntoElement, Render, Rgba, Window, div,
    prelude::*, px, size,
};
use overterm_activity::context::TabId;
use overterm_activity::sampler::Sampler;

use super::{computer, seen, theme};
use crate::{Readings, TabInfo};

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

/// On the ground that the window's panel gives it.
struct Ground(Entity<TabInfo>, bool);

impl Render for Ground {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().size_full().bg(theme(self.1).menu).child(self.0.clone())
    }
}

#[test]
fn a_tab_in_two_panes() {
    for dark in [true, false] {
        let Some(mut cx) = headless() else {
            eprintln!("no pictures: nothing here can draw");
            return;
        };
        cx.allow_parking();
        cx.update(|cx| {
            overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
        });
        let (computer, context) = computer();
        let readings = cx.update(|cx| Readings::made(cx, |wake| Sampler::made(&computer, wake)));
        let opened = cx.open_window(size(px(480.), px(420.)), |_, cx| {
            readings.read(cx).sampler().set_context(context);
            let view = cx.new(|cx| TabInfo::new(TabId(7), &readings, move |_| seen(dark), cx));
            cx.new(|_| Ground(view, dark))
        });
        let window = opened.unwrap();
        // Some work, so that there is a rate.
        let begun = Instant::now();
        let view = window.root(&mut cx).unwrap();
        let has_rate = |cx: &mut HeadlessAppContext| {
            let view = cx.update(|cx| view.read(cx).0.clone());
            cx.update(|cx| view.read(cx).runs().is_some_and(|it| it.cpu.is_some_and(|it| it > 0.)))
        };
        while !has_rate(&mut cx) {
            assert!(begun.elapsed() < Duration::from_secs(20), "no rate");
            computer.work(1_102, Duration::from_millis(3));
            computer.advance(Duration::from_millis(5));
            std::thread::sleep(Duration::from_millis(5));
            cx.run_until_parked();
        }
        for _ in 0..3 {
            let handle = window.into();
            cx.update_window(handle, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        let picture = cx.capture_screenshot(window.into()).unwrap();
        if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
            std::fs::create_dir_all(&folder).unwrap();
            let name = if dark { "info-dark.png" } else { "info-light.png" };
            picture.save(Path::new(&folder).join(name)).unwrap();
        }
        let ink = Rgba::from(theme(dark).text);
        let wanted = [ink.r, ink.g, ink.b].map(|part| (part * 255.0).round() as i32);
        let is_ink = |point: &image::Rgba<u8>| {
            wanted.iter().zip(point.0).all(|(wanted, part)| (wanted - i32::from(part)).abs() <= 3)
        };
        assert!(picture.pixels().filter(|it| is_ink(it)).count() > 500, "nothing is written");
    }
}
