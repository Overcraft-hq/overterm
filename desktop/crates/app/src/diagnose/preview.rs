//! The previews in the app's own window: pictures of them, and how a model of
//! many triangles turns, whose every frame is made on the processor and handed
//! to the graphics card.

use std::f32::consts::TAU;
use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use gpui::{
    AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, WindowKind,
    point, px,
};

use super::editor::Shown;
use super::{Diagnosis, Result, pause, usage};
use crate::document::SWITCH;

/// Three parts on one another, one of them in a colour of its own.
const TOWER: &str = "\
mtllib tower.mtl
o Foot
v 0 0 0\nv 60 0 0\nv 60 0 40\nv 0 0 40\nv 0 10 0\nv 60 10 0\nv 60 10 40\nv 0 10 40
f 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 4 8 5 1
o Post
usemtl red
v 20 10 10\nv 40 10 10\nv 40 10 30\nv 20 10 30\nv 20 40 10\nv 40 40 10\nv 40 40 30\nv 20 40 30
f 9 10 11 12\nf 13 16 15 14\nf 9 13 14 10\nf 10 14 15 11\nf 11 15 16 12\nf 12 16 13 9
";

const DRAWING: &str = "\
<svg xmlns='http://www.w3.org/2000/svg' width='480' height='320'>
  <rect x='40' y='40' width='400' height='240' rx='28' fill='#2f6f8f'/>
  <circle cx='150' cy='160' r='70' fill='#e5c07b' fill-opacity='.8'/>
  <text x='240' y='175' font-size='44' font-family='sans-serif' fill='white'>Drawn</text>
</svg>
";

impl Diagnosis {
    pub(super) async fn preview(&self, cx: &mut AsyncApp) -> Result<()> {
        let home = self.home()?.join("previews");
        std::fs::create_dir_all(&home).map_err(|error| error.to_string())?;
        let write = |name: &str, bytes: &[u8]| {
            let file = home.join(name);
            std::fs::write(&file, bytes).map_err(|error| error.to_string())?;
            Ok::<_, String>(file)
        };
        write("tower.mtl", b"newmtl red\nKd 0.8 0.15 0.1\n")?;
        let tower = write("tower.obj", TOWER.as_bytes())?;
        let shown = self.shown(&tower, (1000., 640.), WindowKind::Normal, cx).await?;
        self.editor_picture(&shown, "preview-model", cx).await?;
        shown.keys("w", cx);
        shown.rest(cx).await?;
        self.editor_picture(&shown, "preview-wireframe", cx).await?;
        shown.keys(SWITCH, cx);
        pause(cx, 500).await;
        self.editor_picture(&shown, "preview-text", cx).await?;
        shown.close(cx);

        let drawing = write("drawing.svg", DRAWING.as_bytes())?;
        let shown = self.edit(&drawing, (800., 560.), WindowKind::Normal, cx).await?;
        pause(cx, 500).await;
        // Keys go to what the last frame had.
        shown.draw(cx);
        shown.keys(SWITCH, cx);
        shown.rest(cx).await?;
        self.editor_picture(&shown, "preview-drawing", cx).await?;
        shown.close(cx);

        let orders = write("orders.csv", rows(5_000).as_bytes())?;
        let shown = self.shown(&orders, (800., 560.), WindowKind::Normal, cx).await?;
        self.editor_picture(&shown, "preview-table", cx).await?;
        shown.keys("down down shift-down shift-down", cx);
        shown.rest(cx).await?;
        self.editor_picture(&shown, "preview-table-chosen", cx).await?;
        shown.close(cx);

        let mut report = String::new();
        for count in [100_000, 5_000_000] {
            let file = write("rows.csv", rows(count).as_bytes())?;
            let size = std::fs::metadata(&file).map_or(0, |about| about.len());
            let _ = writeln!(report, "{count} rows, {} MB", size >> 20);
            self.measure_table(&file, &mut report, cx).await?;
            let _ = std::fs::remove_file(file);
        }
        for count in [100_000, 1_000_000, 5_000_000] {
            let ring = write("ring.stl", &ring(count))?;
            let _ = writeln!(report, "{count} triangles");
            self.measure_preview(&ring, &mut report, cx).await?;
            let _ = std::fs::remove_file(ring);
        }
        print!("{report}");
        self.write("preview.txt", &report)
    }

