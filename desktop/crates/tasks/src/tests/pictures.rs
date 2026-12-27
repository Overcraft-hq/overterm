//! What it looks like, drawn by the system's own renderer without a window on the
//! screen. `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::path::Path;
use std::sync::Arc;

use gpui::{HeadlessAppContext, IntoElement, ParentElement as _, Render, Styled as _, Window, div};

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

/// Over a window.
struct Ground(Entity<NewTask>, bool);

impl Render for Ground {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let ground = div().size_full().flex().justify_center().items_center();
        ground.bg(theme(self.1).win).child(self.0.clone())
    }
}

fn typed(name: &str, sheet: &mut NewTask, cx: &mut Context<NewTask>) {
    let long = "npm ci && npm run build -- --workspace packages/server --workspace packages/web \
                && ./scripts/seed-the-database.sh --only orders";
    let write = |field: &Entity<Field>, text: &str, cx: &mut Context<NewTask>| {
        field.update(cx, |it, cx| it.set_text(text, cx));
    };
    match name {
        "filled" => {
            write(&sheet.branch, "feat/cart", cx);
            write(&sheet.text, "Give the cart a total that follows its lines", cx);
            write(&sheet.copy, ".env", cx);
            write(&sheet.command, long, cx);
            sheet.agent = Some(Agent::Codex);
            sheet.behind =
                Some(Behind { upstream: "origin/main".into(), remote: "origin".into(), count: 3 });
        }
        "wrong" => {
            write(&sheet.branch, "feat/the cart", cx);
            sheet.lists_branches = true;
            sheet.error = Some(
                "fatal: a branch is there\nThe branch feat/cart was made, and is still there."
                    .into(),
            );
        }
        _ => sheet.set_missing(Agent::Codex, cx),
    }
}

#[test]
fn a_new_task_over_a_window() {
    for is_dark in [true, false] {
        for name in ["empty", "filled", "wrong"] {
            let Some(mut cx) = headless() else {
                eprintln!("no pictures: nothing here can draw");
                return;
            };
            let shop = Shop::new();
            cx.update(|cx| {
                overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
            });
            let offer = shop.offer();
            let opened = cx.open_window(size(px(640.), px(860.)), |_, cx| {
                let sheet = cx.new(|cx| {
                    let mut sheet = NewTask::new(offer, theme(is_dark), cx);
                    // As if git had said it.
                    sheet.looking = Task::ready(());
                    sheet.resolves = Some(true);
                    let branches = ["main", "release/2"].map(str::to_owned).to_vec();
                    sheet.branches = Some(Branches { local: branches, remote: Vec::new() });
                    typed(name, &mut sheet, cx);
                    sheet
                });
                cx.new(|_| Ground(sheet, is_dark))
            });
            let window = opened.unwrap();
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
                let shade = if is_dark { "dark" } else { "light" };
                let file = format!("task-{name}-{shade}.png");
                picture.save(Path::new(&folder).join(file)).unwrap();
            }
            // The sheet stands out from the window.
            let sheet = (0..picture.height())
                .any(|y| picture.get_pixel(picture.width() / 2, y) != picture.get_pixel(2, 2));
            assert!(sheet, "{name}");
        }
    }
}
