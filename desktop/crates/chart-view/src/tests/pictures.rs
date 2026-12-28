//! What it looks like, drawn by the system's own renderer without a window on the screen.
//! `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::path::Path;

use gpui::{HeadlessAppContext, Rgba, size};
use overterm_chart::Role;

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

struct Ground(Vec<(f32, Entity<ChartView>)>, ChromeTheme);

impl Render for Ground {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let each = self.0.iter().map(|(high, it)| div().h(px(*high)).child(it.clone()));
        let page = div().size_full().p(px(12.0)).flex().flex_col().gap(px(16.0));
        page.bg(self.1.card).children(each)
    }
}

#[test]
fn a_page_of_charts() {
    for is_dark in [true, false] {
        let Some(mut cx) = headless() else {
            eprintln!("no pictures: nothing here can draw");
            return;
        };
        cx.update(|cx| {
            overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
        });
        let theme = theme(is_dark);
        let opened = cx.open_window(size(px(560.), px(500.)), |_, cx| {
            let pointer = cx.new(|_| Pointer::default());
            let view = |chart: Chart, cx: &mut gpui::App| {
                cx.new(|cx| ChartView::new(Arc::new(chart), pointer.clone(), Zone::UTC, &theme, cx))
            };
            let mut stacked = Chart { is_stacked: true, ..chart() };
            stacked.bands.push(overterm_chart::Band {
                title: "MemoryPressure".into(),
                window: Time { start: START + 5 * MINUTE, end: START + 15 * MINUTE },
            });
            let apart = view(chart(), cx);
            let stacked = view(stacked, cx);
            let bare = view(Chart { series: vec![line("app", |at| at)], ..chart() }, cx);
            bare.read(cx).shown.borrow_mut().is_bare = true;
            // Somebody points at the second.
            let mouse = point(px(300.0), px(260.0));
            let at = At { moment: START + 40 * MINUTE, on: stacked.entity_id(), mouse };
            pointer.update(cx, |pointer, _| pointer.at = Some(at));
            cx.new(|_| Ground(vec![(160.0, apart), (160.0, stacked), (44.0, bare)], theme))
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
            let name = if is_dark { "chart-dark.png" } else { "chart-light.png" };
            picture.save(Path::new(&folder).join(name)).unwrap();
        }
        let count = |ink: Hsla| {
            let ink = Rgba::from(ink);
            let wanted = [ink.r, ink.g, ink.b].map(|part| (part * 255.0).round() as i32);
            let is_ink = |point: &&image::Rgba<u8>| {
                let mut parts = wanted.iter().zip(point.0);
                parts.all(|(wanted, part)| (wanted - i32::from(part)).abs() <= 4)
            };
            picture.pixels().filter(is_ink).count()
        };
        let limit = colors::beside(Role::Level(Level::Limit), is_dark);
        for (what, ink) in [
            ("a line", colors::line(0, is_dark)),
            ("the other", colors::line(1, is_dark)),
            ("its limit", limit),
            ("a marker", colors::marker(Tone::Change, is_dark)),
        ] {
            assert!(count(ink) > 40, "{what} isn't drawn: {}", count(ink));
        }
    }
}
