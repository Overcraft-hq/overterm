//! A storage connection's files in its console's place (Swift's
//! `StorageSession` and `StorageObjectView`): its buckets, a bucket's
//! folders and files under a prefix a page at a time, and a file chosen
//! shown — text and JSON from its first bytes, an image whole — as
//! `file_preview` says. And its writes, each asked as Swift asks
//! (`storage_ask`): files and folders uploaded, a file downloaded, renamed,
//! moved or copied on the server, deleted, a folder or a bucket made, a
//! link to share copied. Files and folders dropped on the list are uploaded
//! as picked ones are. A transfer is listed with its progress and its
//! Cancel. A read-only connection offers none of them.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{
    AppContext as _, Context, Entity, ExternalPaths, Focusable as _, Image, ImageFormat,
    PathPromptOptions, Render, SharedString, Subscription, Task, Window, div, img, prelude::*, px,
};
use overterm_database::file_preview::{self, Kind as FileKind, Preview};
use overterm_database::storage_copy;
use overterm_database_drivers::Opened;
use overterm_database_http::storage::{Bucket, Listing, Metadata, Storage};
use overterm_field::{Field, FieldEvent, here};
use overterm_net::Cancel;
use overterm_platform::Platform;
use overterm_platform::openers::REVEALS;
use overterm_window::{ChromeTheme, Confirmation, push};

use crate::storage_ask;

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

pub use crate::asker::Asker;

/// What a name is being given for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Naming {
    Folder,
    Bucket,
    Rename(String),
    Move(String),
    Copy(String),
}

impl Naming {
    pub fn title(&self) -> &'static str {
        match self {
            Naming::Folder => "New folder",
            Naming::Bucket => "New bucket",
            Naming::Rename(_) => "Rename to",
            Naming::Move(_) => "Move to",
            Naming::Copy(_) => "Copy to",
        }
    }
}

/// An upload or a download, listed while it runs and after.
pub struct Transfer {
    pub id: u64,
    pub name: String,
    pub upward: bool,
    /// A download's file on this computer.
    pub file: Option<PathBuf>,
    pub progress: Arc<Mutex<f64>>,
    pub error: Option<String>,
    pub done: bool,
    pub cancelled: bool,
    /// Cancel was pressed.
    stopping: bool,
    cancel: Cancel,
}

impl Transfer {
    /// Neither finished, failed nor cancelled.
    pub fn running(&self) -> bool {
        !self.done && self.error.is_none() && !self.cancelled
    }

