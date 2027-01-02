//! The editor in the app's own window: pictures of it, and how it does with a
//! file of 50 MB and one of a single line.

use std::cell::OnceCell;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, Focusable as _, Keystroke,
    PlatformInput, ScrollDelta, ScrollEvent, WindowKind, point, px,
};

use super::{Alone, Diagnosis, Result, background, pause, usage};
use crate::config::Configuration;
use crate::document::Document;
use crate::editing::Editing;
use crate::settings::Settings;

const SAMPLE: &str = include_str!("../host.rs");

/// A file in a window.
pub(super) struct Shown {
    pub window: AnyWindowHandle,
    pub document: Entity<Document>,
}

impl Diagnosis {
    pub(super) async fn editor(&self, cx: &mut AsyncApp) -> Result<()> {
        // Not the home folder itself: the editor doesn't watch that one.
        let home = self.home()?.join("work");
        std::fs::create_dir_all(&home).map_err(|error| error.to_string())?;
        let write = |name: &str, text: &str| {
            let file = home.join(name);
            std::fs::write(&file, text).map_err(|error| error.to_string())?;
            Ok::<_, String>(file)
        };
        let file = write("editing.rs", SAMPLE)?;
        let shown = self.edit(&file, (1000., 640.), WindowKind::Normal, cx).await?;
        pause(cx, 500).await;
        self.editor_picture(&shown, "editor", cx).await?;
        shown.keys(&find("Window"), cx);
        pause(cx, 300).await;
        self.editor_picture(&shown, "editor-find", cx).await?;
        shown.keys("escape x", cx);
        // Nobody tells the editor: it sees the file change.
        write("editing.rs", "// Someone else's.\n")?;
        pause(cx, 3000).await;
        self.editor_picture(&shown, "editor-conflict", cx).await?;
        shown.close(cx);

        let mut report = String::new();
        for (name, text) in [("large.rs", large()), ("line.json", line())] {
            let file = write(name, &text)?;
            let _ = writeln!(report, "{name}, {:.1} MB", text.len() as f64 / 1e6);
            drop(text);
            self.measure_editor(&file, &mut report, cx).await?;
            let _ = std::fs::remove_file(file);
        }
        print!("{report}");
        self.write("editor.txt", &report)
    }

    /// Opens a file as the app does.
    pub(super) async fn edit(
        &self,
        file: &Path,
        size: (f32, f32),
        kind: WindowKind,
        cx: &mut AsyncApp,
    ) -> Result<Shown> {
        let options = Self::options(size, kind, cx);
        let (launch, file) = (self.launch.clone(), PathBuf::from(file));
        let servers = self.servers.clone();
        let made = Rc::new(OnceCell::new());
        let place = Rc::clone(&made);
        let opened = cx.update(|cx| {
            let settings = Settings::open(&launch.platform, cx);
            let configuration = Configuration::open(&launch.platform, &settings, cx);
            crate::bind_keys(&settings, &configuration, cx);
            let editing = Editing::new(launch, settings, configuration, &servers, cx);
            cx.open_window(options, move |window, cx| {
                crate::appearance::true_colors(window);
                let document = cx.new(|cx| Document::open(file, &editing, window, cx));
                window.focus(&document.focus_handle(cx), cx);
                let _ = place.set(document.clone());
                let settings = editing.configuration.read(cx).settings();
                let background = background(settings);
                cx.new(|_| Alone { content: document.into(), background })
            })
        });
        let window = opened.await.map_err(|error| error.to_string())?.into();
        let document = made.get().cloned().ok_or("no file in the window")?;
        Ok(Shown { window, document })
    }

    async fn measure_editor(
        &self,
        file: &Path,
        report: &mut String,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let before = usage(&self.launch.processes, cx).await.1;
        let begun = Instant::now();
        let shown = self.edit(file, (1200., 800.), WindowKind::PopUp, cx).await?;
        while cx.update(|cx| shown.is_reading(cx)) {
            pause(cx, 1).await;
        }
        let _ = writeln!(
            report,
            "  its beginning there {:.0} ms after it was asked for",
            begun.elapsed().as_secs_f64() * 1e3
        );
        shown.sample("while the rest came in", 3000, report, cx, |_, _| ()).await;
        shown.sample("a key every 33 ms", 3000, report, cx, |shown, cx| shown.keys("x", cx)).await;
        let scroll = |lines: f32| move |shown: &Shown, cx: &mut AsyncApp| shown.scroll(lines, cx);
        shown.sample("scrolled by 4 lines", 3000, report, cx, scroll(4.)).await;
        shown.sample("scrolled by 400 lines", 3000, report, cx, scroll(400.)).await;
        shown.keys(&find("value"), cx);
        shown.sample("found", 1000, report, cx, |_, _| ()).await;
        shown.sample("the next one", 2000, report, cx, |shown, cx| shown.keys("enter", cx)).await;
        shown.keys("escape", cx);
        shown.sample("a key after it", 2000, report, cx, |shown, cx| shown.keys("y", cx)).await;
        pause(cx, 1000).await;
        let (cpu, memory) = usage(&self.launch.processes, cx).await;
        pause(cx, 4000).await;
        let idle = (usage(&self.launch.processes, cx).await.0 - cpu) / 4.0 * 100.0;
        let _ = writeln!(
            report,
            "  idle after it: CPU {idle:.1}%, {:.0} MB more than before",
            memory - before
        );
        shown.close(cx);
        pause(cx, 500).await;
        Ok(())
    }