    /// Opens it, and waits until it is there as well as it will be.
    async fn shown(
        &self,
        file: &Path,
        size: (f32, f32),
        kind: WindowKind,
        cx: &mut AsyncApp,
    ) -> Result<Shown> {
        let shown = self.edit(file, size, kind, cx).await?;
        shown.rest(cx).await?;
        Ok(shown)
    }

    async fn measure_table(
        &self,
        file: &Path,
        report: &mut String,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let before = usage(&self.launch.processes, cx).await.1;
        let begun = Instant::now();
        let shown = self.edit(file, (1200., 800.), WindowKind::PopUp, cx).await?;
        while shown.seen(cx).is_none() {
            pause(cx, 1).await;
        }
        let _ = writeln!(report, "  its first rows there after {:.0} ms", ms(begun.elapsed()));
        shown.rest(cx).await?;
        let _ = writeln!(report, "  all of it known after {:.0} ms", ms(begun.elapsed()));
        let scroll = |lines: f32| move |shown: &Shown, cx: &mut AsyncApp| shown.scroll(lines, cx);
        shown.sample("scrolled by 1 line", 3000, report, cx, scroll(1.)).await;
        shown.sample("scrolled by 10,000 lines", 3000, report, cx, scroll(10_000.)).await;
        shown.sample("a key every 33 ms", 2000, report, cx, |shown, cx| shown.keys("up", cx)).await;
        pause(cx, 1000).await;
        let (cpu, memory) = usage(&self.launch.processes, cx).await;
        pause(cx, 3000).await;
        let idle = (usage(&self.launch.processes, cx).await.0 - cpu) / 3.0 * 100.0;
        let _ = writeln!(
            report,
            "  idle after it: CPU {idle:.1}%, {:.0} MB more than before",
            memory - before
        );
        shown.close(cx);
        pause(cx, 500).await;
        Ok(())
    }

    async fn measure_preview(
        &self,
        file: &Path,
        report: &mut String,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let before = usage(&self.launch.processes, cx).await.1;
        let begun = Instant::now();
        // Bars included, its picture is about 1600×1200 on a screen of 2×.
        let shown = self.shown(file, (800., 665.), WindowKind::PopUp, cx).await?;
        let _ = writeln!(report, "  there and at rest after {:.0} ms", ms(begun.elapsed()));
        for (name, keys) in [("turned", ""), ("with a wireframe", "w")] {
            shown.keys(keys, cx);
            shown.rest(cx).await?;
            shown.turn(name, 3000, report, cx).await;
            let begun = Instant::now();
            shown.rest(cx).await?;
            let _ = writeln!(report, "    at rest {:.0} ms after it", ms(begun.elapsed()));
        }
        pause(cx, 1000).await;
        let (cpu, memory) = usage(&self.launch.processes, cx).await;
        pause(cx, 3000).await;
        let idle = (usage(&self.launch.processes, cx).await.0 - cpu) / 3.0 * 100.0;
        let _ = writeln!(
            report,
            "  idle after it: CPU {idle:.1}%, {:.0} MB more than before",
            memory - before
        );
        shown.close(cx);
        pause(cx, 500).await;
        Ok(())
    }
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

/// So many of them, as a program writes them out.
fn rows(count: usize) -> String {
    let mut text = String::from("id,customer,city,paid at,amount,note\n");
    for row in 1..=count {
        let city = ["Ankara", "Berlin", "\"Oslo, Norway\"", "São Paulo"][row % 4];
        let note = if row % 7 == 0 { "\"said \"\"later\"\"\"" } else { "" };
        let (customer, day) = (row * 7919 % 100_003, row % 28 + 1);
        let amount = row * 37 % 100_000;
        let _ = writeln!(text, "{row},customer {customer},{city},2026-02-{day:02},{amount},{note}");
    }
    text
}

/// A wavy ring of so many triangles, as a binary STL has it.
fn ring(count: usize) -> Vec<u8> {
    let around = ((count as f64).sqrt() as usize).max(3);
    let across = count / around / 2;
    let at = |step: usize, turn: usize| {
        let a = (step % around) as f32 / around as f32 * TAU;
        let b = (turn % across) as f32 / across as f32 * TAU;
        let thick = 14.0 + 2.0 * (9.0 * a).sin() * (5.0 * b).cos();
        let far = 40.0 + thick * b.cos();
        [far * a.cos(), far * a.sin(), thick * b.sin()]
    };
    let mut bytes = vec![0; 80];
    bytes.extend(((around * across * 2) as u32).to_le_bytes());
    for step in 0..around {
        for turn in 0..across {
            let [a, b] = [at(step, turn), at(step + 1, turn)];
            let [c, d] = [at(step + 1, turn + 1), at(step, turn + 1)];
            for corners in [[a, b, c], [a, c, d]] {
                bytes.extend([0; 12]);
                bytes.extend(corners.as_flattened().iter().flat_map(|value| value.to_le_bytes()));
                bytes.extend([0; 2]);
            }
        }
    }
    bytes
}

impl Shown {
    fn seen(&self, cx: &mut AsyncApp) -> Option<overterm_preview::Seen> {
        cx.update(|cx| self.document.read(cx).preview()?.read(cx).seen(cx))
    }

