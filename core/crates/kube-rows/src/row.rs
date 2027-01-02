//! One row, in one block of bytes of its own.
//!
//! A list of 10,000 pods is 120,000 cells. Each as a value with a string of its
//! own is what a list weighs; here a row is a header, where each of its texts
//! ends, and the texts one after the other. A row is handed about by counting
//! its holders, its memory goes when the last of them does, and nothing is made
//! of a cell until somebody asks for it.
//!
//! ```text
//! 0   cells, u16                  8   created, i64: milliseconds since 1970
//! 2   the cell with the name      16  a u32 for every piece: what it is, 3 bits,
//! 4   labels, u8                      and where its text ends, 29 bits
//! 5   conditions, u8              …   the texts
//! 6   Argo CD's mark, u8
//! 7   what is kept for others, u8
//! ```
//!
//! The pieces are the cells, the namespace, two for each label, three for each
//! condition and one for each thing kept for others.

use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;

use serde_json::value::RawValue;

use crate::json;
use crate::manifest;
use crate::url;

/// What one row may have at most. A Table has a dozen columns and an object a
/// few labels; what goes beyond is a server's mistake or worse.
pub(crate) const CELLS: usize = 1_000;
pub(crate) const LABELS: usize = 100;
pub(crate) const CONDITIONS: usize = 100;
/// The longest text of a cell, in bytes.
pub(crate) const TEXT: usize = 64 * 1024;
/// The longest name, label or reason. Kubernetes' own limit is 253 and 63.
pub(crate) const NAME: usize = 1_024;
/// How many texts are kept for others, and the longest of them.
const KEPT: usize = 32;
const KEPT_TEXT: usize = 4 * 1024;

const HEADER: usize = 16;
const NO_TIME: i64 = i64::MIN;
const END: u32 = (1 << 29) - 1;

/// What a cell is, as the server sent it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CellKind {
    /// Nothing: `null`, or no such cell.
    None,
    Text,
    Integer,
    Number,
    Bool,
    /// An object or a list, as compact JSON.
    Json,
}

/// A cell of a row, borrowed from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell<'a> {
    pub kind: CellKind,
    /// As `kubectl get` prints it.
    pub text: &'a str,
}

impl Cell<'_> {
    /// Its number, where the server sent one.
    pub fn number(self) -> Option<f64> {
        matches!(self.kind, CellKind::Integer | CellKind::Number).then(|| self.text.parse().ok())?
    }

    /// A whole number, also one that came as text.
    pub fn whole(self) -> Option<i64> {
        match self.kind {
            CellKind::Number => self.number().map(|n| n as i64),
            CellKind::Integer | CellKind::Text => self.text.parse().ok(),
            _ => None,
        }
    }
}

/// Which object a row is. In the order of lists: by namespace, then by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id<'a> {
    /// `None` for an object that lives in none.
    pub namespace: Option<&'a str>,
    pub name: &'a str,
}

impl Id<'_> {
    pub fn to_owned(self) -> RowId {
        RowId { namespace: self.namespace.map(Into::into), name: self.name.into() }
    }
}

/// `shop/web-1`, or `node-1`.
impl fmt::Display for Id<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Some(namespace) = self.namespace {
            write!(f, "{namespace}/")?;
        }
        f.write_str(self.name)
    }
}

/// An [`Id`] of its own, for one kept longer than its row.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RowId {
    namespace: Option<Box<str>>,
    name: Box<str>,
}

impl RowId {
    /// A namespace without a name is none.
    pub fn new(namespace: Option<&str>, name: &str) -> Self {
        Id { namespace: namespace.filter(|n| !n.is_empty()), name }.to_owned()
    }

    pub fn as_ref(&self) -> Id<'_> {
        Id { namespace: self.namespace.as_deref(), name: &self.name }
    }
}

/// One of an object's `status.conditions`, without its message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Condition<'a> {
    pub kind: &'a str,
    pub status: &'a str,
    pub reason: Option<&'a str>,
}

