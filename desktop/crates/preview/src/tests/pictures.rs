//! Pictures of the previews, drawn by the system's own renderer without a
//! window, as the editor's are: a test looks at what must be on them;
//! `OVERTERM_PICTURES=<folder>` keeps them for a person to look at.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, AppContext as _, Entity, HeadlessAppContext, Hsla, Rgba, px, rgb, size,
};
use image::RgbaImage;

use super::office::{LETTER, a_page, no_page};
use super::{Shown, pane_with, readers};
use crate::model::Scene;
use crate::model::tests::{painted, tower};
use crate::{Look, PreviewPane, Readers};

struct Stage {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    pane: Entity<PreviewPane>,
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
    fn new(size: (f32, f32), path: &Path) -> Option<Self> {
        Self::with(readers(), size, path)
    }

    fn with(readers: Readers, (width, height): (f32, f32), path: &Path) -> Option<Self> {
        let Some(mut cx) = headless() else {
            eprintln!("no pictures: nothing here can draw");
            return None;
        };
        // A file is read on a thread the test's clock doesn't know.
        cx.allow_parking();
        cx.update(|cx| {
            gpui_base::init(cx);
            overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
        });
        let mut made = None;
        let window = cx
            .open_window(size(px(width), px(height)), |window, cx| {
                window.activate_window();
                let pane = cx.new(|cx| pane_with(readers, path, window, cx));
                made = Some(pane.clone());
                cx.new(|_| Shown(pane))
            })
            .unwrap();
        Some(Self { cx, window: window.into(), pane: made.unwrap() })
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut PreviewPane, &mut gpui::Context<PreviewPane>) -> R,
    ) -> R {
        let pane = self.pane.clone();
        self.cx
            .update_window(self.window, |_, _, cx| pane.update(cx, |pane, cx| update(pane, cx)))
            .unwrap()
    }

    /// Until what is shown is drawn as well as it will be.
    fn settle(&mut self) {
        let started = Instant::now();
        loop {
            self.cx
                .update_window(self.window, |_, window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                })
                .unwrap();
            self.cx.run_until_parked();
            let is_at_rest = self.update(|pane, cx| {
                let model =
                    pane.model().map(|view| view.read(cx).surface().read(cx).seen.is_at_rest);
                let picture =
                    pane.picture().map(|view| view.read(cx).surface().read(cx).seen.is_at_rest);
                let table = pane.table().map(|view| view.read(cx).is_at_rest());
                let pages = pane.pages().map(|view| view.read(cx).is_at_rest());
                model.or(picture).or(table).or(pages)
            });
            let is_failed =
                self.update(|pane, _| pane.failure().is_some() || pane.lock().is_some());
            if is_at_rest == Some(true) || is_failed {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(60), "never at rest");
            std::thread::sleep(Duration::from_millis(2));
            self.cx.advance_clock(Duration::from_millis(50));
        }
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .unwrap();
        self.cx.run_until_parked();
    }

    fn picture(&mut self, name: &str) -> RgbaImage {
        self.settle();
        let picture = self.cx.capture_screenshot(self.window).unwrap();
        if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
            std::fs::create_dir_all(&folder).unwrap();
            picture.save(Path::new(&folder).join(name).with_extension("png")).unwrap();
        }
        picture
    }
}

fn is_near(point: &image::Rgba<u8>, color: Hsla, by: i32) -> bool {
    let color = Rgba::from(color);
    let wanted = [color.r, color.g, color.b].map(|part| (part * 255.0).round() as i32);
    wanted.iter().zip(point.0).all(|(wanted, part)| (wanted - i32::from(part)).abs() <= by)
}

fn count(picture: &RgbaImage, is_it: impl Fn(&image::Rgba<u8>) -> bool) -> usize {
    picture.pixels().filter(|point| is_it(point)).count()
}

fn light() -> Look {
    let color = |hex| Hsla::from(rgb(hex));
    let palette =
        [0x38_3a42, 0xe4_5649, 0x50_a14f, 0xc1_8401, 0x40_78f2, 0xa6_26a4, 0x01_84bc, 0xfa_fafa];
    Look::of_terminal(color(0xfa_fafa), color(0x38_3a42), palette.map(color))
}

