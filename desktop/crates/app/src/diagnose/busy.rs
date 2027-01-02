//! Two panes full of output side by side and a long table scrolled beside
//! them: whether all of it keeps the screen's rate.

use super::{Diagnosis, Result, Shown, pause, scenes, usage};
use gpui::{
    AppContext as _, AsyncApp, Context, Entity, Focusable as _, IntoElement, ParentElement as _,
    Render, Styled as _, UniformListScrollHandle, Window, WindowKind, div, px, rgb, uniform_list,
};
use overterm_terminal::{TerminalPane, TerminalSettings};
use std::cell::OnceCell;
use std::fmt::Write as _;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long is measured, and how long it runs before.
const MEASURED: Duration = Duration::from_secs(8);
const KEYS: usize = 80;
const BEFORE: u64 = 2000;
const ROWS: usize = 100_000;
/// Down for this long, then up again.
const TURN: f32 = 4.0;
/// Pixels a second, about what a hand's quick scrolling does.
const SPEED: f32 = 2400.0;

struct Busy {
    panes: [Entity<TerminalPane>; 2],
    scroll: UniformListScrollHandle,
    begun: Instant,
    /// When each frame began to be made.
    frames: Vec<Instant>,
}

impl Render for Busy {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        window.request_animation_frame();
        self.frames.push(Instant::now());
        let along = self.begun.elapsed().as_secs_f32() % (TURN * 2.0);
        let down = if along < TURN { along } else { TURN * 2.0 - along };
        let handle = self.scroll.0.borrow().base_handle.clone();
        handle.set_offset(gpui::point(px(0.0), px(-(down * SPEED).round())));
        let rows = uniform_list("table", ROWS, |range, _, _| range.map(row).collect::<Vec<_>>())
            .track_scroll(&self.scroll)
            .size_full();
        let part = || div().h_full().flex_1().min_w_0().overflow_hidden();
        div()
            .size_full()
            .flex()
            .gap(px(8.0))
            .bg(rgb(0x1e_2127))
            .text_color(rgb(0xd7_dae0))
            .text_size(px(12.0))
            .children(self.panes.iter().map(|pane| part().child(pane.clone())))
            .child(part().child(rows))
    }
}

/// As a list of containers or pods has: a mark, names, numbers.
fn row(at: usize) -> impl IntoElement {
    let cell = |wide: f32, text: String| div().w(px(wide)).flex_none().truncate().child(text);
    let marks = [0x98_c379, 0xe5_c07b, 0xe0_6c75];
    div()
        .h(px(24.0))
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(8.0))
        .bg(rgb(if at.is_multiple_of(2) { 0x1e_2127 } else { 0x24_272e }))
        .child(div().size(px(8.0)).rounded_full().bg(rgb(marks[at % marks.len()])))
        .child(cell(150.0, format!("service-{at:06}-worker")))
        .child(cell(60.0, "Running".into()))
        .child(cell(50.0, format!("{:.1}%", (at * 37 % 1000) as f32 / 10.0)))
        .child(cell(60.0, format!("{} MB", at * 131 % 4096)))
        .child(cell(40.0, format!("{}m", at % 60)))
}

