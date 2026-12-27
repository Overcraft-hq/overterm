//! What it looks like, drawn by the system's own renderer without a window on
//! the screen. `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Entity, HeadlessAppContext, Rgba, WeakEntity, prelude::*, px, size};
use overterm_activity::made::Computer;
use overterm_activity::meters::{Core, Counters};
use overterm_activity::page::Section;
use overterm_activity::sampler::Sampler;
use overterm_activity::sockets::Protocol;
use overterm_activity::watch::Wait;
use overterm_info::Readings;

use super::{Made, computer, counters, reads, theme};
use crate::page::{ActivityPage, Wishes};
use crate::switcher::Switcher;
use crate::typed::{Asked, Typed};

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

/// Draws the page after `does`, once it is settled.
fn draw(
    name: &str,
    dark: bool,
    does: impl Fn(&mut ActivityPage, &mut gpui::Window, &mut gpui::Context<ActivityPage>),
) {
    draw_of(name, dark, |_, page, window, cx| does(page, window, cx));
}

fn draw_of(
    name: &str,
    dark: bool,
    does: impl Fn(&Computer, &mut ActivityPage, &mut gpui::Window, &mut gpui::Context<ActivityPage>),
) {
    let Some(mut cx) = headless() else {
        eprintln!("no pictures: nothing here can draw");
        return;
    };
    cx.allow_parking();
    cx.update(|cx| {
        overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
    });
    let (computer, context) = computer();
    let readings = cx.update(|cx| Readings::made(cx, |wake| Sampler::made(&computer, wake)));
    let opened = cx.open_window(size(px(1_240.), px(860.)), |window, cx| {
        let hands = Made::over(&computer, &context);
        readings.read(cx).sampler().set_context(context);
        cx.new(|cx| {
            let wishes =
                |_: &gpui::App| Wishes { every: Duration::from_secs(1), ..Wishes::default() };
            let nowhere = WeakEntity::new_invalid();
            let reads = reads(readings.clone(), hands, cx);
            let mut page = ActivityPage::new(reads, nowhere, Rc::new(wishes), window, cx);
            page.apply(&theme(dark), cx);
            page.set_shown(true, cx);
            page
        })
    });
    let window = opened.unwrap();
    let page: Entity<ActivityPage> = window.root(&mut cx).unwrap();
    let begun = Instant::now();
    let mut is_done = false;
    let mut ticks = 0;
    loop {
        // Some work, so that there is a rate.
        if !(is_done && name == "ended") {
            computer.work(1_102, Duration::from_millis(4));
            computer.work(1_202, Duration::from_millis(1));
        }
        computer.advance(Duration::from_millis(5));
        ticks += 1;
        let core = |busy| Core { busy: busy * ticks, all: 100 * ticks };
        let cores = vec![core(31), core(84), core(12), core(3)];
        computer.set_counters(Counters { cores, ..counters() });
        std::thread::sleep(Duration::from_millis(5));
        cx.run_until_parked();
        let has_rates = cx.update(|cx| {
            let page = page.read(cx);
            page.page().is_some_and(|it| it.summary.has_rates) && page.made().is_some()
        });
        assert!(begun.elapsed() < Duration::from_secs(20), "no rate");
        if has_rates && !is_done {
            cx.update_window(window.into(), |_, window, cx| {
                page.update(cx, |it, cx| does(&computer, it, window, cx));
            })
            .unwrap();
            is_done = true;
        } else if has_rates && begun.elapsed() > Duration::from_millis(2_600) {
            break;
        }
    }
    keep(&mut cx, window.into(), name, dark);
}

