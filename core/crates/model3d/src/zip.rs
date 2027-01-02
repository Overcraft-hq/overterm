//! The files in a zip (a 3MF, a USDZ), as its directory lists them, each
//! taken out only when asked for and never past a cap counted as the bytes
//! come: a zip's own word on how large a file is isn't believed.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};
use overterm_reader::size;

use crate::error::{Error, Result};
use crate::format::Format;
use crate::limits::{Job, grouped};
use crate::text::{u16_at, u32_at, u64_at};

struct Entry {
    name: String,
    method: u16,
    flags: u16,
    packed: usize,
    offset: usize,
}

pub(crate) struct Zip<'a> {
    bytes: &'a [u8],
    format: Format,
    job: Job<'a>,
    entries: Vec<Entry>,
    /// By name, in lower case: a 3MF's parts are the same in either.
    by_name: HashMap<String, usize>,
    /// Every file's bytes so far.
    taken: Cell<u64>,
}

/// A part's name begins with a slash in 3MF and with none in the zip.
pub(crate) fn normal(name: &str) -> String {
    name.replace('\\', "/").trim_start_matches('/').to_lowercase()
}

impl<'a> Zip<'a> {
    pub fn new(bytes: &'a [u8], format: Format, job: &Job<'a>) -> Result<Self> {
        let limits = job.limits;
        let damaged = || Error::damaged(damaged(format));
        let (start, count) = directory(bytes).ok_or_else(damaged)?;
        if count > limits.zip_entries as u64 {
            return Err(Error::too_large(format!(
                "This {} file holds too many files to read: more than {}.",
                format.name(),
                grouped(limits.zip_entries)
            )));
        }
        let mut entries = Vec::with_capacity(count as usize);
        let mut by_name = HashMap::with_capacity(count as usize);
        let mut at = usize::try_from(start).map_err(|_| damaged())?;
        for _ in 0..count {
            let (entry, next) = entry(bytes, at).ok_or_else(damaged)?;
            by_name.insert(normal(&entry.name), entries.len());
            entries.push(entry);
            at = next;
        }
        Ok(Self { bytes, format, job: *job, entries, by_name, taken: Cell::new(0) })
    }

    /// In the order the directory has them.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| &*entry.name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.by_name.contains_key(&normal(name))
    }

    /// The file's bytes; none when there is none of that name.
    pub fn file(&self, name: &str, most: u64) -> Result<Option<Cow<'a, [u8]>>> {
        let Some(&at) = self.by_name.get(&normal(name)) else { return Ok(None) };
        let entry = &self.entries[at];
        let format = self.format.name();
        if entry.flags & 1 != 0 {
            return Err(Error::unsupported(format!(
                "This {format} file is encrypted, so it can't be shown."
            )));
        }
        let limit = self.job.limits.unpacked_bytes;
        let left = (limit - self.taken.get()).min(most);
        let too_large = || {
            Error::too_large(format!(
                "This {format} file unpacks to more than {}, too much to show here.",
                size(limit.min(most))
            ))
        };
        let packed = data(self.bytes, entry).ok_or_else(|| Error::damaged(damaged(self.format)))?;
        let out = match entry.method {
            0 if packed.len() as u64 <= left => Cow::Borrowed(packed),
            0 => return Err(too_large()),
            8 => Cow::Owned(self.unpack(packed, left)?.ok_or_else(too_large)?),
            method => {
                return Err(Error::unsupported(format!(
                    "This {format} file is packed in a way that isn't read (method {method})."
                )));
            }
        };
        self.taken.set(self.taken.get() + out.len() as u64);
        Ok(Some(out))
    }

    /// None when there is more than `left` in it.
    fn unpack(&self, mut packed: &[u8], left: u64) -> Result<Option<Vec<u8>>> {
        const CHUNK: usize = 1 << 18;
        let damaged = || Error::damaged(damaged(self.format));
        let mut state = InflateState::new_boxed(DataFormat::Raw);
        let mut out = Vec::new();
        let mut chunk = vec![0; CHUNK];
        loop {
            self.job.check()?;
            let step = inflate(&mut state, packed, &mut chunk, MZFlush::None);
            packed = &packed[step.bytes_consumed..];
            if (out.len() + step.bytes_written) as u64 > left {
                return Ok(None);
            }
            out.extend_from_slice(&chunk[..step.bytes_written]);
            match step.status {
                Ok(MZStatus::StreamEnd) => return Ok(Some(out)),
                Ok(MZStatus::Ok) if step.bytes_written > 0 || step.bytes_consumed > 0 => {}
                Err(MZError::Buf) if step.bytes_written > 0 => {}
                _ => return Err(damaged()),
            }
        }
    }
}

