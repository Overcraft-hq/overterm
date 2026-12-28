//! A browser screenshot with what looks secret boxed out (Swift's
//! `ScreenshotMask`): opaque boxes — never a blur, which can be undone —
//! drawn over the captured picture; the page itself is never changed. The
//! secret places are read first by a script in a world of its own, then the
//! picture is taken, then the boxes drawn; where the places can't be read,
//! no picture leaves. Pure but the scripts.

use overterm_masking::arguments::names_password;
use overterm_masking::names::{is_secret, words};
use overterm_masking::tokens::{joined, token_ranges};
use serde_json::Value;

/// The boxes' colour, sRGB: opaque, the same on every page.
pub const BOX: [u8; 4] = [26, 26, 28, 255];
/// CSS pixels added around each region.
pub const PADDING: f64 = 2.0;

/// A rectangle: x, y, width, height.
pub type Rect = [f64; 4];

/// A form field on screen, as the scan read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    /// Its rectangle in the top viewport, CSS pixels.
    pub r: Vec<f64>,
    pub kind: String,
    /// Its `autocomplete`.
    pub autocomplete: String,
    pub name: String,
    pub id: String,
    /// Its labels', `aria-label`'s and placeholder's words.
    pub label: String,
    /// What it shows; never read of a password field.
    pub value: Option<String>,
}

impl Field {
    pub fn from_json(it: &Value) -> Field {
        let text = |name: &str| it[name].as_str().unwrap_or_default().to_owned();
        Field {
            r: it["r"]
                .as_array()
                .map(|all| all.iter().filter_map(Value::as_f64).collect())
                .unwrap_or_default(),
            kind: text("type"),
            autocomplete: text("ac"),
            name: text("name"),
            id: text("id"),
            label: text("label"),
            value: it["value"].as_str().map(ToOwned::to_owned),
        }
    }

    pub fn rect(&self) -> Option<Rect> {
        (self.r.len() == 4).then(|| [self.r[0], self.r[1], self.r[2], self.r[3]])
    }
}

const LABEL_WORDS: [&str; 10] =
    ["PASSWORD", "PASSWD", "PASSPHRASE", "PASSCODE", "SECRET", "TOKEN", "PIN", "OTP", "CVV", "CVC"];
const KEY_KINDS: [&str; 7] =
    ["API", "SECRET", "PRIVATE", "ACCESS", "LICENSE", "SIGNING", "ENCRYPTION"];
const SECRET_AUTOCOMPLETE: [&str; 3] = ["current-password", "new-password", "one-time-code"];

/// "Password", "API key", "One-time code (OTP)": a label's words.
pub fn label_says_secret(label: &str) -> bool {
    let words = words(label);
    if words.iter().any(|it| LABEL_WORDS.contains(&it.as_str())) {
        return true;
    }
    words.windows(2).any(|it| KEY_KINDS.contains(&it[0].as_str()) && it[1] == "KEY")
}

/// Where each of `values` is in `text`, as byte ranges.
fn value_ranges(values: &[String], text: &str) -> Vec<(usize, usize)> {
    let mut seen: Vec<&String> = Vec::new();
    let mut found = Vec::new();
    for value in values {
        if value.is_empty() || seen.contains(&value) {
            continue;
        }
        seen.push(value);
        found.extend(text.match_indices(value.as_str()).map(|(at, it)| (at, at + it.len())));
    }
    found
}

/// Whether `field` is boxed: by what it is, else by what it shows.
pub fn is_sensitive(field: &Field, values: &[String]) -> bool {
    if field.kind.to_lowercase() == "password" {
        return true;
    }
    let autocomplete = field.autocomplete.to_lowercase();
    if autocomplete
        .split_whitespace()
        .any(|it| SECRET_AUTOCOMPLETE.contains(&it) || it.starts_with("cc-"))
    {
        return true;
    }
    for name in [&field.name, &field.id] {
        if !name.is_empty() && (is_secret(name) || names_password(name)) {
            return true;
        }
    }
    if label_says_secret(&field.label) {
        return true;
    }
    match &field.value {
        Some(value) if !value.is_empty() => {
            !token_ranges(value).is_empty() || !value_ranges(values, value).is_empty()
        }
        _ => false,
    }
}

/// Where in a text node's text a box goes, in UTF-16 units as the page's
/// script counts them: token shapes and the values, joined.
pub fn text_ranges(text: &str, values: &[String]) -> Vec<(usize, usize)> {
    let mut ranges = token_ranges(text);
    ranges.extend(value_ranges(values, text));
    let units = |at: usize| text[..at].encode_utf16().count();
    joined(ranges).into_iter().map(|(start, end)| (units(start), units(end))).collect()
}