/// What somebody wants kept of each object's metadata, which this crate knows
/// nothing of: given all of it as the server sent it, the texts to keep. They
/// come back from [`Row::kept`] in their order, and a row in which one of them
/// changed is another row. At most 32, each cut at 4 KB.
///
/// The metadata may have what must never be kept, in annotations above all: what
/// is made of it is theirs to answer for.
pub type Keep = fn(metadata: &RawValue) -> Vec<Option<String>>;

/// A row of a list. A copy is another holder of the same bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Row(Arc<[u8]>);

impl Row {
    pub fn id(&self) -> Id<'_> {
        Id { namespace: self.namespace(), name: self.name() }
    }

    pub fn namespace(&self) -> Option<&str> {
        self.piece(self.cells())
    }

    pub fn name(&self) -> &str {
        self.text(self.u16(2).into())
    }

    /// How many cells it has.
    pub fn cells(&self) -> usize {
        self.u16(0).into()
    }

    /// The cell at `at`, one of no kind where there is none.
    pub fn cell(&self, at: usize) -> Cell<'_> {
        if at < self.cells() { self.read(at) } else { Cell { kind: CellKind::None, text: "" } }
    }

    /// When the object was made, in milliseconds since 1970: only where the
    /// list was asked for with the objects' metadata.
    pub fn created(&self) -> Option<i64> {
        let created = i64::from_le_bytes(self.0[8..16].try_into().unwrap_or_default());
        (created != NO_TIME).then_some(created)
    }

    /// Its `app.kubernetes.io/…` labels, where its metadata came with it.
    pub fn labels(&self) -> impl Iterator<Item = (&str, &str)> {
        let first = self.first_label();
        (0..self.0[4].into())
            .map(move |at| (self.text(first + 2 * at), self.text(first + 2 * at + 1)))
    }

    pub fn label(&self, key: &str) -> Option<&str> {
        self.labels().find_map(|(known, value)| (known == key).then_some(value))
    }

    /// Its conditions, where the object came with it.
    pub fn conditions(&self) -> impl Iterator<Item = Condition<'_>> {
        let first = self.first_label() + 2 * usize::from(self.0[4]);
        (0..self.0[5].into()).map(move |at| {
            let at = first + 3 * at;
            Condition { kind: self.text(at), status: self.text(at + 1), reason: self.piece(at + 2) }
        })
    }

    /// Whether its metadata has one of Argo CD's own marks. Which one, and what
    /// it says, is not kept.
    pub fn argo_marked(&self) -> bool {
        self.0[6] != 0
    }

    /// What its list was asked to [keep](Keep) of its metadata; nothing where no
    /// metadata came with it.
    pub fn kept(&self) -> impl ExactSizeIterator<Item = Option<&str>> {
        let first = self.pieces() - usize::from(self.0[7]);
        (0..self.0[7]).map(move |at| self.piece(first + usize::from(at)))
    }

    /// The bytes it takes, its count of holders not among them.
    pub fn size(&self) -> usize {
        self.0.len()
    }

    /// The columns in which it differs from `other`.
    pub fn changed_from(&self, other: &Self) -> Changed {
        if self == other {
            return Changed::default();
        }
        let cells =
            (0..self.cells().max(other.cells())).filter(|at| self.cell(*at) != other.cell(*at));
        let changed = cells.fold(Changed::default(), |changed, at| changed.and(Changed::cell(at)));
        let same = self.created() == other.created()
            && self.argo_marked() == other.argo_marked()
            && self.labels().eq(other.labels())
            && self.conditions().eq(other.conditions())
            && self.kept().eq(other.kept());
        if same { changed } else { changed.and(Changed::BESIDE) }
    }

    fn first_label(&self) -> usize {
        self.cells() + 1
    }

    fn pieces(&self) -> usize {
        let [labels, conditions, _, kept] = [4, 5, 6, 7].map(|at| usize::from(self.0[at]));
        self.first_label() + 2 * labels + 3 * conditions + kept
    }

    fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.0[at], self.0[at + 1]])
    }

    fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.0[at..at + 4].try_into().unwrap_or_default())
    }

    fn read(&self, piece: usize) -> Cell<'_> {
        let texts = HEADER + 4 * self.pieces();
        let end = self.u32(HEADER + 4 * piece);
        let start = if piece == 0 { 0 } else { self.u32(HEADER + 4 * piece - 4) & END };
        let kind = match end >> 29 {
            0 => CellKind::None,
            1 => CellKind::Text,
            2 => CellKind::Integer,
            3 => CellKind::Number,
            4 => CellKind::Bool,
            _ => CellKind::Json,
        };
        // Texts went in whole, so this always is one; checking it costs a cell
        // a few nanoseconds, and spares a line of unsafe.
        let text = &self.0[texts + start as usize..texts + (end & END) as usize];
        Cell { kind, text: str::from_utf8(text).unwrap_or_default() }
    }

    fn piece(&self, at: usize) -> Option<&str> {
        let piece = self.read(at);
        (piece.kind != CellKind::None).then_some(piece.text)
    }

    fn text(&self, at: usize) -> &str {
        self.read(at).text
    }
}

