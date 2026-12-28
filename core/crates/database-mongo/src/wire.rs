//! OP_MSG's bytes (Swift's `MongoWire`): the header, no flags, one body
//! section going; an answer's body sections and document sequences folded
//! into one document coming, and OP_REPLY for an old server's refusal.

use overterm_database::bson::{Document, Value};

pub const OP_MSG: i32 = 2013;
pub const OP_REPLY: i32 = 1;
/// MongoDB's largest message.
const LONGEST: usize = 48 * 1024 * 1024;

pub fn message(body: &Document, request_id: i32) -> Vec<u8> {
    let document = body.encoded();
    let length = 16 + 4 + 1 + document.len();
    let mut out = Vec::with_capacity(length);
    out.extend_from_slice(&(length as i32).to_le_bytes());
    out.extend_from_slice(&request_id.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&OP_MSG.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.push(0);
    out.extend_from_slice(&document);
    out
}

/// One whole message read.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub request_id: i32,
    pub response_to: i32,
    pub body: Document,
    /// The bytes it took.
    pub length: usize,
}

fn i32_at(bytes: &[u8], at: usize) -> Result<i32, String> {
    bytes
        .get(at..at + 4)
        .map(|it| i32::from_le_bytes([it[0], it[1], it[2], it[3]]))
        .ok_or_else(|| "a message that ends early".to_string())
}

/// A BSON document at `at`: it, and where what follows starts.
fn document_at(bytes: &[u8], at: usize) -> Result<(Document, usize), String> {
    let size = usize::try_from(i32_at(bytes, at)?).map_err(|_| "a negative length".to_string())?;
    let slice = bytes.get(at..at + size).ok_or_else(|| "a document that ends early".to_string())?;
    let document = Document::decode(slice).map_err(|it| it.0)?;
    Ok((document, at + size))
}

/// The message at the start of `bytes`; `None` when it isn't all here yet.
pub fn reply(bytes: &[u8]) -> Result<Option<Reply>, String> {
    if bytes.len() < 4 {
        return Ok(None);
    }
    let length = i32_at(bytes, 0)?;
    let length = usize::try_from(length).unwrap_or(0);
    if !(16..=LONGEST).contains(&length) {
        return Err(format!("a message of length {length}"));
    }
    if bytes.len() < length {
        return Ok(None);
    }
    let bytes = &bytes[..length];
    let request_id = i32_at(bytes, 4)?;
    let response_to = i32_at(bytes, 8)?;
    let body = match i32_at(bytes, 12)? {
        OP_MSG => {
            let flags = i32_at(bytes, 16)? as u32;
            let end = if flags & 1 != 0 { length - 4 } else { length };
            let mut body = Document::default();
            let mut at = 20;
            while at < end {
                let kind = bytes[at];
                at += 1;
                if kind == 0 {
                    let (document, next) = document_at(bytes, at)?;
                    body.fields.extend(document.fields);
                    at = next;
                } else {
                    let start = at;
                    let size = usize::try_from(i32_at(bytes, at)?).unwrap_or(0);
                    let finish = start + size;
                    if size < 5 || finish > end {
                        return Err("a section that ends early".into());
                    }
                    at += 4;
                    let name_end = bytes[at..finish.min(end)]
                        .iter()
                        .position(|it| *it == 0)
                        .ok_or_else(|| "a section without its name".to_string())?;
                    let name = String::from_utf8_lossy(&bytes[at..at + name_end]).into_owned();
                    at += name_end + 1;
                    let mut items = Vec::new();
                    while at < finish {
                        let (document, next) = document_at(bytes, at)?;
                        items.push(Value::Document(document));
                        at = next;
                    }
                    body.set(&name, Some(Value::Array(items)));
                }
            }
            body
        }
        OP_REPLY => {
            let count = i32_at(bytes, 16 + 4 + 8 + 4)?;
            if count > 0 { document_at(bytes, 36)?.0 } else { Document::default() }
        }
        other => return Err(format!("an answer of op code {other}")),
    };
    Ok(Some(Reply { request_id, response_to, body, length }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_reads_back() {
        let body = Document::new(vec![
            ("ping".into(), Value::Int32(1)),
            ("$db".into(), Value::String("admin".into())),
        ]);
        let mut bytes = message(&body, 7);
        assert_eq!(reply(&bytes[..10]), Ok(None));
        bytes.extend_from_slice(b"next");
        let read = reply(&bytes).unwrap().unwrap();
        assert_eq!(read.request_id, 7);
        assert_eq!(read.body, body);
        assert_eq!(read.length, bytes.len() - 4);
    }

    #[test]
    fn a_document_sequence_is_folded_in_under_its_name() {
        let body = Document::new(vec![("insert".into(), Value::String("t".into()))]).encoded();
        let one = Document::new(vec![("a".into(), Value::Int32(1))]).encoded();
        let mut section = Vec::new();
        section.extend_from_slice(&((4 + 10 + one.len()) as i32).to_le_bytes());
        section.extend_from_slice(b"documents\0");
        section.extend_from_slice(&one);
        let mut bytes = vec![0; 16];
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.push(0);
        bytes.extend_from_slice(&body);
        bytes.push(1);
        bytes.extend_from_slice(&section);
        let length = bytes.len() as i32;
        bytes[..4].copy_from_slice(&length.to_le_bytes());
        bytes[12..16].copy_from_slice(&OP_MSG.to_le_bytes());
        let read = reply(&bytes).unwrap().unwrap();
        assert_eq!(read.body.keys(), ["insert", "documents"]);
        assert!(reply(&[1, 0, 0, 0]).is_err());
    }
}
