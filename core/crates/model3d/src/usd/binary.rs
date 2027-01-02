//! USD as bytes (`.usdc`): tables of words, paths and fields at the file's
//! end, and values anywhere, each read when asked for.
//!
//! Every place and size in it is checked before it is used, and nothing is
//! made room for before the bytes that fill it are known to be there: what
//! is packed may still open into a thousand times its size, so counts have
//! caps of their own.

use std::borrow::Cow;

use super::value::{Data, Layer, Link, Links, Numbers, Prim, Value, Values, Variant};
use crate::error::{Error, Result};
use crate::limits::{Job, grouped};
use crate::text::{array, u32_at, u64_at};

pub(super) const SIGN: &[u8] = b"PXR-USDC";
/// The most words, paths, fields and objects each.
const TABLE: usize = 4_000_000;
/// The deepest a path goes, and a value in a value.
const DEPTH: usize = 512;
const VALUE_DEPTH: usize = 32;
/// Shorter arrays are never packed.
const PACKED: usize = 16;

pub(super) struct Binary<'a> {
    bytes: Cow<'a, [u8]>,
    version: [u8; 3],
    words: Vec<String>,
    /// Numbers of words.
    strings: Vec<u32>,
    /// A field's name, by its word, and its value.
    fields: Vec<(u32, u64)>,
    /// Runs of numbers of fields, each ended by `u32::MAX`.
    sets: Vec<u32>,
    paths: Vec<Path>,
    /// Where an object's run begins.
    objects: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Path {
    parent: u32,
    /// Its last part, a word's number.
    word: u32,
    is_property: bool,
    is_there: bool,
    depth: u32,
}

const NOWHERE: Path =
    Path { parent: u32::MAX, word: 0, is_property: false, is_there: false, depth: 0 };

fn damaged(what: &str) -> Error {
    Error::damaged(format!("This USD file is damaged: {what}."))
}

fn cut_short() -> Error {
    damaged("it is cut short")
}

pub(super) fn read<'a>(bytes: Cow<'a, [u8]>, job: &Job) -> Result<Layer<'a>> {
    let version = array::<3>(&bytes, 8).ok_or_else(cut_short)?;
    if version[0] != 0 {
        return Err(Error::unsupported("This USD file is of a newer kind, which isn't read yet."));
    }
    let contents = u64_at(&bytes, 16).ok_or_else(cut_short)?;
    let mut binary = Binary {
        bytes,
        version,
        words: Vec::new(),
        strings: Vec::new(),
        fields: Vec::new(),
        sets: Vec::new(),
        paths: Vec::new(),
        objects: Vec::new(),
    };
    let tables = binary.tables(contents).ok_or_else(cut_short)?;
    let [words, strings, fields, sets, paths, specs] = tables;
    binary.read_words(words, job)?;
    binary.strings = {
        let mut reader = binary.reader(strings);
        let count = reader.count().ok_or_else(cut_short)?;
        reader.u32s(count).ok_or_else(cut_short)?
    };
    binary.fields = binary.read_fields(fields)?;
    binary.sets = {
        let mut reader = binary.reader(sets);
        let count = reader.count().ok_or_else(cut_short)?;
        reader.table(count).ok_or_else(cut_short)?
    };
    job.check()?;
    binary.read_paths(paths, job)?;
    let objects = binary.read_objects(specs)?;
    let prims = binary.tree(objects, job)?;
    Ok(Layer { prims, data: Data::Binary(binary) })
}

/// Bytes read one after another; none past their end.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    version: [u8; 3],
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(length)?;
        let taken = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(taken)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.array::<1>()?[0])
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    fn f64(&mut self) -> Option<f64> {
        self.array().map(f64::from_le_bytes)
    }

    /// How many entries a table or a list has.
    fn count(&mut self) -> Option<usize> {
        usize::try_from(self.u64()?).ok().filter(|count| *count <= TABLE)
    }

    fn u32s(&mut self, count: usize) -> Option<Vec<u32>> {
        let bytes = self.take(count.checked_mul(4)?)?;
        Some(bytes.as_chunks().0.iter().map(|item| u32::from_le_bytes(*item)).collect())
    }

    /// A table's numbers: packed since 0.4.
    fn table(&mut self, count: usize) -> Option<Vec<u32>> {
        if self.version < [0, 4, 0] {
            return self.u32s(count);
        }
        Some(self.packed(count)?.into_iter().map(|value| value as u32).collect())
    }

    /// Whole numbers written as steps from one to the next, and packed.
    fn packed(&mut self, count: usize) -> Option<Vec<i32>> {
        let length = usize::try_from(self.u64()?).ok()?;
        let most = packed_size(count, 4)?;
        let bytes = unpacked(self.take(length)?, most)?;
        let mut out = Vec::with_capacity(count.min(bytes.len().saturating_mul(4)));
        steps::<4>(&bytes, count, |value| out.push(value as i32))?;
        Some(out)
    }
}

