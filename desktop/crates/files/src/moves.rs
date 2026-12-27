//! A file or a folder beside itself once more, and while it is copied.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui::{Context, Task, Window};
use overterm_field::here;

use crate::disk;
use crate::panel::FilesPanel;

/// What takes no longer isn't spoken of.
const MOMENT: Duration = Duration::from_millis(400);

/// Something that is being copied.
pub(crate) struct Copying {
    /// What it is a copy of.
    pub name: String,
    pub stop: Arc<AtomicBool>,
    pub is_long: bool,
    _clock: Task<()>,
}

impl FilesPanel {
    /// Shows that something is being copied if that takes a while. What it gives is set
    /// when it is to end.
    pub fn show_copying(&mut self, path: &Path, cx: &mut Context<Self>) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        let own = stop.clone();
        let clock = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MOMENT).await;
            let _ = this.update(cx, |this, cx| {
                let copying = this.copying.iter_mut().find(|it| Arc::ptr_eq(&it.stop, &own));
                if let Some(copying) = copying {
                    copying.is_long = true;
                    cx.notify();
                }
            });
        });
        let name = disk::name_of(path).into_owned();
        self.copying.push(Copying { name, stop: stop.clone(), is_long: false, _clock: clock });
        stop
    }

    /// Has the disk copy something. None when the panel is gone.
    pub fn copying<R: Send + 'static>(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
        does: impl FnOnce(&AtomicBool) -> R + Send + 'static,
    ) -> Task<Option<R>> {
        let stop = self.show_copying(path, cx);
        let copied = cx.background_executor().spawn({
            let stop = stop.clone();
            async move { does(&stop) }
        });
        cx.spawn(async move |this, cx| {
            let copied = copied.await;
            let ended = this.update(cx, |this, cx| {
                this.copying.retain(|it| !Arc::ptr_eq(&it.stop, &stop));
                cx.notify();
            });
            ended.ok().map(|()| copied)
        })
    }

    /// A copy beside it, under the first name that is free.
    pub fn duplicate(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.failed = None;
        let path = path.to_owned();
        let copied = self.copying(&path, cx, {
            let path = path.clone();
            move |stop| disk::duplicate(&path, stop)
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(copied) = copied.await else { return };
            here::update(&this, cx, |this, _, cx| {
                if let Some(folder) = path.parent() {
                    this.tree.changed(folder);
                }
                match copied {
                    Ok(copy) => this.reveal(&copy, cx),
                    Err(why) => this.failed = Some(why),
                }
                this.read(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Its path without the links on the way to it.
    pub fn copy_real_path(&self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let found = cx.background_executor().spawn(async move { disk::real(&path) });
        cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            here::update(&this, cx, |this, window, cx| match found {
                Ok(path) => this.copy(path.to_string_lossy().into_owned(), window, cx),
                Err(why) => {
                    this.failed = Some(why);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
