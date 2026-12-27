//! What it looks like, drawn by the system's own renderer without a window on
//! the screen. `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::path::Path;
use std::sync::Arc;

use gpui::{AppContext as _, HeadlessAppContext, Rgba, div, prelude::*, px, size};

use super::{Things, theme};
use crate::Sort;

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

/// On the ground of the window's card.
struct Ground(gpui::Entity<Things>, bool);

impl gpui::Render for Ground {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().size_full().bg(theme(self.1).card).child(self.0.clone())
    }
}

#[test]
fn rows_under_their_columns() {
    for dark in [true, false] {
        let Some(mut cx) = headless() else {
            eprintln!("no pictures: nothing here can draw");
            return;
        };
        cx.update(|cx| {
            overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
        });
        let opened = cx.open_window(size(px(560.), px(230.)), |_, cx| {
            let page = cx.new(|cx| {
                let mut page = Things::new(cx);
                page.theme = theme(dark);
                page.listing.sort = Some(Sort { column: "cpu", is_descending: true });
                page.listing.chosen.one("node");
                page
            });
            cx.new(|_| Ground(page, dark))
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
            let name = if dark { "list-dark.png" } else { "list-light.png" };
            picture.save(Path::new(&folder).join(name)).unwrap();
        }
        let ink = Rgba::from(theme(dark).text);
        let wanted = [ink.r, ink.g, ink.b].map(|part| (part * 255.0).round() as i32);
        let is_ink = |point: &image::Rgba<u8>| {
            wanted.iter().zip(point.0).all(|(wanted, part)| (wanted - i32::from(part)).abs() <= 3)
        };
        assert!(picture.pixels().filter(|it| is_ink(it)).count() > 100, "nothing is written");
    }
}
