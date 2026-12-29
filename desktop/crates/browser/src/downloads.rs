//! The browser's downloads this run (Swift's `BrowserDownloads` and
//! `BrowserDownloadBar`): a file goes to the Downloads folder — or where the
//! person says, `browser.downloadsAsk` — under a name made safe and unique,
//! marked as from the internet and never opened. One an agent's step
//! started is asked first. The newest shows under the page: its name, how
//! far it is, Show in Finder, Cancel or close. Memory only.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, IntoElement, Window, div, prelude::*, px};
use overterm_browser::downloads::{self, State};
use overterm_browser::url::Url;
use overterm_platform::openers::{Openers, REVEALS};
use overterm_webview::Download;
use overterm_window::{Icon, button};

use crate::column::{Column, now};

/// Where the column's files go, from the app.
#[derive(Clone, Debug)]
pub struct Files {
    /// History's file: the app's support folder's, an isolated run's own.
    pub history: PathBuf,
    /// What sites may use, every profile's: the same folder's.
    pub permissions: PathBuf,
    /// Where Shields' lists are compiled to, once.
    pub content_rules: PathBuf,
    /// Where downloads go.
    pub downloads: PathBuf,
    /// What shows a file in its folder.
    pub openers: Openers,
}

/// A download as the column keeps it: its page and the page's number for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Running {
    pub page: u64,
    pub id: u64,
}

fn host_of(address: Option<&str>) -> String {
    address.and_then(Url::parse).and_then(|it| it.host()).unwrap_or_else(|| "a file".to_owned())
}