#[test]
fn a_model_with_its_tools_and_parts_in_dark_and_light() {
    let folder = tempfile::tempdir().unwrap();
    let Some(mut stage) = Stage::new((900., 600.), &folder.path().join("tower.obj")) else {
        return;
    };
    let scene = Arc::new(Scene::new(painted(tower(), [230, 60, 40])));
    stage.update(|pane, cx| pane.show_scene(scene, cx));
    let is_red = |point: &image::Rgba<u8>| {
        let [red, green, blue, _] = point.0;
        red > 90 && green < red / 2 && blue < red / 2
    };
    let dark = stage.picture("model-dark");
    let all = (dark.width() * dark.height()) as usize;
    assert!(count(&dark, is_red) > all / 12, "{} of {all}", count(&dark, is_red));
    let look = Look::default();
    assert!(count(&dark, |point| is_near(point, look.background, 2)) > all / 4);

    // One part gone: less of it is red, and the list says which.
    let view = stage.update(|pane, _| pane.model().unwrap().clone());
    stage.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.viewing().toggle_part(0);
            cx.notify();
        });
    });
    let less = stage.picture("model-hidden-part");
    assert!(count(&less, is_red) < count(&dark, is_red));

    stage.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.viewing().show_all();
            view.viewing().wireframe = true;
            cx.notify();
        });
    });
    let wires = stage.picture("model-wireframe");
    assert!(count(&wires, is_red) * 3 < count(&dark, is_red));

    stage.update(|pane, cx| {
        pane.set_look(light(), cx);
        view.update(cx, |view, _| view.viewing().wireframe = false);
    });
    let bright = stage.picture("model-light");
    assert!(count(&bright, |point| is_near(point, light().background, 2)) > all / 4);
    assert!(count(&bright, is_red) > all / 14);
}

#[test]
fn pictures_with_and_without_a_board_behind_them() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("ring.png");
    RgbaImage::from_fn(400, 300, |x, y| {
        let (x, y) = (f64::from(x) - 200.0, f64::from(y) - 150.0);
        let inside = (80.0..140.0).contains(&x.hypot(y));
        image::Rgba(if inside { [20, 160, 60, 255] } else { [0; 4] })
    })
    .save(&path)
    .unwrap();
    let Some(mut stage) = Stage::new((700., 500.), &path) else { return };
    let picture = stage.picture("picture-transparent");
    let ring = |point: &image::Rgba<u8>| point.0 == [20, 160, 60, 255];
    let factor = picture.width() as f64 / 700.0;
    // Its own size, on this screen's pixels.
    let wanted = std::f64::consts::PI * (140.0f64.powi(2) - 80.0f64.powi(2)) * factor * factor;
    let found = count(&picture, ring) as f64;
    assert!((found / wanted - 1.0).abs() < 0.03, "{found} for {wanted}");

    let path = folder.path().join("words.svg");
    std::fs::write(
        &path,
        "<svg xmlns='http://www.w3.org/2000/svg' width='300' height='200'>\
         <rect width='300' height='200' rx='20' fill='#2050c0'/>\
         <text x='30' y='120' font-size='60' font-family='sans-serif' fill='white'>Words</text></svg>",
    )
    .unwrap();
    let Some(mut stage) = Stage::new((700., 500.), &path) else { return };
    let picture = stage.picture("picture-svg");
    assert!(count(&picture, |point| point.0 == [0x20, 0x50, 0xC0, 255]) > 30_000);
}

#[test]
fn rows_and_columns_in_dark_and_light() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("orders.csv");
    let mut text = String::from("id,name,,note,amount\n");
    for row in 1..=400 {
        let note =
            ["", "\"two\nlines\"", "日本語 and more", "a note that is longer than its column"];
        let (name, note) = (["Ada", "Grace", "Çiğdem"][row % 3], note[row % 4]);
        text += &format!("{row},{name},x{row},{note},{}.50\n", row * 37 % 1000);
    }
    std::fs::write(&path, text).unwrap();
    let Some(mut stage) = Stage::new((700., 420.), &path) else { return };
    let dark = stage.picture("table-dark");
    let ground = Look::default().background;
    assert!(count(&dark, |point| !is_near(point, ground, 60)) > 4_000);

    stage.update(|pane, cx| {
        pane.table().unwrap().update(cx, |view, cx| {
            view.set_order(Some((4, true)), cx);
            view.go(2, false, cx);
            view.go(5, true, cx);
        });
        pane.set_look(light(), cx);
    });
    let bright = stage.picture("table-light-sorted");
    let chosen = light().background.blend(light().selection);
    // Four of the rows.
    let factor = (bright.width() / 700) as usize;
    assert!(count(&bright, |point| is_near(point, chosen, 3)) > 4 * 350 * 15 * factor * factor);
}

