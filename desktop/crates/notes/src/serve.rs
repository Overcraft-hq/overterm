//! What the reading view's page may load: this app's own copy of its scripts
//! (`Resources/notes`), and the vault's files. An address that leaves either
//! is no file.

use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};

use overterm_webview::{Asked, Going, Served};

use crate::render::SCHEME;

/// A note's page.
pub const PAGE: &str = "overterm-note://app/reader.html";
/// A base's own.
pub const BASE: &str = "overterm-note://app/base.html";
/// A canvas's.
pub const CANVAS: &str = "overterm-note://app/canvas.html";
/// A drawing's: Excalidraw.
pub const DRAW: &str = "overterm-note://app/draw.html";

/// The page's scripts, in the program where a page can be laid: 7 MB of them, half of it
/// Excalidraw.
#[cfg(target_os = "macos")]
fn bundled(path: &str) -> Option<&'static [u8]> {
    macro_rules! files {
        ($($name:literal),* $(,)?) => {
            match path {
                $($name => Some(include_bytes!(concat!("../../../../Resources/notes/", $name))),)*
                _ => None,
            }
        };
    }
    files!(
        "reader.html",
        "reader.css",
        "reader.js",
        "base.html",
        "base.css",
        "base.js",
        "canvas.html",
        "canvas.css",
        "canvas.js",
        "draw.html",
        "draw.css",
        "draw.js",
        "drawing-file.js",
        "excalidraw/excalidraw.css",
        "excalidraw/excalidraw.js",
        "excalidraw/fonts/Assistant/Assistant-Bold.woff2",
        "excalidraw/fonts/Assistant/Assistant-Medium.woff2",
        "excalidraw/fonts/Assistant/Assistant-Regular.woff2",
        "excalidraw/fonts/Assistant/Assistant-SemiBold.woff2",
        "excalidraw/fonts/Cascadia/CascadiaCode-Regular.woff2",
        "excalidraw/fonts/ComicShanns/ComicShanns-Regular-279a7b317d12eb88de06167bd672b4b4.woff2",
        "excalidraw/fonts/ComicShanns/ComicShanns-Regular-6e066e8de2ac57ea9283adb9c24d7f0c.woff2",
        "excalidraw/fonts/ComicShanns/ComicShanns-Regular-dc6a8806fa96795d7b3be5026f989a17.woff2",
        "excalidraw/fonts/ComicShanns/ComicShanns-Regular-fcb0fc02dcbee4c9846b3e2508668039.woff2",
        "excalidraw/fonts/Excalifont/Excalifont-Regular-349fac6ca4700ffec595a7150a0d1e1d.woff2",
        "excalidraw/fonts/Excalifont/Excalifont-Regular-3f2c5db56cc93c5a6873b1361d730c16.woff2",
        "excalidraw/fonts/Excalifont/Excalifont-Regular-41b173a47b57366892116a575a43e2b6.woff2",
        "excalidraw/fonts/Excalifont/Excalifont-Regular-623ccf21b21ef6b3a0d87738f77eb071.woff2",
        "excalidraw/fonts/Excalifont/Excalifont-Regular-a88b72a24fb54c9f94e3b5fdaa7481c9.woff2",
        "excalidraw/fonts/Excalifont/Excalifont-Regular-b9dcf9d2e50a1eaf42fc664b50a3fd0d.woff2",
        "excalidraw/fonts/Excalifont/Excalifont-Regular-be310b9bcd4f1a43f571c46df7809174.woff2",
        "excalidraw/fonts/Liberation/LiberationSans-Regular.woff2",
        "excalidraw/fonts/Lilita/Lilita-Regular-i7dPIFZ9Zz-WBtRtedDbYE98RXi4EwSsbg.woff2",
        "excalidraw/fonts/Lilita/Lilita-Regular-i7dPIFZ9Zz-WBtRtedDbYEF8RXi4EwQ.woff2",
        "excalidraw/fonts/Nunito/Nunito-Regular-XRXI3I6Li01BKofiOc5wtlZ2di8HDIkhdTA3j6zbXWjgevT5.woff2",
        "excalidraw/fonts/Nunito/Nunito-Regular-XRXI3I6Li01BKofiOc5wtlZ2di8HDIkhdTQ3j6zbXWjgeg.woff2",
        "excalidraw/fonts/Nunito/Nunito-Regular-XRXI3I6Li01BKofiOc5wtlZ2di8HDIkhdTk3j6zbXWjgevT5.woff2",
        "excalidraw/fonts/Nunito/Nunito-Regular-XRXI3I6Li01BKofiOc5wtlZ2di8HDIkhdTo3j6zbXWjgevT5.woff2",
        "excalidraw/fonts/Nunito/Nunito-Regular-XRXI3I6Li01BKofiOc5wtlZ2di8HDIkhdTs3j6zbXWjgevT5.woff2",
        "excalidraw/fonts/Virgil/Virgil-Regular.woff2",
        "vendor/markdown-it.min.js",
        "vendor/markdown-it-footnote.min.js",
        "vendor/purify.min.js",
        "vendor/katex.min.css",
        "vendor/katex.min.js",
        "vendor/highlight.min.js",
        "vendor/mermaid.min.js",
        "vendor/fonts/KaTeX_AMS-Regular.woff2",
        "vendor/fonts/KaTeX_Caligraphic-Bold.woff2",
        "vendor/fonts/KaTeX_Caligraphic-Regular.woff2",
        "vendor/fonts/KaTeX_Fraktur-Bold.woff2",
        "vendor/fonts/KaTeX_Fraktur-Regular.woff2",
        "vendor/fonts/KaTeX_Main-Bold.woff2",
        "vendor/fonts/KaTeX_Main-BoldItalic.woff2",
        "vendor/fonts/KaTeX_Main-Italic.woff2",
        "vendor/fonts/KaTeX_Main-Regular.woff2",
        "vendor/fonts/KaTeX_Math-BoldItalic.woff2",
        "vendor/fonts/KaTeX_Math-Italic.woff2",
        "vendor/fonts/KaTeX_SansSerif-Bold.woff2",
        "vendor/fonts/KaTeX_SansSerif-Italic.woff2",
        "vendor/fonts/KaTeX_SansSerif-Regular.woff2",
        "vendor/fonts/KaTeX_Script-Regular.woff2",
        "vendor/fonts/KaTeX_Size1-Regular.woff2",
        "vendor/fonts/KaTeX_Size2-Regular.woff2",
        "vendor/fonts/KaTeX_Size3-Regular.woff2",
        "vendor/fonts/KaTeX_Size4-Regular.woff2",
        "vendor/fonts/KaTeX_Typewriter-Regular.woff2",
    )
}