impl Column {
    /// What a page's download said.
    pub(crate) fn downloaded(
        &mut self,
        page: u64,
        event: Download,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            Download::Began { id, source } => {
                self.next_download += 1;
                let mine = self.next_download;
                self.running_downloads.insert(mine, Running { page, id });
                let from_agent = self.driven(page);
                self.downloads.begin(mine, source.as_deref(), from_agent);
                let said = format!("Download started: {}", host_of(source.as_deref()));
                self.log(page, "info", &said);
            }
            Download::Named { id, suggested, address } => {
                let Some(mine) = self.download_of(page, id) else { return };
                let Some(item) = self.downloads.get_mut(mine) else { return };
                let from = address.as_deref().or(item.source.as_deref()).and_then(Url::parse);
                item.name = downloads::safe_name(&suggested, from.as_ref());
                if item.from_agent {
                    self.asking_download = Some(mine);
                } else {
                    self.place_download(mine, window, cx);
                }
            }
            Download::Finished { id } => {
                let Some(mine) = self.download_of(page, id) else { return };
                self.running_downloads.remove(&mine);
                self.downloads.finished(mine);
                if let Some(item) = self.downloads.get(mine) {
                    let folder = item
                        .destination
                        .as_deref()
                        .and_then(Path::parent)
                        .and_then(Path::file_name)
                        .map_or_else(
                            || "Downloads".to_owned(),
                            |it| it.to_string_lossy().into_owned(),
                        );
                    let said = format!("Downloaded {} to {folder}", item.name);
                    self.log(page, "info", &said);
                }
            }
            Download::Failed { id, error } => {
                let Some(mine) = self.download_of(page, id) else { return };
                self.running_downloads.remove(&mine);
                if self.asking_download == Some(mine) {
                    self.asking_download = None;
                }
                if let Some(error) = &error {
                    self.log(page, "error", &format!("Download failed: {error}"));
                }
                self.downloads.failed(mine, error);
            }
        }
        cx.notify();
    }

    fn download_of(&self, page: u64, id: u64) -> Option<u64> {
        self.running_downloads.iter().find(|(_, it)| **it == Running { page, id }).map(|it| *it.0)
    }

    fn log(&mut self, page: u64, level: &str, words: &str) {
        if let Some(shown) = self.views.get_mut(&page) {
            shown.console.log(level, words, false, now());
        }
    }

    /// Its place: the Downloads folder, under a name nothing has there yet; or
    /// where the person says.
    fn place_download(&mut self, mine: u64, _: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.downloads.get(mine).map(|it| it.name.clone()) else { return };
        let Some(folder) = self.files.as_ref().map(|it| it.downloads.clone()) else {
            self.answer_download(mine, None);
            return;
        };
        if (self.wishes)(cx).downloads_ask {
            let asked = cx.prompt_for_new_path(&folder, Some(&name));
            cx.spawn(async move |this, cx| {
                let to = asked.await.ok().and_then(Result::ok).flatten();
                let _ = this.update(cx, |this, cx| {
                    // Replacing what is there was asked about by the system's own sheet.
                    if let Some(to) = &to {
                        let _ = std::fs::remove_file(to);
                    }
                    this.answer_download(mine, to);
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let _ = std::fs::create_dir_all(&folder);
        let to = downloads::unique(&name, &folder, |it| it.symlink_metadata().is_ok());
        self.answer_download(mine, Some(to));
    }

    /// The page told where its download goes, or that it doesn't.
    fn answer_download(&mut self, mine: u64, to: Option<PathBuf>) {
        let Some(running) = self.running_downloads.get(&mine).copied() else { return };
        match &to {
            Some(to) => self.downloads.going(mine, to.clone()),
            None => self.downloads.cancelled(mine),
        }
        if let Some(view) = self.views.get(&running.page).and_then(|it| it.view.as_ref()) {
            view.place_download(running.id, to.as_deref());
        }
    }

    /// The person answers an agent's download.
    fn allow_download(&mut self, allow: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mine) = self.asking_download.take() else { return };
        if allow {
            self.place_download(mine, window, cx);
        } else {
            self.answer_download(mine, None);
        }
        cx.notify();
    }

    /// How far each going one is, read with the page.
    pub(crate) fn read_downloads(&mut self) -> bool {
        let mut changed = false;
        let going: Vec<(u64, Running)> =
            self.running_downloads.iter().map(|(a, b)| (*a, *b)).collect();
        for (mine, running) in going {
            let Some(view) = self.views.get(&running.page).and_then(|it| it.view.as_ref()) else {
                continue;
            };
            if let Some(fraction) = view.download_progress(running.id) {
                let before = self.downloads.get(mine).map(|it| it.fraction);
                self.downloads.progressed(mine, fraction);
                changed |= before != self.downloads.get(mine).map(|it| it.fraction);
            }
        }
        changed
    }

    /// A page closed: what it downloaded ends with it.
    pub(crate) fn downloads_gone(&mut self, page: u64) {
        let gone: Vec<u64> = self
            .running_downloads
            .iter()
            .filter(|(_, it)| it.page == page)
            .map(|it| *it.0)
            .collect();
        for mine in gone {
            self.running_downloads.remove(&mine);
            self.downloads.cancelled(mine);
            if self.asking_download == Some(mine) {
                self.asking_download = None;
            }
        }
    }

    fn cancel_or_close(&mut self, mine: u64, cx: &mut Context<Self>) {
        if let Some(running) = self.running_downloads.remove(&mine) {
            self.downloads.cancelled(mine);
            if let Some(view) = self.views.get(&running.page).and_then(|it| it.view.as_ref()) {
                view.cancel_download(running.id);
            }
        }
        if self.asking_download == Some(mine) {
            self.asking_download = None;
        }
        self.downloads.dismiss(mine);
        cx.notify();
    }

    fn reveal_download(&self, mine: u64, cx: &mut Context<Self>) {
        let Some(path) = self.downloads.get(mine).and_then(|it| it.destination.clone()) else {
            return;
        };
        let Some(openers) = self.files.as_ref().map(|it| it.openers.clone()) else { return };
        // It blocks on the system: never on this thread.
        cx.background_spawn(async move {
            if path.exists() {
                let _ = openers.reveal(&path);
            }
        })
        .detach();
    }

    /// The downloads of this run, the newest last.
    #[cfg(test)]
    pub(crate) fn downloads(&self) -> &[downloads::Item] {
        self.downloads.items()
    }

    /// Over the page: an agent's step started a download, for the person to allow.
    pub(crate) fn download_band(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let mine = self.asking_download?;
        let item = self.downloads.get(mine)?;
        let theme = &self.theme;
        let pill = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px(px(10.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(theme.border)
                .child(label)
        };
        let words = format!(
            "An agent’s step wants to download “{}” from {}.",
            item.name,
            host_of(item.source.as_deref())
        );
        let band = div()
            .id("agent download")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.0))
            .p(px(10.0))
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.tab)
            .text_size(px(12.0))
            .child(div().flex_1().child(words))
            .child(pill("download deny", "Don't Allow").on_click(
                cx.listener(|this, _, window, cx| this.allow_download(false, window, cx)),
            ))
            .child(pill("download allow", "Download").on_click(
                cx.listener(|this, _, window, cx| this.allow_download(true, window, cx)),
            ));
        Some(band.into_any_element())
    }

    /// Under the page: the newest download.
    pub(crate) fn download_bar(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let item = self.downloads.newest()?;
        let theme = &self.theme;
        let mine = item.id;
        let done = item.state == State::Done;
        let reveal = div()
            .id("download reveal")
            .flex_none()
            .px(px(8.0))
            .py(px(2.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .when(!done, |it| it.opacity(0.4))
            .when(done, |it| {
                it.hover(|it| it.bg(theme.row_hovered))
                    .on_click(cx.listener(move |this, _, _, cx| this.reveal_download(mine, cx)))
            })
            .child(format!("Show in {REVEALS}"));
        let close = button("download close", Icon::CLOSE, px(20.0), "Cancel or close", theme)
            .on_click(cx.listener(move |this, _, _, cx| this.cancel_or_close(mine, cx)));
        let bar = item.is_going().then(|| {
            div().flex_none().w(px(90.0)).h(px(4.0)).rounded(px(2.0)).bg(theme.border).child(
                div().h_full().rounded(px(2.0)).bg(theme.accent).w(px(90.0 * item.fraction as f32)),
            )
        });
        let row = div()
            .id("downloads")
            .debug_selector(|| "browser downloads".to_owned())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(32.0))
            .px(px(10.0))
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.tab)
            .child(div().text_size(px(12.0)).text_color(theme.text2).child("↓"))
            .child(
                div()
                    .min_w_0()
                    .flex_shrink(1.0)
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(px(12.0))
                    .child(item.name.clone()),
            )
            .child(
                div().flex_none().text_size(px(11.0)).text_color(theme.text2).child(item.status()),
            )
            .children(bar)
            .child(div().flex_1())
            .child(reveal)
            .child(close);
        Some(row.into_any_element())
    }
}