#[test]
fn a_document_with_its_marks_in_dark_and_light() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("paper.pdf");
    let mut lines: Vec<String> =
        (1..=30).map(|line| format!("Line {line} of a page with words in it")).collect();
    lines[2] = "What is looked for is marked".to_owned();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    std::fs::write(&path, overterm_pages::test_support::words((420, 700), &[&lines, &lines]))
        .unwrap();
    let Some(mut stage) = Stage::new((700., 520.), &path) else { return };
    let dark = stage.picture("document-dark");
    let factor = (dark.width() / 700) as usize;
    let is_paper = |point: &image::Rgba<u8>| point.0 == [255; 4];
    // The paper is white whatever the terminal's colours are, with its ink.
    assert!(count(&dark, is_paper) > 200_000 * factor * factor, "{}", count(&dark, is_paper));
    assert!(count(&dark, |point| point.0[..3].iter().all(|part| *part < 40)) > 1_000);

    let view = stage.update(|pane, _| pane.pages().unwrap().clone());
    stage.update(|pane, cx| {
        pane.set_look(light(), cx);
        view.update(cx, |view, cx| view.choose_all(cx));
    });
    let marked = stage.picture("document-light-chosen");
    let is_blue = |point: &image::Rgba<u8>| {
        let [red, green, blue, _] = point.0;
        blue > 230 && red < 190 && green > red && green < 230
    };
    assert!(count(&dark, is_blue) < 500 && count(&marked, is_blue) > 20_000);

    let window = stage.window;
    stage.update(|pane, cx| pane.set_look(Look::default(), cx));
    let find = |_, window: &mut gpui::Window, cx: &mut gpui::App| {
        view.update(cx, |view, cx| {
            view.choose_nothing();
            view.find_text("words", window, cx);
        });
    };
    stage.cx.update_window(window, find).unwrap();
    let found = stage.picture("document-found");
    let is_yellow = |point: &image::Rgba<u8>| {
        let [red, green, blue, _] = point.0;
        red > 240 && green > 150 && blue < 190
    };
    assert!(count(&found, is_yellow) > 2_000 && count(&dark, is_yellow) < 200);
}

#[test]
fn a_locked_document_has_a_field_for_its_password() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("locked.pdf");
    let locked = include_bytes!("../../../../../core/crates/pages/tests/locked.pdf");
    std::fs::write(&path, locked).unwrap();
    let Some(mut stage) = Stage::new((700., 360.), &path) else { return };
    let picture = stage.picture("document-locked");
    let ground = Look::default().background;
    assert!(count(&picture, |point| !is_near(point, ground, 8)) > 2_000);
}

#[test]
fn an_office_document_with_the_ways_out() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("letter.docx");
    std::fs::write(&path, LETTER).unwrap();
    // Not the system's page, which another version of it draws another way.
    let shown = Readers { office: a_page, ..readers() };
    let Some(mut stage) = Stage::with(shown, (720., 560.), &path) else { return };
    let picture = stage.picture("office-dark");
    let is_white = |point: &image::Rgba<u8>| point.0 == [255; 4];
    let (paper, bar) = (count(&picture, is_white), picture.height() * 14 / 15);
    assert!(paper > 100_000, "{paper}");
    let look = Look::default();
    let foot = picture.enumerate_pixels().filter(|(_, y, _)| *y > bar);
    assert!(foot.filter(|(.., point)| is_near(point, look.dim, 40)).count() > 200);
    stage.update(|pane, cx| pane.set_look(light(), cx));
    stage.picture("office-light");
    drop(stage);

    let none = Readers { office: no_page, ..readers() };
    let Some(mut stage) = Stage::with(none, (720., 300.), &path) else { return };
    let picture = stage.picture("office-none");
    assert!(count(&picture, |point| !is_near(point, look.background, 8)) > 1_500);
}

#[test]
fn a_file_that_cannot_be_shown_has_its_sentence() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("photo.heic");
    std::fs::write(&path, b"\0\0\0\x18ftypheic\0\0\0\0").unwrap();
    let Some(mut stage) = Stage::new((700., 300.), &path) else { return };
    let picture = stage.picture("failed");
    let ground = Look::default().background;
    assert!(count(&picture, |point| !is_near(point, ground, 8)) > 500);
}
