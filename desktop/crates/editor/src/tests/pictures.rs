//! Pictures of the editor, drawn by the system's own renderer without a
//! window: GPUI's headless one, of macOS (Metal) and Linux (Vulkan, or
//! whatever stands in for it). A test looks at what must be on them;
//! `OVERTERM_PICTURES=<folder>` keeps them for a person to look at.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyWindowHandle, AppContext as _, BackgroundExecutor, Entity, Focusable as _,
    HeadlessAppContext, Hsla, Rgba, point, px, rgb, size,
};
use image::RgbaImage;
use overterm_lsp::{Completion, Diagnostic, Severity, Status};
use overterm_platform::Platform;
use overterm_syntax::Language;
use overterm_text::{Rope, position};
use overterm_vim::Fold;
use serde_json::json;

use super::Shown;
use super::navigating::Checkout;
use super::serving::Bench;
use crate::problems::ProblemsOf;
use crate::{EditorPane, Look, Options, Shape, keys};

/// Its fields go in this order: the pane is let go before the app closes, and
/// what it was waiting for after that.
pub(crate) struct Stage {
    pub pane: Entity<EditorPane>,
    pub window: AnyWindowHandle,
    pub cx: HeadlessAppContext,
    _waiting: Waiting,
}

/// The tasks that are left, which would keep the folders they follow.
struct Waiting(BackgroundExecutor);

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some(test) = self.0.dispatcher().as_test() {
            test.drain_tasks();
        }
    }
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
        let waiting = Waiting(cx.background_executor.clone());
        let (window, pane) = (window.into(), made.unwrap());
        let mut stage = Self { pane, window, cx, _waiting: waiting };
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
    picture.pixels().map(is_color(color)).filter(|is_it| *is_it).count()
}

