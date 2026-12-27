//! The panel drawn by the system's own renderer, without a window on the
//! screen. `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext as _, Entity, HeadlessAppContext, Rgba, Window, px, size};
use overterm_platform::Platform;
use overterm_terminal::TerminalSettings;
use overterm_window::Workspace;

use super::panel::{APP, Scripted, put};
use crate::panel::FilesPanel;
use crate::verbs::What;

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

const THERE: [&str; 12] = [
    "shop/.git/HEAD",
    "shop/assets/logo.svg",
    "shop/docs/guide.md",
    "shop/src/cart/discount.rs",
    "shop/src/cart/mod.rs",
    "shop/src/main.rs",
    "shop/src/a-name-that-is-much-longer-than-the-column-is-wide.rs",
    "shop/tests/cart.rs",
    "shop/.env.example",
    "shop/Cargo.lock",
    "shop/Cargo.toml",
    "shop/README.md",
];

fn picture(dark: bool) {
    let Some(mut cx) = headless() else {
        eprintln!("no pictures: nothing here can draw");
        return;
    };
    cx.allow_parking();
    cx.update(|cx| {
        gpui_base::init(cx);
        overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
    });
    let folder = tempfile::tempdir().unwrap();
    THERE.iter().for_each(|it| put(folder.path(), it));
    #[cfg(unix)]
    std::os::unix::fs::symlink("nowhere/config", folder.path().join("shop/config")).unwrap();
    let top = folder.path().join("shop");

    let mut settings = TerminalSettings::default();
    if !dark {
        let colors = &mut settings.colors;
        std::mem::swap(&mut colors.background, &mut colors.foreground);
    }
    let platform = Platform::isolated(APP).unwrap();
    let mut files: Option<Entity<FilesPanel>> = None;
    let opened = cx.open_window(size(px(760.), px(460.)), |window, cx| {
        window.activate_window();
        cx.new(|cx| {
            let host = Rc::new(Scripted { platform, settings: settings.clone() });
            let workspace = Workspace::new(host, settings, true, window, cx);
            files = workspace.shown_panel().unwrap().view().downcast().ok();
            workspace
        })
    });
    let opened = opened.unwrap();
    let (workspace, files) = (opened.root(&mut cx).unwrap(), files.unwrap());
    let update = |cx: &mut HeadlessAppContext,
                  does: &mut dyn FnMut(&mut Window, &mut gpui::App)| {
        cx.update_window(opened.into(), |_, window, cx| does(window, cx)).unwrap();
        cx.run_until_parked();
    };
    let main = top.join("src/main.rs");
    update(&mut cx, &mut |window, cx| {
        workspace.update(cx, |it, cx| {
            let place = overterm_layout::Opening::Here;
            it.open_terminal(Some(top.clone()), place, None, window, cx);
            it.open_file(&main, window, cx);
        });
    });
    // The disk answers when it does.
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(5));
        cx.advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
    }
    update(&mut cx, &mut |window, cx| {
        files.update(cx, |it, cx| {
            it.begin_naming(What::New { folder: top.join("src"), is_folder: false }, window, cx);
            it.naming.as_ref().unwrap().field.update(cx, |it, cx| it.set_text("checkout.rs", cx));
            it.read(cx);
        });
    });
    for _ in 0..3 {
        update(&mut cx, &mut |window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }
    let picture = cx.capture_screenshot(opened.into()).unwrap();
    if let Some(kept) = std::env::var_os("OVERTERM_PICTURES") {
        std::fs::create_dir_all(&kept).unwrap();
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let name = if dark { "files-dark.png" } else { "files-light.png" };
        std::fs::write(Path::new(&kept).join(name), bytes.into_inner()).unwrap();
    }

    // The name being typed has the accent's edge around it; a link to nowhere
    // is said in orange.
    let theme = cx.update(|cx| files.read(cx).theme);
    let has = |color: gpui::Hsla| {
        let color = Rgba::from(color);
        let wanted = [color.r, color.g, color.b].map(|part| (part * 255.0).round() as i32);
        let is_it = |point: &image::Rgba<u8>| {
            let parts = wanted.iter().zip(point.0);
            parts.into_iter().all(|(wanted, part)| (wanted - i32::from(part)).abs() <= 3)
        };
        picture.pixels().filter(|it| is_it(it)).count()
    };
    assert!(has(theme.accent) > 100, "no place for the name");
    #[cfg(unix)]
    assert!(has(theme.orange_text) > 10, "nothing says that the link leads nowhere");
}

#[test]
fn the_tree_on_a_dark_theme() {
    picture(true);
}

#[test]
fn the_tree_on_a_light_theme() {
    picture(false);
}
