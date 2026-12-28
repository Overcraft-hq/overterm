//! The page drawn by the system's own renderer, without a window on the screen.
//! `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use gpui::{AppContext as _, HeadlessAppContext};
use overterm_agents::attention::{Mark, Source as From};
use overterm_window::ChromeTheme;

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

type Tell<'a> = &'a mut dyn FnMut(&mut Workspace, &mut Window, &mut Context<Workspace>);

struct Drawn {
    cx: HeadlessAppContext,
    window: WindowHandle<Workspace>,
    host: Rc<Scripted>,
    home: Home,
    theme: ChromeTheme,
}

impl Drawn {
    fn new(dark: bool, width: f32) -> Option<Self> {
        let Some(mut cx) = headless() else {
            eprintln!("no pictures: nothing here can draw");
            return None;
        };
        cx.update(|cx| overterm_fonts::register(|it| cx.text_system().add_fonts(it)).unwrap());
        let mut settings = TerminalSettings::default();
        if !dark {
            let colors = &mut settings.colors;
            std::mem::swap(&mut colors.background, &mut colors.foreground);
        }
        let theme = ChromeTheme::of_terminal(&settings);
        let home = Home(tempfile::tempdir().unwrap());
        let (computer, context) = computer(&home);
        let readings = cx.update(|cx| Readings::made(cx, |wake| Sampler::made(&computer, wake)));
        cx.update(|cx| readings.read(cx).sampler().set_context(context));
        let host = Rc::new(Scripted {
            settings: settings.clone(),
            names: Rc::default(),
            readings,
            logs: Logs::new(home.0.path().to_owned(), |_| None),
            page: RefCell::default(),
            reader: Reader::new(home.0.path().to_owned(), |_| None),
            earlier: RefCell::default(),
        });
        let made = host.clone();
        let opened = cx.open_window(size(px(width), px(900.)), |window, cx| {
            window.activate_window();
            cx.new(|cx| Workspace::new(made, settings, true, window, cx))
        });
        Some(Self { window: opened.unwrap(), cx, host, home, theme })
    }

    fn until(&mut self, mut is_so: impl FnMut(&App) -> bool) {
        let begun = std::time::Instant::now();
        while !self.cx.update(|cx| is_so(cx)) {
            assert!(begun.elapsed().as_secs() < 20, "in vain");
            std::thread::sleep(Duration::from_millis(5));
            self.cx.run_until_parked();
        }
    }

    fn draw(&mut self) {
        for _ in 0..3 {
            let draw = |_, window: &mut Window, cx: &mut App| {
                window.refresh();
                window.draw(cx).clear(cx);
            };
            self.cx.update_window(self.window.into(), draw).unwrap();
            self.cx.run_until_parked();
        }
    }

    fn tell(&mut self, tell: Tell) {
        let tell = |root: gpui::AnyView, window: &mut Window, cx: &mut App| {
            let root = root.downcast::<Workspace>().unwrap();
            root.update(cx, |it, cx| tell(it, window, cx));
        };
        self.cx.update_window(self.window.into(), tell).unwrap();
        self.cx.run_until_parked();
    }

    fn feed(&mut self, tab: TabId, bytes: &str) {
        self.tell(&mut |it, window, cx| {
            let terminal = it.terminals().find(|it| it.0 == tab).unwrap().1.clone();
            terminal.update(cx, |it, cx| it.feed(bytes.as_bytes(), window, cx));
        });
    }

    fn pass(&mut self, milliseconds: u64) {
        self.cx.advance_clock(Duration::from_millis(milliseconds));
        self.cx.run_until_parked();
    }
}

fn save(picture: &image::RgbaImage, name: &str) {
    if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
        std::fs::create_dir_all(&folder).unwrap();
        picture.save(Path::new(&folder).join(name)).unwrap();
    }
}

