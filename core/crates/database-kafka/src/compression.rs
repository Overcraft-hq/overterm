//! A record batch's codec opened (Swift's `KafkaCompression`): gzip, Snappy
//! (raw, or in xerial's framing as the Java client writes it), LZ4's frame
//! format and Zstandard — each by a pure-Rust decoder, never past what a
//! fetch may decode.

use std::io::Read;

use overterm_database::kafka_wire::{Codec, DECODE_BUDGET, Failure};

const XERIAL: [u8; 8] = [0x82, b'S', b'N', b'A', b'P', b'P', b'Y', 0];

fn failure(codec: Codec, why: impl std::fmt::Display) -> Failure {
    Failure::new(format!("A {}-compressed batch couldn't be opened: {why}.", codec.name()))
}

/// Reads all of `reader`, refusing more than a fetch may decode.
fn bounded(codec: Codec, reader: impl Read) -> Result<Vec<u8>, Failure> {
    let mut out = Vec::new();
    reader.take(DECODE_BUDGET as u64 + 1).read_to_end(&mut out).map_err(|it| failure(codec, it))?;
    if out.len() > DECODE_BUDGET {
        return Err(failure(codec, format!("it opens to more than {} MB", DECODE_BUDGET >> 20)));
    }
    Ok(out)
}

fn snappy_block(block: &[u8]) -> Result<Vec<u8>, Failure> {
    let length = snap::raw::decompress_len(block).map_err(|it| failure(Codec::Snappy, it))?;
    if length > DECODE_BUDGET {
        return Err(failure(
            Codec::Snappy,
            format!("it opens to more than {} MB", DECODE_BUDGET >> 20),
        ));
    }
    snap::raw::Decoder::new().decompress_vec(block).map_err(|it| failure(Codec::Snappy, it))
}

/// The plain bytes of a batch's records.
pub fn inflate(codec: Codec, bytes: &[u8]) -> Result<Vec<u8>, Failure> {
    match codec {
        Codec::None => Ok(bytes.to_vec()),
        Codec::Gzip => bounded(codec, flate2::read::MultiGzDecoder::new(bytes)),
        Codec::Lz4 => bounded(codec, lz4_flex::frame::FrameDecoder::new(bytes)),
        Codec::Zstd => {
            let decoder =
                ruzstd::decoding::StreamingDecoder::new(bytes).map_err(|it| failure(codec, it))?;
            bounded(codec, decoder)
        }
        Codec::Snappy if bytes.len() >= 16 && bytes[..8] == XERIAL => {
            let mut out = Vec::new();
            let mut at = 16;
            while at < bytes.len() {
                let size = bytes
                    .get(at..at + 4)
                    .map(|it| u32::from_be_bytes([it[0], it[1], it[2], it[3]]) as usize)
                    .ok_or_else(|| failure(codec, "a chunk's length is cut"))?;
                at += 4;
                let chunk =
                    bytes.get(at..at + size).ok_or_else(|| failure(codec, "a chunk is cut"))?;
                out.extend(snappy_block(chunk)?);
                if out.len() > DECODE_BUDGET {
                    return Err(failure(
                        codec,
                        format!("it opens to more than {} MB", DECODE_BUDGET >> 20),
                    ));
                }
                at += size;
            }
            Ok(out)
        }
        Codec::Snappy => snappy_block(bytes),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    const TEXT: &[u8] = b"hello hello hello hello, kafka kafka kafka";

    #[test]
    fn every_codec_opens() {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(TEXT).unwrap();
        assert_eq!(inflate(Codec::Gzip, &gzip.finish().unwrap()).unwrap(), TEXT);

        let mut lz4 = lz4_flex::frame::FrameEncoder::new(Vec::new());
        lz4.write_all(TEXT).unwrap();
        assert_eq!(inflate(Codec::Lz4, &lz4.finish().unwrap()).unwrap(), TEXT);

        let raw = snap::raw::Encoder::new().compress_vec(TEXT).unwrap();
        assert_eq!(inflate(Codec::Snappy, &raw).unwrap(), TEXT);
        let mut xerial = XERIAL.to_vec();
        xerial.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 1]);
        for half in [&TEXT[..10], &TEXT[10..]] {
            let block = snap::raw::Encoder::new().compress_vec(half).unwrap();
            xerial.extend_from_slice(&(block.len() as u32).to_be_bytes());
            xerial.extend_from_slice(&block);
        }
        assert_eq!(inflate(Codec::Snappy, &xerial).unwrap(), TEXT);

        // A Zstandard frame of "abc", one raw block (as zstd -1 writes so short a text).
        let zstd = [0x28, 0xB5, 0x2F, 0xFD, 0x20, 0x03, 0x19, 0x00, 0x00, b'a', b'b', b'c'];
        assert_eq!(inflate(Codec::Zstd, &zstd).unwrap(), b"abc");
    }

    #[test]
    fn a_damaged_batch_is_said() {
        let said = inflate(Codec::Gzip, b"not gzip").unwrap_err().message;
        assert!(said.starts_with("A gzip-compressed batch couldn't be opened"), "{said}");
        assert!(inflate(Codec::Zstd, b"nope").is_err());
    }
}
