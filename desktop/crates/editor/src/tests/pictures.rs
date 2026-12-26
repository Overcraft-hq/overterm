//! Pictures of the editor, drawn by the system's own renderer without a
//! window: GPUI's headless one, of macOS (Metal) and Linux (Vulkan, or
//! whatever stands in for it). A test looks at what must be on them;
//! `OVERTERM_PICTURES=<folder>` keeps them for a person to look at.

use std::path::Path;
use std::sync::Arc;

use gpui::{
    AnyWindowHandle, AppContext as _, Entity, Focusable as _, HeadlessAppContext, Hsla, Rgba, px,
    size,
};
use image::RgbaImage;
use overterm_syntax::Language;

use super::Shown;
use crate::{EditorPane, Look, Options, Shape};

pub(crate) struct Stage {
    pub cx: HeadlessAppContext,
    pub window: AnyWindowHandle,
    pub pane: Entity<EditorPane>,
}

#[cfg(target_os = "macos")]
fn headless() -> Option<HeadlessAppContext> {
    use gpui_platform_apple::{AppleTextSystem, metal_renderer::MetalHeadlessRenderer};
    // A machine without a graphics card of any kind (some CI's) has none.
    MetalHeadlessRenderer::new().ok()?;
    let renderer = || Ok(Some(Box::new(MetalHeadlessRenderer::new()?) as Box<_>));
    Some(HeadlessAppContext::with_platform(
        Arc::new(AppleTextSystem::new()),
        Arc::new(()),
        renderer,
    ))
}

#[cfg(target_os = "linux")]
fn headless() -> Option<HeadlessAppContext> {
    use gpui_renderer_wgpu::{CosmicTextSystem, WgpuHeadlessRenderer};
    WgpuHeadlessRenderer::new().ok()?;
    let renderer = || Ok(Some(Box::new(WgpuHeadlessRenderer::new()?) as Box<_>));
    let text = Arc::new(CosmicTextSystem::new("DejaVu Sans Mono"));
    Some(HeadlessAppContext::with_platform(text, Arc::new(()), renderer))
}

impl Stage {
    pub fn new(
        (width, height): (f32, f32),
        make: impl FnOnce(&mut gpui::Window, &mut gpui::Context<EditorPane>) -> EditorPane,
    ) -> Option<Self> {
        let Some(mut cx) = headless() else {
            eprintln!("no pictures: nothing here can draw");
            return None;
        };
        // A file is read on a thread the test's clock doesn't know.
        cx.allow_parking();
        cx.update(|cx| {
            overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
            crate::init(cx);
        });
        let mut made = None;
        let window = cx
            .open_window(size(px(width), px(height)), |window, cx| {
                window.activate_window();
                let pane = cx.new(|cx| make(window, cx));
                window.focus(&pane.focus_handle(cx), cx);
                made = Some(pane.clone());
                cx.new(|_| Shown(pane))
            })
            .unwrap();
        let mut stage = Self { cx, window: window.into(), pane: made.unwrap() };
        stage.settle();
        Some(stage)
    }

    pub fn update<R>(
        &mut self,
        update: impl FnOnce(&mut EditorPane, &mut gpui::Window, &mut gpui::Context<EditorPane>) -> R,
    ) -> R {
        let pane = self.pane.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pane.update(cx, |pane, cx| update(pane, window, cx))
            })
            .unwrap()
    }

    /// Laid out and painted, but for the graphics card's part.
    pub fn frame_only(&mut self) {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .unwrap();
    }

    pub fn frame(&mut self) {
        self.frame_only();
        self.cx.run_until_parked();
    }

    /// Colours come after the frame that shows they are needed.
    pub fn settle(&mut self) {
        for _ in 0..20 {
            self.frame();
            if self.update(|pane, _, _| pane.is_coloured()) {
                break;
            }
        }
        self.frame();
        self.frame();
    }

    pub fn picture(&mut self, name: &str) -> RgbaImage {
        let picture = self.cx.capture_screenshot(self.window).unwrap();
        if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
            std::fs::create_dir_all(&folder).unwrap();
            let bytes = png(&picture);
            std::fs::write(Path::new(&folder).join(name).with_extension("png"), bytes).unwrap();
        }
        picture
    }
}

