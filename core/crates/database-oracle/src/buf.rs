//! TTC's own integers and byte strings, read and written.
//!
//! A "UB" integer is a length byte (its top bit a sign, for the signed ones)
//! then that many big-endian bytes. A byte string is a length byte — 0 or 255
//! empty (NULL), 254 chunked: UB4 lengths, each followed by its bytes, ended
//! by a zero length — then its bytes.

/// Why a read stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Short {
    /// The message continues in a packet not read yet.
    More,
    /// The bytes aren't what the protocol says can be there.
    Malformed(&'static str),
}

pub type Read<T> = Result<T, Short>;

/// Byte strings longer than this are chunked.
pub const MAX_SHORT_LENGTH: usize = 252;
pub const LONG_LENGTH_INDICATOR: u8 = 254;
pub const NULL_LENGTH_INDICATOR: u8 = 255;
/// The longest chunk a client writes.
pub const CHUNK_SIZE: usize = 32767;

#[derive(Debug, Clone)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { bytes, at: 0 }
    }

    pub fn position(&self) -> usize {
        self.at
    }

    pub fn set_position(&mut self, at: usize) {
        self.at = at.min(self.bytes.len());
    }

    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.at
    }

    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    pub fn take(&mut self, count: usize) -> Read<&'a [u8]> {
        if self.remaining() < count {
            return Err(Short::More);
        }
        let taken = &self.bytes[self.at..self.at + count];
        self.at += count;
        Ok(taken)
    }

    pub fn skip(&mut self, count: usize) -> Read<()> {
        self.take(count).map(|_| ())
    }

    pub fn peek(&self) -> Read<u8> {
        self.bytes.get(self.at).copied().ok_or(Short::More)
    }

    pub fn u8(&mut self) -> Read<u8> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Read<u16> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    pub fn u16_le(&mut self) -> Read<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn u32(&mut self) -> Read<u32> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A UB integer of at most `width` bytes, and whether its sign bit was set.
    fn ub(&mut self, width: usize) -> Read<(u64, bool)> {
        let length = self.u8()?;
        let negative = length & 0x80 != 0;
        let count = usize::from(length & 0x7f);
        if count > width {
            return Err(Short::Malformed("an integer longer than its type"));
        }
        let bytes = self.take(count)?;
        Ok((bytes.iter().fold(0u64, |value, b| value << 8 | u64::from(*b)), negative))
    }

    pub fn ub1(&mut self) -> Read<u8> {
        self.u8()
    }

    pub fn ub2(&mut self) -> Read<u16> {
        Ok(self.ub(2)?.0 as u16)
    }

    pub fn ub4(&mut self) -> Read<u32> {
        Ok(self.ub(4)?.0 as u32)
    }

    pub fn ub8(&mut self) -> Read<u64> {
        Ok(self.ub(8)?.0)
    }

    pub fn sb4(&mut self) -> Read<i64> {
        let (value, negative) = self.ub(4)?;
        Ok(if negative { -(value as i64) } else { value as i64 })
    }

    pub fn sb8(&mut self) -> Read<i64> {
        let (value, negative) = self.ub(8)?;
        Ok(if negative { -(value as i64) } else { value as i64 })
    }

    /// A byte string; `None` when sent as NULL (empty is NULL to Oracle).
    pub fn bytes(&mut self) -> Read<Option<Vec<u8>>> {
        let length = self.u8()?;
        match length {
            0 | NULL_LENGTH_INDICATOR => Ok(None),
            LONG_LENGTH_INDICATOR => {
                let mut out = Vec::new();
                loop {
                    let chunk = self.ub4()? as usize;
                    if chunk == 0 {
                        break;
                    }
                    out.extend_from_slice(self.take(chunk)?);
                }
                Ok(Some(out))
            }
            length => Ok(Some(self.take(usize::from(length))?.to_vec())),
        }
    }

    /// A byte string's bytes, NULL as none.
    pub fn bytes_or_empty(&mut self) -> Read<Vec<u8>> {
        Ok(self.bytes()?.unwrap_or_default())
    }

    /// A byte string skipped.
    pub fn skip_bytes(&mut self) -> Read<()> {
        let length = self.u8()?;
        match length {
            LONG_LENGTH_INDICATOR => loop {
                let chunk = self.ub4()? as usize;
                if chunk == 0 {
                    return Ok(());
                }
                self.skip(chunk)?;
            },
            0 | NULL_LENGTH_INDICATOR => Ok(()),
            length => self.skip(usize::from(length)),
        }
    }

    /// A byte string read as text (the session's character set is UTF-8).
    pub fn string(&mut self) -> Read<String> {
        Ok(String::from_utf8_lossy(&self.bytes_or_empty()?).into_owned())
    }

    /// Text up to a zero byte, the zero read too.
    pub fn nul_terminated(&mut self) -> Read<&'a [u8]> {
        let rest = &self.bytes[self.at..];
        let end = rest.iter().position(|b| *b == 0).ok_or(Short::More)?;
        self.at += end + 1;
        Ok(&rest[..end])
    }
}