impl fmt::Debug for Row {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let cells: Vec<_> = (0..self.cells()).map(|at| self.cell(at).text).collect();
        write!(f, "{} {cells:?}", self.id())
    }
}

/// What changed in a row: which of its cells, and whether anything beside them
/// (its labels, its conditions, when it was made, what is kept for others). Cells from the 63rd on count
/// as what is beside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changed(u64);

impl Changed {
    const BESIDE: Self = Self(1 << 63);

    pub(crate) fn cell(at: usize) -> Self {
        if at < 63 { Self(1 << at) } else { Self::BESIDE }
    }

    pub(crate) fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// This without the cell at `at`.
    pub fn without(self, at: usize) -> Self {
        if at < 63 { Self(self.0 & !(1 << at)) } else { self }
    }

    pub fn is_nothing(self) -> bool {
        self.0 == 0
    }

    /// Whether the cell at `at` may have changed.
    pub fn has(self, at: usize) -> bool {
        self.0 & Self::cell(at).0 != 0
    }
}

/// What a row's `object` says of it, as much as is kept.
#[derive(Default)]
pub(crate) struct Beside {
    pub(crate) namespace: Option<String>,
    pub(crate) created: Option<i64>,
    pub(crate) labels: Vec<(String, String)>,
    pub(crate) conditions: Vec<(String, String, Option<String>)>,
    pub(crate) argo_marked: bool,
    pub(crate) kept: Vec<Option<String>>,
}

/// Rows in the making. Its buffers serve every row of a list, so a row costs
/// one allocation: its own.
#[derive(Default)]
pub(crate) struct Maker {
    ends: Vec<u32>,
    text: String,
    bytes: Vec<u8>,
}

impl Maker {
    /// Begins a row, and forgets one that was not finished.
    pub(crate) fn begin(&mut self) {
        self.ends.clear();
        self.text.clear();
        // One monstrous row doesn't keep its room for the rest of the watch.
        self.text.shrink_to(1024 * 1024);
        self.bytes.shrink_to(1024 * 1024);
    }

    /// The next cell. A manifest in it goes, but not from its row's `name`, which
    /// is what the object is asked for by. `careful`: any address in it loses its
    /// credentials. `address`: all of it is one. All that first of all, so that a
    /// text cut short has lost them too.
    pub(crate) fn cell(&mut self, raw: &RawValue, name: bool, careful: bool, address: bool) {
        if self.ends.len() >= CELLS {
            return;
        }
        let from = self.text.len();
        let kind = match raw.get().as_bytes().first() {
            Some(b'"') => {
                let text = json::text(raw).unwrap_or_default();
                let cut = if name { None } else { manifest::of_cell(&text) };
                let text = cut.map_or(text, Cow::Owned);
                let whole = if careful && address { url::without_userinfo(&text) } else { text };
                self.text.push_str(&if careful { url::without_credentials(&whole) } else { whole });
                CellKind::Text
            }
            Some(b't' | b'f') => {
                self.text.push_str(raw.get());
                CellKind::Bool
            }
            Some(b'n') | None => CellKind::None,
            Some(b'{' | b'[') => {
                json::write_compact(raw, careful, &mut self.text);
                if let Some(cut) = manifest::of_cell(&self.text[from..]) {
                    self.text.replace_range(from.., &cut);
                }
                CellKind::Json
            }
            Some(_) => self.number(raw.get()),
        };
        let end = from + json::cut(&self.text[from..], TEXT).len();
        self.text.truncate(end);
        self.end(kind);
    }

