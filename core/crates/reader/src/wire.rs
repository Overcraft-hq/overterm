//! What passes between the app and the program is numbers of four and eight
//! bytes, the lowest first, and texts and lists after their count.
//!
//! The program read a file from anywhere, so nothing it says is taken on
//! trust: a count is held against a limit before there is room made for it.

use std::fmt;
use std::io::{self, Read, Write};

/// The longest text there is: a name, a note, a sentence.
pub const TEXT: usize = 4 << 10;
/// "None", for a number that is a place in a list or a count.
const ABSENT: u32 = u32::MAX;
/// So many bytes at a time, between numbers and what they are written as.
const ROOM: usize = 48 << 10;
/// A piece of a file on its way. Its end is an empty one.
const PIECE: usize = 1 << 20;

/// What came can't be meant, or it ended in the middle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Damaged;

impl fmt::Display for Damaged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the other half's words can't be read")
    }
}

impl std::error::Error for Damaged {}

pub type Result<T, E = Damaged> = std::result::Result<T, E>;

pub fn sound(is_it: bool) -> Result<()> {
    if is_it { Ok(()) } else { Err(Damaged) }
}

/// What a list is made of: four bytes each.
pub trait Four: Copy {
    fn four(self) -> [u8; 4];
    fn of(four: [u8; 4]) -> Self;
    fn is_sound(self) -> bool {
        true
    }
}

impl Four for u32 {
    fn four(self) -> [u8; 4] {
        self.to_le_bytes()
    }
    fn of(four: [u8; 4]) -> Self {
        Self::from_le_bytes(four)
    }
}

impl Four for f32 {
    fn four(self) -> [u8; 4] {
        self.to_le_bytes()
    }
    fn of(four: [u8; 4]) -> Self {
        Self::from_le_bytes(four)
    }
    fn is_sound(self) -> bool {
        self.is_finite()
    }
}

/// Writes to `out`, which needs no buffer of its own. [`Out::done`] is its end.
pub struct Out<'a> {
    out: &'a mut dyn Write,
    room: Vec<u8>,
}

impl<'a> Out<'a> {
    pub fn new(out: &'a mut dyn Write) -> Self {
        Self { out, room: Vec::with_capacity(ROOM) }
    }

    /// Whose words these are, and which form of them.
    pub fn head(&mut self, magic: [u8; 4], version: u32) -> io::Result<()> {
        self.bytes(&magic)?;
        self.number(version)
    }

    pub fn number(&mut self, number: u32) -> io::Result<()> {
        self.bytes(&number.to_le_bytes())
    }

    pub fn long(&mut self, number: u64) -> io::Result<()> {
        self.bytes(&number.to_le_bytes())
    }

    pub fn count(&mut self, count: usize) -> io::Result<()> {
        let count = u32::try_from(count).map_err(|_| io::ErrorKind::InvalidInput)?;
        self.number(count)
    }

    pub fn place(&mut self, at: Option<usize>) -> io::Result<()> {
        self.number(at.and_then(|at| u32::try_from(at).ok()).unwrap_or(ABSENT))
    }

    pub fn text(&mut self, text: &str) -> io::Result<()> {
        let text = &text[..text.floor_char_boundary(TEXT)];
        self.count(text.len())?;
        self.bytes(text.as_bytes())
    }

    pub fn bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.room.len() + bytes.len() > ROOM {
            self.flush()?;
        }
        if bytes.len() > ROOM {
            return self.out.write_all(bytes);
        }
        self.room.extend_from_slice(bytes);
        Ok(())
    }

    pub fn list<T: Four>(&mut self, list: &[T]) -> io::Result<()> {
        for piece in list.chunks(ROOM / 4) {
            if self.room.len() + piece.len() * 4 > ROOM {
                self.flush()?;
            }
            self.room.extend(piece.iter().flat_map(|one| one.four()));
        }
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.write_all(&self.room)?;
        self.room.clear();
        Ok(())
    }

    /// What is left in the buffer goes out too.
    pub fn done(mut self) -> io::Result<()> {
        self.flush()?;
        self.out.flush()
    }
}

/// Never reads past what it is asked for: more may follow.
pub struct In<'a> {
    input: &'a mut dyn Read,
}

impl<'a> In<'a> {
    pub fn new(input: &'a mut dyn Read) -> Self {
        Self { input }
    }

    pub fn fill(&mut self, bytes: &mut [u8]) -> Result<()> {
        self.input.read_exact(bytes).map_err(|_| Damaged)
    }

    /// Another form than [`Out::head`]'s is refused: the app and its programs
    /// come in one package.
    pub fn head(&mut self, magic: [u8; 4], version: u32) -> Result<()> {
        let mut said = [0; 4];
        self.fill(&mut said)?;
        sound(said == magic && self.number()? == version)
    }

    pub fn number(&mut self) -> Result<u32> {
        let mut four = [0; 4];
        self.fill(&mut four)?;
        Ok(u32::from_le_bytes(four))
    }

    pub fn long(&mut self) -> Result<u64> {
        let mut eight = [0; 8];
        self.fill(&mut eight)?;
        Ok(u64::from_le_bytes(eight))
    }

    pub fn count(&mut self, most: usize) -> Result<usize> {
        let count = self.number()? as usize;
        sound(count <= most)?;
        Ok(count)
    }

    pub fn flag(&mut self) -> Result<bool> {
        Ok(self.count(1)? == 1)
    }