/// The most bytes `count` numbers of `width` bytes take as steps.
fn packed_size(count: usize, width: usize) -> Option<usize> {
    count.checked_mul(width)?.checked_add(count.div_ceil(4))?.checked_add(width)
}

/// The commonest step, two bits a number that say how wide its own step is,
/// and the steps.
fn steps<const N: usize>(bytes: &[u8], count: usize, mut each: impl FnMut(i64)) -> Option<()> {
    let wide = N == 8;
    let common = if wide {
        i64::from_le_bytes(array(bytes, 0)?)
    } else {
        i64::from(i32::from_le_bytes(array(bytes, 0)?))
    };
    let codes = bytes.get(N..N.checked_add(count.div_ceil(4))?)?;
    let mut at = N + codes.len();
    let mut value = 0i64;
    for item in 0..count {
        let step = match codes[item / 4] >> (item % 4 * 2) & 3 {
            0 => common,
            code => {
                let width = if wide { 1usize << code } else { 1 << (code - 1) };
                let step = match width {
                    1 => i64::from(i8::from_le_bytes(array(bytes, at)?)),
                    2 => i64::from(i16::from_le_bytes(array(bytes, at)?)),
                    4 => i64::from(i32::from_le_bytes(array(bytes, at)?)),
                    _ => i64::from_le_bytes(array(bytes, at)?),
                };
                at += width;
                step
            }
        };
        value = value.wrapping_add(step);
        if !wide {
            value = i64::from(value as i32);
        }
        each(value);
    }
    Some(())
}

/// One or more LZ4 blocks, `most` bytes at most once open.
fn unpacked(packed: &[u8], most: usize) -> Option<Vec<u8>> {
    let (&blocks, mut rest) = packed.split_first()?;
    let mut out = Vec::new();
    if blocks == 0 {
        lz4(rest, &mut out, most)?;
        return Some(out);
    }
    for _ in 0..blocks {
        let length = u32_at(rest, 0)? as usize;
        lz4(rest.get(4..length.checked_add(4)?)?, &mut out, most)?;
        rest = &rest[length + 4..];
    }
    Some(out)
}

/// An LZ4 block put at the end of `out`.
fn lz4(mut packed: &[u8], out: &mut Vec<u8>, most: usize) -> Option<()> {
    fn long(first: u8, packed: &mut &[u8]) -> Option<usize> {
        let mut length = usize::from(first);
        if first == 15 {
            loop {
                let (&more, rest) = packed.split_first()?;
                *packed = rest;
                length = length.checked_add(more.into())?;
                if more != 255 {
                    break;
                }
            }
        }
        Some(length)
    }
    let start = out.len();
    while let Some((&token, rest)) = packed.split_first() {
        packed = rest;
        let plain = long(token >> 4, &mut packed)?;
        if plain > packed.len() || out.len() + plain > most {
            return None;
        }
        let (bytes, rest) = packed.split_at(plain);
        out.extend_from_slice(bytes);
        packed = rest;
        if packed.is_empty() {
            break;
        }
        let back = usize::from(u16::from_le_bytes(array(packed, 0)?));
        packed = &packed[2..];
        let length = long(token & 15, &mut packed)? + 4;
        if back == 0 || back > out.len() - start || out.len() + length > most {
            return None;
        }
        let from = out.len() - back;
        if back >= length {
            out.extend_from_within(from..from + length);
        } else {
            // It copies what it has just written.
            for at in from..from + length {
                out.push(out[at]);
            }
        }
    }
    Some(())
}

// A value's own 64 bits: what it is, and where, or itself when it is small.

const IS_ARRAY: u64 = 1 << 63;
const IS_INLINE: u64 = 1 << 62;
const IS_PACKED: u64 = 1 << 61;

/// Numbers as one kind writes them.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    U8,
    I32,
    U32,
    I64,
    U64,
    Half,
    F32,
    F64,
}

