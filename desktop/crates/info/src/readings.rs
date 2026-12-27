//! The computer read, for views.

use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, AppContext as _, Entity, Task};
use overterm_activity::command::Masker;
use overterm_activity::sampler::Sampler;

/// One for the app. It notifies whoever observes it of each reading.
pub struct Readings {
    sampler: Sampler,
    _hearing: Task<()>,
}

impl Readings {
    /// Of this computer. Nothing is read until somebody wants it.
    pub fn new(cx: &mut App) -> Entity<Self> {
        Self::made(cx, |wake| Sampler::new(Arc::new(Mask), wake))
    }

    /// Of whatever `make` has: it is given what to call after each reading.
    pub fn made(
        cx: &mut App,
        make: impl FnOnce(Box<dyn Fn() + Send + Sync>) -> Sampler,
    ) -> Entity<Self> {
        // One that isn't heard yet is as good as two.
        let (tell, mut told) = mpsc::channel(1);
        let sampler = make(Box::new(move || drop(tell.clone().try_send(()))));
        cx.new(|cx| Self {
            sampler,
            _hearing: cx.spawn(async move |this, cx| {
                while told.next().await.is_some() {
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            }),
        })
    }

    pub fn sampler(&self) -> &Sampler {
        &self.sampler
    }
}

/// Other programs' command lines and titles, without what is secret in them.
pub struct Mask;

impl Masker for Mask {
    fn words(&self, words: &[String]) -> Vec<String> {
        overterm_masking::arguments::mask_arguments(words)
    }

    fn text(&self, text: &str) -> String {
        overterm_masking::scrub(&overterm_masking::url::without_credentials(text)).into_owned()
    }
}