/// Draws what is in the window and keeps it.
fn keep(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle, name: &str, dark: bool) {
    for _ in 0..3 {
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    let picture = cx.capture_screenshot(window).unwrap();
    if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
        std::fs::create_dir_all(&folder).unwrap();
        let name = format!("activity-{name}-{}.png", if dark { "dark" } else { "light" });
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
fn the_processes() {
    for dark in [true, false] {
        draw("processes", dark, |page, _, cx| {
            let id = page.census_id(1_102);
            page.reveal(id, cx);
        });
    }
}

/// What ended is under the list, and one of it beside it.
#[test]
fn what_ended() {
    for dark in [true, false] {
        draw_of("ended", dark, |computer, page, _, cx| {
            let id = page.census_id(1_102);
            [1_202, 1_201, 1_102].into_iter().for_each(|pid| computer.remove(pid));
            page.choose_ended(id, cx);
            let wait = Wait::Listens { port: 3_000, protocol: Protocol::Tcp, opens: true };
            page.wait_for(wait, None, cx);
        });
    }
}

/// An agent, whose charts are also of all that is under it.
#[test]
fn an_agent() {
    draw("agent", true, |page, _, cx| {
        let id = page.census_id(1_201);
        page.reveal(id, cx);
    });
}

#[test]
fn a_port() {
    draw("port", true, |page, _, cx| {
        page.go(Section::Listening, cx);
        let id = page.page().unwrap().ports[1].id.as_str().into();
        page.part_mut().listing.chosen.one(crate::making::At::Port(id));
        page.chose_another(cx);
    });
}

#[test]
fn the_ports() {
    draw("listening", true, |page, _, cx| page.go(Section::Listening, cx));
}

/// What was refused, on as many lines as it needs, over what else is said.
#[test]
fn what_is_said() {
    draw("said", true, |page, _, cx| {
        page.follows = true;
        let why = "Overterm doesn’t do that to “WindowServer” (pid 200): it is the system’s own, and \
                   ending it ends the person’s session with everything that is open in it, saved or \
                   not. Its own app or the system’s settings are where it is changed.";
        page.refuse(why, cx);
    });
}

#[test]
fn the_keys() {
    draw("keys", true, |page, _, cx| {
        page.shows_keys = true;
        cx.notify();
    });
}

#[test]
fn the_command() {
    draw("command", true, |page, window, cx| {
        page.does(crate::keys::Does::Command, window, cx);
    });
}

#[test]
fn the_switcher() {
    let Some(mut cx) = headless() else {
        eprintln!("no pictures: nothing here can draw");
        return;
    };
    cx.allow_parking();
    cx.update(|cx| {
        overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
    });
    let (computer, context) = computer();
    let readings = cx.update(|cx| Readings::made(cx, |wake| Sampler::made(&computer, wake)));
    let mut kept = None;
    let opened = cx.open_window(size(px(760.), px(480.)), |window, cx| {
        let hands = Made::over(&computer, &context);
        readings.read(cx).sampler().set_context(context);
        let reads = reads(readings.clone(), hands, cx);
        let page = cx.new(|cx| {
            let wishes = Rc::new(|_: &gpui::App| Wishes::default());
            let mut page = ActivityPage::new(reads, WeakEntity::new_invalid(), wishes, window, cx);
            page.apply(&theme(true), cx);
            page
        });
        let of = page.update(cx, |it, cx| it.for_switcher(false, cx));
        kept = Some(page);
        cx.new(|cx| Switcher::new(of, false, window, cx))
    });
    let window = opened.unwrap();
    let view = window.root(&mut cx).unwrap();
    let begun = Instant::now();
    while cx.update(|cx| view.read(cx).lines(cx).len()) < 6 {
        assert!(begun.elapsed() < Duration::from_secs(20), "no rate");
        computer.work(1_102, Duration::from_millis(3));
        computer.advance(Duration::from_millis(5));
        std::thread::sleep(Duration::from_millis(5));
        cx.run_until_parked();
    }
    keep(&mut cx, window.into(), "switcher", true);
    drop(kept);
}

/// What is typed over the window, and why it wasn't taken.
#[test]
fn what_is_typed() {
    let Some(mut cx) = headless() else {
        eprintln!("no pictures: nothing here can draw");
        return;
    };
    cx.update(|cx| {
        overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
    });
    let opened = cx.open_window(size(px(760.), px(480.)), |window, cx| {
        cx.new(|cx| {
            let takes = Rc::new(|_: String, _: &mut gpui::App| {
                gpui::Task::ready(Err("It needs a name.".to_owned()))
            });
            let asked = Asked {
                title: "Save This Filter",
                about: "“name:node” in Processes, kept by that name.".into(),
                hint: "Name",
                text: "name:node".into(),
                does: "Save",
            };
            Typed::new(asked, WeakEntity::new_invalid(), theme(true), takes, window, cx)
        })
    });
    let window = opened.unwrap();
    keep(&mut cx, window.into(), "typed", true);
    let view = window.root(&mut cx).unwrap();
    cx.update(|cx| view.update(cx, |it, cx| it.take(cx)));
    cx.run_until_parked();
    keep(&mut cx, window.into(), "typed-not", true);
}