fn png(picture: &RgbaImage) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// How many points are of this colour, but for what drawing rounds.
fn count(picture: &RgbaImage, color: Hsla) -> usize {
    let color = Rgba::from(color);
    let wanted = [color.r, color.g, color.b].map(|part| (part * 255.0).round() as i32);
    let is_it = |point: &&image::Rgba<u8>| {
        wanted.iter().zip(point.0).all(|(wanted, part)| (wanted - i32::from(part)).abs() <= 2)
    };
    picture.pixels().filter(is_it).count()
}

const SAMPLE: &str = "\
/// What a greeting says, in Türkçe: İyi günler, ğüşiöç.
#[derive(Debug, Clone)]
pub struct Greeting<'a> {
    name: &'a str,
    times: usize,
}

impl<'a> Greeting<'a> {
    // 日本語 and 😀 👩‍👩‍👧 are letters too.
    pub fn say(&self) -> String {
        let mut words = String::new();
        for index in 0..self.times {
            words.push_str(&format!(\"{}: hello, {}!\\n\", index + 1, self.name));
        }
        if words.is_empty() { \"nothing\".to_owned() } else { words }
    }
}
";

fn rust() -> Options {
    Options { language: Language::named("rust"), ..Options::default() }
}

#[test]
fn a_text_in_its_colours() {
    let look = Look::default();
    let Some(mut stage) = Stage::new((900., 480.), |window, cx| {
        EditorPane::with_text(SAMPLE, rust(), Look::default(), window, cx)
    }) else {
        return;
    };
    let words = SAMPLE.find("words").unwrap();
    stage.update(|pane, _, cx| pane.select(&[words..words + 5, 200..200], cx));
    stage.settle();
    let picture = stage.picture("text");
    let color = |name| look.syntax.get(name).and_then(|style| style.color).unwrap();
    for name in ["keyword", "string", "function", "type"] {
        assert!(count(&picture, color(name)) > 20, "{name} is nowhere");
    }
    assert!(count(&picture, look.background) > 100_000);
}

#[test]
fn found_and_composed_and_asked() {
    let look = Look::default();
    let Some(mut stage) = Stage::new((900., 480.), |window, cx| {
        EditorPane::with_text(SAMPLE, rust(), Look::default(), window, cx)
    }) else {
        return;
    };
    stage.update(|pane, window, cx| {
        let word = SAMPLE.find("words").unwrap();
        pane.select(&[word..word + 5], cx);
        pane.find(window, cx);
    });
    stage.settle();
    let picture = stage.picture("find");
    let over = |color| look.background.blend(color);
    assert!(count(&picture, over(look.found)) > 200, "no match is marked");
    assert!(count(&picture, look.raised) > 2_000, "there is no bar");
    stage.update(|pane, window, cx| {
        pane.close_find(window, cx);
        let comment = SAMPLE.find("日本語").unwrap();
        pane.select(&[comment..comment], cx);
        pane.compose(None, "にほんご", Some(4..4), window, cx);
    });
    stage.settle();
    stage.picture("composing");
}

#[test]
fn asked_about_a_file() {
    let files = tempfile::tempdir().unwrap();
    let file = files.path().join("greeting.rs");
    std::fs::write(&file, SAMPLE).unwrap();
    let platform = overterm_platform::Platform::isolated(super::APP).unwrap();
    let path = file.clone();
    let Some(mut stage) = Stage::new((900., 300.), |window, cx| {
        EditorPane::open(path, &platform, Options::default(), Look::default(), window, cx)
    }) else {
        return;
    };
    stage.update(|pane, window, cx| pane.type_text(None, "// Mine.\n", window, cx));
    std::fs::write(&file, "// Theirs.\n").unwrap();
    stage.update(|pane, window, cx| pane.look_at_file(window, cx));
    stage.cx.run_until_parked();
    stage.settle();
    let picture = stage.picture("asked");
    let look = Look::default();
    assert!(count(&picture, look.background.blend(look.warning)) > 10_000, "nothing is asked");
}

#[test]
fn the_parts_of_others() {
    let options =
        Options { shape: Shape::Line, placeholder: "SELECT …".into(), ..Options::default() };
    let Some(mut stage) = Stage::new((500., 60.), |window, cx| {
        EditorPane::with_text("", options, Look::default(), window, cx)
    }) else {
        return;
    };
    stage.picture("line-empty");
    stage.update(|pane, window, cx| pane.type_text(None, "select 1", window, cx));
    stage.settle();
    stage.picture("line");
}
