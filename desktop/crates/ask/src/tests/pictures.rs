//! What it looks like, drawn by the system's own renderer without a window on the
//! screen. `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::path::Path;
use std::sync::Arc;

use gpui::{Entity, HeadlessAppContext, IntoElement, Render, Window, div, px, size};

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

/// Over a terminal.
struct Ground(Entity<Card>, bool);

impl Render for Ground {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .justify_center()
            .pt(px(24.0))
            .bg(theme(self.1).term)
            .child(div().w(px(460.0)).child(self.0.clone()))
    }
}

fn questions() -> Vec<(&'static str, Question)> {
    let lines: Vec<String> = (1..=30).map(|it| format!("  replicas: {it}")).collect();
    let mut asks = Question::new("Which database may I use for the tests?", "", "Staging");
    asks.kind = Kind::Question;
    asks.choices = vec!["Local".into(), "None of them".into()];
    asks.cancel = "Not Now".into();
    asks.words =
        Some("The tests need a database with some orders in it.\nStaging has them.".into());
    let mut apply = Question::new("Apply this to a cluster?", lines.join("\n"), "Apply");
    apply.scope = Some("live-eu / shop".into());
    apply.production = true;
    let mut typed = restart().typed("live-eu");
    typed.scope = Some("live-eu / shop".into());
    typed.production = true;
    vec![("restart", restart()), ("asks", asks), ("apply", apply), ("typed", typed)]
}

#[test]
fn a_question_over_a_pane() {
    for is_dark in [true, false] {
        for (name, question) in questions() {
            let Some(mut cx) = headless() else {
                eprintln!("no pictures: nothing here can draw");
                return;
            };
            cx.update(|cx| {
                overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
            });
            let opened = cx.open_window(size(px(520.), px(440.)), |_, cx| {
                let behind = usize::from(name == "apply") * 2;
                let look = move |_: &gpui::App| look(is_dark, behind);
                let card = cx.new(|cx| Card::new(request(question), look, cx));
                cx.new(|_| Ground(card, is_dark))
            });
            let window = opened.unwrap();
            for _ in 0..3 {
                cx.update_window(window.into(), |_, window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                })
                .unwrap();
                cx.advance_clock(MOMENT);
                cx.run_until_parked();
            }
            let picture = cx.capture_screenshot(window.into()).unwrap();
            if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
                std::fs::create_dir_all(&folder).unwrap();
                let shade = if is_dark { "dark" } else { "light" };
                picture.save(Path::new(&folder).join(format!("ask-{name}-{shade}.png"))).unwrap();
            }
            // The card stands out from the terminal it lies over.
            let (middle, corner) = (picture.width() / 2, 4);
            let row = picture.height() / 8;
            assert_ne!(picture.get_pixel(middle, row), picture.get_pixel(corner, corner), "{name}");
        }
    }
}
