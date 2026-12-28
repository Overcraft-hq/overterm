//! TNS packets: an 8-byte header — the length (two bytes and a checksum
//! before the listener accepts a version that has the large SDU, four after),
//! the type, flags, two bytes unused — then the payload.

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const HEADER: usize = 8;

pub const CONNECT: u8 = 1;
pub const ACCEPT: u8 = 2;
pub const REFUSE: u8 = 4;
pub const REDIRECT: u8 = 5;
pub const DATA: u8 = 6;
pub const RESEND: u8 = 11;
pub const MARKER: u8 = 12;
pub const CONTROL: u8 = 14;

/// A resend's flag asking for a new TLS handshake over the same socket.
pub const FLAG_TLS_RENEG: u8 = 0x08;

/// A data packet's flags: the server's last of a response, and the end.
pub const DATA_END_OF_REQUEST: u16 = 0x2000;
pub const DATA_EOF: u16 = 0x0040;

pub const MARKER_BREAK: u8 = 1;
pub const MARKER_RESET: u8 = 2;

/// The longest packet anything here reads: a guard against a length that
/// isn't one.
const LONGEST: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub kind: u8,
    pub flags: u8,
    /// Everything after the header.
    pub payload: Vec<u8>,
}

impl Packet {
    /// A data packet's flags (its payload's first two bytes).
    pub fn data_flags(&self) -> u16 {
        match self.payload.get(..2) {
            Some(b) => u16::from_be_bytes([b[0], b[1]]),
            None => 0,
        }
    }
}

/// One packet's bytes.
pub fn frame(kind: u8, flags: u8, payload: &[u8], large: bool) -> Vec<u8> {
    let length = HEADER + payload.len();
    let mut out = Vec::with_capacity(length);
    if large {
        out.extend_from_slice(&(length as u32).to_be_bytes());
    } else {
        out.extend_from_slice(&(length as u16).to_be_bytes());
        out.extend_from_slice(&[0, 0]);
    }
    out.extend_from_slice(&[kind, flags, 0, 0]);
    out.extend_from_slice(payload);
    out
}

/// A data request's packets: its flags then its messages, cut so no packet
/// is longer than the SDU (a continuation's own flags zero).
pub fn data_packets(flags: u16, messages: &[u8], sdu: usize, large: bool) -> Vec<Vec<u8>> {
    let room = sdu.max(64) - HEADER - 2;
    let mut packets = Vec::new();
    let mut first = true;
    let mut rest = messages;
    loop {
        let (part, after) = rest.split_at(rest.len().min(room));
        let mut payload = Vec::with_capacity(part.len() + 2);
        payload.extend_from_slice(&if first { flags } else { 0 }.to_be_bytes());
        payload.extend_from_slice(part);
        packets.push(frame(DATA, 0, &payload, large));
        first = false;
        rest = after;
        if rest.is_empty() {
            return packets;
        }
    }
}

pub async fn read<S: AsyncRead + Unpin + ?Sized>(
    stream: &mut S,
    large: bool,
) -> std::io::Result<Packet> {
    let mut header = [0u8; HEADER];
    stream.read_exact(&mut header).await?;
    let length = if large {
        u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize
    } else {
        usize::from(u16::from_be_bytes([header[0], header[1]]))
    };
    if !(HEADER..=LONGEST).contains(&length) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "The server sent a packet that isn't one of Oracle's.",
        ));
    }
    let mut payload = vec![0u8; length - HEADER];
    stream.read_exact(&mut payload).await?;
    Ok(Packet { kind: header[4], flags: header[5], payload })
}

pub async fn write_all<S: AsyncWrite + Unpin + ?Sized>(
    stream: &mut S,
    packets: &[Vec<u8>],
) -> std::io::Result<()> {
    for packet in packets {
        stream.write_all(packet).await?;
    }
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_small_and_large() {
        assert_eq!(frame(CONNECT, 0, &[1, 2], false), [0, 10, 0, 0, 1, 0, 0, 0, 1, 2]);
        assert_eq!(frame(DATA, 0, &[0, 0], true), [0, 0, 0, 10, 6, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_long_request_is_cut_at_the_sdu() {
        let messages: Vec<u8> = (0..300u32).map(|it| it as u8).collect();
        let packets = data_packets(0x40, &messages, 128, true);
        assert!(packets.iter().all(|it| it.len() <= 128));
        assert_eq!(&packets[0][8..10], &[0, 0x40]);
        assert_eq!(&packets[1][8..10], &[0, 0]);
        let joined: Vec<u8> = packets.iter().flat_map(|it| it[10..].to_vec()).collect();
        assert_eq!(joined, messages);
    }
}
