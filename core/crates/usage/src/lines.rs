//! A file's lines from its end backwards, or on from a place.
//!
//! A log of an agent is long and what is asked of it is at its end: what today
//! took, what was said last. It is read in steps from there until the reader
//! has enough, and no more of it is held than one step and the line that goes
//! on before it. Whoever has to know what stood before a line reads on.

use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::ops::{ControlFlow, Range};
use std::sync::atomic::{AtomicBool, Ordering};

use memchr::{memchr_iter, memrchr};

/// How it is read. Tests take smaller ones.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sizes {
    /// Read at a time.
    pub step: usize,
    /// A longer line is passed over, and never held whole. A tool's answer may
    /// have any length; what an agent says of its usage is short.
    pub longest: usize,
}

impl Default for Sizes {
    fn default() -> Self {
        Self { step: 256 << 10, longest: 32 << 20 }
    }
}

/// How a walk ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ended {
    /// At the beginning of what was to be read, or at its end: all of it was.
    Beginning,
    /// The reader had enough.
    Enough,
    Cancelled,
}

/// Where the last whole line in `within` ends, its newline included. A line
/// that is still being written is no line yet.
pub(crate) fn last_end(
    file: &mut (impl Read + Seek),
    within: Range<u64>,
    sizes: Sizes,
) -> io::Result<u64> {
    let mut buffer = Vec::new();
    let mut top = within.end;
    while top > within.start {
        let from = within.start.max(top.saturating_sub(sizes.step as u64));
        read_at(file, from..top, &mut buffer)?;
        if let Some(newline) = memrchr(b'\n', &buffer) {
            return Ok(from + newline as u64 + 1);
        }
        top = from;
    }
    Ok(within.start)
}

/// Gives each line in `within`, the last one first, and where it begins. Both
/// ends of `within` are where a line begins. Empty lines are left out, and
/// those that are longer than `sizes.longest`: these are counted in `skipped`.
pub(crate) fn backwards(
    file: &mut (impl Read + Seek),
    within: Range<u64>,
    sizes: Sizes,
    cancel: &AtomicBool,
    skipped: &mut u64,
    mut each: impl FnMut(u64, &[u8]) -> ControlFlow<()>,
) -> io::Result<Ended> {
    let mut buffer = Vec::new();
    let mut rest = Rest::default();
    let mut top = within.end;
    while top > within.start {
        if cancel.load(Ordering::Relaxed) {
            return Ok(Ended::Cancelled);
        }
        let from = within.start.max(top.saturating_sub(sizes.step as u64));
        read_at(file, from..top, &mut buffer)?;
        let mut to = buffer.len();
        loop {
            let newline = memrchr(b'\n', &buffer[..to]);
            if newline.is_none() && from > within.start {
                rest.hold(&buffer[..to], sizes.longest);
                break;
            }
            let begins = newline.map_or(0, |newline| newline + 1);
            let line = &buffer[begins..to];
            if rest.is_empty() {
                if !line.is_empty() && each(from + begins as u64, line).is_break() {
                    return Ok(Ended::Enough);
                }
            } else {
                match rest.take(line, sizes.longest) {
                    None => *skipped += 1,
                    Some(line) => {
                        if each(from + begins as u64, &line).is_break() {
                            return Ok(Ended::Enough);
                        }
                    }
                }
            }
            match newline {
                Some(newline) => to = newline,
                None => break,
            }
        }
        top = from;
    }
    Ok(Ended::Beginning)
}

/// Gives each whole line in `within`, which begins where a line does, the first one
/// first. It says how far that went: from there it goes on the next time. What is
/// left out is as for [`backwards`].
pub(crate) fn onwards(
    file: &mut (impl Read + Seek),
    within: Range<u64>,
    sizes: Sizes,
    cancel: &AtomicBool,
    skipped: &mut u64,
    mut each: impl FnMut(&[u8]),
) -> io::Result<(u64, Ended)> {
    // The beginning of a line whose end wasn't read yet, and what is read behind it.
    let mut buffer = Vec::new();
    let mut is_too_long = false;
    let (mut covered, mut at) = (within.start, within.start);
    file.seek(SeekFrom::Start(at))?;
    while at < within.end {
        if cancel.load(Ordering::Relaxed) {
            return Ok((covered, Ended::Cancelled));
        }
        let held = buffer.len();
        let more = (within.end - at).min(sizes.step as u64);
        buffer.resize(held + more as usize, 0);
        file.read_exact(&mut buffer[held..])?;
        at += more;
        let mut begins = 0;
        for newline in memchr_iter(b'\n', &buffer[held..]) {
            let line = &buffer[begins..held + newline];
            if std::mem::take(&mut is_too_long) || line.len() > sizes.longest {
                *skipped += 1;
            } else if !line.is_empty() {
                each(line);
            }
            begins = held + newline + 1;
        }
        buffer.drain(..begins);
        if begins > 0 {
            covered = at - buffer.len() as u64;
        }
        if is_too_long || buffer.len() > sizes.longest {
            is_too_long = true;
            buffer.clear();
        }
    }
    Ok((covered, Ended::Beginning))
}