    async fn rest(&self, cx: &mut AsyncApp) -> Result<()> {
        let begun = Instant::now();
        let mut last = begun;
        // What was just asked for begins with the next frame.
        self.draw(cx);
        while !self.seen(cx).is_some_and(|seen| seen.is_at_rest) {
            let failure = cx.update(|cx| {
                let preview = self.document.read(cx).preview()?.read(cx);
                preview.failure().map(str::to_owned)
            });
            if let Some(failure) = failure {
                return Err(failure);
            }
            if begun.elapsed() > Duration::from_secs(60) {
                return Err("the preview never came to rest".to_owned());
            }
            pause(cx, 5).await;
            // A window that others cover is asked for no frame.
            if last.elapsed() > Duration::from_millis(100) {
                self.draw(cx);
                last = Instant::now();
            }
        }
        self.draw(cx);
        Ok(())
    }

    /// Dragged as a hand does it, which a mouse tells of 125 times a second.
    async fn turn(&self, name: &str, milliseconds: u64, report: &mut String, cx: &mut AsyncApp) {
        let tell = |event: PlatformInput, cx: &mut AsyncApp| {
            let _ = self.window.update(cx, |_, window, cx| window.dispatch_event(event, cx));
        };
        let drawn = |cx: &mut AsyncApp| {
            self.window.update(cx, |_, window, _| {
                window.frame_duration_snapshot().draw_duration_histogram.clone()
            })
        };
        let button = MouseButton::Left;
        let mut position = point(px(300.), px(300.));
        let down = MouseDownEvent { button, position, click_count: 1, ..Default::default() };
        tell(PlatformInput::MouseDown(down), cx);
        let (before, first) = (drawn(cx), self.seen(cx).map_or(0, |seen| seen.frames));
        let begun = Instant::now();
        let mut late = Duration::ZERO;
        while begun.elapsed() < Duration::from_millis(milliseconds) {
            position += point(px(1.3), px(0.2));
            let moved =
                MouseMoveEvent { position, pressed_button: Some(button), ..Default::default() };
            tell(PlatformInput::MouseMove(moved), cx);
            let asked = Instant::now();
            pause(cx, 8).await;
            late = late.max(asked.elapsed().saturating_sub(Duration::from_millis(8)));
        }
        let took = begun.elapsed().as_secs_f64();
        let Some(seen) = self.seen(cx) else { return };
        let frames = seen.frames - first;
        let mut times = seen.took[seen.took.len().saturating_sub(frames)..].to_vec();
        times.sort();
        if times.is_empty() {
            report.push_str("  nothing was drawn while it turned\n");
            return;
        }
        let _ = write!(
            report,
            "  {name}: {:.0} pictures a second, {:.1} ms each, {:.1} for 95 in 100, at {:.0}% of \
             its size; the window held {:.1} ms at most",
            frames as f64 / took,
            ms(times[times.len() / 2]),
            ms(times[times.len() * 95 / 100]),
            seen.share * 100.0,
            ms(late)
        );
        if let (Ok(mut all), Ok(before)) = (drawn(cx), before) {
            let _ = all.subtract(&before);
            let at = |quantile| all.value_at_quantile(quantile) as f64 / 1e6;
            let _ = write!(
                report,
                "; {} frames of it, {:.2} ms each, {:.2} at most",
                all.len(),
                at(0.5),
                at(1.0)
            );
        }
        report.push('\n');
        tell(PlatformInput::MouseUp(MouseUpEvent { button, position, ..Default::default() }), cx);
    }
}
