//! What it looks like, drawn by the system's own renderer without a window on the
//! screen. `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::sync::Arc;

use gpui::{
    HeadlessAppContext, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px,
};
use overterm_window::Tone;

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

/// The column at the right of a window.
struct Column(Entity<List>, ChromeTheme);

impl Render for Column {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(self.1.card).child(self.0.clone())
    }
}

#[test]
fn what_changed_in_a_column() {
    let (ground, text) = (Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
    for (shade, theme) in
        [("dark", ChromeTheme::of(ground, text)), ("light", ChromeTheme::of(Tone::WHITE, ground))]
    {
        let Some(mut cx) = headless() else {
            eprintln!("no pictures: nothing here can draw");
            return;
        };
        cx.update(|cx| {
            overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
        });
        let long = "The total was taken before the discount, so a cart with a voucher showed the \
                    old price until it was opened again. It follows its lines now.";
        let edits = [
            ("src/cart/total.rs".to_owned(), vec![edit(long), edit("A first try")]),
            ("src/cart/a/folder/that/is/deep/enough/to/be/cut.rs".to_owned(), vec![edit("Tax")]),
        ];
        let told = Told::default();
        let read = since(&["src/cart/total.rs", &edits[1].0, "notes.txt"], "now");
        let interrupted = Some(Interrupted { to: one(1), before: one(2) });
        told.read.replace(Read {
            interrupted,
            note: Some("Not taken: git is busy in this checkout".into()),
            ..read
        });
        told.why.replace(Why { edits: edits.into(), unread: vec!["pi".into()] });
        let opened = cx.open_window(size(px(420.), px(680.)), |_, cx| {
            let source = Rc::new(Teller(Rc::new(told)));
            let list = cx.new(|cx| {
                let mut list = List::new(source, WeakEntity::new_invalid(), cx);
                list.theme = theme;
                list.is_shown = true;
                list.look_at(Some("/work/shop".into()), cx);
                list
            });
            cx.new(|_| Column(list, theme))
        });
        let window = opened.unwrap();
        cx.run_until_parked();
        let press = |it: &mut Column, _: &mut Window, cx: &mut Context<Column>| {
            it.0.update(cx, |it, cx| it.press("src/cart/total.rs", cx));
        };
        cx.update(|cx| window.update(cx, press)).unwrap();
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
            picture.save(Path::new(&folder).join(format!("checkpoints-{shade}.png"))).unwrap();
        }
        let ground = picture.get_pixel(2, 2);
        assert!((0..picture.height()).any(|y| picture.get_pixel(30, y) != ground));
    }
}