/// The end of a line that begins before what was read.
#[derive(Default)]
struct Rest {
    /// The last piece first.
    pieces: Vec<Vec<u8>>,
    held: usize,
    /// More than is held of a line: the rest of it is only read past.
    is_too_long: bool,
}

impl Rest {
    fn is_empty(&self) -> bool {
        self.pieces.is_empty() && !self.is_too_long
    }

    fn hold(&mut self, piece: &[u8], longest: usize) {
        self.held += piece.len();
        if self.is_too_long || self.held > longest {
            *self = Self { is_too_long: true, ..Self::default() };
        } else if !piece.is_empty() {
            self.pieces.push(piece.to_vec());
        }
    }

    /// The whole line, now that its beginning is there. `None`: too long.
    fn take(&mut self, beginning: &[u8], longest: usize) -> Option<Vec<u8>> {
        let Self { pieces, held, is_too_long } = std::mem::take(self);
        if is_too_long || held + beginning.len() > longest {
            return None;
        }
        let mut line = Vec::with_capacity(held + beginning.len());
        line.extend_from_slice(beginning);
        for piece in pieces.iter().rev() {
            line.extend_from_slice(piece);
        }
        Some(line)
    }
}

/// Gives the lines at a file's beginning, no more than so many bytes of them.
pub(crate) fn forwards(
    file: impl Read,
    longest: u64,
    mut each: impl FnMut(&[u8]) -> ControlFlow<()>,
) -> io::Result<()> {
    let mut file = BufReader::new(file.take(longest));
    let mut line = Vec::new();
    while file.read_until(b'\n', &mut line)? > 0 {
        if each(&line).is_break() {
            break;
        }
        line.clear();
    }
    Ok(())
}