/// The earlier conversations beside a tab, and one of them read back.
fn sessions_picture(dark: bool) {
    let Some(mut drawn) = Drawn::new(dark, 1_500.0) else { return };
    drawn.home.earlier();
    let mut ids: Vec<TabId> = Vec::new();
    drawn.tell(&mut |it, window, cx| ids.push(it.new_tab(window, cx)));
    drawn.draw();
    drawn.feed(ids[0], "\x1b]0;cart\x07\x1b]7;file:///work/shop\x07$ ");
    drawn.host.names.runs.borrow_mut().insert(super::earlier::TAX.into(), ids[0]);
    let list = drawn.host.earlier.borrow().as_ref().unwrap().clone();
    if !drawn.cx.update(|cx| list.0.read(cx).is_shown) {
        drawn.tell(&mut |it, window, cx| it.show_panel(sessions::SESSIONS.id, window, cx));
    }
    drawn.until(|cx| list.0.read(cx).read.is_some());
    let shows = |_, window: &mut Window, cx: &mut App| {
        list.0.update(cx, |it, cx| it.shows(0, window, cx));
    };
    drawn.cx.update_window(drawn.window.into(), shows).unwrap();
    drawn.until(|cx| !list.1.read(cx).turns.is_empty());
    drawn.draw();
    let picture = drawn.cx.capture_screenshot(drawn.window.into()).unwrap();
    save(&picture, if dark { "sessions-dark.png" } else { "sessions-light.png" });
}

fn picture(dark: bool) {
    let Some(mut drawn) = Drawn::new(dark, 1_240.0) else { return };
    let (host, theme) = (drawn.host.clone(), drawn.theme);
    let mut ids: Vec<TabId> = Vec::new();
    for title in ["cart", "api", "page", "prices", "shell"] {
        drawn.tell(&mut |it, window, cx| ids.push(it.new_tab(window, cx)));
        drawn.draw();
        drawn.feed(*ids.last().unwrap(), &format!("\x1b]0;{title}\x07$ "));
    }
    host.names.left.borrow_mut().insert(ids[4], 2);
    drawn.feed(ids[0], "\x1b]7;file:///work/shop-cart\x07\x1b]133;C;cmdline_url=claude\x07");
    drawn.feed(ids[1], "\x1b]133;C;cmdline_url=claude\x07");
    drawn.pass(1_000);
    let mut columns = 0;
    drawn.tell(&mut |it, _, cx| {
        let terminal = it.terminals().find(|it| it.0 == ids[1]).unwrap().1.clone();
        columns = terminal.read(cx).grid().cols.into();
    });
    let about: Vec<String> = (1..=7).map(|it| format!("rm -r build/{it}")).collect();
    let about: Vec<&str> = about.iter().map(String::as_str).collect();
    let asks = claude_asks(&about, columns) + "\x1b]9;Claude needs your permission\x07";
    drawn.feed(ids[1], &asks);
    drawn.feed(ids[2], "Reading src/prices.md\r\nWriting the table of the plans\r\n> ");
    drawn.tell(&mut |it, window, cx| {
        let pane = it.tabs().get(ids[3]).unwrap().focused;
        it.tell(pane, From::Hook, Mark::Failed, "The build failed", window, cx);
    });
    drawn.pass(125_000);
    drawn.tell(&mut |it, window, cx| it.show_panel(AGENTS.id, window, cx));
    let page = host.page.borrow().clone().unwrap();
    let begun = std::time::Instant::now();
    loop {
        drawn.pass(2_000);
        let is_read = drawn.cx.update(|cx| {
            let cards = page.read(cx).cards.read(cx);
            let cards = cards.cards.as_deref().unwrap_or_default();
            cards.iter().filter(|it| it.card.doing.is_some()).count() == 2
                && cards.iter().any(|it| it.card.task.is_some())
        });
        if is_read {
            break;
        }
        assert!(begun.elapsed().as_secs() < 20, "in vain");
        std::thread::sleep(Duration::from_millis(5));
    }
    drawn.draw();
    let picture = drawn.cx.capture_screenshot(drawn.window.into()).unwrap();
    save(&picture, if dark { "agents-dark.png" } else { "agents-light.png" });
    let accent = gpui::Rgba::from(theme.accent);
    let wanted = [accent.r, accent.g, accent.b].map(|part| (part * 255.0).round() as i32);
    let is_it = |point: &image::Rgba<u8>| {
        wanted.iter().zip(point.0).all(|(wanted, part)| (wanted - i32::from(part)).abs() <= 3)
    };
    assert!(picture.pixels().filter(|it| is_it(it)).count() > 500, "no card is highlighted");
}

#[test]
fn it_looks_right_in_the_dark() {
    picture(true);
    sessions_picture(true);
}

#[test]
fn and_in_the_light() {
    picture(false);
    sessions_picture(false);
}
