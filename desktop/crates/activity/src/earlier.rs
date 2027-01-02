//! What an earlier run of the app left behind, and what that one stopped and
//! nobody has let go on: asked about in the window's corner, once the app has
//! started. Nothing is ended or resumed without a yes, and what was answered is
//! written down, so that nobody is asked about the same twice.

use std::collections::HashSet;
use std::time::Duration;

use futures::channel::oneshot;
use gpui::{App, AsyncApp, PromptLevel, Window, WindowHandle};
use overterm_activity::left_behind::{AtLaunch, Found};
use overterm_activity::owner::Owners;
use overterm_activity::page::Section;
use overterm_activity::process::{Id, Status};
use overterm_activity::signal::Aim;
use overterm_activity::text::{count, displayed};
use overterm_window::{Question, Workspace, windows};

use crate::links::with_page;
use crate::reads::Reads;

/// How often it is looked whether the corner is free, or a window there.
const AGAIN: Duration = Duration::from_secs(2);
/// So many names a question has.
const NAMED: usize = 8;

const SHOW: &str = "Show";
const LEAVE: &str = "Leave Running";
const RESUME: &str = "Resume";
const STOPPED: &str = "Leave Stopped";

impl Reads {
    /// Asks, `after` the app has started; the windows and their shells come first.
    pub fn asks_about_an_earlier_run(
        &self,
        after: Duration,
        is_on: impl Fn(&App) -> bool + 'static,
        cx: &mut App,
    ) {
        let reads = self.clone();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(after).await;
            if cx.update(|cx| is_on(cx)) {
                reads.asks_about_stopped(cx).await;
                reads.asks_about_left(cx).await;
            }
        })
        .detach();
    }

    async fn asks_about_stopped(&self, cx: &mut AsyncApp) {
        // Its file may be at work at a first try.
        for _ in 0..3 {
            if self.whole(cx).await.is_none() {
                return;
            }
            if cx.update(|cx| self.holding.read(cx).is_restored()) {
                break;
            }
            cx.background_executor().timer(AGAIN).await;
        }
        let stopped = cx.update(|cx| self.holding.read(cx).still_stopped());
        let Some((first, name)) = stopped.first() else { return };
        let title = match stopped.len() {
            1 => format!("Activity stopped “{}” before Overterm ended", displayed(name)),
            all => format!("Activity stopped {all} processes before Overterm ended"),
        };
        let mut words: Vec<String> = match stopped.len() {
            1 => vec![format!("pid {}", first.pid)],
            _ => stopped.iter().take(NAMED).map(|it| line(&it.1, it.0)).collect(),
        };
        words.extend(
            (stopped.len() > NAMED).then(|| format!("…and {} more", stopped.len() - NAMED)),
        );
        words.push("They are still stopped, and nobody else lets them go on.".to_owned());
        let question = Question {
            title: title.into(),
            words: words.join("\n").into(),
            answers: vec![RESUME.into(), STOPPED.into()],
        };
        let Some((window, Some(answer))) = ask(question, cx).await else { return };
        let ids: HashSet<Id> = stopped.iter().map(|it| it.0).collect();
        self.answered(ids.iter().copied(), cx);
        if answer != 0 {
            return;
        }
        // As it is by now: one that somebody else let go on is let alone.
        let Some(now) = self.whole(cx).await else { return };
        let is_stopped =
            |id: &Id| now.0.table.get(*id).is_some_and(|it| it.status == Status::Stopped);
        let ids = ids.into_iter().filter(is_stopped).collect();
        let failed = cx.update(|cx| self.let_go(&ids, cx)).await;
        if !failed.is_empty() {
            let lines = failed
                .iter()
                .map(|(pid, name, why)| displayed(&format!("{name} (pid {pid}): {why}")));
            let lines = lines.collect::<Vec<_>>().join("\n");
            let title = count(failed.len(), "process wasn’t resumed", "processes weren’t resumed");
            let told = window.update(cx, |_, window, cx| {
                window.prompt(PromptLevel::Warning, &title, Some(&lines), &["OK"], cx)
            });
            if let Ok(read) = told {
                let _ = read.await;
            }
        }
    }

    async fn asks_about_left(&self, cx: &mut AsyncApp) {
        let Some((snapshot, context)) = self.whole(cx).await else { return };
        let reading = cx.background_executor().spawn(async move {
            let owners = Owners::of(&snapshot, &context);
            AtLaunch::of(&snapshot, &owners)
        });
        let found = reading.await;
        let found = cx.update(|cx| {
            let holding = self.holding.read(cx);
            found.without(|it| holding.is_known(it))
        });
        if found.is_empty() {
            return;
        }
        let stops: Vec<&Found> = found.all().filter(|it| it.stops).collect();
        let stop = (!stops.is_empty()).then(|| format!("Stop {}…", stops.len()).into());
        let answers: Vec<_> = stop.into_iter().chain([SHOW.into(), LEAVE.into()]).collect();
        let last = answers.len() - 1;
        let question = Question {
            title: displayed(&found.title()).into(),
            words: displayed_lines(&found.detail()).into(),
            answers,
        };
        // Set aside: at the next start, then.
        let Some((window, Some(answer))) = ask(question, cx).await else { return };
        self.answered(found.all().map(|it| it.id), cx);
        if answer == last {
            return;
        }
        let stops = (answer == 0 && !stops.is_empty()).then(|| {
            let all = stops.into_iter();
            all.map(|it| (Aim::new(it.id, it.path.clone()), it.name.clone())).collect()
        });
        let _ = window.update(cx, |_, window, cx| {
            with_page(window, cx, move |page, window, cx| {
                page.go(Section::LeftBehind, cx);
                // It reads them again and asks, and reads them again after the yes.
                if let Some(all) = stops {
                    page.stop_these(all, window, cx);
                }
            });
        });
    }

    fn answered(&self, ids: impl IntoIterator<Item = Id>, cx: &mut AsyncApp) {
        let known = |it: &mut crate::Holding| it.answer(ids);
        cx.update(|cx| self.holding.update(cx, |it, cx| it.changes(cx, known)));
    }
}

fn line(name: &str, id: Id) -> String {
    displayed(&format!("{name} (pid {})", id.pid))
}

fn displayed_lines(all: &str) -> String {
    all.lines().map(displayed).collect::<Vec<_>>().join("\n")
}

/// Asks in the window in front, once nothing else is asked there. A question of
/// somebody else's that takes its place, or a window that closes, is waited out.
/// None once no window is left.
async fn ask(
    question: Question,
    cx: &mut AsyncApp,
) -> Option<(WindowHandle<Workspace>, Option<usize>)> {
    loop {
        let window = cx.update(|cx| {
            let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
            front.or_else(|| windows(cx).into_iter().next())
        })?;
        let (says, answer) = oneshot::channel();
        let question = question.clone();
        let asked = window.update(cx, |it, window: &mut Window, cx| {
            if it.question().is_none() {
                let answered = move |answer: Option<usize>| {
                    let _ = says.send(answer);
                };
                it.ask_corner(question, |_, answer, _, _| answered(answer), window, cx);
            }
        });
        if asked.is_ok()
            && let Ok(answer) = answer.await
        {
            return Some((window, answer));
        }
        cx.background_executor().timer(AGAIN).await;
    }
}
