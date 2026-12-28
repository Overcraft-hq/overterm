//! What it looks like, drawn by the system's own renderer without a window on the
//! screen. `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::path::Path;
use std::sync::Arc;

use gpui::{HeadlessAppContext, WeakEntity, size};
use overterm_agents::queue::{Held, Queue};
use overterm_window::Tone;

use super::*;
use crate::prompts::Waiting;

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

/// As a window shows it, over its middle.
struct Over(Entity<Sheet>, ChromeTheme);

impl Render for Over {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let middle = div().size_full().flex().items_center().justify_center();
        middle.bg(self.1.card).child(self.0.clone())
    }
}

/// Three, one of them long and one with a time.
fn three() -> Queue {
    let mut queue = Queue::default();
    let long = "Take the total from the lines, and say in the README how a voucher is counted, \
                with an example of a cart that has two of them and one that has run out since";
    for text in ["Write the tests for the cart", long, "Look for new versions of what we use"] {
        assert!(queue.add(text));
    }
    let now = Now { clock: Timestamp::now(), at: std::time::Instant::now() };
    let id = queue.prompts()[2].id;
    let later = now.clock + jiff::SignedDuration::from_hours(3);
    queue.due(id, Some(later), true, now, &TimeZone::system());
    queue
}

#[test]
fn empty_and_with_three() {
    let (ground, text) = (Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
    let themes =
        [("dark", ChromeTheme::of(ground, text)), ("light", ChromeTheme::of(Tone::WHITE, ground))];
    for (shade, theme) in themes {
        for (what, queue) in [("empty", Queue::default()), ("three", three())] {
            let Some(mut cx) = headless() else {
                eprintln!("no pictures: nothing here can draw");
                return;
            };
            cx.update(|cx| {
                overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
            });
            let opened = cx.open_window(size(px(640.), px(520.)), |_, cx| {
                let prompts = Prompts::new(cx);
                let pane = prompts.entity_id();
                prompts.update(cx, |it, _| {
                    let held = (!queue.prompts().is_empty()).then_some(Held::Working);
                    let waiting = Waiting { queue, held, ..Waiting::of(WeakEntity::new_invalid()) };
                    it.panes.insert(pane, waiting);
                });
                let sheet = cx.new(|cx| Sheet::new(&prompts, pane, "shop".into(), theme, cx));
                // The one with a time has its field open.
                sheet.update(cx, |it, cx| {
                    let waiting = prompts.read(cx).queue(pane).unwrap();
                    it.timed = waiting.queue.prompts().get(2).map(|it| it.id);
                    it.is_daily = true;
                    it.time.update(cx, |it, cx| it.set_text("09:00", cx));
                });
                cx.new(|_| Over(sheet, theme))
            });
            let window = opened.unwrap();
            cx.run_until_parked();
            for _ in 0..2 {
                cx.update_window(window.into(), |_, window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                })
                .unwrap();
            }
            let picture = cx.capture_screenshot(window.into()).unwrap();
            if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
                std::fs::create_dir_all(&folder).unwrap();
                picture
                    .save(Path::new(&folder).join(format!("prompts-{what}-{shade}.png")))
                    .unwrap();
            }
            let (ground, middle) = (picture.get_pixel(2, 2), picture.width() / 2);
            assert!((0..picture.height()).any(|y| picture.get_pixel(middle, y) != ground));
        }
    }
}