    pub fn progress(&self) -> f64 {
        *self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct StorageView {
    session: Entity<Session>,
    theme: ChromeTheme,
    asker: Asker,
    /// Where a download is offered to go first.
    downloads: PathBuf,
    /// What a download is shown in its folder with, and a presigned link
    /// copied by; none in a test that gives none.
    platform: Option<Platform>,
    /// The name being given, its field.
    pub naming: Option<(Naming, Entity<Field>, Subscription)>,
    pub transfers: Vec<Transfer>,
    transfers_made: u64,
    /// What a write said last: done, or why not.
    pub said: Option<(String, bool)>,
    writing: Option<Task<()>>,
    ticking: Option<Task<()>>,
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
    pub fn new(
        session: Entity<Session>,
        theme: ChromeTheme,
        asker: Asker,
        downloads: PathBuf,
        platform: Option<Platform>,
        cx: &mut Context<Self>,
    ) -> Self {
        let hears = cx.observe(&session, |this, session, cx| {
            if session.read(cx).is_open() && this.buckets.is_empty() && this.opening.is_none() {
                this.read_buckets(cx);
            }
        });
        let mut view = Self {
            session,
            theme,
            asker,
            downloads,
            platform,
            naming: None,
            transfers: Vec::new(),
            transfers_made: 0,
            said: None,
            writing: None,
            ticking: None,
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

    /// A file's verbs: Download… and Copy Link always; Rename…, Move…,
    /// Copy… and Delete… where the connection writes.
    fn file_actions(&self, key: &str, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let theme = self.theme;
        let mut verbs: Vec<(&'static str, &'static str, bool)> =
            vec![("Download…", "download file", false), ("Copy Link", "copy link", false)];
        if self.writes(cx) {
            verbs.extend([
                ("Rename…", "rename file", false),
                ("Move…", "move file", false),
                ("Copy…", "copy file", false),
                ("Delete…", "delete file", true),
            ]);
        }
        verbs
            .into_iter()
            .map(|(title, selector, _)| {
                let key = key.to_owned();
                push(title, false, &theme)
                    .debug_selector(move || selector.into())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let key = key.clone();
                        match selector {
                            "download file" => this.download(key, cx),
                            "copy link" => this.copy_link(key, cx),
                            "rename file" => this.begin_naming(Naming::Rename(key), window, cx),
                            "move file" => this.begin_naming(Naming::Move(key), window, cx),
                            "copy file" => this.begin_naming(Naming::Copy(key), window, cx),
                            _ => this.delete(key, cx),
                        }
                    }))
                    .into_any_element()
            })
            .collect()
    }

    fn transfers_view(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if self.transfers.is_empty() {
            return None;
        }
        let theme = self.theme;
        let rows = self.transfers.iter().map(|transfer| {
            let id = transfer.id;
            let arrow = if transfer.upward { "↑" } else { "↓" };
            let state = if let Some(why) = &transfer.error {
                why.clone()
            } else if transfer.cancelled {
                "Cancelled".into()
            } else if transfer.done {
                match (&transfer.file, transfer.upward) {
                    (Some(file), false) => format!("Saved to {}", file.display()),
                    _ => "Done".into(),
                }
            } else {
                format!("{:.0}%", transfer.progress() * 100.0)
            };
            // A download that is there, shown in its folder (Swift's Show in Finder).
            let reveal =
                (transfer.done && !transfer.upward && transfer.file.is_some()).then(|| {
                    push(format!("Show in {REVEALS}"), false, &theme)
                        .debug_selector(move || format!("reveal transfer {id}"))
                        .on_click(cx.listener(move |this, _, _, cx| this.reveal(id, cx)))
                });
            let button = if transfer.running() {
                push("Cancel", false, &theme)
                    .debug_selector(move || format!("cancel transfer {id}"))
                    .on_click(cx.listener(move |this, _, _, cx| this.cancel(id, cx)))
            } else {
                push("×", false, &theme)
                    .debug_selector(move || format!("dismiss transfer {id}"))
                    .on_click(cx.listener(move |this, _, _, cx| this.dismiss(id, cx)))
            };
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().min_w_0().child(format!("{arrow} {}", transfer.name)))
                .child(
                    div()
                        .text_color(if transfer.error.is_some() {
                            theme.orange_text
                        } else {
                            theme.text3
                        })
                        .child(state),
                )
                .children(reveal)
                .child(button)
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .pt(px(6.0))
                .border_t_1()
                .border_color(theme.border)
                .children(rows)
                .into_any_element(),
        )
    }

    fn naming_view(&self) -> Option<gpui::AnyElement> {
        let theme = self.theme;
        let (naming, field, _) = self.naming.as_ref()?;
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().text_color(theme.text3).child(naming.title()))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(120.0))
                        .px(px(6.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(theme.border)
                        .child(field.clone()),
                )
                .child(div().text_color(theme.text3).child("↩ to go, Esc to leave it"))
                .into_any_element(),
        )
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
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .children(self.file_actions(key, cx)),
                )
                .child(div().text_color(theme.text3).child(detail))
                .child(div().id("file").flex_1().min_h_0().overflow_y_scroll().child(body))
                .into_any_element(),
        )
    }
}

/// The files under what was picked, each with the key it goes to under
/// `prefix`: a file by its name, a folder's files under the folder's name.
/// Hidden files and links are left out; at most 100,000.
pub fn files_to_upload(picked: &[PathBuf], prefix: &str) -> Vec<(PathBuf, String)> {
    fn walk(folder: &Path, key: &str, out: &mut Vec<(PathBuf, String)>) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|it| it.file_name());
        for entry in entries {
            if out.len() >= 100_000 {
                return;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                walk(&entry.path(), &format!("{key}{name}/"), out);
            } else if kind.is_file() {
                out.push((entry.path(), format!("{key}{name}")));
            }
        }
    }
    let mut out = Vec::new();
    for path in picked {
        let name = path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(kind) = std::fs::symlink_metadata(path).map(|it| it.file_type()) else { continue };
        if kind.is_dir() {
            walk(path, &format!("{prefix}{name}/"), &mut out);
        } else if kind.is_file() {
            out.push((path.clone(), format!("{prefix}{name}")));
        }
    }
    out
}