    pub fn place(&mut self) -> Result<Option<usize>> {
        Ok(Some(self.number()?).filter(|at| *at != ABSENT).map(|at| at as usize))
    }

    pub fn text(&mut self) -> Result<String> {
        let mut text = vec![0; self.count(TEXT)?];
        self.fill(&mut text)?;
        String::from_utf8(text).map_err(|_| Damaged)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut array = [0.0; N];
        for value in &mut array {
            *value = f32::from_bits(self.number()?);
        }
        sound(array.iter().all(|value| value.is_finite()))?;
        Ok(array)
    }

    /// `count` pieces of `N` numbers each.
    pub fn list<T: Four, const N: usize>(&mut self, count: usize) -> Result<Vec<[T; N]>> {
        let mut list = Vec::with_capacity(count);
        let most = ROOM / (4 * N);
        let mut room = vec![0; most.min(count) * 4 * N];
        while list.len() < count {
            let room = &mut room[..most.min(count - list.len()) * 4 * N];
            self.fill(room)?;
            let fours = room.as_chunks().0;
            sound(fours.iter().all(|four| T::of(*four).is_sound()))?;
            list.extend(fours.as_chunks::<N>().0.iter().map(|piece| piece.map(|four| T::of(four))));
        }
        Ok(list)
    }
}

/// All that `file` gives, in pieces. An error of the file's own is
/// [`io::ErrorKind::Other`], whatever it calls itself; any other is the
/// pipe's.
pub fn send(file: &mut dyn Read, to: &mut dyn Write) -> io::Result<()> {
    let mut piece = vec![0; PIECE];
    loop {
        let count = match file.read(&mut piece) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(io::Error::other(error)),
            Ok(count) => count,
        };
        send_piece(&piece[..count], to)?;
        if count == 0 {
            return Ok(());
        }
    }
}

/// [`send`], of what is in memory already.
pub fn send_bytes(bytes: &[u8], to: &mut dyn Write) -> io::Result<()> {
    for piece in bytes.chunks(PIECE) {
        send_piece(piece, to)?;
    }
    send_piece(&[], to)
}

fn send_piece(piece: &[u8], to: &mut dyn Write) -> io::Result<()> {
    let mut out = Out::new(to);
    out.count(piece.len())?;
    out.bytes(piece)?;
    out.done()
}

/// Why there is no file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsent {
    /// Longer than it may be.
    TooLong,
    Damaged,
}

impl From<Damaged> for Unsent {
    fn from(_: Damaged) -> Self {
        Self::Damaged
    }
}

/// What [`send`] sent, `most` bytes of it and not one more.
pub fn receive(input: &mut dyn Read, most: u64) -> Result<Vec<u8>, Unsent> {
    let mut bytes = Vec::new();
    loop {
        let piece = In::new(input).number()? as usize;
        if piece == 0 {
            return Ok(bytes);
        }
        if (bytes.len() + piece) as u64 > most {
            return Err(Unsent::TooLong);
        }
        let start = bytes.len();
        bytes.resize(start + piece, 0);
        In::new(input).fill(&mut bytes[start..])?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_in_pieces_is_the_same_file() {
        for length in [0, 1, PIECE, PIECE + 1, PIECE * 2 + 77] {
            let file: Vec<u8> = (0..length).map(|at| (at * 7 % 251) as u8).collect();
            let (mut read, mut whole) = (Vec::new(), Vec::new());
            send(&mut &*file, &mut read).unwrap();
            send_bytes(&file, &mut whole).unwrap();
            assert!(read == whole);
            let mut rest = &*read;
            assert!(receive(&mut rest, length as u64).as_ref() == Ok(&file));
            assert!(rest.is_empty());
            assert_eq!(receive(&mut &read[..read.len() - 1], 1 << 30), Err(Unsent::Damaged));
            if length > 0 {
                let short = receive(&mut &*read, length as u64 - 1);
                assert_eq!(short, Err(Unsent::TooLong));
            }
        }
    }

    #[test]
    fn what_is_said_is_understood() {
        let mut said = Vec::new();
        let mut out = Out::new(&mut said);
        out.head(*b"TEST", 3).unwrap();
        out.place(None).unwrap();
        out.place(Some(7)).unwrap();
        out.long(1 << 40).unwrap();
        out.text("día").unwrap();
        out.text(&"é".repeat(TEXT)).unwrap();
        out.list(&[1.5f32, -2.0]).unwrap();
        out.done().unwrap();
        let mut rest = &*said;
        let mut input = In::new(&mut rest);
        input.head(*b"TEST", 3).unwrap();
        assert_eq!((input.place(), input.place()), (Ok(None), Ok(Some(7))));
        assert_eq!((input.long(), input.text().as_deref()), (Ok(1 << 40), Ok("día")));
        assert_eq!(input.text().unwrap().len(), TEXT);
        assert_eq!(input.list::<f32, 2>(1), Ok(vec![[1.5, -2.0]]));
        assert_eq!(input.number(), Err(Damaged));
        assert_eq!(In::new(&mut &*said).head(*b"TEST", 4), Err(Damaged));
        assert_eq!(In::new(&mut &5u32.to_le_bytes()[..]).count(4), Err(Damaged));
        assert_eq!(In::new(&mut &2u32.to_le_bytes()[..]).flag(), Err(Damaged));
    }
}
