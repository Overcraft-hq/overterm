//! What a stored file (S3, GCS) is shown as, from its name and its first
//! bytes: JSON pretty-printed, text, an image, a PDF, a 3D model — or
//! nothing to show. Swift's `FilePreview`, but for its rows: CSV, TSV and
//! JSON Lines wait for `overterm-table` to read rows from text
//! (issue-tracker#173), so `make` gives `None` for them.

use overterm_model3d::Format;
use serde_json::Value;

use crate::json;

/// The first this many bytes are read for a text-like preview.
pub const TEXT_LIMIT: u64 = 2 << 20;
/// Images, PDFs and 3D files are read whole up to this.
pub const FILE_LIMIT: u64 = 30 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Rows, by this separator; `None` for JSON Lines.
    Table(Option<char>),
    Json,
    Text,
    Image,
    Pdf,
    Model(Format),
    Other,
}

impl Kind {
    /// Shown only from the whole file.
    pub fn is_whole(&self) -> bool {
        matches!(self, Kind::Image | Kind::Pdf | Kind::Model(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    Text { text: String, truncated: bool },
    Image,
    Pdf,
    Model(Format),
    None,
}

/// `NSString.pathExtension`: after the last dot of the last component;
/// none for a name that only starts with one, or one with a space in it.
pub fn path_extension(name: &str) -> &str {
    let trimmed = name.trim_end_matches('/');
    let last = trimmed.rsplit('/').next().unwrap_or_default();
    match last.rfind('.') {
        Some(0) | None => "",
        Some(at) if last[at + 1..].contains(' ') => "",
        Some(at) => &last[at + 1..],
    }
}

pub fn kind(name: &str) -> Kind {
    let extension = path_extension(name).to_lowercase();
    match extension.as_str() {
        "csv" => Kind::Table(Some(',')),
        "tsv" | "tab" => Kind::Table(Some('\t')),
        "jsonl" | "ndjson" => Kind::Table(None),
        "json" | "geojson" => Kind::Json,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "bmp" | "tiff" | "tif" | "svg"
        | "ico" => Kind::Image,
        "pdf" => Kind::Pdf,
        other => {
            if let Some(format) = Format::of_extension(other) {
                return Kind::Model(format);
            }
            match other {
                "txt" | "log" | "md" | "yaml" | "yml" | "xml" | "html" | "htm" | "css" | "js"
                | "ts" | "tsx" | "jsx" | "sql" | "sh" | "py" | "rb" | "go" | "rs" | "swift"
                | "java" | "kt" | "c" | "h" | "cpp" | "toml" | "ini" | "conf" | "env"
                | "properties" | "csv.gz.txt" | "gitignore" | "dockerfile" | "" => Kind::Text,
                _ => Kind::Other,
            }
        }
    }
}

/// The preview of `data` — the file's first bytes when `truncated`;
/// `None` for rows, not yet read here.
pub fn make(name: &str, data: &[u8], truncated: bool) -> Option<Preview> {
    Some(match kind(name) {
        Kind::Image => Preview::Image,
        Kind::Pdf => Preview::Pdf,
        Kind::Model(format) => Preview::Model(format),
        Kind::Other => match std::str::from_utf8(data) {
            // Text after all, when it reads as UTF-8 with no NULs — its
            // byte order mark dropped, as `String(data:encoding:)` drops it.
            Ok(text) if !text.contains('\0') => Preview::Text {
                text: text.strip_prefix('\u{FEFF}').unwrap_or(text).into(),
                truncated,
            },
            _ => Preview::None,
        },
        Kind::Text => Preview::Text { text: String::from_utf8_lossy(data).into_owned(), truncated },
        Kind::Json => {
            if !truncated && let Ok(value) = serde_json::from_slice::<Value>(data) {
                return Some(Preview::Text {
                    text: json::serialization_pretty_unescaped(&value),
                    truncated: false,
                });
            }
            Preview::Text { text: String::from_utf8_lossy(data).into_owned(), truncated }
        }
        Kind::Table(_) => return None,
    })
}

/// A file's type for an upload, from its name.
pub fn content_type(name: &str) -> &'static str {
    match path_extension(name).to_lowercase().as_str() {
        "json" => "application/json",
        "csv" => "text/csv",
        "txt" | "log" => "text/plain",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" => "text/javascript",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "parquet" => "application/vnd.apache.parquet",
        "xml" => "application/xml",
        "md" => "text/markdown",
        _ => "application/octet-stream",
    }
}