impl StorageView {
    fn connection(&self, cx: &gpui::App) -> overterm_database::connection::Connection {
        self.session.read(cx).connection.clone()
    }

    /// Whether it writes at all: a read-only connection offers no write.
    pub fn writes(&self, cx: &gpui::App) -> bool {
        !self.session.read(cx).connection.read_only
    }

    /// `s3://bucket/prefix`, `gs://…`.
    fn place(&self, key: &str, cx: &gpui::App) -> String {
        let scheme = if self.connection(cx).kind == overterm_database::connection::Kind::Gcs {
            "gs"
        } else {
            "s3"
        };
        format!("{scheme}://{}/{key}", self.bucket.clone().unwrap_or_default())
    }

    fn tell(&mut self, words: impl Into<String>, failed: bool, cx: &mut Context<Self>) {
        self.said = Some((words.into(), failed));
        cx.notify();
    }

    /// Asked over the window; a yes does `then`.
    fn ask(
        &mut self,
        confirmation: Confirmation,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.asker.clone().ask(confirmation, then, cx);
    }

    /// A write on the background, then what it said, the folder read again.
    fn write<F>(
        &mut self,
        done: impl Into<String>,
        work: impl FnOnce(Arc<Opened>) -> F + Send + 'static,
        cx: &mut Context<Self>,
    ) where
        F: Future<Output = Result<(), String>> + Send + 'static,
    {
        let Some(opened) = self.session.read(cx).opened() else { return };
        let done = done.into();
        let task = cx.background_spawn(async move { work(opened).await });
        self.said = Some(("Working…".into(), false));
        self.writing = Some(cx.spawn(async move |this, cx| {
            let answer = task.await;
            let _ = this.update(cx, |this, cx| {
                this.writing = None;
                match answer {
                    Ok(()) => this.said = Some((done, false)),
                    Err(why) => this.said = Some((why, true)),
                }
                this.refresh(cx);
            });
        }));
        cx.notify();
    }

