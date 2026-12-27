//! The tar the engine's `archive` endpoint speaks, as little of it as a file
//! browser needs: plain ustar entries written (macOS' `tar` adds extended
//! attributes the engine fails on), GNU's long names and links for what
//! ustar can't hold, and archives read as they come — GNU's long names, PAX's
//! `path`, `linkpath` and `size`, base-256 numbers.

use std::collections::BTreeMap;

use serde::Deserialize;

pub const BLOCK: usize = 512;
/// The largest file a ustar header holds: 11 octal digits.
pub const MAXIMUM_SIZE: i64 = 0o777_7777_7777;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    File,
    Directory,
    Symlink,
    Hardlink,
    Other,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Directory => "directory",
            Kind::Symlink => "symlink",
            Kind::Hardlink => "hardlink",
            Kind::Other => "other",
        }
    }
}

/// One entry's header, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub kind: Kind,
    pub size: i64,
    pub mode: i64,
    /// A Unix second.
    pub modified: i64,
    pub link_target: String,
    pub uid: i64,
    pub gid: i64,
}

/// One entry, its data too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub header: Header,
    pub data: Vec<u8>,
}

/// The zeros that take `size` bytes to the end of their block.
pub fn padding(size: usize) -> usize {
    (BLOCK - size % BLOCK) % BLOCK
}

/// A name as ustar holds it: up to 100 bytes as it is, else its folders in
/// the 155-byte prefix and the rest in the name. None when neither fits.
pub fn split(name: &str) -> Option<(String, String)> {
    let bytes = name.as_bytes();
    if bytes.len() <= 100 {
        return Some((String::new(), name.to_owned()));
    }
    let slash = (0..bytes.len()).rev().find(|&at| bytes[at] == b'/' && bytes.len() - at <= 101)?;
    if slash > 155 {
        return None;
    }
    Some((
        String::from_utf8_lossy(&bytes[..slash]).into_owned(),
        String::from_utf8_lossy(&bytes[slash + 1..]).into_owned(),
    ))
}

#[allow(clippy::too_many_arguments)]
fn block(
    name: &str,
    prefix: &str,
    size: i64,
    mode: i64,
    modified: i64,
    kind: u8,
    uid: i64,
    gid: i64,
    link: &str,
) -> Option<Vec<u8>> {
    if !(0..=MAXIMUM_SIZE).contains(&size) {
        return None;
    }
    let mut header = vec![0_u8; BLOCK];
    let put = |header: &mut Vec<u8>, text: &[u8], offset: usize, length: usize| {
        for (at, byte) in text.iter().take(length).enumerate() {
            header[offset + at] = *byte;
        }
    };
    let octal = |header: &mut Vec<u8>, value: i64, offset: usize, length: usize| {
        let digits = format!("{value:o}");
        let digits = &digits[digits.len().saturating_sub(length - 1)..];
        let text = format!("{digits:0>width$}\0", width = length - 1);
        put(header, text.as_bytes(), offset, length);
    };
    put(&mut header, name.as_bytes(), 0, 100);
    octal(&mut header, mode, 100, 8);
    octal(&mut header, uid, 108, 8);
    octal(&mut header, gid, 116, 8);
    octal(&mut header, size, 124, 12);
    octal(&mut header, modified.clamp(0, MAXIMUM_SIZE), 136, 12);
    put(&mut header, b"        ", 148, 8);
    put(&mut header, &[kind], 156, 1);
    put(&mut header, link.as_bytes(), 157, 100);
    put(&mut header, b"ustar\0", 257, 6);
    put(&mut header, b"00", 263, 2);
    put(&mut header, prefix.as_bytes(), 345, 155);
    let sum: u64 = header.iter().map(|it| u64::from(*it)).sum();
    put(&mut header, format!("{sum:06o}\0 ").as_bytes(), 148, 8);
    Some(header)
}

/// One header block; None for a name ustar can't hold or a size past
/// [`MAXIMUM_SIZE`].
#[allow(clippy::too_many_arguments)]
pub fn header(
    name: &str,
    size: i64,
    mode: i64,
    modified: i64,
    kind: u8,
    uid: i64,
    gid: i64,
    link: &str,
) -> Option<Vec<u8>> {
    let (prefix, short) = split(name)?;
    block(&short, &prefix, size, mode, modified, kind, uid, gid, link)
}