impl Part {
    fn size(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::Half => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::I64 | Self::U64 | Self::F64 => 8,
        }
    }

    fn read(self, bytes: &[u8]) -> f64 {
        fn part<const N: usize>(bytes: &[u8]) -> [u8; N] {
            array(bytes, 0).unwrap_or([0; N])
        }
        match self {
            Self::U8 => part::<1>(bytes)[0].into(),
            Self::I32 => i32::from_le_bytes(part(bytes)).into(),
            Self::U32 => u32::from_le_bytes(part(bytes)).into(),
            Self::I64 => i64::from_le_bytes(part(bytes)) as f64,
            Self::U64 => u64::from_le_bytes(part(bytes)) as f64,
            Self::Half => half(u16::from_le_bytes(part(bytes))),
            Self::F32 => f32::from_le_bytes(part(bytes)).into(),
            Self::F64 => f64::from_le_bytes(part(bytes)),
        }
    }
}

fn half(bits: u16) -> f64 {
    let sign = if bits >> 15 == 1 { -1.0 } else { 1.0 };
    let fraction = f64::from(bits & 0x3FF) / 1024.0;
    sign * match bits >> 10 & 0x1F {
        0 => fraction * 2f64.powi(-14),
        31 if fraction == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        power => (1.0 + fraction) * 2f64.powi(i32::from(power) - 15),
    }
}

/// What a kind of value is made of, by its number: how many numbers and of
/// what. None for kinds that aren't numbers.
fn numeric(kind: u8) -> Option<(usize, Part)> {
    Some(match kind {
        1 | 2 => (1, Part::U8),
        3 => (1, Part::I32),
        4 => (1, Part::U32),
        5 => (1, Part::I64),
        6 => (1, Part::U64),
        7 => (1, Part::Half),
        8 => (1, Part::F32),
        9 | 56 => (1, Part::F64),
        13 => (4, Part::F64),
        14 => (9, Part::F64),
        15 => (16, Part::F64),
        16 => (4, Part::F64),
        17 => (4, Part::F32),
        18 => (4, Part::Half),
        19..=30 => {
            let width = usize::from(kind - 19) / 4 + 2;
            (width, [Part::F64, Part::F32, Part::Half, Part::I32][usize::from(kind - 19) % 4])
        }
        _ => return None,
    })
}

const STRING: u8 = 10;
const TOKEN: u8 = 11;
const ASSET: u8 = 12;

