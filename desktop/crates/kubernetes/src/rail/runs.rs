//! Which commit runs, by the tags of the bound workloads' images: the checkout's git is asked
//! in the background, once for as long as neither the images nor the checkout are others.

use gpui::{AppContext as _, Context as Cx, Task};
use overterm_git::program::Git;
use overterm_kube_gitops::deployed::{Deployed, Tagged, answer};

use super::Rail;

#[derive(Default)]
pub struct Runs {
    /// What the answer is of, or what is being asked: `None` once the checkout is at
    /// something else.
    pub(super) of: Option<Vec<Tagged>>,
    pub answer: Option<Deployed>,
    pub(super) asking: Option<Task<()>>,
}

impl Rail {
    /// Asks which commit runs, if that isn't known.
    pub(super) fn ask_what_runs(&mut self, cx: &mut Cx<Self>) {
        let Some((place, stands)) = self.stands_now() else { return };
        // Those that fail come first in the panel, and that changes by itself.
        let mut lines: Vec<_> = self.lines.workloads.iter().collect();
        lines.sort_by(|a, b| (&a.name, &a.kind).cmp(&(&b.name, &b.kind)));
        if lines.is_empty() {
            // Still to come, or gone: the next that are there are asked about.
            return;
        }
        let images = lines.iter().flat_map(|it| it.images.iter().map(|image| (&it.name, image)));
        let images: Vec<_> = images.filter_map(|(name, it)| Tagged::of(name, it)).collect();
        if self.reaches.runs.of.as_ref() == Some(&images) {
            return;
        }
        let platform = self.clusters.read(cx).platform().clone();
        let (processes, known) = (self.processes.clone(), self.reaches.known.clone());
        let of = images.clone();
        let answered = cx.background_spawn(async move {
            let git = Git::new(&processes, &platform.environment())?;
            let run = super::reach::asker(&git, &place.checkout.root, &known);
            Some(answer(&of, &place.checkout, &stands, &run))
        });
        let runs = &mut self.reaches.runs;
        runs.of = Some(images);
        runs.asking = Some(cx.spawn(async move |this, cx| {
            let answer = answered.await;
            let _ = this.update(cx, |this, cx| {
                this.reaches.runs.asking = None;
                this.reaches.runs.answer = answer;
                cx.notify();
            });
        }));
    }
}