    pub(super) async fn editor_picture(
        &self,
        shown: &Shown,
        name: &str,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        shown.draw(cx);
        pause(cx, 200).await;
        shown.draw(cx);
        let taken = shown.window.update(cx, |_, window, _| window.render_to_image());
        if let Ok(Ok(image)) = taken {
            let file = self.folder.join(format!("{name}.png"));
            return image.save(&file).map_err(|error| error.to_string());
        }
        // GPUI can't on Linux: the screen has to be taken from outside.
        self.write("showing", name)?;
        pause(cx, 2500).await;
        Ok(())
    }
}

/// The keys that open the bar and type into it.
fn find(text: &str) -> String {
    let typed: Vec<String> = text.chars().map(String::from).collect();
    let open = if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" };
    format!("{open} {}", typed.join(" "))
}

fn large() -> String {
    let mut text = String::new();
    let mut at = 0;
    while text.len() < 50_000_000 {
        at += 1;
        let _ = write!(
            text,
            "/// What number {at} has.\npub fn value_{at}(names: &[&str]) -> usize {{\n    \
             let value = names.len() + {at};\n    println!(\"{{value}} of {at}\");\n    value\n}}\n\n"
        );
    }
    text
}

fn line() -> String {
    let mut text = String::from("[");
    let mut at = 0;
    while text.len() < 5_000_000 {
        at += 1;
        let _ = write!(text, "{{\"value\": {at}, \"name\": \"number {at}\"}}, ");
    }
    text.push_str("0]\n");
    text
}

impl Shown {
    fn is_reading(&self, cx: &App) -> bool {
        self.document.read(cx).editor().is_none_or(|editor| editor.read(cx).is_reading())
    }

    pub fn draw(&self, cx: &mut AsyncApp) {
        let _ = self.window.update(cx, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    /// Through the window's own handling of keys. They reach nothing else.
    pub fn keys(&self, keys: &str, cx: &mut AsyncApp) {
        let os = cx.update(|cx| cx.platform_info().os);
        for key in keys.split_whitespace() {
            let Ok(mut stroke) = Keystroke::parse_with_os(key, os) else { continue };
            if key.chars().count() == 1 {
                stroke.key_char = Some(key.to_owned());
            }
            let _ = self.window.update(cx, |_, window, cx| window.dispatch_keystroke(stroke, cx));
        }
    }

    pub fn scroll(&self, lines: f32, cx: &mut AsyncApp) {
        let event = ScrollEvent {
            position: point(px(300.), px(300.)),
            delta: ScrollDelta::Lines(point(0., -lines)),
            ..Default::default()
        };
        let _ = self.window.update(cx, |_, window, cx| {
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        });
    }

    /// How long frames took, and how long the window was held at most, with
    /// `act` done every 33 ms.
    pub async fn sample(
        &self,
        name: &str,
        milliseconds: u64,
        report: &mut String,
        cx: &mut AsyncApp,
        mut act: impl FnMut(&Self, &mut AsyncApp),
    ) {
        let drawn = |cx: &mut AsyncApp| {
            self.window.update(cx, |_, window, _| {
                window.frame_duration_snapshot().draw_duration_histogram.clone()
            })
        };
        let before = drawn(cx);
        let begun = Instant::now();
        let (mut took, mut late) = (Vec::new(), Duration::ZERO);
        while begun.elapsed() < Duration::from_millis(milliseconds) {
            let at = Instant::now();
            act(self, cx);
            took.push(at.elapsed());
            for _ in 0..11 {
                let asked = Instant::now();
                pause(cx, 3).await;
                late = late.max(asked.elapsed().saturating_sub(Duration::from_millis(3)));
            }
        }
        took.sort();
        let ms = |time: Duration| time.as_secs_f64() * 1e3;
        let _ = write!(
            report,
            "  {name}: done in {:.2} ms, at most {:.2}; the window held {:.1} ms at most",
            ms(took[took.len() / 2]),
            ms(took[took.len() - 1]),
            ms(late)
        );
        if let (Ok(mut all), Ok(before)) = (drawn(cx), before) {
            let _ = all.subtract(&before);
            let at = |quantile| all.value_at_quantile(quantile) as f64 / 1e6;
            let _ = write!(
                report,
                "; {} frames, {:.2} ms each, {:.2} at most",
                all.len(),
                at(0.5),
                at(1.0)
            );
        }
        report.push('\n');
    }

    pub fn close(&self, cx: &mut AsyncApp) {
        let _ = self.window.update(cx, |_, window, _| window.remove_window());
    }
}
