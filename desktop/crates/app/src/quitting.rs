//! Quitting, with what was suspended from the Activity page asked about first:
//! once the app is gone nobody lets it go on.

use gpui::{App, AsyncApp, PromptLevel};
use overterm_activity::held::{AtQuit, Held};
use overterm_activity_page::Reads;
use overterm_window::{Workspace, windows};

/// Not from inside a window's own work.
pub fn quit(reads: &Reads, cx: &mut App) {
    let held = reads.held(cx);
    reads.leave_stopped(false, cx);
    if held == 0 {
        return overterm_window::quit(cx);
    }
    let reads = reads.clone();
    cx.spawn(async move |cx| {
        let Some(asked) = Held::at_quit(held) else { return };
        match ask(&asked, cx).await {
            Some(0) => {
                let failed = cx.update(|cx| reads.let_go(cx)).await;
                if let Some(asked) = Held::not_resumed(&failed) {
                    // Quit anyway is the second there.
                    if ask(&asked, cx).await != Some(1) {
                        return;
                    }
                }
            }
            Some(1) => cx.update(|cx| reads.leave_stopped(true, cx)),
            _ => return,
        }
        cx.update(overterm_window::quit);
    })
    .detach();
}

/// The number of the button; none where there is no window to ask in.
async fn ask(asked: &AtQuit, cx: &mut AsyncApp) -> Option<usize> {
    let answer = cx.update(|cx| {
        let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
        let window = front.or_else(|| windows(cx).first().copied())?;
        let ask = window.update(cx, |_, window, cx| {
            let (title, detail) = (&asked.title, Some(asked.detail.as_str()));
            window.prompt(PromptLevel::Warning, title, detail, asked.buttons, cx)
        });
        ask.ok()
    });
    answer?.await.ok()
}