/// One file as a ustar archive: a header, its contents padded, two empty
/// blocks.
pub fn archive(
    name: &str,
    data: &[u8],
    mode: i64,
    modified: i64,
    uid: i64,
    gid: i64,
) -> Option<Vec<u8>> {
    let mut out =
        header(name, i64::try_from(data.len()).ok()?, mode, modified, b'0', uid, gid, "")?;
    out.extend_from_slice(data);
    out.resize(out.len() + padding(data.len()) + 2 * BLOCK, 0);
    Some(out)
}

/// What a drop sends, an item at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemKind {
    File,
    Directory,
    /// A link, kept a link: its target.
    Symlink(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Its name in the archive, a folder's ending in `/`.
    pub name: String,
    pub kind: ItemKind,
    pub size: i64,
    pub mode: i64,
    pub modified: i64,
}

/// `site`, `index.html and site`, `3 items`.
pub fn summary(names: &[String]) -> String {
    match names {
        [] => "nothing".to_owned(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        _ => format!("{} items", names.len()),
    }
}

/// GNU's long name or long link: the text, NUL ended, as the next entry's.
fn long_entry(text: &str, kind: u8) -> Option<Vec<u8>> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    let mut out =
        block("././@LongLink", "", i64::try_from(bytes.len()).ok()?, 0, 0, kind, 0, 0, "")?;
    let pad = padding(bytes.len());
    out.extend(bytes);
    out.resize(out.len() + pad, 0);
    Some(out)
}

/// The blocks before an item's data: a long name ('L') when ustar can't hold
/// its name, a long link ('K') past 100 bytes, then its header, owned by
/// root. None for a file past [`MAXIMUM_SIZE`].
pub fn headers(item: &Item) -> Option<Vec<u8>> {
    let (kind, size, mode, link) = match &item.kind {
        ItemKind::File => (b'0', item.size, item.mode, ""),
        ItemKind::Directory => (b'5', 0, item.mode, ""),
        ItemKind::Symlink(target) => (b'2', 0, 0o777, target.as_str()),
    };
    let mut out = Vec::new();
    let parts = match split(&item.name) {
        Some(parts) => parts,
        None => {
            out.extend(long_entry(&item.name, b'L')?);
            (String::new(), item.name.clone())
        }
    };
    if link.len() > 100 {
        out.extend(long_entry(link, b'K')?);
    }
    out.extend(block(&parts.1, &parts.0, size, mode, item.modified, kind, 0, 0, link)?);
    Some(out)
}

/// An item's bytes in the archive: its headers, its data, padded.
pub fn length(item: &Item) -> i64 {
    let rounded = |size: usize| (size + padding(size)) as i64;
    let mut length = BLOCK as i64;
    if split(&item.name).is_none() {
        length += BLOCK as i64 + rounded(item.name.len() + 1);
    }
    match &item.kind {
        ItemKind::File => {
            length += item.size + padding(usize::try_from(item.size).unwrap_or(0)) as i64
        }
        ItemKind::Symlink(target) if target.len() > 100 => {
            length += BLOCK as i64 + rounded(target.len() + 1)
        }
        _ => {}
    }
    length
}

/// Whether a link's target, read from the link's folder, climbs above the
/// archive's top: the engine refuses the whole archive for one.
pub fn escapes(target: &str, name: &str) -> bool {
    if target.starts_with('/') {
        return false;
    }
    let folders: Vec<&str> = name.split('/').filter(|it| !it.is_empty()).collect();
    let mut depth =
        folders[..folders.len().saturating_sub(1)].iter().filter(|it| **it != ".").count();
    for part in target.split('/').filter(|it| !it.is_empty() && *it != ".") {
        if part == ".." {
            if depth == 0 {
                return true;
            }
            depth -= 1;
        } else {
            depth += 1;
        }
    }
    false
}

/// What the reader says as an archive comes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Entry(Header),
    /// A file's bytes, in order.
    Data(Vec<u8>),
    /// After every entry, one with no data too.
    End,
}

#[derive(Clone, Debug)]
enum State {
    Header,
    Data { left: usize, padding: usize, handed: bool },
    Meta { kind: u8, size: usize },
    Skip(usize),
    Done,
}

/// An archive read as it comes, in pieces of any size. It ends at a zero
/// block.
#[derive(Clone, Debug)]
pub struct Reader {
    state: State,
    carry: Vec<u8>,
    long_name: Option<String>,
    long_link: Option<String>,
    pax: BTreeMap<String, String>,
}

impl Default for Reader {
    fn default() -> Reader {
        Reader {
            state: State::Header,
            carry: Vec::new(),
            long_name: None,
            long_link: None,
            pax: BTreeMap::new(),
        }
    }
}