#[derive(Debug, Default, Clone)]
pub struct Writer {
    pub out: Vec<u8>,
}

impl Writer {
    pub fn new() -> Writer {
        Writer::default()
    }

    pub fn u8(&mut self, value: u8) {
        self.out.push(value);
    }

    pub fn u16(&mut self, value: u16) {
        self.out.extend_from_slice(&value.to_be_bytes());
    }

    pub fn u16_le(&mut self, value: u16) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u32(&mut self, value: u32) {
        self.out.extend_from_slice(&value.to_be_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.out.extend_from_slice(&value.to_be_bytes());
    }

    pub fn raw(&mut self, bytes: &[u8]) {
        self.out.extend_from_slice(bytes);
    }

    pub fn ub2(&mut self, value: u16) {
        match value {
            0 => self.u8(0),
            1..=0xff => {
                self.u8(1);
                self.u8(value as u8);
            }
            _ => {
                self.u8(2);
                self.u16(value);
            }
        }
    }

    pub fn ub4(&mut self, value: u32) {
        match value {
            0 => self.u8(0),
            1..=0xff => {
                self.u8(1);
                self.u8(value as u8);
            }
            0x100..=0xffff => {
                self.u8(2);
                self.u16(value as u16);
            }
            _ => {
                self.u8(4);
                self.u32(value);
            }
        }
    }

    pub fn ub8(&mut self, value: u64) {
        match value {
            0 => self.u8(0),
            1..=0xff => {
                self.u8(1);
                self.u8(value as u8);
            }
            0x100..=0xffff => {
                self.u8(2);
                self.u16(value as u16);
            }
            0x1_0000..=0xffff_ffff => {
                self.u8(4);
                self.u32(value as u32);
            }
            _ => {
                self.u8(8);
                self.u64(value);
            }
        }
    }

    /// A byte string: a length byte, or chunks past 252 bytes.
    pub fn bytes(&mut self, bytes: &[u8]) {
        if bytes.len() <= MAX_SHORT_LENGTH {
            self.u8(bytes.len() as u8);
            self.raw(bytes);
            return;
        }
        self.u8(LONG_LENGTH_INDICATOR);
        for chunk in bytes.chunks(CHUNK_SIZE) {
            self.ub4(chunk.len() as u32);
            self.raw(chunk);
        }
        self.ub4(0);
    }
}

/// Hex, upper-cased, as O5LOGON's values are written.
pub fn hex_upper(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[usize::from(b >> 4)] as char);
        out.push(DIGITS[usize::from(b & 0xf)] as char);
    }
    out
}

/// Hex read back; `None` when it isn't.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    };
    text.as_bytes().chunks(2).map(|pair| Some(digit(pair[0])? << 4 | digit(pair[1])?)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_go_and_come_back() {
        for value in [0u64, 1, 255, 256, 65535, 65536, 0xffff_ffff, 0x1_0000_0000, u64::MAX] {
            let mut w = Writer::new();
            w.ub8(value);
            assert_eq!(Reader::new(&w.out).ub8(), Ok(value), "{value}");
        }
        let mut w = Writer::new();
        w.ub4(0x0001_0000);
        assert_eq!(w.out, [4, 0, 1, 0, 0]);
        w = Writer::new();
        w.ub2(300);
        assert_eq!(w.out, [2, 1, 44]);
        assert_eq!(Reader::new(&[3, 1, 2, 3]).ub4(), Ok(0x010203));
        assert_eq!(Reader::new(&[0x81, 5]).sb4(), Ok(-5));
        assert_eq!(
            Reader::new(&[5, 1]).ub4(),
            Err(Short::Malformed("an integer longer than its type"))
        );
        assert_eq!(Reader::new(&[2, 1]).ub2(), Err(Short::More));
    }

    #[test]
    fn byte_strings_short_chunked_and_null() {
        let long: Vec<u8> = (0..70_000u32).map(|it| it as u8).collect();
        for bytes in [b"hello".to_vec(), vec![7; 252], vec![9; 253], long] {
            let mut w = Writer::new();
            w.bytes(&bytes);
            let mut r = Reader::new(&w.out);
            assert_eq!(r.bytes(), Ok(Some(bytes.clone())));
            assert!(r.is_empty());
            let mut r = Reader::new(&w.out);
            assert_eq!(r.skip_bytes(), Ok(()));
            assert!(r.is_empty());
        }
        assert_eq!(Reader::new(&[0]).bytes(), Ok(None));
        assert_eq!(Reader::new(&[255]).bytes(), Ok(None));
        assert_eq!(Reader::new(&[254, 1, 3, 1, 2]).bytes(), Err(Short::More));
    }

    #[test]
    fn hex_both_ways() {
        assert_eq!(hex_upper(&[0x0a, 0xff, 0x10]), "0AFF10");
        assert_eq!(from_hex("0aFF10"), Some(vec![0x0a, 0xff, 0x10]));
        assert_eq!(from_hex("0g"), None);
        assert_eq!(from_hex("abc"), None);
    }
}
