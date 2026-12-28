//! What it looks like, drawn by the system's own renderer without a window on
//! the screen. `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Entity, HeadlessAppContext, Rgba, WeakEntity, prelude::*, px, size};

use super::doing::Hand;
use super::{Home, theme, volume, wishes};
use crate::known::Tabs;
use crate::making::Row;
use crate::page::DiskPage;
use crate::rows::Section;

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

/// Draws the page after `does`, once everything in sight is read.
fn draw(
    name: &str,
    dark: bool,
    does: impl Fn(&mut DiskPage, &mut gpui::Window, &mut gpui::Context<DiskPage>),
) {
    let Some(mut cx) = headless() else {
        eprintln!("no pictures: nothing here can draw");
        return;
    };
    cx.allow_parking();
    cx.update(|cx| {
        overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
    });
    let home = Home::new();
    home.write(".npm/_cacache/content/one", &[3; 400_000]);
    home.write(".cargo/registry/cache/one", &[3; 700_000]);
    let mut web = home.tab("web", "code/shop", "main");
    web.is_running = true;
    let tabs = Tabs { all: vec![web], is_waiting: false };
    let front = home.path("code/shop");
    let opened = cx.open_window(size(px(1_240.), px(620.)), |window, cx| {
        let reads = home.reads(cx);
        if name == "low" {
            reads.guard.make_up(vec![volume(4)]);
        }
        cx.new(|cx| {
            let mut page = DiskPage::new(
                reads,
                Rc::new(Hand::default()),
                WeakEntity::new_invalid(),
                wishes(),
                window,
                cx,
            );
            page.made_up = Some((tabs, Some(front)));
            page.apply(&theme(dark), cx);
            page.set_shown(true, cx);
            does(&mut page, window, cx);
            page
        })
    });
    let window = opened.unwrap();
    let page: Entity<DiskPage> = window.root(&mut cx).unwrap();
    let begun = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(5));
        cx.run_until_parked();
        let is_read = cx.update(|cx| {
            let page = page.read(cx);
            let is_read = |row: &Row| match row {
                Row::Checkout(row) => row.figures.is_some() && !row.is_reading,
                Row::Tool(_) => !page.reads.meter.is_measuring(),
                Row::Folder(_) => true,
            };
            page.made().is_some_and(|it| it.rows.iter().all(is_read) && !it.rows.is_empty())
                && !page.reads.guard.volumes().is_empty()
        });
        if is_read {
            break;
        }
        // Where no tool's caches are known yet, the list stays empty.
        if begun.elapsed() > Duration::from_secs(20) {
            let is_tools = cx.update(|cx| page.read(cx).section == Section::Tools);
            assert!(is_tools && !cfg!(target_os = "macos"), "not read");
            break;
        }
    }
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
        let name = format!("disk-{name}-{}.png", if dark { "dark" } else { "light" });
        picture.save(Path::new(&folder).join(name)).unwrap();
    }
    let ink = Rgba::from(theme(dark).text);
    let wanted = [ink.r, ink.g, ink.b].map(|part| (part * 255.0).round() as i32);
    let is_ink = |point: &image::Rgba<u8>| {
        wanted.iter().zip(point.0).all(|(wanted, part)| (wanted - i32::from(part)).abs() <= 3)
    };
    assert!(picture.pixels().filter(|it| is_ink(it)).count() > 500, "nothing is written");
}

#[test]
fn checkouts() {
    for dark in [true, false] {
        draw("checkouts", dark, |_, _, _| {});
    }
}

#[test]
fn low() {
    draw("low", true, |_, _, _| {});
}

#[test]
fn tools() {
    draw("tools", true, |it, _, cx| it.go(Section::Tools, cx));
}

#[test]
fn folders() {
    draw("folders", true, |it, _, cx| {
        let shop = it.made_up.clone().unwrap().1.unwrap();
        it.open_checkout(shop, cx);
    });
}

#[test]
fn keys() {
    draw("keys", true, |it, _, _| it.shows_keys = true);
}
