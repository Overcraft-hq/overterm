//! A screen where every cell is another icon: the most their drawing can cost.

use super::{Diagnosis, Result, pause, usage};
use gpui::{AsyncApp, WindowKind};
use overterm_terminal::{TerminalPane, TerminalSettings};
use std::fmt::Write as _;
use std::time::{Duration, Instant};

const MEASURED: Duration = Duration::from_secs(6);

/// `count` of them, each in one of many colours, all different while there are
/// enough.
fn full(cols: u16, count: usize) -> String {
    // Font Awesome's, the octicons and the material ones.
    let icons = ('\u{f000}'..='\u{f2ff}').chain('\u{f400}'..='\u{f533}');
    let icons: Vec<char> = icons.chain('\u{f0001}'..='\u{f1af0}').collect();
    let mut text = String::from("\x1b[H");
    for (at, icon) in icons.iter().cycle().take(count).enumerate() {
        if at > 0 && at % usize::from(cols) == 0 {
            text.push_str("\r\n");
        }
        let _ = write!(text, "\x1b[38;5;{}m{icon}", 16 + at % 216);
    }
    text + "\x1b[m\x1b[?25l"
}

impl Diagnosis {
    pub(super) async fn icons(&self, cx: &mut AsyncApp) -> Result<()> {
        let mut report = String::new();
        for (name, size) in [("icons-small", (820., 520.)), ("icons-large", (1920., 1080.))] {
            let shown = self
                .open(size, WindowKind::PopUp, cx, |window, cx| {
                    TerminalPane::scripted(TerminalSettings::default(), window, cx)
                })
                .await?;
            pause(cx, 1000).await;
            let grid = cx.update(|cx| shown.pane.read(cx).grid());
            let count = usize::from(grid.cols) * usize::from(grid.rows);
            let text = full(grid.cols, count);
            shown.update(cx, |pane, window, cx| pane.feed(text.as_bytes(), window, cx));
            let begun = Instant::now();
            shown.draw(cx);
            let first = begun.elapsed().as_secs_f64() * 1e3;
            pause(cx, 500).await;
            let histogram = |cx: &mut AsyncApp| {
                shown.window.update(cx, |_, window, _| {
                    window.frame_duration_snapshot().draw_duration_histogram.clone()
                })
            };
            let frames = |cx: &mut AsyncApp| cx.update(|cx| shown.pane.read(cx).stats().frames);
            let before = (histogram(cx), frames(cx), usage(&self.launch.processes, cx).await);
            let begun = Instant::now();
            while begun.elapsed() < MEASURED {
                let _ = shown.window.update(cx, |_, window, _| window.refresh());
                pause(cx, 2).await;
            }
            let wall = begun.elapsed().as_secs_f64();
            let after = (histogram(cx), frames(cx), usage(&self.launch.processes, cx).await);
            let _ = writeln!(
                report,
                "{name}, {}x{}: first drawn in {first:.1} ms; then {:.0} frames/s, CPU {:.0}%, \
                 memory {:.0} MB",
                grid.cols,
                grid.rows,
                (after.1 - before.1) as f64 / wall,
                (after.2.0 - before.2.0) / wall * 100.0,
                after.2.1
            );
            if let (Ok(mut all), Ok(drawn)) = (after.0, before.0) {
                let _ = all.subtract(&drawn);
                let at = |quantile| all.value_at_quantile(quantile) as f64 / 1e6;
                let [middle, nearly, most] = [0.5, 0.99, 1.0].map(at);
                let _ = writeln!(
                    report,
                    "  a frame made in {middle:.2} ms (median), {nearly:.2} (p99), {most:.2} (most)"
                );
            }
            self.picture(&shown, name, cx).await?;
            shown.close(cx);
        }
        print!("{report}");
        self.write("icons.txt", &report)
    }
}