#[cfg(not(target_os = "macos"))]
fn bundled(_: &str) -> Option<&'static [u8]> {
    None
}

/// Blocks: a file may be the cloud's to bring.
pub fn serve(asked: &Asked, vault: Option<&Path>) -> Option<Served> {
    let rest = asked.address.strip_prefix(SCHEME)?.strip_prefix("://")?;
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (host, path) = rest.split_once('/')?;
    let path = decoded(path)?;
    match host {
        "app" => Some(whole(&path, bundled(&path)?.into())),
        "vault" => file(&path, vault?, asked.range.as_deref()),
        _ => None,
    }
}

/// Whether `page` goes there: only to itself, and a frame in it to a PDF of
/// the vault's, which the system's viewer shows.
pub fn goes(page: &str, going: &Going) -> bool {
    let address = going.address.split(['?', '#']).next().unwrap_or_default();
    !going.is_link
        && if going.is_page {
            address == page
        } else {
            address.starts_with("overterm-note://vault/")
                && address.to_ascii_lowercase().ends_with(".pdf")
        }
}

fn file(path: &str, vault: &Path, range: Option<&str>) -> Option<Served> {
    let place = inside(path, vault)?;
    let mut file = File::open(&place).ok()?;
    let about = file.metadata().ok()?;
    if !about.is_file() {
        return None;
    }
    let size = about.len();
    let Some(range) = range.and_then(|it| byte_range(it, size)) else {
        let mut all = Vec::new();
        file.read_to_end(&mut all).ok()?;
        return Some(whole(path, all.into()));
    };
    file.seek(SeekFrom::Start(range.start)).ok()?;
    let mut part = Vec::new();
    file.take(range.end - range.start).read_to_end(&mut part).ok()?;
    let last = (range.start + part.len() as u64).saturating_sub(1);
    let mut served = whole(path, part.into());
    served.status = 206;
    served.headers.push(("Content-Range", format!("bytes {}-{last}/{size}", range.start)));
    Some(served)
}

/// Where `path` is in the vault, its links followed; None when that is
/// somewhere else.
fn inside(path: &str, vault: &Path) -> Option<PathBuf> {
    let vault = fs::canonicalize(vault).ok()?;
    let place = fs::canonicalize(vault.join(path)).ok()?;
    place.starts_with(&vault).then_some(place)
}

fn whole(path: &str, body: Cow<'static, [u8]>) -> Served {
    let headers = vec![
        ("Content-Type", kind(path).to_owned()),
        ("Content-Length", body.len().to_string()),
        ("Accept-Ranges", "bytes".to_owned()),
    ];
    Served { status: 200, headers, body }
}

/// `bytes=a-b`'s part of a file of `size`: `a-` and `-n` too. None for none,
/// several, or one that isn't in the file, which is answered whole then.
fn byte_range(asked: &str, size: u64) -> Option<Range<u64>> {
    let asked = asked.trim().to_ascii_lowercase();
    let (from, to) = asked.strip_prefix("bytes=")?.split_once('-')?;
    let (from, to) = (from.trim(), to.trim());
    if from.is_empty() {
        let last: u64 = to.parse().ok().filter(|it| *it > 0 && size > 0)?;
        return Some(size.saturating_sub(last)..size);
    }
    let from: u64 = from.parse().ok().filter(|it| *it < size)?;
    if to.is_empty() {
        return Some(from..size);
    }
    let to: u64 = to.parse().ok().filter(|it| *it >= from)?;
    Some(from..to.saturating_add(1).min(size))
}

fn decoded(path: &str) -> Option<String> {
    let mut out = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let digits = [bytes.next()?, bytes.next()?];
        let digits = std::str::from_utf8(&digits).ok()?;
        out.push(u8::from_str_radix(digits, 16).ok()?);
    }
    String::from_utf8(out).ok().filter(|it| !it.contains('\0'))
}

fn kind(path: &str) -> &'static str {
    match overterm_notes::names::extension(path).as_str() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "woff2" => "font/woff2",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "heic" => "image/heic",
        "avif" => "image/avif",
        "pdf" => "application/pdf",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        _ => "application/octet-stream",
    }
}