/// These bytes of the file. An error when it has become shorter.
pub(crate) fn read_at(
    file: &mut (impl Read + Seek),
    bytes: Range<u64>,
    into: &mut Vec<u8>,
) -> io::Result<()> {
    into.resize((bytes.end - bytes.start) as usize, 0);
    file.seek(SeekFrom::Start(bytes.start))?;
    file.read_exact(into)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use proptest::prelude::*;

    use super::*;

    static NEVER: AtomicBool = AtomicBool::new(false);

    /// The lines of `text` by their places, as read in steps of `step`.
    fn read(text: &[u8], step: usize, longest: usize) -> (Vec<(u64, Vec<u8>)>, u64) {
        let sizes = Sizes { step, longest };
        let mut file = Cursor::new(text);
        let end = last_end(&mut file, 0..text.len() as u64, sizes).unwrap();
        let (mut lines, mut skipped) = (Vec::new(), 0);
        let ended = backwards(&mut file, 0..end, sizes, &NEVER, &mut skipped, |at, line| {
            lines.push((at, line.to_vec()));
            ControlFlow::Continue(())
        });
        assert_eq!(ended.unwrap(), Ended::Beginning);
        lines.reverse();
        (lines, skipped)
    }

    fn whole(text: &[u8]) -> Vec<(u64, Vec<u8>)> {
        let end = text.iter().rposition(|&byte| byte == b'\n').map_or(0, |at| at + 1);
        let mut at = 0;
        let mut lines = Vec::new();
        for line in text[..end].split_inclusive(|&byte| byte == b'\n') {
            if line.len() > 1 {
                lines.push((at, line[..line.len() - 1].to_vec()));
            }
            at += line.len() as u64;
        }
        lines
    }

    /// The same, read on from its beginning, and how far.
    fn read_on(text: &[u8], step: usize, longest: usize) -> (Vec<Vec<u8>>, u64, u64) {
        let (mut lines, mut skipped) = (Vec::new(), 0);
        let mut file = Cursor::new(text);
        let within = 0..text.len() as u64;
        let sizes = Sizes { step, longest };
        let each = |line: &[u8]| lines.push(line.to_vec());
        let (covered, ended) =
            onwards(&mut file, within, sizes, &NEVER, &mut skipped, each).unwrap();
        assert_eq!(ended, Ended::Beginning);
        (lines, covered, skipped)
    }

    #[test]
    fn a_line_that_is_too_long_is_passed_over_on_the_way_down_too() {
        let text = [b"before\n".as_slice(), &[b'x'; 1000], b"\nafter\n"].concat();
        for step in [1, 7, 64, 5000] {
            let (lines, covered, skipped) = read_on(&text, step, 100);
            assert_eq!(lines, [b"before".to_vec(), b"after".to_vec()], "in steps of {step}");
            assert_eq!((covered, skipped), (text.len() as u64, 1));
        }
        // It isn't over yet: the next time it is read from its beginning.
        let (lines, covered, skipped) = read_on(&text[..500], 7, 100);
        assert_eq!((lines, covered, skipped), (vec![b"before".to_vec()], 7, 0));
    }

    #[test]
    fn reading_on_stops_when_it_is_told_to_and_says_where() {
        let cancel = AtomicBool::new(false);
        let mut lines = 0;
        let sizes = Sizes { step: 5, longest: 99 };
        let read =
            onwards(&mut Cursor::new(b"one\ntwo\nthree\n"), 0..14, sizes, &cancel, &mut 0, |_| {
                lines += 1;
                cancel.store(true, Ordering::Relaxed);
            });
        assert_eq!((read.unwrap(), lines), ((4, Ended::Cancelled), 1));
        let read = onwards(&mut Cursor::new(b"one\n"), 0..14, sizes, &NEVER, &mut 0, |_| {});
        assert_eq!(read.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_line_that_is_being_written_is_no_line_yet() {
        let lines =
            |text: &[u8]| read(text, 4, 99).0.into_iter().map(|(_, line)| line).collect::<Vec<_>>();
        assert_eq!(lines(b"one\ntwo\nthr"), [b"one", b"two"]);
        assert_eq!(lines("one\nüç".as_bytes()), [b"one"]);
        assert_eq!(lines(&"one\nü".as_bytes()[..5]), [b"one"], "cut in the middle of a letter");
        assert!(lines(b"no end to it").is_empty());
        assert!(lines(b"").is_empty());
        assert!(lines(b"\n\n\n").is_empty());
    }

    #[test]
    fn a_line_that_is_too_long_is_passed_over_and_the_others_arent() {
        let text = [b"before\n".as_slice(), &[b'x'; 1000], b"\nafter\n"].concat();
        for step in [1, 7, 64, 5000] {
            let (lines, skipped) = read(&text, step, 100);
            if step < 1000 {
                assert_eq!(lines, [(0, b"before".to_vec()), (1008, b"after".to_vec())]);
                assert_eq!(skipped, 1);
            } else {
                assert_eq!(
                    lines.len(),
                    3,
                    "it was read whole at once: nothing is won by dropping it"
                );
            }
        }
        assert_eq!(read(&text, 7, 1000).0.len(), 3);
    }

    #[test]
    fn it_stops_where_the_reader_has_enough_and_when_it_is_told_to() {
        let text = b"one\ntwo\nthree\n";
        let mut seen = Vec::new();
        let mut file = Cursor::new(text);
        let sizes = Sizes { step: 5, longest: 99 };
        let ended = backwards(&mut file, 0..14, sizes, &NEVER, &mut 0, |at, line| {
            seen.push(at);
            if line == b"two" { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
        });
        assert_eq!((ended.unwrap(), seen), (Ended::Enough, vec![8, 4]));
        let cancelled = AtomicBool::new(true);
        let ended = backwards(&mut file, 0..14, sizes, &cancelled, &mut 0, |_, _| unreachable!());
        assert_eq!(ended.unwrap(), Ended::Cancelled);
    }

    #[test]
    fn a_file_that_became_shorter_is_an_error_and_not_an_answer() {
        let mut file = Cursor::new(b"one\n");
        let sizes = Sizes { step: 5, longest: 99 };
        let each = |_: u64, _: &[u8]| ControlFlow::Continue(());
        let ended = backwards(&mut file, 0..14, sizes, &NEVER, &mut 0, each);
        assert_eq!(ended.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }

    proptest! {
        /// Whatever the steps, the lines are the same as read forwards.
        #[test]
        fn the_steps_make_no_difference(
            text in proptest::collection::vec(prop_oneof![3 => Just(b'\n'), 9 => any::<u8>()], 0..200),
            step in 1usize..40,
        ) {
            prop_assert_eq!(read(&text, step, 1000), (whole(&text), 0));
            let end = text.iter().rposition(|&byte| byte == b'\n').map_or(0, |at| at + 1);
            let lines = whole(&text).into_iter().map(|(_, line)| line).collect();
            prop_assert_eq!(read_on(&text, step, 1000), (lines, end as u64, 0));
        }
    }
}
