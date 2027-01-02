//! The app looking at itself: it opens its window without taking the
//! keyboard, fills it from inside, and writes the window's own picture and
//! what it measured to a folder. docs/rust.md, Looking at the pane.
//!
//! `OVERTERM_DIAGNOSE=<folder>` asks for it, `OVERTERM_DIAGNOSE_ONLY` for one
//! part: `pictures`, `recorded`, `configured`, `shell`, `measure`, `busy`,
//! `icons`, `images`, `editor`, `preview` or `window`.
//! Only in an isolated run: nothing of the person's is read.

#![cfg_attr(windows, allow(unsafe_code, reason = "no safe wrapper says what this program uses"))]

mod busy;
mod editor;
mod icons;
mod images;
mod preview;
mod scenes;
mod window;

use crate::config::Configuration;
use crate::settings::Settings;
use ghostty_vt::{Key, Modifiers};
use gpui::{
    AnyView, AnyWindowHandle, App, AsyncApp, Context, Entity, Focusable as _, IntoElement,
    Keystroke, QuitMode, Render, Rgba, TitlebarOptions, Window, WindowKind, WindowOptions, div,
    prelude::*, rgb,
};
use overterm_editor::Servers;
use overterm_field::here;
use overterm_platform::Folder;
use overterm_platform::process::Processes;
use overterm_terminal::{Launch, PaneEvent, TerminalPane, TerminalSettings};
use std::cell::OnceCell;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

static STARTED: OnceLock<Instant> = OnceLock::new();

/// The program begins.
pub fn started() {
    let _ = STARTED.set(Instant::now());
}

pub fn asked() -> Option<PathBuf> {
    std::env::var_os("OVERTERM_DIAGNOSE").map(PathBuf::from)
}