impl Diagnosis {
    pub(super) async fn busy(&self, cx: &mut AsyncApp) -> Result<()> {
        let home = self.home()?;
        std::fs::write(home.join("dense.txt"), scenes::dense())
            .map_err(|error| error.to_string())?;
        let options = Self::options((1500., 860.), WindowKind::PopUp, cx);
        let launch = self.launch.clone();
        let made = Rc::new(OnceCell::new());
        let place = Rc::clone(&made);
        let opened = cx.update(|cx| {
            cx.open_window(options, move |window, cx| {
                crate::appearance::true_colors(window);
                let mut pane = || {
                    let settings = TerminalSettings::default();
                    let pane = TerminalPane::open(launch.clone(), settings, window, cx);
                    let pane = pane.expect("a terminal");
                    pane.update(cx, TerminalPane::assume_focus);
                    pane
                };
                let panes = [pane(), pane()];
                window.focus(&panes[0].focus_handle(cx), cx);
                let scroll = UniformListScrollHandle::new();
                let busy = cx.new(|_| Busy {
                    panes: panes.clone(),
                    scroll,
                    begun: Instant::now(),
                    frames: Vec::new(),
                });
                let _ = place.set((panes, busy.clone()));
                busy
            })
        });
        let window = opened.await.map_err(|error| error.to_string())?.into();
        let (panes, busy) = made.get().cloned().ok_or("the window opened with nothing in it")?;
        let shown = panes.map(|pane| Shown { window, pane });
        pause(cx, 1500).await;
        for shown in &shown {
            shown.enter("exec /bin/sh", cx);
        }
        pause(cx, 500).await;
        for shown in &shown {
            shown.enter("while :; do cat dense.txt; done", cx);
        }
        pause(cx, BEFORE).await;

        let mut report = String::new();
        let screen = cx.update(|cx| {
            window.update(cx, |_, window, cx| {
                window.display(cx).and_then(|display| display.refresh_interval())
            })
        });
        let screen = screen.ok().flatten().ok_or("the screen doesn't say its rate")?;
        let _ = writeln!(report, "the screen: {:.0} frames/s at most", 1.0 / screen.as_secs_f64());
        let read = |cx: &mut AsyncApp| {
            let frames = window.update(cx, |_, window, _| window.frame_duration_snapshot());
            let shaped = cx.update(|cx| {
                shown.each_ref().map(|shown| {
                    let stats = shown.pane.read(cx).stats();
                    (stats.frames, stats.rows_shaped)
                })
            });
            frames.map(|frames| (frames, shaped)).map_err(|error| error.to_string())
        };
        let (before, shaped_before) = read(cx)?;
        let cpu = usage(&self.launch.processes, cx).await;
        let begun = Instant::now();
        pause(cx, MEASURED.as_millis() as u64).await;
        let wall = begun.elapsed().as_secs_f64();
        let after = usage(&self.launch.processes, cx).await;
        let (mut now, shaped) = read(cx)?;
        let seen = window.update(cx, |_, window, _| window.is_visible()).unwrap_or(false);
        if !seen {
            let _ = writeln!(report, "(nobody could see the window: it drew nothing)");
        }
        let _ = now.draw_duration_histogram.subtract(&before.draw_duration_histogram);
        let drawn = now.draw_duration_histogram.len();
        let _ = writeln!(
            report,
            "{:.1} frames/s, CPU {:.0}%, memory {:.0} MB",
            drawn as f64 / wall,
            (after.0 - cpu.0) / wall * 100.0,
            after.1
        );
        for ((frames, rows), (old_frames, old_rows)) in shaped.into_iter().zip(shaped_before) {
            let frames = frames - old_frames;
            let _ = writeln!(
                report,
                "  a pane: {:.1} frames/s, {:.1} rows shaped a frame",
                frames as f64 / wall,
                (rows - old_rows) as f64 / frames.max(1) as f64
            );
        }
        let drawing = &now.draw_duration_histogram;
        let at = |quantile| drawing.value_at_quantile(quantile) as f64 / 1e6;
        let drawing = [at(0.5), at(0.95), at(0.99), at(1.0)];
        let _ = writeln!(report, "a frame made in {}", parts(drawing));
        // GPUI counts these only for a window that is the active one.
        let ended = begun + Duration::from_secs_f64(wall);
        let mut every: Vec<f64> = cx.update(|cx| {
            let frames = &busy.read(cx).frames;
            let within = |at: &Instant| (begun..ended).contains(at);
            let frames: Vec<_> = frames.iter().copied().filter(within).collect();
            frames.windows(2).map(|two| (two[1] - two[0]).as_secs_f64() * 1e3).collect()
        });
        let late = screen.as_secs_f64() * 1e3 * 1.5;
        let missed = every.iter().filter(|took| **took > late).count();
        let _ = writeln!(
            report,
            "from a frame to the next {}; {missed} of {} missed the screen's turn",
            parts(quantiles(&mut every)),
            every.len()
        );
        let mut keys = self.keys(&shown[0], cx).await;
        let _ = writeln!(
            report,
            "from a key to its write {}, of {}",
            parts(quantiles(&mut keys)),
            keys.len()
        );
        print!("{report}");
        self.write("busy.txt", &report)?;
        // On a Mac a picture is taken of the window itself.
        self.picture(&shown[0], "busy", cx).await?;
        for shown in &shown {
            shown.control_c(cx);
        }
        shown[0].close(cx);
        Ok(())
    }

    /// How long a key takes from the moment it comes, when the interface may
    /// be making a frame, until the program has it.
    async fn keys(&self, shown: &Shown, cx: &mut AsyncApp) -> Vec<f64> {
        let mut took = Vec::new();
        for _ in 0..KEYS {
            let timer = cx.background_executor().timer(Duration::from_millis(43));
            let came = cx.background_executor().spawn(async move {
                timer.await;
                Instant::now()
            });
            let came = came.await;
            shown.keys("x", cx);
            for _ in 0..200 {
                let wrote = cx.update(|cx| shown.pane.read(cx).wrote_at());
                if let Some(wrote) = wrote.filter(|wrote| *wrote >= came) {
                    took.push((wrote - came).as_secs_f64() * 1e3);
                    break;
                }
                pause(cx, 1).await;
            }
        }
        took
    }
}

/// The middle, the 95th and 99th of a hundred, and the most.
fn quantiles(took: &mut [f64]) -> [f64; 4] {
    took.sort_by(f64::total_cmp);
    let last = took.len().saturating_sub(1) as f64;
    [0.5, 0.95, 0.99, 1.0].map(|part| took.get((last * part) as usize).copied().unwrap_or(f64::NAN))
}

fn parts([middle, most_of, nearly, most]: [f64; 4]) -> String {
    format!("{middle:.2} ms (p50), {most_of:.2} (p95), {nearly:.2} (p99), {most:.2} (most)")
}
