//! What a pane costs when a program has filled it with images. On a Mac run it
//! with `MallocLargeCache=0`, or what was let go of still counts.

use super::{Diagnosis, Result, Shown, pause, scenes, usage};
use gpui::{AsyncApp, WindowKind};
use overterm_platform::process::Processes;
use overterm_terminal::{TerminalPane, TerminalSettings};
use std::fmt::Write as _;

/// A picture of a whole large window, and as many as the limit has room for.
const SIZE: (usize, usize) = (2560, 1600);
const COUNT: usize = 19;

impl Diagnosis {
    pub(super) async fn images(&self, cx: &mut AsyncApp) -> Result<()> {
        let shown = self
            .open((900., 560.), WindowKind::PopUp, cx, |window, cx| {
                TerminalPane::scripted(TerminalSettings::default(), window, cx)
            })
            .await?;
        pause(cx, 500).await;
        let mut report = String::new();
        self.weigh("an empty pane", &shown, &mut report, cx).await;
        for id in 1..=COUNT {
            let sent = image(id);
            shown.update(cx, |pane, window, cx| pane.feed(sent.as_bytes(), window, cx));
            pause(cx, 10).await;
        }
        self.weigh("none of them shown", &shown, &mut report, cx).await;
        let place = |id: usize| {
            let (col, row) = ((id - 1) % 5 * 16 + 1, (id - 1) / 5 * 6 + 1);
            format!("\x1b[{row};{col}H\x1b_Ga=p,i={id},c=15,r=5,C=1,q=2\x1b\\")
        };
        let show = |ids: std::ops::RangeInclusive<usize>, cx: &mut AsyncApp| {
            let placed: String = ids.map(place).collect();
            shown.update(cx, |pane, window, cx| pane.feed(placed.as_bytes(), window, cx));
        };
        show(1..=1, cx);
        self.weigh("one shown", &shown, &mut report, cx).await;
        show(2..=COUNT, cx);
        self.weigh("all shown", &shown, &mut report, cx).await;
        shown.update(cx, |pane, window, cx| pane.feed(b"\x1b[?1049h", window, cx));
        self.weigh("behind the other screen", &shown, &mut report, cx).await;
        shown.update(cx, |pane, window, cx| {
            let settings = TerminalSettings { image_bytes: 0, ..pane.settings().clone() };
            pane.apply(settings, window, cx);
        });
        self.weigh("with a limit of 0", &shown, &mut report, cx).await;
        print!("{report}");
        self.write("images.txt", &report)?;
        shown.close(cx);
        Ok(())
    }

    async fn weigh(&self, when: &str, shown: &Shown, report: &mut String, cx: &mut AsyncApp) {
        shown.draw(cx);
        pause(cx, 1500).await;
        shown.draw(cx);
        pause(cx, 1500).await;
        let held = cx.update(|cx| shown.pane.read(cx).memory().images);
        let resident = usage(&self.launch.processes, cx).await.1;
        let processes = self.launch.processes.clone();
        let whole = cx.background_executor().spawn(async move { footprint(&processes) }).await;
        let whole = whole.map_or_else(String::new, |whole| format!(", {whole} with its textures"));
        let _ = writeln!(
            report,
            "{when}: {:.0} MB in the terminal, {resident:.0} MB resident{whole}",
            held as f64 / 1e6
        );
    }
}

/// What the system counts against this program, the card's memory too, which
/// on a Mac is the same memory.
#[cfg(target_os = "macos")]
fn footprint(processes: &Processes) -> Option<String> {
    use overterm_platform::process::{Cancel, Command, Environment, Run};
    let command = Command::new("/usr/bin/footprint", Environment::empty())
        .arg(std::process::id().to_string());
    let finished = processes.run(Run::new(command), &Cancel::new()).ok()?;
    let said = String::from_utf8_lossy(&finished.stdout).into_owned();
    let mut words = said.split_once("Footprint: ")?.1.split_whitespace();
    Some(format!("{} {}", words.next()?, words.next()?))
}

#[cfg(not(target_os = "macos"))]
fn footprint(_: &Processes) -> Option<String> {
    None
}

/// Sent and not shown. No two rows are the same, for a system that packs
/// memory.
fn image(id: usize) -> String {
    let (wide, high) = SIZE;
    let mut state = id as u32 * 0x9e37_79b9;
    let mut pixels = Vec::with_capacity(wide * high * 4);
    for _ in 0..wide * high {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        pixels.extend((state | 0xff00_0000).to_le_bytes());
    }
    let data = scenes::base64(&pixels);
    let mut out = String::with_capacity(data.len() + data.len() / 100);
    let mut keys = format!("a=t,f=32,i={id},s={wide},v={high},q=2,");
    let mut chunks = data.as_bytes().chunks(4096).peekable();
    while let Some(chunk) = chunks.next() {
        let more = u8::from(chunks.peek().is_some());
        let _ = write!(out, "\x1b_G{keys}m={more};{}\x1b\\", String::from_utf8_lossy(chunk));
        keys.clear();
    }
    out
}