fn is_color(color: Hsla) -> impl Fn(&image::Rgba<u8>) -> bool {
    let color = Rgba::from(color);
    let wanted = [color.r, color.g, color.b].map(|part| (part * 255.0).round() as i32);
    move |point| {
        wanted.iter().zip(point.0).all(|(wanted, part)| (wanted - i32::from(part)).abs() <= 2)
    }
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

/// A terminal's dark colours, and a light one's: One Light's.
fn looks() -> [(Look, &'static str); 2] {
    let palette =
        [0x38_3a42, 0xe4_5649, 0x50_a14f, 0xc1_8401, 0x40_78f2, 0xa6_26a4, 0x01_84bc, 0xfa_fafa];
    let color = |hex| Hsla::from(rgb(hex));
    let light = Look::of_terminal(color(0xfa_fafa), color(0x38_3a42), palette.map(color));
    [(Look::default(), "dark"), (light, "light")]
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

/// The line over the text, whole and in a window with no room for it.
#[test]
fn where_the_caret_is() {
    let folder = tempfile::tempdir().unwrap();
    let source = folder.path().join("overterm").join("desktop").join("src");
    std::fs::create_dir_all(folder.path().join("overterm").join(".git")).unwrap();
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("greeting.rs"), SAMPLE).unwrap();
    let platform = Platform::isolated(super::APP).unwrap();
    let look = Look::default();
    for (width, name) in [(700., "breadcrumb"), (200., "breadcrumb-narrow")] {
        let (path, options) = (source.join("greeting.rs"), Options { breadcrumb: true, ..rust() });
        let Some(mut stage) = Stage::new((width, 300.), |window, cx| {
            EditorPane::open(path, &platform, options, Look::default(), window, cx)
        }) else {
            return;
        };
        let begun = std::time::Instant::now();
        while stage.update(|pane, _, _| pane.is_reading()) {
            assert!(begun.elapsed() < Duration::from_secs(20), "it is not read");
            stage.settle();
        }
        let words = SAMPLE.find("words").unwrap();
        stage.update(|pane, _, cx| pane.select(&[words..words], cx));
        let is_known = |pane: &EditorPane| pane.breadcrumb_words().0.ends_with("say");
        while !stage.update(|pane, _, _| is_known(pane)) {
            assert!(begun.elapsed() < Duration::from_secs(20), "it is not known");
            stage.cx.background_executor().advance_clock(Duration::from_millis(100));
            stage.settle();
        }
        let picture = stage.picture(name);
        let scale = picture.width() as f32 / width;
        let line = image::imageops::crop_imm(&picture, 0, 0, picture.width(), (26. * scale) as u32);
        let line = line.to_image();
        assert!(count(&line, look.text) > 20 && count(&line, look.dim) > 20);
    }
}

/// The menu, and one that has no room below the pointer nor beside it.
#[test]
fn what_a_right_click_offers() {
    let look = Look::default();
    for (at, name) in [((160., 60.), "menu"), ((690., 290.), "menu-in-the-corner")] {
        let Some(mut stage) = Stage::new((700., 300.), |window, cx| {
            EditorPane::with_text(SAMPLE, rust(), Look::default(), window, cx)
        }) else {
            return;
        };
        let words = SAMPLE.find("words").unwrap();
        stage.update(|pane, _, cx| pane.select(&[words..words + 5], cx));
        stage.settle();
        let before = stage.picture("menu-before");
        stage.update(|pane, window, cx| {
            pane.open_menu(gpui::point(px(at.0), px(at.1)), window, cx);
            pane.menu.as_mut().unwrap().list.go(1);
        });
        stage.settle();
        let picture = stage.picture(name);
        let raised = count(&picture, look.raised);
        assert!(raised > count(&before, look.raised) + 40_000, "{raised}");
    }
}

/// One block folded, with the pointer beside the lines and without it.
#[test]
fn what_is_folded() {
    for (look, name) in looks() {
        let Some(mut stage) = Stage::new((760., 400.), |window, cx| {
            EditorPane::with_text(SAMPLE, rust(), look.clone(), window, cx)
        }) else {
            return;
        };
        let line = SAMPLE.find("words.push").unwrap();
        stage.update(|pane, window, cx| {
            pane.select(&[line..line], cx);
            pane.fold(Fold::Close, window, cx).unwrap();
        });
        stage.settle();
        let folded = stage.picture(&format!("folded-{name}"));
        // What stands for them, and the arrow of the one that is folded.
        let dots = count(&folded, look.border);
        assert!(dots > 100, "{dots}");
        stage.update(|pane, _, cx| pane.pointer_is_at(Some(point(px(20.), px(100.))), cx));
        stage.settle();
        let beside = stage.picture(&format!("folded-beside-{name}"));
        // Three more can be.
        assert!(count(&beside, look.dim) > count(&folded, look.dim) + 30);
        // The menu's part for it, a list beside the menu.
        stage.update(|pane, window, cx| pane.open_menu(point(px(150.), px(40.)), window, cx));
        stage.settle();
        let menu = count(&stage.picture("folding-menu"), look.raised);
        for key in ["f", "right"] {
            let key = gpui::Keystroke::parse(key).unwrap();
            let pressed = |_, window: &mut gpui::Window, cx: &mut gpui::App| {
                window.dispatch_keystroke(key, cx);
            };
            stage.cx.update_window(stage.window, pressed).unwrap();
            stage.settle();
        }
        let both = count(&stage.picture(&format!("folding-menu-{name}")), look.raised);
        assert!(both > menu + 20_000, "{both} after {menu}");
    }
}

/// A conflict and a broken one; and where there is little room.
#[test]
fn what_a_merge_left() {
    let sides = "\
        <<<<<<< HEAD\n        let mut words = Vec::new();\n||||||| 1f2e3d4\n        \
        let mut words = String::new();\n=======\n        \
        let mut words = String::with_capacity(80);\n>>>>>>> feature/longer-greetings\n";
    let text = SAMPLE.replacen("        let mut words = String::new();\n", sides, 1);
    let text = format!("{}<<<<<<< HEAD\n}}\n", text.strip_suffix("}\n").unwrap());
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("greeting.rs");
    std::fs::write(&file, &text).unwrap();
    let platform = Platform::isolated(super::APP).unwrap();
    for (look, name) in looks() {
        for (width, wide) in [(760., "wide"), (330., "narrow")] {
            let Some(mut stage) = Stage::new((width, 460.), |window, cx| {
                let file = file.clone();
                EditorPane::open(file, &platform, rust(), look.clone(), window, cx)
            }) else {
                return;
            };
            while stage.update(|pane, _, _| !pane.merging.is_read()) {
                std::thread::sleep(std::time::Duration::from_millis(2));
                stage.settle();
            }
            stage.settle();
            let picture = stage.picture(&format!("merge-{wide}-{name}"));
            let over = |color: Hsla| look.background.blend(color);
            let shades =
                [look.added.opacity(0.14), look.caution.opacity(0.1), look.note.opacity(0.14)];
            for shade in shades {
                assert!(count(&picture, over(shade)) > 1_500, "{shade:?} is nowhere");
            }
            stage.update(|pane, _, cx| pane.select(&[text.len()..text.len()], cx));
            stage.settle();
            let picture = stage.picture(&format!("merge-broken-{wide}-{name}"));
            assert!(count(&picture, over(look.error.opacity(0.16))) > 1_500);
        }
    }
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
    // Its second row, looking in some lines only.
    stage.update(|pane, window, cx| {
        pane.close_find(window, cx);
        let first = SAMPLE.find("words").unwrap();
        pane.select(&[first..SAMPLE.rfind("words").unwrap()], cx);
        pane.replaced_with = "$1 of it".to_owned();
        pane.replace(&keys::Replace, window, cx);
        pane.toggle(|query| &mut query.regex, cx);
        pane.toggle_scope(cx);
        pane.look_for("(words?)", window, cx);
    });
    stage.settle();
    let both = stage.picture("replace");
    let raised = |picture| count(picture, look.raised);
    assert!(raised(&both) > raised(&picture) * 5 / 4, "there is no second row");
    let scope = over(look.text.opacity(0.07));
    assert!(count(&both, scope) > 2_000, "where it looks isn't to be seen");
    stage.update(|pane, window, cx| {
        pane.close_find(window, cx);
        let comment = SAMPLE.find("日本語").unwrap();
        pane.select(&[comment..comment], cx);
        pane.compose(None, "にほんご", Some(4..4), window, cx);
    });
    stage.settle();
    stage.picture("composing");
}

/// `SAMPLE` in a checkout whose last commit is another; None without git.
fn changed_sample(look: Look) -> Option<(Checkout, Stage)> {
    let checkout = Checkout::new()?;
    let file = checkout.file("greeting.rs");
    let others: Vec<_> = SAMPLE.lines().filter(|line| !line.contains("times")).collect();
    std::fs::write(&file, others.join("\n").replace("words", "word") + "\n").unwrap();
    checkout.git(&["add", "greeting.rs"]).unwrap();
    checkout.git(&["commit", "--quiet", "--message", "one"]).unwrap();
    std::fs::write(&file, SAMPLE.replace("#[derive(Debug, Clone)]\n", "")).unwrap();
    let (platform, options) = (checkout.platform.clone(), checkout.options());
    let mut stage = Stage::new((900., 480.), |window, cx| {
        EditorPane::open(file, &platform, options, look, window, cx)
    })?;
    let begun = std::time::Instant::now();
    while stage.update(|pane, _, _| pane.marks.changes.len() < 4) {
        assert!(begun.elapsed() < Duration::from_secs(20), "git never answered");
        stage.settle();
    }
    stage.settle();
    Some((checkout, stage))
}

#[test]
fn what_is_changed_since_the_last_commit() {
    let look = Look::default();
    let Some((_checkout, mut stage)) = changed_sample(look.clone()) else { return };
    let picture = stage.picture("marks");
    // In the strip alone: the letters have these colours too.
    let strip = |color| {
        let is_one = is_color(color);
        let column =
            |x: u32| (0..picture.height()).filter(|&y| is_one(picture.get_pixel(x, y))).count();
        (0..picture.width() / 6).map(column).max().unwrap()
    };
    let line = picture.height() as usize / 480 * 21;
    assert!(strip(look.added) >= line, "no line is marked as added");
    assert!(strip(look.changed) >= 2 * line, "no line is marked as changed");
    assert!(strip(look.removed) >= 4, "nothing says that a line is gone");
}

/// At the foot, and dim: it is there all the time.
#[test]
fn whose_line_it_is() {
    for (look, name) in looks() {
        let Some((_checkout, mut stage)) = changed_sample(look.clone()) else { return };
        let begun = std::time::Instant::now();
        while stage.update(|pane, _, cx| pane.who(0, cx).is_none()) {
            assert!(begun.elapsed() < Duration::from_secs(20), "git never answered");
            stage.cx.advance_clock(Duration::from_secs(1));
            stage.settle();
        }
        stage.settle();
        let picture = stage.picture(&format!("blame-{name}"));
        let (is_dim, foot) = (is_color(look.dim), picture.height() / 480 * 455);
        let named = picture.enumerate_pixels().filter(|(_, y, one)| *y > foot && is_dim(one));
        assert!(named.count() > 20, "nobody is named");
    }
}

/// All that its commit says, over the foot.
#[test]
fn the_whole_message_of_a_commit() {
    for (look, name) in looks() {
        let Some((checkout, mut stage)) = changed_sample(look.clone()) else { return };
        let message = "Greet by name\n\nThe page said “Hello” to everybody, and a person who \
                       came back couldn’t tell whether it knew them. It takes the name from the \
                       account now, and says none where there is none.\n\nReviewed by Bob.";
        checkout.git(&["commit", "--amend", "--quiet", "--message", message]).unwrap();
        let remote = "git@github.com:acme/shop.git";
        checkout.git(&["remote", "add", "origin", remote]).unwrap();
        checkout.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]).unwrap();
        stage.update(|pane, window, cx| pane.look_at_file(window, cx));
        let begun = std::time::Instant::now();
        let goes_on = |stage: &mut Stage, what: &str| {
            assert!(begun.elapsed() < Duration::from_secs(20), "git never answered: {what}");
            stage.cx.advance_clock(Duration::from_secs(1));
            stage.settle();
        };
        while stage.update(|pane, _, cx| !pane.has_commit(cx)) {
            goes_on(&mut stage, "whose it is");
        }
        let before = count(&stage.picture("without"), look.raised);
        stage.update(|pane, window, cx| pane.show_commit(window, cx));
        let is_told = |pane: &EditorPane| {
            pane.carded().is_some_and(|(told, page)| told.is_some() && page.is_some())
        };
        while !stage.update(|pane, _, _| is_told(pane)) {
            goes_on(&mut stage, "what it says");
        }
        stage.settle();
        let after = count(&stage.picture(&format!("commit-{name}")), look.raised);
        assert!(after > before + 100_000, "{after} after {before}");
    }
}

