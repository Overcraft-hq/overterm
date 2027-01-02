//! The checkout's chart against the release that it installs, and the release upgraded by it:
//! what the checkout's panel has the page do.
//!
//! The chart is rendered by the person's own `helm`, here, and what differs is shown masked.
//! An upgrade begins with that anew, and is then asked and run as all that runs in a tab is
//! ([`running`](crate::running)).

use std::rc::Rc;
use std::time::Duration;

use gpui::{Context as Cx, Window};
use overterm_kube::change::READ_ONLY;
use overterm_kube::tab::Runs;
use overterm_kube::tab::chart::{Chart, Rendered};
use overterm_kube_rows::discovery::{Discovery, Served};
use overterm_window::Confirmation;

use crate::changing::BUSY;
use crate::compare::Compared;
use crate::going::Going;
use crate::page::{Over, Page};

/// What is asked for, and whether an upgrade is to follow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Charting {
    pub chart: Chart,
    pub upgrades: bool,
}

/// The page may read what a cluster serves first. It looks so often, and for so long.
const LOOKS: Duration = Duration::from_millis(50);
const AT_MOST: u32 = 1_200;
const READS: &str = "Rendering the checkout's chart with the release's values…";

impl Page {
    /// Goes there, and does something once it is there. Nothing where it doesn't arrive: the
    /// person went elsewhere, or keeps what they were at.
    pub fn go_and(
        &mut self,
        going: Going,
        window: &mut Window,
        cx: &mut Cx<Self>,
        does: impl FnOnce(&mut Self, &mut Window, &mut Cx<Self>) + 'static,
    ) {
        let context = going.context.clone();
        self.go_to(going.clone(), cx);
        self.arriving = Some(cx.spawn_in(window, async move |this, cx| {
            for _ in 0..AT_MOST {
                let stands = this.update(cx, |this, _| {
                    let is_on_its_way = this.going.as_ref() == Some(&going);
                    let is_there = this
                        .looks
                        .as_ref()
                        .is_some_and(|it| it.context.name == context && it.discovery.is_some());
                    (is_on_its_way, is_there && this.going.is_none())
                });
                match stands {
                    Ok((_, true)) => {
                        let _ = this.update_in(cx, does);
                        return;
                    }
                    Ok((true, _)) => cx.background_executor().timer(LOOKS).await,
                    _ => return,
                }
            }
        }));
    }

    /// Reads the release's newest record, so it is for a press and for nothing else.
    pub fn compares_chart(&mut self, it: Charting, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(looks) = self.looks.as_ref() else { return };
        if it.upgrades && !looks.context.is_writable() {
            return self.say(READ_ONLY, cx);
        }
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        let asks = |title: &str| Confirmation {
            title: "Read this release's values to compare its chart?".into(),
            scope: Some(title.to_owned().into()),
            is_grave: true,
            lines: vec![
                "Helm keeps them in a Secret: they are read once, given to helm template on its \
                 stdin, compared masked, and dropped. They are never written or kept."
                    .into(),
                "Asked once per production context until the app ends.".into(),
            ],
            button: "Read and Compare".into(),
            ..Confirmation::default()
        };
        self.once_asked_by(asks, window, cx, move |this, window, cx| this.renders(it, window, cx));
    }

    fn renders(&mut self, it: Charting, window: &mut Window, cx: &mut Cx<Self>) {
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        let ways = self.clusters.read(cx).ways().cloned();
        let Some((looks, ways)) = self.looks.as_ref().filter(|_| self.is_shown).zip(ways) else {
            return;
        };
        let context = looks.context.name.clone();
        let served: &[Served] = looks.discovery.as_ref().map_or(&[], Discovery::kinds);
        let reads = ways.renders(&looks.context, it.chart.clone(), served);
        let reads = cx.background_executor().spawn(reads);
        let title = format!("Helm {}: the checkout's chart", it.chart.release);
        self.over = Some(Over::Compared(Compared::of_chart(title, READS, it.clone())));
        self.says = None;
        cx.notify();
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let rendered = reads.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.changing = None;
                cx.notify();
                let is_same = this.looks.as_ref().is_some_and(|it| it.context.name == context);
                let Some(Over::Compared(shown)) = this.over.as_mut().filter(|_| is_same) else {
                    return;
                };
                if shown.chart.as_ref() != Some(&it) {
                    return;
                }
                let rendered = match rendered {
                    Ok(rendered) => rendered,
                    Err(why) => return shown.came = Some(Err(why)),
                };
                shown.note = note(&rendered).into();
                shown.came = Some(Ok(Rc::new(rendered.differs().lines.clone())));
                if it.upgrades {
                    let runs = Runs::Upgrade(Box::new(rendered));
                    this.wants_to_run(runs, Vec::new(), window, cx);
                }
            });
        }));
    }
}

fn note(it: &Rendered) -> String {
    let (called, revision) = (it.called(), it.revision());
    let called = if called.is_empty() { "the chart" } else { called };
    let differs = it.differs();
    let secrets = match differs.secrets {
        0 => "",
        _ => " Secrets' values are masked: (before) and (after) where one isn't the same.",
    };
    format!(
        "{} helm template of {called} with revision {revision}'s values, rendered here with no \
         cluster asked, against what revision {revision} has. Hooks aren't in it.{secrets}",
        differs.said()
    )
}
