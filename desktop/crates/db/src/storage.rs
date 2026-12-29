//! A storage connection's files in its console's place (Swift's
//! `StorageSession` and `StorageObjectView`): its buckets, a bucket's
//! folders and files under a prefix a page at a time, and a file chosen
//! shown — text and JSON from its first bytes, an image whole — as
//! `file_preview` says. Reads only: nothing here uploads, copies or deletes.

use std::sync::Arc;

use gpui::{
    AppContext as _, Context, Entity, Image, ImageFormat, Render, SharedString, Subscription, Task,
    Window, div, img, prelude::*, px,
};
use overterm_database::file_preview::{self, Kind as FileKind, Preview};
use overterm_database_drivers::Opened;
use overterm_database_http::storage::{Bucket, Listing, Metadata, Storage};
use overterm_window::{ChromeTheme, push};

use crate::session::{Session, State};

/// What a file chosen came to.
pub enum Shown {
    Reading,
    Text {
        text: String,
        truncated: bool,
        metadata: Metadata,
    },
    Image {
        image: Arc<Image>,
        metadata: Metadata,
    },
    /// Not previewed here: why.
    Not {
        why: String,
        metadata: Metadata,
    },
    Failed(String),
}

pub struct StorageView {
    session: Entity<Session>,
    theme: ChromeTheme,
    pub buckets: Vec<Bucket>,
    pub bucket: Option<String>,
    pub prefix: String,
    pub listing: Listing,
    pub error: Option<String>,
    /// The file shown, and what it came to.
    pub file: Option<(String, Shown)>,
    reading: Option<Task<()>>,
    opening: Option<Task<()>>,
    _hears: Subscription,
}

fn storage(opened: &Opened) -> Result<&Storage, String> {
    opened
        .driver
        .as_any()
        .and_then(|it| it.downcast_ref::<Storage>())
        .ok_or_else(|| "This connection isn't storage.".to_owned())
}

/// What `gpui` draws an image of this name as.
fn image_format(name: &str) -> Option<ImageFormat> {
    Some(match file_preview::path_extension(name).to_lowercase().as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "webp" => ImageFormat::Webp,
        "svg" => ImageFormat::Svg,
        "bmp" => ImageFormat::Bmp,
        "tif" | "tiff" => ImageFormat::Tiff,
        _ => return None,
    })
}

/// The part of a key under the prefix: a folder's or a file's own name.
pub fn under(key: &str, prefix: &str) -> String {
    key.strip_prefix(prefix).unwrap_or(key).to_owned()
}

/// The prefix one folder up: `a/b/` → `a/`, `a/` → ``.
pub fn parent(prefix: &str) -> String {
    let trimmed = prefix.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(at) => trimmed[..=at].to_owned(),
        None => String::new(),
    }
}

impl StorageView {
    pub fn new(session: Entity<Session>, theme: ChromeTheme, cx: &mut Context<Self>) -> Self {
        let hears = cx.observe(&session, |this, session, cx| {
            if session.read(cx).is_open() && this.buckets.is_empty() && this.opening.is_none() {
                this.read_buckets(cx);
            }
        });
        let mut view = Self {
            session,
            theme,
            buckets: Vec::new(),
            bucket: None,
            prefix: String::new(),
            listing: Listing::default(),
            error: None,
            file: None,
            reading: None,
            opening: None,
            _hears: hears,
        };
        view.start(cx);
        view
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        cx.notify();
    }

    pub fn is_reading(&self) -> bool {
        self.reading.is_some() || self.opening.is_some()
    }