    /// The next cell, one of our own words.
    pub(crate) fn words(&mut self, text: &str) {
        self.text.push_str(json::cut(text, NAME));
        self.end(CellKind::Text);
    }

    /// A number as `kubectl` prints it: `5.0` and `5e0` are `5`.
    fn number(&mut self, raw: &str) -> CellKind {
        if raw.len() <= 20 && !raw.contains(['.', 'e', 'E']) {
            self.text.push_str(if raw == "-0" { "0" } else { raw });
            return CellKind::Integer;
        }
        // Beside zero, for `-0.0` is one.
        let number = raw.parse::<f64>().unwrap_or_default() + 0.0;
        let short = number == 0.0 || (1e-6..1e21).contains(&number.abs());
        self.text.push_str(&if short { number.to_string() } else { format!("{number:e}") });
        CellKind::Number
    }

    fn end(&mut self, kind: CellKind) {
        // A thousand cells of 64 KB, and what is beside them, are far from 2^29.
        self.ends.push((kind as u32) << 29 | self.text.len() as u32);
    }

    fn piece(&mut self, text: Option<&str>, most: usize) {
        self.text.push_str(json::cut(text.unwrap_or_default(), most));
        self.end(if text.is_some() { CellKind::Text } else { CellKind::None });
    }

    /// The text of the cell at `at`, of the row in the making.
    pub(crate) fn text(&self, at: usize) -> &str {
        let Some(end) = self.ends.get(at) else { return "" };
        let start = if at == 0 { 0 } else { self.ends[at - 1] & END };
        &self.text[start as usize..(end & END) as usize]
    }

    /// The row, its name in the cell at `name`. `None` where that says nothing:
    /// a row without a name is no object.
    pub(crate) fn finish(
        &mut self,
        name: usize,
        namespace: Option<&str>,
        beside: &Beside,
    ) -> Option<Row> {
        if self.text(name).is_empty() {
            return None;
        }
        let cells = self.ends.len();
        // A name that is a list, say, or longer than any may be, is kept as it
        // is: it only has to be the same one the next time.
        self.piece(namespace.filter(|n| !n.is_empty()), NAME);
        for (key, value) in &beside.labels {
            self.piece(Some(key), NAME);
            self.piece(Some(value), NAME);
        }
        for (kind, status, reason) in &beside.conditions {
            self.piece(Some(kind), NAME);
            self.piece(Some(status), NAME);
            self.piece(reason.as_deref(), NAME);
        }
        let kept = &beside.kept[..beside.kept.len().min(KEPT)];
        for text in kept {
            self.piece(text.as_deref(), KEPT_TEXT);
        }
        self.bytes.clear();
        self.bytes.extend((cells as u16).to_le_bytes());
        self.bytes.extend((name as u16).to_le_bytes());
        self.bytes.extend([
            beside.labels.len() as u8,
            beside.conditions.len() as u8,
            beside.argo_marked.into(),
            kept.len() as u8,
        ]);
        self.bytes.extend(beside.created.unwrap_or(NO_TIME).to_le_bytes());
        for end in &self.ends {
            self.bytes.extend_from_slice(&end.to_le_bytes());
        }
        self.bytes.extend_from_slice(self.text.as_bytes());
        Some(Row(Arc::from(&*self.bytes)))
    }
}