pub fn run(folder: PathBuf, launch: Launch, servers: Arc<Servers>, cx: &mut App) {
    // Between two pictures there is no window, which on Linux ends the app.
    cx.set_quit_mode(QuitMode::Explicit);
    crate::appearance::thicken(false, true);
    cx.spawn(async move |cx| {
        let result = if launch.platform.is_isolated() {
            Diagnosis { folder, launch, servers }.run(cx).await
        } else {
            Err("it runs only with OVERTERM_ISOLATED set".to_owned())
        };
        if let Err(error) = &result {
            eprintln!("overterm: the diagnosis failed: {error}");
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

struct Diagnosis {
    folder: PathBuf,
    launch: Launch,
    /// None of a person's starts here: the run is an isolated one.
    servers: Arc<Servers>,
}

struct Shown {
    window: AnyWindowHandle,
    pane: Entity<TerminalPane>,
}

/// One thing alone in a window with the system's own title bar, to look at and
/// to measure without the app around it.
struct Alone {
    content: AnyView,
    background: Rgba,
}

impl Render for Alone {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(self.background).child(self.content.clone())
    }
}

fn background(settings: &TerminalSettings) -> Rgba {
    let color = settings.colors.background;
    rgb(u32::from_be_bytes([0, color.r, color.g, color.b]))
}

/// Gives the pane the configuration whenever it is another, as the app's
/// windows give it to theirs.
fn follow(
    configuration: &Entity<Configuration>,
    pane: Entity<TerminalPane>,
    window: &mut Window,
    cx: &mut Context<Alone>,
) {
    here::observe(configuration, window, cx, move |alone, configuration, window, cx| {
        let settings = configuration.read(cx).settings().clone();
        alone.background = background(&settings);
        pane.update(cx, |pane, cx| pane.apply(settings, window, cx));
        cx.notify();
    })
    .detach();
}

type Result<T> = std::result::Result<T, String>;

impl Diagnosis {
    async fn run(&self, cx: &mut AsyncApp) -> Result<()> {
        std::fs::create_dir_all(&self.folder).map_err(|error| error.to_string())?;
        self.start(cx).await?;
        let only = std::env::var("OVERTERM_DIAGNOSE_ONLY").ok();
        let wanted = |part: &str| only.as_deref().is_none_or(|only| only == part);
        if wanted("pictures") {
            self.pictures(cx).await?;
        }
        if wanted("recorded") {
            self.recorded(cx).await?;
        }
        if wanted("configured") {
            self.configured(cx).await?;
        }
        if wanted("shell") {
            self.shell(cx).await?;
        }
        if wanted("measure") {
            self.measure(cx).await?;
        }
        if wanted("busy") {
            self.busy(cx).await?;
        }
        if wanted("icons") {
            self.icons(cx).await?;
        }
        if wanted("images") {
            self.images(cx).await?;
        }
        if wanted("editor") {
            self.editor(cx).await?;
        }
        if wanted("preview") {
            self.preview(cx).await?;
        }
        if wanted("window") {
            self.window(cx).await?;
        }
        Ok(())
    }

    fn options(size: (f32, f32), kind: WindowKind, cx: &mut AsyncApp) -> WindowOptions {
        cx.update(|cx| WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::centered(
                None,
                gpui::size(gpui::px(size.0), gpui::px(size.1)),
                cx,
            ))),
            focus: false,
            // Shown over the others without being made the active one; a window
            // that is covered is never drawn, and there would be nothing to
            // measure.
            kind,
            // As in front, though it isn't.
            inactive_frame_interval: None,
            titlebar: Some(TitlebarOptions {
                title: Some(crate::NAME.into()),
                ..Default::default()
            }),
            ..Default::default()
        })
    }

    async fn open(
        &self,
        size: (f32, f32),
        kind: WindowKind,
        cx: &mut AsyncApp,
        pane: impl FnOnce(
            &mut Window,
            &mut App,
        ) -> std::result::Result<Entity<TerminalPane>, ghostty_vt::Error>
        + 'static,
    ) -> Result<Shown> {
        let options = Self::options(size, kind, cx);
        let made = Rc::new(OnceCell::new());
        let place = Rc::clone(&made);
        let opened = cx.update(|cx| {
            cx.open_window(options, move |window, cx| {
                crate::appearance::true_colors(window);
                let pane = pane(window, cx).expect("a terminal");
                window.focus(&pane.focus_handle(cx), cx);
                pane.update(cx, TerminalPane::assume_focus);
                let _ = place.set(pane.clone());
                cx.new(|cx| {
                    let background = background(pane.read(cx).settings());
                    Alone { content: pane.into(), background }
                })
            })
        });
        let window = opened.await.map_err(|error| error.to_string())?;
        let pane = made.get().cloned().ok_or("the window opened with nothing in it")?;
        let shown = Shown { window: window.into(), pane };
        shown.draw(cx);
        Ok(shown)
    }

    /// How long a window with a prompt's text takes, from the program's start.
    async fn start(&self, cx: &mut AsyncApp) -> Result<()> {
        let shown = self
            .open((900., 560.), WindowKind::Normal, cx, |window, cx| {
                TerminalPane::scripted(TerminalSettings::default(), window, cx)
            })
            .await?;
        shown.update(cx, |pane, window, cx| {
            pane.feed(b"\x1b[1mbold\x1b[0m \x1b[3mitalic\x1b[0m \xef\x80\x95 $ ", window, cx);
        });
        shown.draw(cx);
        if let Some(started) = STARTED.get() {
            println!(
                "the first text drawn {:.0} ms after the start",
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        shown.close(cx);
        Ok(())
    }

    async fn pictures(&self, cx: &mut AsyncApp) -> Result<()> {
        for scene in scenes::all() {
            let settings = if scene.light { scenes::light() } else { TerminalSettings::default() };
            let shown = self
                .open((900., 560.), WindowKind::Normal, cx, |window, cx| {
                    TerminalPane::scripted(settings, window, cx)
                })
                .await?;
            pause(cx, 300).await;
            shown.update(cx, |pane, window, cx| pane.feed(scene.bytes.as_bytes(), window, cx));
            pause(cx, 300).await;
            (scene.then)(&shown, cx);
            pause(cx, 300).await;
            self.picture(&shown, scene.name, cx).await?;
            shown.close(cx);
        }
        Ok(())
    }

    /// What programs wrote, on a screen of the size they wrote it for, to look
    /// at beside what Ghostty draws of it (docs/rust.md, Beside Ghostty's
    /// drawing). The made-up ones are left in the folder for it to play.
    async fn recorded(&self, cx: &mut AsyncApp) -> Result<()> {
        let mut size = (900., 560.);
        let made = [
            "text",
            "boxes",
            "monitor",
            "prompt",
            "east",
            "fonts",
            "cursor-bar",
            "cursor-underline",
        ];
        let made: Vec<_> =
            scenes::all().into_iter().filter(|scene| made.contains(&scene.name)).collect();
        for scene in &made {
            self.write(&format!("{}.rec", scene.name), &scene.bytes)?;
        }
        let made = made.iter().map(|scene| (scene.name, scene.bytes.as_bytes()));
        for (name, bytes) in scenes::RECORDED.iter().copied().chain(made) {
            let shown = loop {
                let shown = self
                    .open(size, WindowKind::Normal, cx, |window, cx| {
                        let settings = TerminalSettings {
                            cursor_blinks: false,
                            ..TerminalSettings::default()
                        };
                        TerminalPane::scripted(settings, window, cx)
                    })
                    .await?;
                pause(cx, 300).await;
                let grid = cx.update(|cx| shown.pane.read(cx).grid());
                if (grid.cols, grid.rows) == (80, 24) {
                    break shown;
                }
                // The first says how large a cell is.
                let scale = shown.window.update(cx, |_, window, _| window.scale_factor());
                let scale = scale.map_err(|error| error.to_string())?;
                let room = TerminalSettings::default().padding;
                let wanted = (
                    80.0 * grid.cell_width as f32 / scale + room.left + room.right,
                    24.0 * grid.cell_height as f32 / scale + room.top + room.bottom,
                );
                shown.close(cx);
                if wanted == size {
                    return Err(format!("no window of 80x24 cells: {grid:?}"));
                }
                println!("a cell {}x{}", grid.cell_width, grid.cell_height);
                size = wanted;
            };
            shown.update(cx, |pane, window, cx| pane.feed(bytes, window, cx));
            pause(cx, 300).await;
            self.picture(&shown, name, cx).await?;
            shown.close(cx);
        }
        Ok(())
    }

    /// A Ghostty configuration in the run's own home, read by the app's own
    /// window, and changed while that is open.
    async fn configured(&self, cx: &mut AsyncApp) -> Result<()> {
        let folder = self.home()?.join(".config/ghostty");
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        let write = |text: &str| {
            std::fs::write(folder.join("config.ghostty"), text).map_err(|error| error.to_string())
        };
        write(scenes::CONFIGURED)?;
        let launch = self.launch.clone();
        let made = Rc::new(OnceCell::new());
        let place = Rc::clone(&made);
        let configuration = cx.update(|cx| {
            let settings = Settings::open(&launch.platform, cx);
            Configuration::open(&launch.platform, &settings, cx)
        });
        let shown = self
            .open((900., 560.), WindowKind::Normal, cx, move |window, cx| {
                let settings = configuration.read(cx).settings().clone();
                let _ = place.set(configuration);
                TerminalPane::scripted(settings, window, cx)
            })
            .await?;
        let configuration: Entity<Configuration> = made.get().cloned().ok_or("not read")?;
        let _ = shown.window.update(cx, |root, window, cx| {
            if let Ok(root) = root.downcast::<Alone>() {
                let pane = shown.pane.clone();
                root.update(cx, |_, cx| follow(&configuration, pane, window, cx));
            }
        });
        pause(cx, 1000).await;
        let text = scenes::configured();
        shown.update(cx, |pane, window, cx| pane.feed(text.as_bytes(), window, cx));
        pause(cx, 300).await;
        shown.update(cx, |pane, _, cx| pane.select_all(cx));
        self.picture(&shown, "configured-selected", cx).await?;
        shown.update(cx, |pane, _, cx| pane.type_text(" ", cx));
        self.picture(&shown, "configured", cx).await?;
        // The lines are parted elsewhere once the font is another.
        let words = |text: String| text.split_whitespace().collect::<String>();
        let before = words(shown.text(cx));
        // Nobody tells the app: it sees the file change.
        write(scenes::CONFIGURED_AFTER)?;
        pause(cx, 2000).await;
        self.picture(&shown, "configured-after", cx).await?;
        let font = cx.update(|cx| shown.pane.read(cx).font().unwrap_or_default().to_owned());
        println!("after the change: {font}, the text kept: {}", before == words(shown.text(cx)));
        shown.close(cx);
        Ok(())
    }

    /// The person's kind of shell, in a home that is empty.
    async fn shell(&self, cx: &mut AsyncApp) -> Result<()> {
        let shown = self.open_shell((900., 560.), WindowKind::Normal, cx).await?;
        let home = self.home()?;
        let source = include_str!("diagnose.rs");
        std::fs::write(home.join("diagnose.rs"), source).map_err(|error| error.to_string())?;
        shown.enter("echo \"$TERM $TERM_PROGRAM $COLORTERM\"; tput colors; stty size", cx);
        pause(cx, 800).await;
        shown.enter("printf 'Türkçe: ığüşöçİ 日本語 👩‍💻\\n'; ls -la", cx);
        pause(cx, 800).await;
        self.picture(&shown, "shell", cx).await?;
        shown.enter("vim -u NONE -c 'syntax on' -c 'set number hlsearch' diagnose.rs", cx);
        pause(cx, 1500).await;
        shown.keys("/ f n enter j j", cx);
        pause(cx, 500).await;
        self.picture(&shown, "shell-vim", cx).await?;
        shown.keys(": q ! enter", cx);
        pause(cx, 500).await;
        self.write("shell.txt", &shown.text(cx))?;
        shown.close(cx);
        pause(cx, 500).await;
        Ok(())
    }

    async fn open_shell(
        &self,
        size: (f32, f32),
        kind: WindowKind,
        cx: &mut AsyncApp,
    ) -> Result<Shown> {
        let launch = self.launch.clone();
        let shown = self
            .open(size, kind, cx, |window, cx| {
                TerminalPane::open(launch, TerminalSettings::default(), window, cx)
            })
            .await?;
        cx.update(|cx| {
            cx.subscribe(&shown.pane, |_, event, _| {
                if matches!(event, PaneEvent::Closed) {
                    eprintln!("overterm: the shell ended");
                }
            })
            .detach();
        });
        pause(cx, 1500).await;
        Ok(shown)
    }

    fn home(&self) -> Result<PathBuf> {
        self.launch.platform.folders().make(Folder::Home).map_err(|error| error.to_string())
    }

    async fn measure(&self, cx: &mut AsyncApp) -> Result<()> {
        let home = self.home()?;
        std::fs::write(home.join("prose.txt"), scenes::prose())
            .map_err(|error| error.to_string())?;
        std::fs::write(home.join("dense.txt"), scenes::dense())
            .map_err(|error| error.to_string())?;
        let mut report = String::new();
        let shown = self.open_shell((1200., 800.), WindowKind::PopUp, cx).await?;
        shown.enter("exec /bin/sh", cx);
        pause(cx, 500).await;
        let (grid, font) = cx.update(|cx| {
            let pane = shown.pane.read(cx);
            (pane.grid(), pane.font().unwrap_or_default().to_owned())
        });
        let _ = writeln!(report, "grid {}x{}, {font}", grid.cols, grid.rows);
        let drawn_by = shown.window.update(cx, |_, window, _| window.gpu_specs());
        if let Ok(Some(gpu)) = drawn_by {
            // Software's numbers say nothing of a graphics card's.
            let kind = if gpu.is_software_emulated { "software" } else { "a graphics card" };
            let _ = writeln!(report, "drawn by {kind}: {}, {}", gpu.device_name, gpu.driver_name);
        }

        self.sample("idle, cursor blinking", 6, &shown, &mut report, cx).await;
        self.latency(&shown, &mut report, cx).await;
        shown.enter("while :; do cat dense.txt; done", cx);
        self.sample("dense output, as fast as it comes", 6, &shown, &mut report, cx).await;
        shown.control_c(cx);
        pause(cx, 700).await;
        shown.enter(
            "printf '\\033[H\\033[2J'; i=0; while :; do i=$((i+1)); printf '\\r%s' $i; done",
            cx,
        );
        self.sample("one row changing", 6, &shown, &mut report, cx).await;
        shown.control_c(cx);
        pause(cx, 700).await;
        shown.enter("printf '\\033[H\\033[2J'", cx);
        pause(cx, 500).await;
        self.sample("idle after it, the scrollback full", 6, &shown, &mut report, cx).await;
        self.search(&shown, &mut report, cx).await;
        let memory = cx.update(|cx| shown.pane.read(cx).memory());
        let _ = writeln!(report, "lines held take {:.1} MB", memory.lines as f64 / 1e6);
        print!("{report}");
        self.write("measure.txt", &report)?;
        shown.close(cx);
        Ok(())
    }

    /// What `seconds` of whatever the pane is doing cost.
    async fn sample(
        &self,
        name: &str,
        seconds: u64,
        shown: &Shown,
        report: &mut String,
        cx: &mut AsyncApp,
    ) {
        pause(cx, 1000).await;
        let stats = |cx: &mut AsyncApp| cx.update(|cx| shown.pane.read(cx).stats());
        let histogram = |cx: &mut AsyncApp| {
            shown.window.update(cx, |_, window, _| {
                window.frame_duration_snapshot().draw_duration_histogram.clone()
            })
        };
        let (before, drawn) = (stats(cx), histogram(cx));
        let cpu = usage(&self.launch.processes, cx).await;
        let begun = Instant::now();
        // How late the interface's thread is for a timer of its own; seldom
        // when idle, for the timers not to be what is measured.
        let every = if name.starts_with("idle") { 500 } else { 20 };
        let mut late = Vec::new();
        while begun.elapsed() < Duration::from_secs(seconds) {
            let asked = Instant::now();
            pause(cx, every).await;
            late.push(asked.elapsed().saturating_sub(Duration::from_millis(every)));
        }
        let wall = begun.elapsed().as_secs_f64();
        let after = usage(&self.launch.processes, cx).await;
        let (now, all) = (stats(cx), histogram(cx));
        if !shown.window.update(cx, |_, window, _| window.is_visible()).unwrap_or(false) {
            let _ = writeln!(report, "(nobody could see the window: it drew nothing)");
        }
        let frames = now.frames - before.frames;
        let _ = writeln!(
            report,
            "{name}: {:.0} frames/s, {:.1} rows shaped a frame, CPU {:.1}%, memory {:.0} MB",
            frames as f64 / wall,
            (now.rows_shaped - before.rows_shaped) as f64 / frames.max(1) as f64,
            (after.0 - cpu.0) / wall * 100.0,
            after.1,
        );
        if let (Ok(mut all), Ok(drawn)) = (all, drawn) {
            let _ = all.subtract(&drawn);
            let at = |quantile| all.value_at_quantile(quantile) as f64 / 1e6;
            let _ = writeln!(
                report,
                "  a frame drawn in {:.1} ms (median), {:.1} (p99), {:.1} (most)",
                at(0.5),
                at(0.99),
                at(1.0)
            );
        }
        late.sort();
        let at = |part: f64| late[((late.len() - 1) as f64 * part) as usize].as_secs_f64() * 1e3;
        let _ = writeln!(
            report,
            "  the interface's thread late by {:.1} ms (median), {:.1} (p99), {:.1} (most)",
            at(0.5),
            at(0.99),
            at(1.0)
        );
    }

    /// From a key to the frame that has what the shell answered.
    async fn latency(&self, shown: &Shown, report: &mut String, cx: &mut AsyncApp) {
        let mut took = Vec::new();
        for _ in 0..60 {
            pause(cx, 37).await;
            let before = cx.update(|cx| shown.pane.read(cx).stats().rows_shaped);
            let begun = Instant::now();
            shown.keys("x", cx);
            while begun.elapsed() < Duration::from_millis(500) {
                pause(cx, 1).await;
                let stats = cx.update(|cx| shown.pane.read(cx).stats());
                if stats.rows_shaped > before
                    && let Some(at) = stats.drawn_at
                {
                    took.push(at.saturating_duration_since(begun).as_secs_f64() * 1e3);
                    break;
                }
            }
        }
        shown.control_c(cx);
        // It throws away what the shell has not read yet: the next command too.
        pause(cx, 700).await;
        took.sort_by(f64::total_cmp);
        if let (Some(middle), Some(most)) = (took.get(took.len() / 2), took.last()) {
            let _ = writeln!(
                report,
                "from a key to its frame: {middle:.1} ms (median), {most:.1} (most), of {}",
                took.len()
            );
        }
    }

    /// Looks for a text through every line held, first while nothing else
    /// happens, then with output pouring in.
    async fn search(&self, shown: &Shown, report: &mut String, cx: &mut AsyncApp) {
        for (what, line, texts, wait) in [
            (
                "a full scrollback",
                "i=0; while [ $i -lt 40 ]; do cat prose.txt; i=$((i+1)); done",
                ["e", "between", "nowhere at all"],
                6000,
            ),
            (
                "a full scrollback, more coming",
                "while :; do cat prose.txt; done",
                ["e", "between", "nowhere at all"],
                2500,
            ),
            (
                "dense lines",
                "i=0; while [ $i -lt 3 ]; do cat dense.txt; i=$((i+1)); done",
                ["abc", "", "nowhere at all"],
                2500,
            ),
            (
                "dense lines, more coming",
                "while :; do cat dense.txt; done",
                ["abc", "", "nowhere at all"],
                2500,
            ),
        ] {
            shown.enter(line, cx);
            pause(cx, wait).await;
            let held = cx.update(|cx| shown.pane.read(cx).lines());
            for text in texts.into_iter().filter(|text| !text.is_empty()) {
                shown.find(text, cx);
                // One is chosen while the rest is still read.
                shown.keys("enter", cx);
                let begun = Instant::now();
                let (mut late, mut read) = (Duration::ZERO, None);
                while begun.elapsed() < Duration::from_secs(3) {
                    let asked = Instant::now();
                    pause(cx, 1).await;
                    late = late.max(asked.elapsed());
                    let matches = cx.update(|cx| shown.pane.read(cx).matches());
                    if let Some(matches) = matches.filter(|matches| matches.complete) {
                        read = Some((begun.elapsed(), matches));
                        break;
                    }
                }
                let ms = |time: Duration| time.as_secs_f64() * 1e3;
                let _ = match read {
                    Some((took, matches)) => writeln!(
                        report,
                        "search, {what}: {held} lines, {text:?} read in {:.0} ms, \
                         {}{} found, \
                         the interface's thread late by {:.1} ms at most",
                        ms(took),
                        matches.found,
                        if matches.more { " and more" } else { "" },
                        ms(late)
                    ),
                    None => writeln!(report, "search, {what}: not read to the end in 3 s"),
                };
                if text == texts[0] {
                    self.sample("  open", 3, shown, report, cx).await;
                }
            }
            shown.keys("escape", cx);
            pause(cx, 100).await;
            shown.control_c(cx);
            pause(cx, 1200).await;
        }
    }

    async fn picture(&self, shown: &Shown, name: &str, cx: &mut AsyncApp) -> Result<()> {
        // Twice: an image is made ready after the frame that first has it.
        shown.draw(cx);
        pause(cx, 200).await;
        shown.draw(cx);
        let taken = shown.window.update(cx, |_, window, _| window.render_to_image());
        match taken {
            Ok(Ok(image)) => {
                let file = self.folder.join(format!("{name}.png"));
                image.save(&file).map_err(|error| error.to_string())
            }
            // GPUI can't on Linux: the screen has to be taken from outside.
            _ => {
                std::fs::write(self.folder.join("showing"), name)
                    .map_err(|error| error.to_string())?;
                pause(cx, 2500).await;
                Ok(())
            }
        }
    }

    fn write(&self, name: &str, text: &str) -> Result<()> {
        std::fs::write(self.folder.join(name), text).map_err(|error| error.to_string())
    }
}

impl Shown {
    /// Draws now: the system asks for no frame of a window that others cover.
    fn draw(&self, cx: &mut AsyncApp) {
        let _ = self.window.update(cx, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    fn update(
        &self,
        cx: &mut AsyncApp,
        act: impl FnOnce(&mut TerminalPane, &mut Window, &mut gpui::Context<TerminalPane>),
    ) {
        let _ = self.window.update(cx, |_, window, cx| {
            self.pane.update(cx, |pane, cx| act(pane, window, cx));
        });
    }

    /// Types a line and Return, from inside the app.
    fn enter(&self, line: &str, cx: &mut AsyncApp) {
        self.update(cx, |pane, _, cx| {
            pane.type_text(line, cx);
            pane.press(Key::Enter, Modifiers::NONE, cx);
        });
    }

    /// Opens the find bar and types into it.
    fn find(&self, text: &str, cx: &mut AsyncApp) {
        self.update(cx, |pane, window, cx| {
            pane.find(window, cx);
            pane.look_for(text, cx);
        });
    }

    fn control_c(&self, cx: &mut AsyncApp) {
        self.keys("ctrl-c", cx);
    }

    /// Keys through the window's own handling of them, in GPUI's words. They
    /// reach this window and nothing else.
    fn keys(&self, keys: &'static str, cx: &mut AsyncApp) {
        for key in keys.split_whitespace() {
            let Ok(mut stroke) = Keystroke::parse(key) else { continue };
            if stroke.key.chars().count() == 1 && !stroke.modifiers.control {
                stroke.key_char = Some(stroke.key.clone());
            }
            let _ = self.window.update(cx, |_, window, cx| window.dispatch_keystroke(stroke, cx));
        }
    }

    /// As an input method shows what it is making.
    fn compose(&self, text: &str, cx: &mut AsyncApp) {
        self.update(cx, |pane, window, cx| pane.show_composing(text, window, cx));
    }

    /// As a trackpad does, in pixels of the window; up when negative.
    fn scroll(&self, pixels: f32, cx: &mut AsyncApp) {
        let event = gpui::ScrollEvent {
            position: gpui::point(gpui::px(100.), gpui::px(100.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-pixels))),
            ..Default::default()
        };
        self.update(cx, |pane, _, cx| pane.scroll_by(&event, cx));
    }

    fn text(&self, cx: &mut AsyncApp) -> String {
        cx.update(|cx| self.pane.read(cx).text())
    }

    fn close(&self, cx: &mut AsyncApp) {
        let _ = self.window.update(cx, |_, window, _| window.remove_window());
    }
}

async fn pause(cx: &mut AsyncApp, milliseconds: u64) {
    cx.background_executor().timer(Duration::from_millis(milliseconds)).await;
}

/// The seconds of processor this program has used, and its memory in MB.
async fn usage(processes: &Processes, cx: &mut AsyncApp) -> (f64, f64) {
    let processes = processes.clone();
    cx.background_executor().spawn(async move { read_usage(&processes) }).await.unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn read_usage(_: &Processes) -> Option<(f64, f64)> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let ticks: f64 = fields.get(11)?.parse::<f64>().ok()? + fields.get(12)?.parse::<f64>().ok()?;
    let pages: f64 = fields.get(21)?.parse().ok()?;
    Some((ticks / 100.0, pages * 4096.0 / 1e6))
}

#[cfg(target_os = "macos")]
fn read_usage(processes: &Processes) -> Option<(f64, f64)> {
    use overterm_platform::process::{Cancel, Command, Environment, Run};
    let command = Command::new("/bin/ps", Environment::empty())
        .args(["-o", "time=,rss=", "-p"])
        .arg(std::process::id().to_string());
    let finished = processes.run(Run::new(command), &Cancel::new()).ok()?;
    let said = String::from_utf8_lossy(&finished.stdout).into_owned();
    let mut words = said.split_whitespace();
    let time = words
        .next()?
        .split(':')
        .fold(0.0, |sum, part| sum * 60.0 + part.parse::<f64>().unwrap_or_default());
    Some((time, words.next()?.parse::<f64>().ok()? * 1024.0 / 1e6))
}

#[cfg(windows)]
fn read_usage(_: &Processes) -> Option<(f64, f64)> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let [mut made, mut ended, mut system, mut own] = [FILETIME::default(); 4];
    let mut memory = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of_val(&memory) as u32;
    // SAFETY: this process's handle is always open, and each place to write to
    // is as large as is said.
    unsafe {
        let process = GetCurrentProcess();
        GetProcessTimes(process, &mut made, &mut ended, &mut system, &mut own).ok()?;
        GetProcessMemoryInfo(process, &mut memory, size).ok()?;
    }
    // In steps of 100 ns.
    let seconds = |time: FILETIME| {
        (f64::from(time.dwHighDateTime) * 2f64.powi(32) + f64::from(time.dwLowDateTime)) / 1e7
    };
    Some((seconds(system) + seconds(own), memory.WorkingSetSize as f64 / 1e6))
}

#[cfg(test)]
mod tests {
    use super::*;
    use overterm_platform::process::warden::Guard;

    #[test]
    fn the_system_says_what_this_program_uses() {
        let processes = Processes::new(Guard::Nobody).unwrap();
        let (_, memory) = read_usage(&processes).unwrap();
        assert!((1.0..10_000.0).contains(&memory), "{memory} MB");
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(1) {
            std::hint::black_box(begun);
        }
        // A Mac's `ps` counts in hundredths of a second.
        let (computed, _) = read_usage(&processes).unwrap();
        assert!((0.3..600.0).contains(&computed), "{computed} s");
    }
}