fn is_drawn(rect: &Rect) -> bool {
    rect[2] > 0.0 && rect[3] > 0.0 && rect.iter().all(|it| it.is_finite())
}

/// Whether `outer` holds `inner` whole, as `CGRect.contains` says.
fn holds(outer: &Rect, inner: &Rect) -> bool {
    outer[0] <= inner[0]
        && outer[1] <= inner[1]
        && inner[0] + inner[2] <= outer[0] + outer[2]
        && inner[1] + inner[3] <= outer[1] + outer[3]
}

/// Regions — each one field or one match, its rectangles — less those
/// lying wholly inside another's: what is counted. Empty rectangles dropped.
pub fn distinct(regions: &[Vec<Rect>]) -> Vec<Vec<Rect>> {
    let kept: Vec<Vec<Rect>> = regions
        .iter()
        .map(|it| it.iter().copied().filter(is_drawn).collect::<Vec<_>>())
        .filter(|it| !it.is_empty())
        .collect();
    let mut out = Vec::new();
    for (index, region) in kept.iter().enumerate() {
        let inside = region.iter().all(|rect| {
            kept.iter().enumerate().any(|(other_at, other)| {
                // Of two the same, the first stays.
                other_at != index
                    && (other != region || other_at < index)
                    && other.iter().any(|it| holds(it, rect))
            })
        });
        if !inside {
            out.push(region.clone());
        }
    }
    out
}

/// The regions' rectangles in the picture's pixels, top-left origin:
/// scaled from the viewport, padded, made whole, clipped to the picture.
pub fn pixel_rects(regions: &[Vec<Rect>], viewport: (f64, f64), image: (f64, f64)) -> Vec<Rect> {
    if viewport.0 <= 0.0 || viewport.1 <= 0.0 {
        return Vec::new();
    }
    let (sx, sy) = (image.0 / viewport.0, image.1 / viewport.1);
    regions
        .iter()
        .flatten()
        .filter_map(|rect| {
            let (pad_x, pad_y) = (PADDING * sx, PADDING * sy);
            let x0 = (rect[0] * sx - pad_x).floor();
            let y0 = (rect[1] * sy - pad_y).floor();
            let x1 = ((rect[0] + rect[2]) * sx + pad_x).ceil();
            let y1 = ((rect[1] + rect[3]) * sy + pad_y).ceil();
            let (x0, y0) = (x0.max(0.0), y0.max(0.0));
            let (x1, y1) = (x1.min(image.0), y1.min(image.1));
            (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
        })
        .collect()
}

/// What a picture says of itself: how many regions were hidden, and that it
/// may not be all.
pub fn summary(hidden: usize, masked: bool, unread_frames: usize) -> String {
    if !masked {
        return "Not masked: the page as it shows.".to_owned();
    }
    let mut text =
        if hidden == 1 { "1 region hidden".to_owned() } else { format!("{hidden} regions hidden") };
    match unread_frames {
        0 => {}
        1 => text.push_str("; 1 embedded frame from another site could not be read"),
        many => {
            text.push_str(&format!("; {many} embedded frames from other sites could not be read"))
        }
    }
    text + " — password and secret fields, token-shaped text and this tab's secret env values; masking may miss some."
}

/// The thumbnail's caption.
pub fn caption(hidden: usize, masked: bool) -> String {
    match (masked, hidden) {
        (false, _) => "Not masked".to_owned(),
        (true, 1) => "1 region hidden".to_owned(),
        (true, hidden) => format!("{hidden} regions hidden"),
    }
}

/// Reads the fields and the text on screen, in the top frame and the frames
/// of its origin, open shadow roots too; keeps the text nodes for
/// [`RECTS_SCRIPT`]. JSON.
pub const SCAN_SCRIPT: &str = r#"const vw = window.innerWidth, vh = window.innerHeight;
const state = { nodes: [], texts: [], offs: [] };
window.__overtermMask = state;
const fields = [], texts = [];
let unread = 0;
const skip = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE']);
const seen = new Map();
const onScreen = (r, ox, oy) => r.width > 0 && r.height > 0 && r.right + ox > 0 && r.bottom + oy > 0 && r.left + ox < vw && r.top + oy < vh;
const labelOf = (el) => {
  const parts = [];
  try { if (el.labels) for (const l of el.labels) parts.push(l.textContent || ''); } catch (e) {}
  parts.push(el.getAttribute('aria-label') || '', el.getAttribute('placeholder') || '', el.getAttribute('title') || '');
  const by = el.getAttribute('aria-labelledby');
  if (by) for (const id of by.split(/\s+/)) { const n = el.ownerDocument.getElementById(id); if (n) parts.push(n.textContent || ''); }
  return parts.join(' ').replace(/\s+/g, ' ').trim().slice(0, 300);
};
const scan = (root, ox, oy, depth) => {
  if (depth > 8) return;
  for (const el of root.querySelectorAll('input, textarea, select')) {
    const r = el.getBoundingClientRect();
    if (!onScreen(r, ox, oy)) continue;
    const type = (el.getAttribute('type') || '').toLowerCase();
    let value = null;
    if (type !== 'password' && el.type !== 'password') {
      value = el.tagName === 'SELECT' ? (el.selectedOptions[0] ? el.selectedOptions[0].text : '') : String(el.value || '');
    }
    fields.push({ r: [r.left + ox, r.top + oy, r.width, r.height], type: el.type === 'password' ? 'password' : type,
      ac: el.getAttribute('autocomplete') || '', name: el.getAttribute('name') || '', id: el.id || '', label: labelOf(el), value });
  }
  const walker = (root.ownerDocument || root).createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const parent = node.parentElement;
    if (!parent || skip.has(parent.tagName) || node.data.trim().length < 4) continue;
    let visible = seen.get(parent);
    if (visible === undefined) { visible = onScreen(parent.getBoundingClientRect(), ox, oy); seen.set(parent, visible); }
    if (!visible) continue;
    const k = state.nodes.length;
    state.nodes.push(node); state.texts.push(node.data); state.offs.push([ox, oy]);
    texts.push({ k, t: node.data });
  }
  for (const el of root.querySelectorAll('*')) {
    if (el.shadowRoot) scan(el.shadowRoot, ox, oy, depth + 1);
    if (el.tagName === 'IFRAME' || el.tagName === 'FRAME') {
      const r = el.getBoundingClientRect();
      if (!onScreen(r, ox, oy)) continue;
      let doc = null;
      try { doc = el.contentDocument; } catch (e) { doc = null; }
      if (doc && doc.documentElement) scan(doc, ox + r.left + el.clientLeft, oy + r.top + el.clientTop, depth + 1);
      else unread += 1;
    }
  }
};
scan(document, 0, 0, 0);
return JSON.stringify({ vw, vh, sx: window.scrollX, sy: window.scrollY, fields, texts, unread });"#;