/// Swift's `Int(text, radix: 8)`: a sign perhaps, octal digits, nothing else.
fn octal(text: &str) -> Option<i64> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if digits.is_empty() || !digits.bytes().all(|it| (b'0'..=b'7').contains(&it)) {
        return None;
    }
    let value = i64::from_str_radix(digits, 8).ok()?;
    Some(if negative { -value } else { value })
}

fn text_until_nul(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|it| *it == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

impl Reader {
    pub fn new() -> Reader {
        Reader::default()
    }

    /// The archive's end was read.
    pub fn finished(&self) -> bool {
        matches!(self.state, State::Done)
    }

    /// Nothing half read: the end, or between two entries.
    pub fn at_boundary(&self) -> bool {
        match self.state {
            State::Done => true,
            State::Header => {
                self.carry.is_empty()
                    && self.long_name.is_none()
                    && self.long_link.is_none()
                    && self.pax.is_empty()
            }
            _ => false,
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Event> {
        let mut input = std::mem::take(&mut self.carry);
        input.extend_from_slice(bytes);
        let mut at = 0;
        let mut events = Vec::new();
        loop {
            match self.state.clone() {
                State::Done => break,
                State::Header => {
                    if input.len() - at < BLOCK {
                        break;
                    }
                    let block = input[at..at + BLOCK].to_vec();
                    at += BLOCK;
                    if block.iter().all(|it| *it == 0) {
                        self.state = State::Done;
                        break;
                    }
                    events.extend(self.header(&block));
                }
                State::Data { left, padding, handed } => {
                    if at >= input.len() {
                        break;
                    }
                    let count = left.min(input.len() - at);
                    if handed {
                        events.push(Event::Data(input[at..at + count].to_vec()));
                    }
                    at += count;
                    if count == left {
                        events.push(Event::End);
                        self.state = if padding > 0 { State::Skip(padding) } else { State::Header };
                    } else {
                        self.state = State::Data { left: left - count, padding, handed };
                    }
                }
                State::Meta { kind, size } => {
                    let whole = size + padding(size);
                    if input.len() - at < whole {
                        break;
                    }
                    let data = input[at..at + size].to_vec();
                    self.meta(kind, &data);
                    at += whole;
                    self.state = State::Header;
                }
                State::Skip(count) => {
                    if at >= input.len() {
                        break;
                    }
                    let skipped = count.min(input.len() - at);
                    at += skipped;
                    self.state =
                        if skipped == count { State::Header } else { State::Skip(count - skipped) };
                }
            }
        }
        if at < input.len() && !self.finished() {
            self.carry = input[at..].to_vec();
        }
        events
    }

    fn header(&mut self, block: &[u8]) -> Vec<Event> {
        let field = |start: usize, length: usize| text_until_nul(&block[start..start + length]);
        let number = |start: usize, length: usize| -> i64 {
            let bytes = &block[start..start + length];
            if bytes[0] & 0x80 != 0 {
                if bytes[0] == 0xff {
                    return 0;
                }
                let mut value = i64::from(bytes[0] & 0x7f);
                for byte in &bytes[1..] {
                    if value > i64::MAX >> 8 {
                        return 0;
                    }
                    value = value << 8 | i64::from(*byte);
                }
                return value;
            }
            octal(field(start, length).trim_matches([' ', '\0'])).unwrap_or(0)
        };
        let kind = block[156];
        let mut size = number(124, 12).max(0);
        if matches!(kind, b'L' | b'K' | b'x' | b'g') {
            let size = usize::try_from(size).unwrap_or(usize::MAX);
            self.state = if size > 1 << 20 {
                State::Skip(size.saturating_add(padding(size)))
            } else if size == 0 {
                State::Header
            } else {
                State::Meta { kind, size }
            };
            return Vec::new();
        }
        if let Some(said) = self.pax.get("size").and_then(|it| swift_int(it)) {
            size = said;
        }
        let prefix = field(345, 155);
        let mut name =
            if prefix.is_empty() { field(0, 100) } else { format!("{prefix}/{}", field(0, 100)) };
        if let Some(long) = self.long_name.take().or_else(|| self.pax.get("path").cloned()) {
            name = long;
        }
        let link = self
            .long_link
            .take()
            .or_else(|| self.pax.get("linkpath").cloned())
            .unwrap_or_else(|| field(157, 100));
        self.pax.clear();
        let entry_kind = match kind {
            0 | b'0' | b'7' => Kind::File,
            b'5' => Kind::Directory,
            b'2' => Kind::Symlink,
            b'1' => Kind::Hardlink,
            _ => Kind::Other,
        };
        let header = Header {
            name,
            kind: entry_kind,
            size,
            mode: number(100, 8),
            modified: number(136, 12),
            link_target: link,
            uid: number(108, 8),
            gid: number(116, 8),
        };
        // As Go reads them: links, devices, folders and pipes have no data.
        let follows = if (b'1'..=b'6').contains(&kind) { 0 } else { size };
        if follows <= 0 {
            self.state = State::Header;
            return vec![Event::Entry(header), Event::End];
        }
        let follows = usize::try_from(follows).unwrap_or(usize::MAX);
        self.state = State::Data {
            left: follows,
            padding: padding(follows),
            handed: entry_kind == Kind::File,
        };
        vec![Event::Entry(header)]
    }

    fn meta(&mut self, kind: u8, data: &[u8]) {
        match kind {
            b'L' => self.long_name = Some(text_until_nul(data)),
            b'K' => self.long_link = Some(text_until_nul(data)),
            b'x' => self.pax.extend(pax_records(data)),
            _ => {}
        }
    }
}

fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Every entry of an archive; an entry cut short keeps what came of it.
pub fn entries(archive: &[u8]) -> Vec<Entry> {
    let mut reader = Reader::new();
    let mut entries = Vec::new();
    let mut current: Option<Entry> = None;
    for event in reader.feed(archive) {
        match event {
            Event::Entry(header) => current = Some(Entry { header, data: Vec::new() }),
            Event::Data(data) => {
                if let Some(current) = &mut current {
                    current.data.extend(data);
                }
            }
            Event::End => entries.extend(current.take()),
        }
    }
    entries.extend(current);
    entries
}

/// A PAX extended header's `<length> key=value\n` records, by key.
pub fn pax_records(data: &[u8]) -> BTreeMap<String, String> {
    let mut records = BTreeMap::new();
    let mut at = 0;
    while at < data.len() {
        let Some(space) = data[at..].iter().position(|it| *it == b' ').map(|it| at + it) else {
            break;
        };
        let Some(length) = swift_int(&String::from_utf8_lossy(&data[at..space])) else { break };
        let Ok(length) = usize::try_from(length) else { break };
        if length <= space - at || at + length > data.len() {
            break;
        }
        let mut record = &data[space + 1..at + length];
        if record.last() == Some(&b'\n') {
            record = &record[..record.len() - 1];
        }
        if let Some(equals) = record.iter().position(|it| *it == b'=') {
            records.insert(
                String::from_utf8_lossy(&record[..equals]).into_owned(),
                String::from_utf8_lossy(&record[equals + 1..]).into_owned(),
            );
        }
        at += length;
    }
    records
}

/// What `X-Docker-Container-Path-Stat` says about a path.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PathStat {
    pub name: String,
    pub size: i64,
    /// Go's FileMode: the permission bits, and a high bit for a folder.
    pub mode: u32,
    pub mtime: String,
    #[serde(rename = "linkTarget")]
    pub link_target: String,
}

impl PathStat {
    pub fn is_directory(&self) -> bool {
        self.mode & (1 << 31) != 0
    }

    pub fn is_symlink(&self) -> bool {
        self.mode & (1 << 27) != 0
    }

    /// The header's base64 JSON; None for what isn't one.
    pub fn parse(header: &str) -> Option<PathStat> {
        let value: serde_json::Value = serde_json::from_slice(&base64(header)?).ok()?;
        if !value.is_object() {
            return None;
        }
        serde_json::from_value(value).ok()
    }
}

/// Foundation's `Data(base64Encoded:)`: the standard alphabet, padded to a
/// multiple of four, nothing else.
pub fn base64(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let value = |byte: u8| -> Option<u32> {
        Some(match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for (index, group) in bytes.chunks(4).enumerate() {
        let last = index + 1 == bytes.len() / 4;
        let pads = group.iter().rev().take_while(|it| **it == b'=').count();
        if pads > 2 || (pads > 0 && !last) {
            return None;
        }
        let mut bits = 0_u32;
        for byte in &group[..4 - pads] {
            bits = bits << 6 | value(*byte)?;
        }
        bits <<= 6 * pads as u32;
        let decoded = [(bits >> 16) as u8, (bits >> 8) as u8, bits as u8];
        out.extend_from_slice(&decoded[..3 - pads]);
    }
    Some(out)
}
