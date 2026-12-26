//! One message after another over a pipe: `Content-Length: N`, an empty line,
//! and N bytes of JSON.
//!
//! What isn't a message is passed over until the next one begins: servers do
//! print to their stdout by mistake. Nothing is held for longer than a message
//! may be.

use std::io::{self, BufRead, Read as _};

/// The longest message that is taken: read, it is up to sixteen times as
/// large. A longer one is read past.
pub(crate) const MOST: u64 = 32 << 20;
/// A header that says more than this is nonsense, not a message to read past.
const BELIEVED: u64 = 1 << 30;
/// The longest line of a header, or of something that isn't one.
const LINE: u64 = 4 << 10;

pub(crate) fn frame(body: &[u8]) -> Vec<u8> {
    let mut frame = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    frame.extend_from_slice(body);
    frame
}

/// The next message's JSON; nothing at the end.
pub(crate) fn read(from: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut length = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        if from.take(LINE).read_until(b'\n', &mut line)? == 0 {
            return Ok(None);
        }
        let text = line.trim_ascii();
        if !text.is_empty() {
            length = content_length(text).or(length);
            continue;
        }
        let Some(length) = length.take().filter(|&length| length <= BELIEVED) else { continue };
        if length > MOST {
            io::copy(&mut from.take(length), &mut io::sink())?;
            continue;
        }
        // It grows as the bytes come, not by what the header promises.
        let mut body = Vec::new();
        from.take(length).read_to_end(&mut body)?;
        return Ok((body.len() as u64 == length).then_some(body));
    }
}

/// Anywhere in the line: what was printed before it may not have ended its own.
fn content_length(line: &[u8]) -> Option<u64> {
    const NAME: &[u8] = b"content-length:";
    let at = line.windows(NAME.len()).rposition(|part| part.eq_ignore_ascii_case(NAME))?;
    std::str::from_utf8(line[at + NAME.len()..].trim_ascii()).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    fn all(bytes: &[u8], at_once: usize) -> Vec<String> {
        let mut from = BufReader::with_capacity(at_once, bytes);
        let mut messages = Vec::new();
        while let Some(body) = read(&mut from).unwrap() {
            messages.push(String::from_utf8(body).unwrap());
        }
        messages
    }

    #[test]
    fn messages_come_whole_however_they_are_cut() {
        let mut bytes = frame(b"{\"a\":\"\xC3\xBC\"}");
        bytes.extend(b"content-type: application/vscode-jsonrpc; charset=utf-8\r\nCONTENT-LENGTH:  2 \r\n\r\n{}");
        bytes.extend(frame(b""));
        bytes.extend(frame(b"[1]"));
        for at_once in [1, 2, 7, 64, 4096] {
            assert_eq!(all(&bytes, at_once), ["{\"a\":\"ü\"}", "{}", "", "[1]"], "{at_once}");
        }
    }

    #[test]
    fn what_is_no_message_is_passed_over() {
        let mut bytes = b"Listening on stdio\nserver 1.2\r\n\r\n\r\n".to_vec();
        bytes.extend(b"Content-Length: many\r\n\r\n");
        bytes.extend(b"Content-Length: -4\r\n\r\n");
        bytes.extend(b"Content-Length: 99999999999999\r\n\r\n");
        bytes.extend(b"debug: ");
        bytes.extend(frame(b"{}"));
        bytes.extend(vec![b'x'; 100_000]);
        bytes.extend(b"\n");
        bytes.extend(frame(b"[]"));
        assert_eq!(all(&bytes, 4096), ["{}", "[]"]);
    }

    #[test]
    fn too_long_a_message_is_read_past_and_not_held() {
        let long = MOST + 1;
        let header = format!("Content-Length: {long}\r\n\r\n").into_bytes();
        let rest = frame(b"{}");
        let mut from =
            BufReader::new((&header[..]).chain(io::repeat(b' ').take(long)).chain(&rest[..]));
        assert_eq!(read(&mut from).unwrap().as_deref(), Some(&b"{}"[..]));
    }

    #[test]
    fn a_message_cut_short_is_the_end() {
        assert!(all(b"Content-Length: 10\r\n\r\n{}", 64).is_empty());
        assert!(all(b"Content-Length: 10", 64).is_empty());
    }
}