    /// Connected first, where it isn't; then its buckets.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        let state = self.session.read(cx).state.clone();
        match state {
            State::Open => self.read_buckets(cx),
            State::Opening => {}
            State::Closed | State::Failed(_) => self.session.update(cx, |it, cx| it.open(cx)),
        }
    }

    fn read_buckets(&mut self, cx: &mut Context<Self>) {
        let Some(opened) = self.session.read(cx).opened() else { return };
        let work = cx.background_spawn(async move {
            storage(&opened)?.buckets().await.map_err(|it| it.to_string())
        });
        self.opening = Some(cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.opening = None;
                match answer {
                    Ok(buckets) => {
                        let first = buckets.first().map(|it| it.name.clone());
                        this.buckets = buckets;
                        if let (None, Some(first)) = (&this.bucket, first) {
                            this.open(first, String::new(), cx);
                        }
                    }
                    Err(why) => this.error = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// A bucket's prefix, from its first page.
    pub fn open(&mut self, bucket: String, prefix: String, cx: &mut Context<Self>) {
        (self.bucket, self.prefix) = (Some(bucket), prefix);
        self.listing = Listing::default();
        self.file = None;
        self.page(None, cx);
    }

    /// The next page, after where the last ended.
    pub fn more(&mut self, cx: &mut Context<Self>) {
        let next = self.listing.next.clone();
        if next.is_some() {
            self.page(next, cx);
        }
    }

    fn page(&mut self, after: Option<String>, cx: &mut Context<Self>) {
        let (Some(opened), Some(bucket)) = (self.session.read(cx).opened(), self.bucket.clone())
        else {
            return;
        };
        let prefix = self.prefix.clone();
        let work = cx.background_spawn(async move {
            storage(&opened)?
                .list(&bucket, &prefix, after.as_deref())
                .await
                .map_err(|it| it.to_string())
        });
        self.error = None;
        self.reading = Some(cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                match answer {
                    Ok(page) => {
                        this.listing.folders.extend(page.folders);
                        this.listing.objects.extend(page.objects);
                        this.listing.next = page.next;
                    }
                    Err(why) => this.error = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// A file shown: its head, then its first bytes, or all of it for an image.
    pub fn show(&mut self, key: String, cx: &mut Context<Self>) {
        let (Some(opened), Some(bucket)) = (self.session.read(cx).opened(), self.bucket.clone())
        else {
            return;
        };
        self.file = Some((key.clone(), Shown::Reading));
        let name = key.clone();
        let work = cx.background_spawn(async move {
            let storage = storage(&opened).map_err(|it| it.to_string())?;
            let metadata = storage.head(&bucket, &key).await.map_err(|it| it.to_string())?;
            let size = u64::try_from(metadata.size).unwrap_or(0);
            let kind = file_preview::kind(&key);
            if kind == FileKind::Image {
                let format = image_format(&key);
                if size > file_preview::FILE_LIMIT || format.is_none() {
                    let why = "An image this large, or of this kind, isn't shown here.".to_owned();
                    return Ok(Shown::Not { why, metadata });
                }
                let bytes = storage.read(&bucket, &key, None).await.map_err(|it| it.to_string())?;
                let image = Arc::new(Image::from_bytes(format.unwrap_or(ImageFormat::Png), bytes));
                return Ok(Shown::Image { image, metadata });
            }
            if kind.is_whole() {
                let why = "A PDF or a 3D model isn't shown here yet.".to_owned();
                return Ok(Shown::Not { why, metadata });
            }
            let limit = file_preview::TEXT_LIMIT;
            let range = (size > limit).then(|| (0, limit - 1));
            let data = if size == 0 {
                Vec::new()
            } else {
                storage.read(&bucket, &key, range).await.map_err(|it| it.to_string())?
            };
            let truncated = range.is_some();
            Ok(match file_preview::make(&key, &data, truncated) {
                Some(Preview::Text { text, truncated }) => {
                    Shown::Text { text, truncated, metadata }
                }
                // Rows read as text, until the table reads them.
                None => Shown::Text {
                    text: String::from_utf8_lossy(&data).into_owned(),
                    truncated,
                    metadata,
                },
                Some(_) => Shown::Not { why: "Not text: nothing to show.".into(), metadata },
            })
        });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let answer: Result<Shown, String> = work.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                if this.file.as_ref().is_some_and(|(it, _)| *it == name) {
                    let shown = answer.unwrap_or_else(Shown::Failed);
                    this.file = Some((name, shown));
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn file_view(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let theme = self.theme;
        let (key, shown) = self.file.as_ref()?;
        let said = |metadata: &Metadata| {
            let size = overterm_database::byte_count::file(metadata.size);
            let kind = metadata.content_type.clone().unwrap_or_default();
            format!("{size}  {kind}  {}", metadata.modified.clone().unwrap_or_default())
        };
        let (detail, body): (String, gpui::AnyElement) = match shown {
            Shown::Reading => {
                (String::new(), div().text_color(theme.text3).child("Reading…").into_any_element())
            }
            Shown::Failed(why) => (
                String::new(),
                div().text_color(theme.orange_text).child(why.clone()).into_any_element(),
            ),
            Shown::Not { why, metadata } => (
                said(metadata),
                div().text_color(theme.text3).child(why.clone()).into_any_element(),
            ),
            Shown::Image { image, metadata } => {
                (said(metadata), img(image.clone()).max_w_full().into_any_element())
            }
            Shown::Text { text, truncated, metadata } => {
                let mut detail = said(metadata);
                if *truncated {
                    detail.push_str("  · its first part");
                }
                (detail, div().font_family("monospace").child(text.clone()).into_any_element())
            }
        };
        Some(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(6.0))
                .p(px(10.0))
                .border_l_1()
                .border_color(theme.border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(key.clone()),
                        )
                        .child(push("Close", false, &theme).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.file = None;
                                cx.notify();
                            },
                        ))),
                )
                .child(div().text_color(theme.text3).child(detail))
                .child(div().id("file").flex_1().min_h_0().overflow_y_scroll().child(body))
                .into_any_element(),
        )
    }
}

impl Render for StorageView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let buckets = self.buckets.iter().map(|bucket| {
            let name = bucket.name.clone();
            let chosen = self.bucket.as_deref() == Some(name.as_str());
            push(name.clone(), chosen, &theme)
                .debug_selector({
                    let name = name.clone();
                    move || format!("bucket {name}")
                })
                .on_click(
                    cx.listener(move |this, _, _, cx| this.open(name.clone(), String::new(), cx)),
                )
        });
        let up = (!self.prefix.is_empty()).then(|| {
            push("↑ Up", false, &theme).debug_selector(|| "folder up".into()).on_click(cx.listener(
                |this, _, _, cx| {
                    let (bucket, prefix) = (this.bucket.clone(), parent(&this.prefix));
                    if let Some(bucket) = bucket {
                        this.open(bucket, prefix, cx);
                    }
                },
            ))
        });
        let place = format!("{}/{}", self.bucket.clone().unwrap_or_default(), self.prefix);
        let prefix = self.prefix.clone();
        let folders = self.listing.folders.iter().map(|folder| {
            let (bucket, wanted) = (self.bucket.clone(), folder.clone());
            div()
                .id(SharedString::from(format!("folder {folder}")))
                .debug_selector({
                    let folder = folder.clone();
                    move || format!("folder {folder}")
                })
                .flex()
                .gap(px(8.0))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .hover(|it| it.bg(theme.row_hovered))
                .cursor_pointer()
                .child(div().flex_1().min_w_0().child(format!("▸ {}", under(folder, &prefix))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(bucket) = bucket.clone() {
                        this.open(bucket, wanted.clone(), cx);
                    }
                }))
        });
        let chosen = self.file.as_ref().map(|(it, _)| it.clone());
        let files = self.listing.objects.iter().map(|object| {
            let key = object.key.clone();
            div()
                .id(SharedString::from(format!("file {key}")))
                .debug_selector({
                    let key = key.clone();
                    move || format!("file {key}")
                })
                .flex()
                .gap(px(8.0))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .when(chosen.as_deref() == Some(key.as_str()), |it| it.bg(theme.row_selected))
                .hover(|it| it.bg(theme.row_hovered))
                .cursor_pointer()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(under(&object.key, &prefix)),
                )
                .child(
                    div()
                        .text_color(theme.text3)
                        .child(overterm_database::byte_count::file(object.size)),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.show(key.clone(), cx)))
        });
        let more = (self.listing.next.is_some() && !self.is_reading()).then(|| {
            push("More", false, &theme)
                .debug_selector(|| "more files".into())
                .on_click(cx.listener(|this, _, _, cx| this.more(cx)))
        });
        let state = self.session.read(cx).state.clone();
        let said = match (&self.error, &state) {
            (Some(why), _) | (None, State::Failed(why)) => Some((why.clone(), true)),
            (None, State::Opening) => Some(("Connecting…".to_owned(), false)),
            _ if self.is_reading() && self.file.is_none() => Some(("Reading…".to_owned(), false)),
            _ if self.bucket.is_some()
                && self.listing.folders.is_empty()
                && self.listing.objects.is_empty() =>
            {
                Some(("Nothing here.".to_owned(), false))
            }
            _ => None,
        };
        let list = div()
            .id("files")
            .flex_1()
            .min_w(px(240.0))
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(folders)
            .children(files)
            .children(more);
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .child(div().flex().flex_wrap().items_center().gap(px(6.0)).children(buckets))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .children(up)
                    .child(div().text_color(theme.text3).child(place)),
            )
            .children(said.map(|(words, failed)| {
                div().text_color(if failed { theme.orange_text } else { theme.text3 }).child(words)
            }))
            .child(div().flex_1().min_h_0().flex().child(list).children(self.file_view(cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prefix_and_its_parent() {
        assert_eq!(parent("a/b/"), "a/");
        assert_eq!(parent("a/"), "");
        assert_eq!(parent(""), "");
        assert_eq!(under("logs/2026/a.csv", "logs/2026/"), "a.csv");
        assert_eq!(image_format("x.JPG"), Some(ImageFormat::Jpeg));
        assert_eq!(image_format("x.heic"), None);
    }
}