fn damaged(format: Format) -> String {
    format!("This {} file is damaged: it isn't a whole zip.", format.name())
}

/// Where the directory begins and how many files it lists.
fn directory(bytes: &[u8]) -> Option<(u64, u64)> {
    // Its end: a record of 22 bytes and a comment of at most 65,535.
    let last = bytes.len().checked_sub(22)?;
    let end = (last.saturating_sub(65_535)..=last)
        .rev()
        .find(|&at| bytes[at..].starts_with(b"PK\x05\x06"))?;
    let count = u16_at(bytes, end + 10)?;
    let start = u32_at(bytes, end + 16)?;
    // Zip64: its locator just before, naming the record with the real numbers.
    if (count == u16::MAX || start == u32::MAX)
        && let Some(locator) = end.checked_sub(20)
        && u32_at(bytes, locator) == Some(0x0706_4B50)
    {
        let record = usize::try_from(u64_at(bytes, locator + 8)?).ok()?;
        if u32_at(bytes, record)? != 0x0606_4B50 {
            return None;
        }
        return Some((
            u64_at(bytes, record.checked_add(48)?)?,
            u64_at(bytes, record.checked_add(32)?)?,
        ));
    }
    Some((start.into(), count.into()))
}

fn entry(bytes: &[u8], at: usize) -> Option<(Entry, usize)> {
    if u32_at(bytes, at)? != 0x0201_4B50 {
        return None;
    }
    let packed = u32_at(bytes, at + 20)?;
    let whole = u32_at(bytes, at + 24)?;
    let [name, extra, comment] =
        [u16_at(bytes, at + 28)?, u16_at(bytes, at + 30)?, u16_at(bytes, at + 32)?]
            .map(usize::from);
    let offset = u32_at(bytes, at + 42)?;
    let names = at + 46;
    let extras = names + name;
    let next = extras + extra + comment;
    if next > bytes.len() {
        return None;
    }
    let (mut packed_bytes, mut place) = (u64::from(packed), u64::from(offset));
    let mut field = extras;
    while let (Some(id), Some(length)) = (u16_at(bytes, field), u16_at(bytes, field + 2)) {
        if field + 4 > extras + extra {
            break;
        }
        if id == 1 {
            let mut value = field + 4;
            let mut long = |short: u32| {
                (short == u32::MAX).then(|| {
                    value += 8;
                    u64_at(bytes, value - 8)
                })
            };
            long(whole);
            packed_bytes = long(packed).flatten().unwrap_or(packed_bytes);
            place = long(offset).flatten().unwrap_or(place);
            break;
        }
        field += 4 + usize::from(length);
    }
    let entry = Entry {
        name: String::from_utf8_lossy(&bytes[names..extras]).into_owned(),
        flags: u16_at(bytes, at + 8)?,
        method: u16_at(bytes, at + 10)?,
        packed: usize::try_from(packed_bytes).ok()?,
        offset: usize::try_from(place).ok()?,
    };
    Some((entry, next))
}

fn data<'a>(bytes: &'a [u8], entry: &Entry) -> Option<&'a [u8]> {
    let at = entry.offset;
    if u32_at(bytes, at)? != 0x0403_4B50 {
        return None;
    }
    let skipped = usize::from(u16_at(bytes, at.checked_add(26)?)?)
        + usize::from(u16_at(bytes, at.checked_add(28)?)?);
    let start = at.checked_add(30)?.checked_add(skipped)?;
    bytes.get(start..start.checked_add(entry.packed)?)
}