/// Each of `ranges` ([node, start, end] in UTF-16) as the rectangles it
/// covers in the top viewport; null when a node changed since the scan.
pub const RECTS_SCRIPT: &str = r#"const state = window.__overtermMask;
if (!state) return JSON.stringify(null);
const out = [];
for (const [k, a, b] of ranges) {
  const node = state.nodes[k];
  if (!node || !node.isConnected || node.data !== state.texts[k] || b > node.data.length) return JSON.stringify(null);
  const o = state.offs[k];
  const range = node.ownerDocument.createRange();
  range.setStart(node, a); range.setEnd(node, b);
  const rects = [];
  for (const c of range.getClientRects()) if (c.width > 0 && c.height > 0) rects.push([c.left + o[0], c.top + o[1], c.width, c.height]);
  out.push(rects);
}
window.__overtermMask = null;
return JSON.stringify(out);"#;

/// Where the viewport is now: compared with the scan's after the picture.
pub const PLACE_SCRIPT: &str = r#"return JSON.stringify([window.innerWidth, window.innerHeight, window.scrollX, window.scrollY]);"#;

/// `png` with an opaque box over each of `boxes` (pixels, top-left origin),
/// as a PNG again.
pub fn draw(png: &[u8], boxes: &[Rect]) -> Result<Vec<u8>, String> {
    let picture = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|it| format!("The picture can't be read: {it}"))?;
    let mut picture = picture.to_rgba8();
    let (width, height) = picture.dimensions();
    for rect in boxes {
        let x0 = rect[0].max(0.0) as u32;
        let y0 = rect[1].max(0.0) as u32;
        let x1 = ((rect[0] + rect[2]).max(0.0) as u32).min(width);
        let y1 = ((rect[1] + rect[3]).max(0.0) as u32).min(height);
        for y in y0..y1 {
            for x in x0..x1 {
                picture.put_pixel(x, y, image::Rgba(BOX));
            }
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|it| format!("The picture can't be written: {it}"))?;
    Ok(out.into_inner())
}

/// The size of a PNG, in pixels.
pub fn size(png: &[u8]) -> Option<(u32, u32)> {
    let reader =
        image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png);
    reader.into_dimensions().ok()
}