/// The old lines of a change under what they are now, and of lines that are
/// gone where they were.
#[test]
fn what_was_there_before() {
    for (look, name) in looks() {
        let Some((_checkout, mut stage)) = changed_sample(look.clone()) else { return };
        let tint = look.background.blend(look.removed.opacity(0.1));
        let before = count(&stage.picture("unopened"), tint);
        let changes = stage.update(|pane, _, _| pane.marks.changes.clone());
        let is_gone = |mark: &crate::marks::Mark| mark.place.is_empty();
        let changed = changes.iter().position(|one| !is_gone(one) && !one.before.is_empty());
        let gone = changes.iter().position(is_gone);
        for (index, what) in [(changed.unwrap(), "changed"), (gone.unwrap(), "gone")] {
            stage.update(|pane, _, cx| pane.open_change(index, cx));
            let begun = std::time::Instant::now();
            while stage
                .update(|pane, _, _| pane.marks.opened.as_ref().is_some_and(|one| one.said().1 < 2))
            {
                assert!(begun.elapsed() < Duration::from_secs(20), "git never answered");
                stage.settle();
            }
            stage.settle();
            let opened = count(&stage.picture(&format!("old-{what}-{name}")), tint);
            assert!(opened > before + 20_000, "{opened} after {before}");
        }
    }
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

fn problem(text: &str, words: &str, severity: Severity) -> Diagnostic {
    let start = text.find(words).unwrap();
    Diagnostic {
        range: start..start + words.len(),
        severity,
        message: format!("something is wrong\nwith `{words}`"),
        source: Some("rustc".into()),
        code: None,
    }
}

#[test]
fn what_is_wrong_is_marked() {
    let look = Look::default();
    let Some(mut stage) = Stage::new((900., 480.), |window, cx| {
        EditorPane::with_text(SAMPLE, rust(), Look::default(), window, cx)
    }) else {
        return;
    };
    let plain = stage.picture("no-problems");
    let mut problems = vec![
        problem(SAMPLE, "let mut words", Severity::Error),
        problem(SAMPLE, "for index", Severity::Warning),
        problem(SAMPLE, "impl<'a> Greeting<'a> {\n    // 日本語 and", Severity::Information),
        problem(SAMPLE, "times: usize", Severity::Hint),
        problem(SAMPLE, "😀", Severity::Error),
    ];
    // Between two letters, and at a line's end.
    let end = SAMPLE.find("\n}").unwrap();
    problems.push(Diagnostic { range: end..end, ..problems[0].clone() });
    stage.update(|pane, _, cx| {
        let at = problems[0].range.start + 2;
        pane.select(&[at..at], cx);
        pane.pretend(problems);
    });
    stage.settle();
    let picture = stage.picture("problems");
    for (color, name) in [(look.error, "error"), (look.caution, "warning"), (look.note, "note")] {
        assert!(count(&picture, color) > count(&plain, color) + 40, "no {name} is marked");
    }
    stage.update(|pane, window, cx| pane.list_problems(ProblemsOf::File, window, cx));
    stage.settle();
    let picture = stage.picture("problems-list");
    assert!(count(&picture, look.raised) > 20_000, "there is no list");
}

/// A line of several rows is underlined in each.
#[test]
fn what_is_wrong_in_a_wrapped_line() {
    let text = format!("start {}end", "wrapped words and more ".repeat(9));
    let options =
        Options { wraps: crate::Wraps::Always, line_numbers: false, ..Options::default() };
    let look = Look::default();
    let Some(mut stage) = Stage::new((420., 200.), |window, cx| {
        EditorPane::with_text(&*text, options, Look::default(), window, cx)
    }) else {
        return;
    };
    let wrong = problem(&text, &text[6..text.len() - 3], Severity::Error);
    stage.update(|pane, _, _| pane.pretend(vec![wrong]));
    stage.settle();
    let picture = stage.picture("problem-wrapped");
    let scale = picture.width() as f32 / 420.;
    let height = stage.update(|pane, _, cx| pane.view.read(cx).line_height()).unwrap();
    for row in 0..4 {
        let rows = (row as f32 * f32::from(height) * scale) as u32;
        let of_row = image::imageops::crop_imm(
            &picture,
            0,
            rows,
            picture.width(),
            (f32::from(height) * scale) as u32,
        );
        assert!(count(&of_row.to_image(), look.error) > 60, "row {row}");
    }
}

/// Said, with a button under it, and in a narrow pane in more rows than one.
#[test]
fn a_file_that_isnt_there() {
    let folder = tempfile::tempdir().unwrap();
    let platform = overterm_platform::Platform::isolated(super::APP).unwrap();
    for ((look, name), width) in looks().into_iter().zip([420., 200.]) {
        let options = Options { breadcrumb: true, ..Options::default() };
        for (file, has_button) in [("a new file.rs", true), ("no folder/a.rs", false)] {
            let path = file.split('/').fold(folder.path().to_owned(), |path, part| path.join(part));
            let Some(mut stage) = Stage::new((width, 200.), |window, cx| {
                EditorPane::open(path, &platform, options.clone(), look.clone(), window, cx)
            }) else {
                return;
            };
            stage.settle();
            let about = if has_button { "missing" } else { "missing-folder" };
            let picture = stage.picture(&format!("{about}-{name}"));
            // The breadcrumb over it has the file's name in the same colour.
            let (width, height) = picture.dimensions();
            let under = image::imageops::crop_imm(&picture, 0, height / 6, width, height * 5 / 6);
            let button = count(&under.to_image(), look.text);
            assert_eq!(button > 100, has_button, "{about} {name}: {button}");
        }
    }
}

fn completions() -> Vec<Completion> {
    let item = |label: &str, kind, detail: &str, documentation: Option<&str>| Completion {
        label: label.into(),
        text: label.into(),
        kind: Some(kind),
        detail: Some(detail.into()),
        documentation: documentation.map(str::to_owned),
        ..Completion::default()
    };
    let about = "```rust\nfn words(&self) -> Vec<&'a str>\n```\n---\nThe words of a greeting, one after \
                 another, without what is between them.\n\n# Panics\nIf there are **more** than \
                 `u32::MAX`, which no greeting has.\n\n- [one](https://a.b) and\n- `two`";
    let mut items = vec![
        item("words", 2, "fn(&self) -> Vec<&'a str>", Some(about)),
        item("wordOfTheDay", 5, "String", Some("Short.")),
        item("WORDS", 21, "usize", None),
        item(
            "WordStream",
            22,
            "WordStream<'a, impl Iterator<Item = &'a str> + Clone + Send>",
            None,
        ),
    ];
    for item in &mut items {
        item.sort_text = Some(String::new());
    }
    items.extend((0..30).map(|index| item(&format!("word{index}"), 6, "&str", None)));
    items
}

/// The list under its word, over it at the window's foot, and in a window that
/// has hardly room for it.
#[test]
fn completions_are_seen() {
    let look = Look::default();
    let Some(mut stage) = Stage::new((900., 480.), |window, cx| {
        EditorPane::with_text(SAMPLE, rust(), Look::default(), window, cx)
    }) else {
        return;
    };
    let list = |at: usize, stage: &mut Stage| {
        stage.update(|pane, window, cx| {
            pane.select(&[at..at], cx);
            pane.type_text(None, "wo", window, cx);
            pane.type_text(None, "r", window, cx);
            pane.offer(completions(), cx);
        });
        stage.settle();
    };
    let height = |picture: &image::RgbaImage| {
        let is_chosen = is_color(look.raised.blend(look.selection));
        let rows = picture.rows().enumerate();
        let rows = rows.filter(|(_, row)| row.clone().filter(|one| is_chosen(one)).count() > 200);
        let rows: Vec<_> = rows.map(|(row, _)| row).collect();
        rows.first().map(|row| *row as f32 / picture.height() as f32)
    };
    list(SAMPLE.find("times: usize").unwrap(), &mut stage);
    let under = stage.picture("completion");
    let at = height(&under).expect("a list");
    assert!((0.2..0.3).contains(&at), "{at}: not under the fifth line");
    // As the text is scrolled the list goes with it, and is gone with its line.
    stage.update(|pane, _, cx| pane.move_in_completions(true, cx));
    stage.settle();
    stage.picture("completion-second");
    stage.update(|pane, window, cx| pane.set_text(SAMPLE, window, cx));
    list(SAMPLE.rfind("}\n").unwrap(), &mut stage);
    let over = stage.picture("completion-over");
    let at = height(&over).expect("a list");
    assert!(at < 0.75, "{at}: not over the last line");
    // The stage's window can't be made smaller: another one.
    drop(stage);
    let mut stage = Stage::new((300., 130.), |window, cx| {
        EditorPane::with_text(SAMPLE, rust(), Look::default(), window, cx)
    })
    .unwrap();
    list(SAMPLE.find("name: &").unwrap(), &mut stage);
    let small = stage.picture("completion-small");
    assert!(height(&small).is_some(), "no list in a small window");
}

/// The heights where something in the look's raised colour is, as parts of the
/// picture's.
fn boxes(picture: &RgbaImage, look: &Look) -> Vec<(f32, f32)> {
    let is_raised = is_color(look.raised);
    let rows = picture.rows().enumerate();
    let rows = rows.filter(|(_, row)| row.clone().filter(|one| is_raised(one)).count() > 150);
    let mut boxes: Vec<(usize, usize)> = Vec::new();
    for (row, _) in rows {
        match boxes.last_mut() {
            Some((_, last)) if row - *last < 24 => *last = row,
            _ => boxes.push((row, row)),
        }
    }
    let part = |row: usize| row as f32 / picture.height() as f32;
    boxes.into_iter().map(|(from, to)| (part(from), part(to))).collect()
}

/// What a word is under it, what a call takes over it, and a list and a call
/// at once, each on a side of the line.
#[test]
fn what_is_known_is_seen() {
    let (look, all) = (Look::default(), completions());
    let bench = Bench::answering(|_| {
        json!({
            "textDocument/hover": {"contents": all[0].documentation.as_deref().unwrap()},
            "textDocument/signatureHelp": {
                "signatures": [{"label": "fn new()"}, {
                    "label": "fn new(name: &str, times: usize) -> String",
                    "documentation": "A greeting. It says how good it is to see `name`.",
                    "parameters": [
                        {"label": "name: &str"},
                        {"label": "times: usize", "documentation": "How often, **once** at least."},
                    ],
                }],
                "activeSignature": 1,
                "activeParameter": 1,
            },
        })
    });
    bench.serve("rust", &["answers=FILEanswers"]);
    let (path, platform) = (bench.write("a.rs", SAMPLE), bench.platform.clone());
    let Some(mut stage) = Stage::new((900., 480.), |window, cx| {
        EditorPane::open(path, &platform, bench.options(), look.clone(), window, cx)
    }) else {
        return;
    };
    let begun = std::time::Instant::now();
    let until = |stage: &mut Stage, is_so: fn(&EditorPane) -> bool| {
        while !stage.update(|pane, _, _| is_so(pane)) {
            assert!(begun.elapsed().as_secs() < 20);
            stage.cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        stage.settle();
    };
    until(&mut stage, |pane| pane.server_status() == Some(Status::Running));
    // The eleventh line, of the 22 there is room for.
    let at = SAMPLE.find("String::new").unwrap();
    stage.update(|pane, _, cx| {
        pane.pretend(vec![problem(SAMPLE, "String::new", Severity::Error)]);
        pane.select(&[at..at], cx);
    });
    stage.settle();
    stage.update(|pane, _, cx| pane.hover_at_caret(cx));
    until(&mut stage, |pane| pane.hovered().is_some_and(|text| text.contains("Panics")));
    let known = boxes(&stage.picture("hover"), &look);
    assert!(matches!(known[..], [(top, _)] if top > 0.45), "{known:?}: not under its line");

    let place = at + "String::new(".len();
    stage.update(|pane, _, cx| pane.select(&[place..place], cx));
    stage.settle();
    stage.update(|pane, _, cx| pane.signature_hears("(", cx));
    until(&mut stage, |pane| pane.signature().is_some());
    let call = boxes(&stage.picture("signature"), &look);
    assert!(matches!(call[..], [(_, end)] if end < 0.46), "{call:?}: not over its line");

    stage.update(|pane, window, cx| {
        pane.type_text(None, "wo", window, cx);
        pane.type_text(None, "r", window, cx);
        pane.offer(all, cx);
    });
    until(&mut stage, |pane| pane.signature().is_some());
    let both = boxes(&stage.picture("signature-and-completion"), &look);
    assert!(matches!(both[..], [(_, end), (top, _)] if end < 0.46 && top > 0.45), "{both:?}");

    stage.update(|pane, window, cx| {
        pane.select(&[at..at], cx);
        pane.rename_symbol(&crate::RenameSymbol, window, cx);
    });
    stage.settle();
    let field = boxes(&stage.picture("rename"), &look);
    assert!(matches!(field[..], [(top, end)] if top > 0.45 && end < 0.65), "{field:?}");
}

/// Keys as a person presses them; only plain letters.
fn press(keys: &str, stage: &mut Stage) {
    for key in keys.chars() {
        let key = key.to_string();
        stage.update(|pane, window, cx| pane.type_commands(&key, window, cx));
    }
    stage.settle();
}

fn vim() -> Options {
    Options { vim: Some(crate::VimMemory::default()), ..rust() }
}

/// Over whole letters: narrow, wide, of several characters, tabs, none.
#[test]
fn block_cursors() {
    const TEXT: &str = "narrow\n日本語\n👩‍👩‍👧 a\n\ttab\n\nend";
    let look = Look::default();
    let Some(mut stage) = Stage::new((420., 240.), |window, cx| {
        EditorPane::with_text(TEXT, vim(), Look::default(), window, cx)
    }) else {
        return;
    };
    let (mut widths, mut scale) = (Vec::new(), 1.);
    let height = stage.update(|pane, _, cx| pane.view.read(cx).line_height()).unwrap();
    for line in 0..6 {
        let at = position::line_start(&Rope::from_str(TEXT), line);
        stage.update(|pane, _, cx| pane.select(&[at..at], cx));
        stage.settle();
        let picture = stage.picture(&format!("vim-cursor-{line}"));
        // Along its top, where no letter is.
        scale = picture.width() as f32 / 420.;
        let top = ((line as f32 * f32::from(height) + 1.) * scale) as usize;
        let row = picture.rows().nth(top).unwrap();
        widths.push(row.map(is_color(look.caret)).filter(|is_it| *is_it).count());
    }
    let [narrow, wide, family, tab, empty, _] = widths[..] else { panic!() };
    let near = |a: usize, b: usize| a.abs_diff(b) <= 2;
    assert!(narrow > 10, "{widths:?}");
    assert!(near(empty, narrow) && near(tab, 4 * narrow), "{widths:?}");
    // As wide as the letter is here: a system without a font for it has a narrow box instead.
    let shown = |letter: &'static str, stage: &mut Stage| {
        let run = gpui::TextRun {
            len: letter.len(),
            font: look.font.clone(),
            color: look.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size = gpui::px(look.font_size);
        let shaped = stage.update(|_, window, _| {
            window.text_system().shape_line(letter.into(), size, &[run], None).width()
        });
        (f32::from(shaped) * scale).round() as usize
    };
    for (letter, width) in [("日", wide), ("👩‍👩‍👧", family)] {
        let shown = shown(letter, &mut stage);
        assert!(near(width, shown), "{letter} is {shown} wide: {widths:?}");
        assert!(cfg!(target_os = "linux") || shown > narrow * 3 / 2, "{letter} is {shown} wide");
    }
    // The letter is seen in it, and all of them at once are one each.
    let starts: Vec<_> = [0, 7, 17].map(|at| at..at).into();
    stage.update(|pane, _, cx| pane.select(&starts, cx));
    stage.settle();
    stage.picture("vim-cursors");
}

#[test]
fn vims_line_and_folds() {
    let options = Options { relative_line_numbers: true, ..vim() };
    let Some(mut stage) = Stage::new((900., 480.), |window, cx| {
        EditorPane::with_text(SAMPLE, options, Look::default(), window, cx)
    }) else {
        return;
    };
    press("9ggw", &mut stage);
    stage.picture("vim-normal");
    press("2d", &mut stage);
    stage.picture("vim-pending");
    press("fxgg/wor", &mut stage);
    stage.picture("vim-line");
    press("\n", &mut stage);
    let look = Look::default();
    let found = stage.picture("vim-found");
    assert!(count(&found, look.background.blend(look.found)) > 200, "no match is marked");
    press("vjj", &mut stage);
    stage.picture("vim-visual");
    press(
        ":long line that has no end to it and goes on further than there is room for in this window, so that what is typed last is what is seen of it all",
        &mut stage,
    );
    stage.picture("vim-long-line");
    press("\n", &mut stage);
    press("zc", &mut stage);
    stage.picture("vim-folded");
    press("gg:nope\n", &mut stage);
    stage.picture("vim-said");
    press("i", &mut stage);
    stage.picture("vim-insert");
}

const NOTE: &str = "\
# A note, and *its* title
Some **bold**, *slanted*, ~~gone~~ and ==marked== words, `code` and [[Plan|the plan]] #tag.

## Tasks
- [ ] an open one
- [x] one that is done
- a dot
1. a number

> [!note] A callout
> what it says, over so many words that the line goes on in the next row of the window

---

```sh
ls **.rs
```
the **line** one is on
";

/// A note in Live Preview, and a rule across it.
#[test]
fn a_note_as_what_it_says() {
    for (look, name) in looks() {
        let shown = look.clone();
        let Some(mut stage) = Stage::new((640., 460.), |window, cx| {
            let options = Options { language: Language::named("markdown"), ..Options::default() };
            let mut pane = EditorPane::with_text(NOTE, options, shown, window, cx);
            pane.set_live_preview(true, window, cx);
            pane
        }) else {
            return;
        };
        let end = NOTE.len() - 1;
        stage.update(|pane, _, cx| pane.select(&[end..end], cx));
        stage.settle();
        let picture = stage.picture(&format!("live-{name}"));
        let rule = look.background.blend(look.dim.opacity(0.5));
        assert!(count(&picture, rule) > 500, "no line across");
        assert!(count(&picture, look.note) > 20, "no link");
    }
}