    /// The buckets and the folder shown, read again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(bucket) = self.bucket.clone() {
            let shown = self.file.as_ref().map(|(key, _)| key.clone());
            let prefix = self.prefix.clone();
            self.open(bucket, prefix, cx);
            if let Some(key) = shown {
                self.show(key, cx);
            }
        }
        self.read_buckets(cx);
    }

    /// A name asked for in the list's place, a suggestion selected in it.
    pub fn begin_naming(&mut self, naming: Naming, window: &mut Window, cx: &mut Context<Self>) {
        let suggested = match &naming {
            Naming::Folder | Naming::Bucket => String::new(),
            Naming::Rename(key) => storage_copy::name(key),
            Naming::Move(key) => key.clone(),
            Naming::Copy(key) => storage_copy::copy_name(key),
        };
        let field = cx.new(|cx| {
            let mut field = Field::new(naming.title(), cx);
            field.set_text(&suggested, cx);
            field.select_all(cx);
            field
        });
        let hears = here::subscribe(
            &field,
            window,
            cx,
            |this, field, event: &FieldEvent, _, cx| match event {
                FieldEvent::Entered(_) => this.finish_naming(cx),
                FieldEvent::Escaped => {
                    this.naming = None;
                    cx.notify();
                }
                FieldEvent::Changed => cx.notify(),
                said => crate::history::clipboard(field, said, cx),
            },
        );
        let focus = field.focus_handle(cx);
        window.focus(&focus, cx);
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
        self.naming = Some((naming, field, hears));
        cx.notify();
    }

    /// The name given: what it was asked for, asked first where it must be.
    pub fn finish_naming(&mut self, cx: &mut Context<Self>) {
        let Some((naming, field, _)) = self.naming.take() else { return };
        let text = field.read(cx).text().to_owned();
        cx.notify();
        if !self.writes(cx) {
            return self.tell("This connection only reads.", true, cx);
        }
        let connection = self.connection(cx);
        let bucket = self.bucket.clone();
        match naming {
            Naming::Bucket => {
                let name = text.trim().to_lowercase();
                if name.is_empty() {
                    return;
                }
                let made = name.clone();
                let asked = storage_ask::create("bucket", &name, &connection.name, &connection);
                let go = move |this: &mut Self, cx: &mut Context<Self>| {
                    let said = format!("Bucket {made} made.");
                    this.write(
                        said,
                        move |opened| async move {
                            let storage = storage(&opened)?;
                            storage.create_bucket(&made).await.map_err(|it| it.to_string())
                        },
                        cx,
                    );
                };
                match asked {
                    Some(asked) => self.ask(asked, go, cx),
                    None => go(self, cx),
                }
            }
            Naming::Folder => {
                let clean = text.trim_matches(|c| c == '/' || c == ' ').to_owned();
                let Some(bucket) = bucket.filter(|_| !clean.is_empty()) else { return };
                let key = format!("{}{clean}/", self.prefix);
                let place = self.place(&self.prefix.clone(), cx);
                let asked = storage_ask::create("folder", &key, &place, &connection);
                let go = move |this: &mut Self, cx: &mut Context<Self>| {
                    let said = format!("Folder {clean} made.");
                    this.write(
                        said,
                        move |opened| async move {
                            let storage = storage(&opened)?;
                            let kind = Some("application/x-directory");
                            storage
                                .put(&bucket, &key, Vec::new(), kind)
                                .await
                                .map_err(|it| it.to_string())
                        },
                        cx,
                    );
                };
                match asked {
                    Some(asked) => self.ask(asked, go, cx),
                    None => go(self, cx),
                }
            }
            Naming::Rename(key) => {
                if let Some(target) = storage_copy::renamed(&key, &text) {
                    self.copy_to(key, target, true, cx);
                }
            }
            Naming::Move(key) => {
                if let Some(target) = storage_copy::moved(&text) {
                    self.copy_to(key, target, true, cx);
                }
            }
            Naming::Copy(key) => {
                if let Some(target) = storage_copy::moved(&text) {
                    self.copy_to(key, target, false, cx);
                }
            }
        }
    }

    /// A file copied on the server — or, `is_move`, copied, read back, then
    /// its old key deleted. Whether a file is at the target is read first:
    /// over one, or unread, it is asked; on production always.
    pub fn copy_to(&mut self, key: String, target: String, is_move: bool, cx: &mut Context<Self>) {
        let (Some(opened), Some(bucket)) = (self.session.read(cx).opened(), self.bucket.clone())
        else {
            return;
        };
        if key == target || target.is_empty() {
            return;
        }
        let place = self.place("", cx);
        let connection = self.connection(cx);
        let (asked_bucket, asked_target) = (bucket.clone(), target.clone());
        let exists = cx.background_spawn(async move {
            let storage = storage(&opened).ok()?;
            storage.exists(&asked_bucket, &asked_target).await.ok()
        });
        self.writing = Some(cx.spawn(async move |this, cx| {
            let exists = exists.await;
            let _ = this.update(cx, move |this, cx| {
                this.writing = None;
                let asked = storage_ask::copy(&key, &target, is_move, exists, &place, &connection);
                let go = move |this: &mut Self, cx: &mut Context<Self>| {
                    let verb = if is_move { "Moved" } else { "Copied" };
                    let said = format!("{verb} to {target}.");
                    if is_move && this.file.as_ref().is_some_and(|(it, _)| *it == key) {
                        this.file = None;
                    }
                    this.write(
                        said,
                        move |opened| async move {
                            let storage = storage(&opened)?;
                            let failed =
                                |it: overterm_database::result::DatabaseError| it.to_string();
                            storage.copy(&bucket, &key, &bucket, &target).await.map_err(failed)?;
                            if is_move {
                                // The copy read back before the old one goes.
                                storage.head(&bucket, &target).await.map_err(failed)?;
                                storage
                                    .delete(&bucket, std::slice::from_ref(&key))
                                    .await
                                    .map_err(failed)?;
                            }
                            Ok(())
                        },
                        cx,
                    );
                };
                match asked {
                    Some(asked) => this.ask(asked, go, cx),
                    None => go(this, cx),
                }
            });
        }));
    }

    /// A file deleted — or a folder's every key, read first —, asked first.
    pub fn delete(&mut self, key: String, cx: &mut Context<Self>) {
        let (Some(opened), Some(bucket)) = (self.session.read(cx).opened(), self.bucket.clone())
        else {
            return;
        };
        if !self.writes(cx) {
            return self.tell("This connection only reads.", true, cx);
        }
        let place = self.place("", cx);
        let connection = self.connection(cx);
        let (read_bucket, read_key) = (bucket.clone(), key.clone());
        let keys = cx.background_spawn(async move {
            if !read_key.ends_with('/') {
                return Ok(vec![read_key]);
            }
            let storage = storage(&opened)?;
            storage.keys(&read_bucket, &read_key).await.map_err(|it| it.to_string())
        });
        self.writing = Some(cx.spawn(async move |this, cx| {
            let keys = keys.await;
            let _ = this.update(cx, move |this, cx| {
                this.writing = None;
                let keys = match keys {
                    Ok(keys) if keys.is_empty() => vec![key.clone()],
                    Ok(keys) => keys,
                    Err(why) => return this.tell(why, true, cx),
                };
                let asked = storage_ask::delete(&keys, &place, &connection);
                this.ask(
                    asked,
                    move |this, cx| {
                        if this.file.as_ref().is_some_and(|(it, _)| keys.contains(it)) {
                            this.file = None;
                        }
                        if key.ends_with('/') && this.prefix.starts_with(&key) {
                            this.prefix = parent(&key);
                        }
                        let said = match keys.len() {
                            1 => "Deleted.".to_owned(),
                            count => format!("{count} files deleted."),
                        };
                        this.write(
                            said,
                            move |opened| async move {
                                let storage = storage(&opened)?;
                                storage.delete(&bucket, &keys).await.map_err(|it| it.to_string())
                            },
                            cx,
                        );
                    },
                    cx,
                );
            });
        }));
    }

    /// Files and folders of this computer's, picked, into the folder shown
    /// — on production asked first.
    pub fn upload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.writes(cx) || self.bucket.is_none() {
            return;
        }
        let options = PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Upload".into()),
        };
        let asked = cx.prompt_for_paths(options);
        self.writing = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.writing = None;
                this.upload_paths(paths, cx);
            });
        }));
    }

    /// What was picked, uploaded a file at a time — asked first on production.
    pub fn upload_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if !self.writes(cx) {
            return self.tell("This connection only reads.", true, cx);
        }
        let Some(bucket) = self.bucket.clone() else { return };
        let names: Vec<String> = paths
            .iter()
            .filter_map(|it| it.file_name().map(|it| it.to_string_lossy().into_owned()))
            .collect();
        let place = self.place(&self.prefix.clone(), cx);
        let connection = self.connection(cx);
        let prefix = self.prefix.clone();
        let go = move |this: &mut Self, cx: &mut Context<Self>| {
            let files = files_to_upload(&paths, &prefix);
            if files.is_empty() {
                return this.tell("Nothing there can be uploaded.", true, cx);
            }
            let ids: Vec<u64> = files
                .iter()
                .map(|(file, key)| this.add_transfer(key.clone(), true, Some(file.clone())))
                .collect();
            this.run_uploads(bucket, files.into_iter().zip(ids).collect(), cx);
        };
        match storage_ask::upload(&names, &place, &connection) {
            Some(asked) => self.ask(asked, go, cx),
            None => go(self, cx),
        }
    }

    fn add_transfer(&mut self, name: String, upward: bool, file: Option<PathBuf>) -> u64 {
        self.transfers_made += 1;
        let id = self.transfers_made;
        self.transfers.push(Transfer {
            id,
            name,
            upward,
            file,
            progress: Arc::new(Mutex::new(0.0)),
            error: None,
            done: false,
            cancelled: false,
            stopping: false,
            cancel: Cancel::new(),
        });
        id
    }

    fn transfer(&self, id: u64) -> Option<&Transfer> {
        self.transfers.iter().find(|it| it.id == id)
    }

    fn finish_transfer(&mut self, id: u64, answer: Result<(), String>) {
        if let Some(transfer) = self.transfers.iter_mut().find(|it| it.id == id) {
            // A finished request cancels its own token as it goes: what was
            // pressed is `stopping`.
            match answer {
                Err(_) if transfer.stopping => transfer.cancelled = true,
                Ok(()) => {
                    transfer.done = true;
                    *transfer.progress.lock().unwrap_or_else(PoisonError::into_inner) = 1.0;
                }
                Err(why) => transfer.error = Some(why),
            }
        }
    }

    fn run_uploads(
        &mut self,
        bucket: String,
        files: Vec<((PathBuf, String), u64)>,
        cx: &mut Context<Self>,
    ) {
        let Some(opened) = self.session.read(cx).opened() else { return };
        self.tick(cx);
        cx.spawn(async move |this, cx| {
            for ((file, key), id) in files {
                let Ok(Some((progress, cancel))) = this.read_with(cx, |this, _| {
                    this.transfer(id).map(|it| (it.progress.clone(), it.cancel.clone()))
                }) else {
                    continue;
                };
                let opened = opened.clone();
                let bucket = bucket.clone();
                let answer = cx
                    .background_spawn(async move {
                        let storage = storage(&opened)?;
                        let kind = file_preview::content_type(&key);
                        let told = move |it: f64| {
                            *progress.lock().unwrap_or_else(PoisonError::into_inner) = it;
                        };
                        storage
                            .upload(&bucket, &key, &file, Some(kind), &told, &cancel)
                            .await
                            .map_err(|it| it.to_string())
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.finish_transfer(id, answer);
                    cx.notify();
                });
            }
            let _ = this.update(cx, |this, cx| this.refresh(cx));
        })
        .detach();
    }

    /// A file to this computer, where the person says, listed with its
    /// progress and Cancel.
    pub fn download(&mut self, key: String, cx: &mut Context<Self>) {
        let name = storage_copy::name(&key);
        let asked = cx.prompt_for_new_path(&self.downloads, Some(&name));
        self.writing = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(to))) = asked.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.writing = None;
                this.download_to(key, to, cx);
            });
        }));
    }

    /// Where a download is offered to go first: the Downloads folder, under
    /// the file's name — `name 2.ext` and on where one is there already.
    pub fn first_offer(&self, key: &str) -> PathBuf {
        let name = storage_copy::name(key);
        let (stem, extension) = match name.rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
            _ => (name.as_str(), String::new()),
        };
        let mut path = self.downloads.join(&name);
        let mut count = 2;
        while path.exists() {
            path = self.downloads.join(format!("{stem} {count}{extension}"));
            count += 1;
        }
        path
    }

    pub fn download_to(&mut self, key: String, to: PathBuf, cx: &mut Context<Self>) {
        let (Some(opened), Some(bucket)) = (self.session.read(cx).opened(), self.bucket.clone())
        else {
            return;
        };
        let id = self.add_transfer(storage_copy::name(&key), false, Some(to.clone()));
        let Some(transfer) = self.transfer(id) else { return };
        let (progress, cancel) = (transfer.progress.clone(), transfer.cancel.clone());
        self.tick(cx);
        let work = cx.background_spawn(async move {
            let storage = storage(&opened)?;
            let told = move |it: f64| *progress.lock().unwrap_or_else(PoisonError::into_inner) = it;
            storage.download(&bucket, &key, &to, &told, &cancel).await.map_err(|it| it.to_string())
        });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.finish_transfer(id, answer);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The list redrawn while a transfer runs, for its progress.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticking.is_some() {
            return;
        }
        self.ticking = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                let Ok(running) = this.update(cx, |this, cx| {
                    cx.notify();
                    this.transfers.iter().any(Transfer::running)
                }) else {
                    return;
                };
                if !running {
                    let _ = this.update(cx, |this, _| this.ticking = None);
                    return;
                }
            }
        }));
    }

    /// Cancel: the transfer alone stops.
    pub fn cancel(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(transfer) = self.transfers.iter_mut().find(|it| it.id == id && it.running()) {
            transfer.stopping = true;
            transfer.cancel.cancel();
        }
        cx.notify();
    }

    /// A finished download's file, selected in the system's file manager.
    pub fn reveal(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(file) = self.transfer(id).filter(|it| it.done).and_then(|it| it.file.clone())
        else {
            return;
        };
        let Some(platform) = &self.platform else { return };
        if let Err(why) = platform.openers().reveal(&file) {
            self.tell(why.to_string(), true, cx);
        }
    }

    /// One that is over, out of the list.
    pub fn dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        self.transfers.retain(|it| it.id != id || it.running());
        cx.notify();
    }

    /// A link that opens the file — S3's presigned for an hour, GCS's
    /// console page — on the clipboard. A presigned one carries its
    /// signature: whoever holds it reads the file for the hour.
    pub fn copy_link(&mut self, key: String, cx: &mut Context<Self>) {
        let (Some(opened), Some(bucket)) = (self.session.read(cx).opened(), self.bucket.clone())
        else {
            return;
        };
        let (title, seconds) = storage_copy::LINK_LIFETIMES[0];
        let link = storage(&opened)
            .and_then(|it| it.link(&bucket, &key, seconds).map_err(|it| it.to_string()));
        match link {
            Ok(link) => {
                // Its signature reads the file for the hour: marked so no
                // clipboard history keeps it, where the system's clipboard
                // takes marks.
                let presigned = crate::copying::is_presigned(&link);
                if !(presigned && crate::copying::copy_secret(self.platform.as_ref(), &link)) {
                    let _ = self.asker.workspace.update(cx, |it, cx| it.copy(link, cx));
                }
                let said = if presigned {
                    format!(
                        "Link copied — {}: whoever has it reads the file.",
                        title.to_lowercase()
                    )
                } else {
                    "Link copied: the console's page, for who may read the bucket.".to_owned()
                };
                self.tell(said, false, cx);
            }
            Err(why) => self.tell(why, true, cx),
        }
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
        let writes = self.writes(cx);
        let tools = writes.then(|| {
            let in_bucket = self.bucket.is_some();
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .when(in_bucket, |it| {
                    it.child(
                        push("Upload…", false, &theme)
                            .debug_selector(|| "upload files".into())
                            .on_click(cx.listener(|this, _, window, cx| this.upload(window, cx))),
                    )
                    .child(
                        push("New Folder…", false, &theme)
                            .debug_selector(|| "new folder".into())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.begin_naming(Naming::Folder, window, cx)
                            })),
                    )
                })
                .child(
                    push("New Bucket…", false, &theme)
                        .debug_selector(|| "new bucket".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.begin_naming(Naming::Bucket, window, cx)
                        })),
                )
                .when(!self.prefix.is_empty(), |it| {
                    let folder = self.prefix.clone();
                    it.child(
                        push("Delete Folder…", false, &theme)
                            .debug_selector(|| "delete folder".into())
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.delete(folder.clone(), cx)),
                            ),
                    )
                })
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
        let drops = writes && self.bucket.is_some();
        let list = div()
            .id("files")
            .flex_1()
            .min_w(px(240.0))
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .when(drops, |it| {
                it.drag_over::<ExternalPaths>(move |style, _, _, _| {
                    style.border_1().border_color(theme.accent)
                })
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    this.upload_paths(paths.paths().to_vec(), cx);
                }))
            })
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
            .children(tools)
            .children(self.naming_view())
            .children(said.or_else(|| self.said.clone()).map(|(words, failed)| {
                div().text_color(if failed { theme.orange_text } else { theme.text3 }).child(words)
            }))
            .child(div().flex_1().min_h_0().flex().child(list).children(self.file_view(cx)))
            .children(self.transfers_view(cx))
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