impl Binary<'_> {
    fn reader(&self, (at, length): (usize, usize)) -> Reader<'_> {
        let bytes = &self.bytes[..(at + length).min(self.bytes.len())];
        Reader { bytes, at, version: self.version }
    }

    fn from(&self, at: u64) -> Option<Reader<'_>> {
        let at = usize::try_from(at).ok()?;
        Some(Reader { bytes: &self.bytes, at, version: self.version })
    }

    /// Where the six tables stand.
    fn tables(&self, at: u64) -> Option<[(usize, usize); 6]> {
        let mut reader = self.from(at)?;
        let mut found = [None; 6];
        for _ in 0..reader.u64()?.min(64) {
            let name = reader.array::<16>()?;
            let (start, length) = (reader.u64()?, reader.u64()?);
            let names: [&[u8]; 6] =
                [b"TOKENS", b"STRINGS", b"FIELDS", b"FIELDSETS", b"PATHS", b"SPECS"];
            let name = name.split(|byte| *byte == 0).next()?;
            if let Some(at) = names.iter().position(|known| *known == name) {
                let (start, length) = (usize::try_from(start).ok()?, usize::try_from(length).ok()?);
                self.bytes.get(start..start.checked_add(length)?)?;
                found[at] = Some((start, length));
            }
        }
        let [a, b, c, d, e, f] = found;
        Some([a?, b?, c?, d?, e?, f?])
    }

    fn read_words(&mut self, table: (usize, usize), job: &Job) -> Result<()> {
        let mut reader = self.reader(table);
        let count = reader.count().ok_or_else(cut_short)?;
        let length = reader.u64().and_then(|length| usize::try_from(length).ok());
        let length = length.ok_or_else(cut_short)?;
        // Each word ends with a zero.
        let bytes = if self.version < [0, 4, 0] {
            reader.take(length).map(<[u8]>::to_vec)
        } else {
            let most = usize::try_from(job.limits.unpacked_bytes).unwrap_or(usize::MAX);
            let packed = reader.u64().and_then(|packed| usize::try_from(packed).ok());
            packed.and_then(|packed| unpacked(reader.take(packed)?, length.min(most)))
        };
        let bytes = bytes.ok_or_else(cut_short)?;
        let words = bytes.split(|byte| *byte == 0).take(count);
        self.words = words.map(|word| String::from_utf8_lossy(word).into_owned()).collect();
        Ok(())
    }

    fn read_fields(&self, table: (usize, usize)) -> Result<Vec<(u32, u64)>> {
        let mut reader = self.reader(table);
        let read = |reader: &mut Reader| {
            let count = reader.count()?;
            if self.version < [0, 4, 0] {
                return (0..count)
                    .map(|_| {
                        reader.u32()?;
                        Some((reader.u32()?, reader.u64()?))
                    })
                    .collect::<Option<Vec<_>>>();
            }
            let names = reader.table(count)?;
            let length = usize::try_from(reader.u64()?).ok()?;
            let values = unpacked(reader.take(length)?, count.checked_mul(8)?)?;
            let values = values.as_chunks().0.iter().map(|item| u64::from_le_bytes(*item));
            (values.len() == count).then(|| names.into_iter().zip(values).collect())
        };
        read(&mut reader).ok_or_else(cut_short)
    }

    fn read_paths(&mut self, table: (usize, usize), job: &Job) -> Result<()> {
        let mut reader = self.reader(table);
        let count = reader.count().ok_or_else(cut_short)?;
        let mut paths = vec![NOWHERE; count];
        if self.version < [0, 4, 0] {
            self.linked_paths(&mut reader, &mut paths, job)?;
        } else {
            let tables = (|| {
                let count = reader.count()?;
                Some([reader.table(count)?, reader.table(count)?, reader.table(count)?])
            })();
            let [numbers, words, jumps] = tables.ok_or_else(cut_short)?;
            // Places to come back to, with the path each hangs from.
            let mut later = vec![(0usize, u32::MAX)];
            let mut steps = 0;
            while let Some((mut at, mut parent)) = later.pop() {
                while at < numbers.len() {
                    job.every(steps)?;
                    steps += 1;
                    let word = words[at] as i32;
                    let made =
                        self.path(&mut paths, numbers[at], parent, word.unsigned_abs(), word < 0);
                    made.ok_or_else(|| damaged("its objects have no order"))?;
                    let jump = jumps[at] as i32;
                    let has_child = jump > 0 || jump == -1;
                    let has_sibling = jump >= 0;
                    if has_child {
                        if has_sibling {
                            later.push((at + jump as usize, parent));
                        }
                        parent = numbers[at];
                    }
                    if !has_child && !has_sibling {
                        break;
                    }
                    at += 1;
                }
            }
        }
        self.paths = paths;
        Ok(())
    }

    /// Each path is said once, after the one it hangs from.
    fn path(
        &self,
        paths: &mut [Path],
        number: u32,
        parent: u32,
        word: u32,
        is_property: bool,
    ) -> Option<()> {
        let depth = match paths.get(parent as usize) {
            Some(parent) => parent.depth + 1,
            None => 0,
        };
        let path = paths.get_mut(number as usize).filter(|path| !path.is_there)?;
        if depth as usize > DEPTH || word as usize >= self.words.len().max(1) {
            return None;
        }
        *path = Path { parent, word, is_property, is_there: true, depth };
        Some(())
    }

    /// Before 0.4: a tree written as it is walked, siblings by their place.
    fn linked_paths(&self, reader: &mut Reader, paths: &mut [Path], job: &Job) -> Result<()> {
        let mut later = vec![(reader.at as u64, u32::MAX)];
        let mut steps = 0;
        while let Some((at, mut parent)) = later.pop() {
            let mut reader = self.from(at).ok_or_else(cut_short)?;
            loop {
                job.every(steps)?;
                steps += 1;
                let head = (|| {
                    if self.version == [0, 0, 1] {
                        reader.u32()?;
                    }
                    let (number, word) = (reader.u32()?, reader.u32()?);
                    let bits = reader.u8()?;
                    if self.version == [0, 0, 1] {
                        reader.take(3)?;
                    }
                    Some((number, word, bits))
                })();
                let (number, word, bits) = head.ok_or_else(cut_short)?;
                let made = self.path(paths, number, parent, word, bits & 4 != 0);
                made.ok_or_else(|| damaged("its objects have no order"))?;
                let (has_child, has_sibling) = (bits & 1 != 0, bits & 2 != 0);
                if has_child {
                    if has_sibling {
                        later.push((reader.u64().ok_or_else(cut_short)?, parent));
                    }
                    parent = number;
                }
                if !has_child && !has_sibling {
                    break;
                }
            }
        }
        Ok(())
    }

    /// Every object's path, run of fields and kind.
    fn read_objects(&self, table: (usize, usize)) -> Result<[Vec<u32>; 3]> {
        let mut reader = self.reader(table);
        let read = |reader: &mut Reader| {
            let count = reader.count()?;
            if self.version >= [0, 4, 0] {
                return Some([reader.table(count)?, reader.table(count)?, reader.table(count)?]);
            }
            let mut out = [const { Vec::new() }; 3];
            for _ in 0..count {
                if self.version == [0, 0, 1] {
                    reader.u32()?;
                }
                for list in &mut out {
                    list.push(reader.u32()?);
                }
            }
            Some(out)
        };
        read(&mut reader).ok_or_else(cut_short)
    }

    /// The prims, their properties and variants, hung on one another.
    fn tree(&mut self, objects: [Vec<u32>; 3], job: &Job) -> Result<Vec<Prim>> {
        const ATTRIBUTE: u32 = 1;
        const PRIM: u32 = 6;
        const ROOT: u32 = 7;
        const RELATIONSHIP: u32 = 8;
        const VARIANT: u32 = 10;
        let [paths, sets, kinds] = objects;
        let mut prims = vec![Prim::default()];
        // By the number of its path.
        let mut at_path = vec![u32::MAX; self.paths.len()];
        for (object, (&path, &kind)) in paths.iter().zip(&kinds).enumerate() {
            let there = self.paths.get(path as usize).is_some_and(|path| path.is_there);
            if !there || !matches!(kind, PRIM | ROOT | VARIANT) {
                continue;
            }
            let number = if kind == ROOT { 0 } else { prims.len() };
            if number > 0 {
                prims.push(Prim::default());
            }
            prims[number].fields = object;
            at_path[path as usize] = number as u32;
        }
        self.objects = sets;
        if prims.len() > job.limits.vertices {
            let most = grouped(job.limits.vertices);
            return Err(Error::too_large(format!(
                "Too many objects to show here: more than {most}."
            )));
        }
        for (object, (&path, &kind)) in paths.iter().zip(&kinds).enumerate() {
            job.every(object)?;
            let Some(path) = self.paths.get(path as usize).filter(|path| path.is_there) else {
                continue;
            };
            let above = at_path.get(path.parent as usize).copied().unwrap_or(u32::MAX) as usize;
            let word = self.word(path.word).to_string();
            match kind {
                PRIM if above < prims.len() => {
                    let own = at_path[paths[object] as usize] as usize;
                    // A child whose object says so itself is no child.
                    if own != above && own != 0 {
                        prims[above].add_child(word, own);
                    }
                }
                VARIANT if above < prims.len() => {
                    let own = at_path[paths[object] as usize] as usize;
                    let inner = word.trim_start_matches('{').trim_end_matches('}');
                    if let Some((set, name)) = inner.split_once('=')
                        && own != above
                    {
                        let (set, name) = (set.to_string(), name.to_string());
                        prims[above].variants.push(Variant { set, name, prim: own });
                    }
                }
                ATTRIBUTE | RELATIONSHIP if above < prims.len() => {
                    prims[above].properties.insert(word, object);
                }
                _ => {}
            }
        }
        // Their own order, which the tables needn't have.
        for prim in &mut prims {
            if prim.children.len() < 2 {
                continue;
            }
            let Some(Value::Words(order)) = self.field(prim.fields, "primChildren", job)? else {
                continue;
            };
            let rank: std::collections::HashMap<&str, usize> =
                order.iter().enumerate().map(|(at, name)| (&**name, at)).collect();
            prim.children.sort_by_key(|(name, _)| rank.get(&**name).copied().unwrap_or(usize::MAX));
        }
        Ok(prims)
    }

    fn word(&self, number: u32) -> &str {
        self.words.get(number as usize).map_or("", |word| word)
    }

    fn string(&self, number: u32) -> &str {
        self.strings.get(number as usize).map_or("", |word| self.word(*word))
    }

    /// `/A/B.property`.
    fn path_text(&self, number: u32) -> String {
        let mut parts = Vec::new();
        let mut at = number;
        while let Some(path) = self.paths.get(at as usize).filter(|path| path.is_there) {
            if path.parent == u32::MAX {
                break;
            }
            parts.push(path);
            at = path.parent;
        }
        let mut out = String::new();
        for path in parts.iter().rev() {
            let word = self.word(path.word);
            // A chosen variant is no part of where its prims stand.
            if !word.starts_with('{') {
                out.push(if path.is_property { '.' } else { '/' });
                out.push_str(word);
            }
        }
        out
    }

    pub fn field(&self, object: usize, name: &str, job: &Job) -> Result<Option<Value>> {
        let Some(&start) = self.objects.get(object) else { return Ok(None) };
        let run = self.sets.get(start as usize..).unwrap_or_default();
        for field in run.iter().take_while(|field| **field != u32::MAX).take(10_000) {
            let Some(&(word, value)) = self.fields.get(*field as usize) else { continue };
            if self.word(word) == name {
                return match self.value(value, job, 0) {
                    Some(value) => Ok(Some(value)),
                    None => {
                        job.check()?;
                        Err(damaged("a value in it can't be read"))
                    }
                };
            }
        }
        Ok(None)
    }

    fn value(&self, bits: u64, job: &Job, depth: usize) -> Option<Value> {
        if depth > VALUE_DEPTH {
            return None;
        }
        let kind = (bits >> 48 & 0xFF) as u8;
        let place = bits & ((1 << 48) - 1);
        if bits & IS_ARRAY != 0 {
            return self.many(kind, bits & IS_PACKED != 0, place, job);
        }
        let is_inline = bits & IS_INLINE != 0;
        if let Some((width, part)) = numeric(kind) {
            return self.number(kind, (width, part), is_inline, place);
        }
        if is_inline {
            let number = place as u32;
            return Some(match kind {
                STRING => Value::Text(self.string(number).into()),
                TOKEN | ASSET => {
                    let word = self.word(number).to_string();
                    if kind == ASSET { Value::Asset(word) } else { Value::Text(word) }
                }
                42 => Value::Text(["def", "over", "class"].get(number as usize)?.to_string()),
                51 => Value::Blocked,
                _ => Value::Other,
            });
        }
        let mut reader = self.from(place)?;
        Some(match kind {
            31 => {
                let mut out = Vec::new();
                for _ in 0..reader.count()? {
                    let name = self.string(reader.u32()?).to_string();
                    let start = reader.at;
                    let away = i64::from_le_bytes(reader.array()?);
                    let at = i64::try_from(start).ok()?.checked_add(away)?;
                    let bits = self.from(u64::try_from(at).ok()?)?.u64()?;
                    // Values in values may be the same bytes again and again.
                    if out.len() < 1000 {
                        out.push((name, self.value(bits, job, depth + 8)?));
                    }
                }
                Value::Map(out)
            }
            // Lists of paths, references and payloads.
            34 | 35 | 55 => Value::Links(self.links(&mut reader, kind)?),
            47 => {
                let link = self.link(&mut reader, kind)?;
                Value::Links(Links { explicit: Some(vec![link]), ..Links::default() })
            }
            40 => {
                let count = reader.count()?;
                let paths = reader.u32s(count)?;
                let link = |path| Link { path: self.path_text(path), ..Link::default() };
                let links = paths.into_iter().map(link);
                Value::Links(Links { explicit: Some(links.collect()), ..Links::default() })
            }
            41 | 50 => {
                let count = reader.count()?;
                let words = reader.u32s(count)?;
                let text = |word: u32| if kind == 41 { self.word(word) } else { self.string(word) };
                Value::Words(words.into_iter().map(|word| text(word).to_string()).collect())
            }
            45 => {
                let mut out = Vec::new();
                for _ in 0..reader.count()? {
                    let (set, name) = (reader.u32()?, reader.u32()?);
                    let name = Value::Text(self.string(name).into());
                    out.push((self.string(set).to_string(), name));
                }
                Value::Map(out)
            }
            46 => self.earliest(&mut reader, job, depth)?,
            // A value in a value.
            52 => self.value(reader.u64()?, job, depth + 1)?,
            _ => Value::Other,
        })
    }

    fn number(
        &self,
        kind: u8,
        (width, part): (usize, Part),
        is_inline: bool,
        place: u64,
    ) -> Option<Value> {
        if is_inline {
            let small = (place as u32).to_le_bytes();
            if width == 1 {
                let value = match part {
                    // Shortened to what fits.
                    Part::F64 => f32::from_le_bytes(small).into(),
                    Part::I64 => i32::from_le_bytes(small).into(),
                    Part::U64 => u32::from_le_bytes(small).into(),
                    part => part.read(&small),
                };
                return Some(if kind == 1 {
                    Value::Bool(value != 0.0)
                } else {
                    Value::Number(value)
                });
            }
            let small = small.map(|byte| f64::from(byte as i8));
            return Some(Value::Tuple(match kind {
                // A matrix with nothing off its diagonal.
                13..=15 => {
                    let side = usize::from(kind) - 11;
                    let on = |at: usize| (at / side == at % side).then(|| small[at / side]);
                    (0..width).map(|at| on(at).unwrap_or(0.0)).collect()
                }
                _ => small.get(..width)?.to_vec(),
            }));
        }
        let bytes = self.from(place)?.take(width * part.size())?;
        let mut values: Vec<f64> =
            bytes.chunks_exact(part.size()).map(|item| part.read(item)).collect();
        if let 16..=18 = kind {
            values.rotate_right(1);
        }
        Some(match (kind, values[..].first()) {
            (1, Some(value)) => Value::Bool(*value != 0.0),
            (_, Some(value)) if width == 1 => Value::Number(*value),
            _ => Value::Tuple(values),
        })
    }

    fn many(&self, kind: u8, is_packed: bool, place: u64, job: &Job) -> Option<Value> {
        let empty = place == 0;
        if let STRING | TOKEN | ASSET = kind {
            if empty {
                return Some(Value::Words(Vec::new()));
            }
            let mut reader = self.from(place)?;
            let count = self.array_count(&mut reader, TABLE)?;
            let text = |word: u32| if kind == TOKEN { self.word(word) } else { self.string(word) };
            let words = reader.u32s(count)?;
            return Some(Value::Words(words.into_iter().map(|word| text(word).into()).collect()));
        }
        let Some((width, part)) = numeric(kind) else { return Some(Value::Other) };
        if empty {
            return Some(Value::Numbers(Numbers { width, values: Values::Whole(Vec::new()) }));
        }
        let mut reader = self.from(place)?;
        let most = job.limits.vertices.saturating_mul(4) / width;
        let count = self.array_count(&mut reader, most)?;
        job.check().ok()?;
        let whole = |values: Vec<i32>| {
            Some(Value::Numbers(Numbers { width, values: Values::Whole(values) }))
        };
        let real = |values: Vec<f32>| {
            Some(Value::Numbers(Numbers { width, values: Values::Real(values) }))
        };
        let is_packed = is_packed && count >= PACKED && width == 1;
        if is_packed {
            return match part {
                Part::I32 | Part::U32 => whole(reader.packed(count)?),
                Part::I64 | Part::U64 => {
                    let length = usize::try_from(reader.u64()?).ok()?;
                    let bytes = unpacked(reader.take(length)?, packed_size(count, 8)?)?;
                    let mut out = Vec::new();
                    steps::<8>(&bytes, count, |value| out.push(value as i32))?;
                    whole(out)
                }
                Part::Half | Part::F32 | Part::F64 => match reader.u8()? {
                    b'i' => {
                        real(reader.packed(count)?.into_iter().map(|value| value as f32).collect())
                    }
                    b't' => {
                        let size = reader.u32()? as usize;
                        let known = reader.take(size.checked_mul(part.size())?)?;
                        let known: Vec<f32> = known
                            .chunks_exact(part.size())
                            .map(|item| part.read(item) as f32)
                            .collect();
                        let places = reader.packed(count)?;
                        let values: Option<Vec<f32>> = places
                            .into_iter()
                            .map(|at| known.get(usize::try_from(at).ok()?).copied())
                            .collect();
                        real(values?)
                    }
                    _ => None,
                },
                Part::U8 => None,
            };
        }
        let numbers = count.checked_mul(width)?;
        let bytes = reader.take(numbers.checked_mul(part.size())?)?;
        match part {
            Part::F32 => {
                let values = bytes.as_chunks().0.iter().map(|item| f32::from_le_bytes(*item));
                let mut values: Vec<f32> = values.collect();
                if kind == 17 {
                    values.as_chunks_mut::<4>().0.iter_mut().for_each(|item| item.rotate_right(1));
                }
                real(values)
            }
            Part::I32 | Part::U32 => {
                whole(bytes.as_chunks().0.iter().map(|item| i32::from_le_bytes(*item)).collect())
            }
            part => {
                let values = bytes.chunks_exact(part.size()).map(|item| part.read(item));
                if let Part::Half | Part::F64 = part {
                    let mut values: Vec<f32> = values.map(|value| value as f32).collect();
                    if let 16 | 18 = kind {
                        values
                            .as_chunks_mut::<4>()
                            .0
                            .iter_mut()
                            .for_each(|item| item.rotate_right(1));
                    }
                    real(values)
                } else {
                    whole(values.map(|value| value as i32).collect())
                }
            }
        }
    }

    fn array_count(&self, reader: &mut Reader, most: usize) -> Option<usize> {
        if self.version < [0, 5, 0] {
            // How many sides it has: always one.
            reader.u32()?;
        }
        let count = if self.version < [0, 7, 0] { reader.u32()?.into() } else { reader.u64()? };
        usize::try_from(count).ok().filter(|count| *count <= most)
    }

    fn links(&self, reader: &mut Reader, kind: u8) -> Option<Links> {
        let bits = reader.u8()?;
        let mut list = |bit: u8| {
            if bits & bit == 0 {
                return Some(Vec::new());
            }
            (0..reader.count()?).map(|_| self.link(reader, kind)).collect::<Option<Vec<_>>>()
        };
        let explicit = list(2)?;
        let added = list(4)?;
        let prepended = list(32)?;
        let mut appended = list(64)?;
        let deleted = list(8)?;
        appended.extend(added);
        let explicit = (bits & 1 != 0).then_some(explicit);
        Some(Links { explicit, prepended, appended, deleted })
    }

    fn link(&self, reader: &mut Reader, kind: u8) -> Option<Link> {
        if kind == 34 {
            return Some(Link {
                asset: String::new(),
                path: self.path_text(reader.u32()?),
                from: 0,
            });
        }
        let asset = self.string(reader.u32()?).to_string();
        let path = self.path_text(reader.u32()?);
        // Its times moved and stretched, which a drawing of one moment
        // doesn't need.
        if kind == 35 || self.version >= [0, 8, 0] {
            reader.f64()?;
            reader.f64()?;
        }
        if kind == 35 {
            // Anything a program kept with it.
            for _ in 0..reader.count()? {
                reader.u32()?;
                reader.u64()?;
            }
        }
        Some(Link { asset, path, from: 0 })
    }

    /// Of values over time, the first there is.
    fn earliest(&self, reader: &mut Reader, job: &Job, depth: usize) -> Option<Value> {
        // The times, which are in order, and then the values: each behind a
        // jump to where it is.
        let jump = |reader: &mut Reader| {
            let start = i64::try_from(reader.at).ok()?;
            let away = i64::from_le_bytes(reader.array()?);
            reader.at = usize::try_from(start.checked_add(away)?).ok()?;
            Some(())
        };
        jump(reader)?;
        reader.u64()?;
        jump(reader)?;
        for _ in 0..reader.count()?.min(1000) {
            let value = self.value(reader.u64()?, job, depth + 1)?;
            if value != Value::Blocked {
                return Some(value);
            }
        }
        Some(Value::Other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_repeats_what_it_wrote() {
        // "ab" and then ten bytes from two back.
        let mut out = Vec::new();
        assert_eq!(lz4(&[0x26, b'a', b'b', 2, 0], &mut out, 100), Some(()));
        assert_eq!(out, b"abababababab");
        // From before its beginning, past what is allowed, cut short.
        assert_eq!(lz4(&[0x26, b'a', b'b', 3, 0], &mut Vec::new(), 100), None);
        assert_eq!(lz4(&[0x26, b'a', b'b', 2, 0], &mut Vec::new(), 11), None);
        assert_eq!(lz4(&[0x26, b'a', b'b', 2], &mut Vec::new(), 100), None);
        assert_eq!(lz4(&[0x46, b'a', b'b'], &mut Vec::new(), 100), None);
    }

    #[test]
    fn numbers_are_steps_from_one_to_the_next() {
        // The commonest step is 1; then one byte, two and four.
        let mut bytes = vec![1, 0, 0, 0, 0b1110_0100, 5];
        bytes.extend(300i16.to_le_bytes());
        bytes.extend((-70_000i32).to_le_bytes());
        let mut out = Vec::new();
        assert_eq!(steps::<4>(&bytes, 4, |value| out.push(value)), Some(()));
        assert_eq!(out, [1, 6, 306, -69_694]);
        assert_eq!(steps::<4>(&bytes[..9], 4, |_| ()), None);
        assert_eq!(steps::<4>(&bytes, 1000, |_| ()), None);
    }

    #[test]
    fn half_numbers() {
        for (bits, value) in [(0x3C00, 1.0), (0xC000, -2.0), (0x3555, 0.333_251_953_125), (0, 0.0)]
        {
            assert_eq!(half(bits), value);
        }
        assert_eq!(half(0x0001), 2f64.powi(-24));
        assert!(half(0x7C00).is_infinite() && half(0x7E00).is_nan());
    }
}
