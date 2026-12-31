//! HTTP/1.1 as the databases' fakes speak it: a request read whole (its body
//! by its length), one answer, the connection closed.

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};

use crate::place::Connection;

/// One request: its method, its target as sent (path and query), its headers
/// (names in lower case) and body.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// The path, without the query.
    pub fn path(&self) -> &str {
        self.target.split_once('?').map_or(self.target.as_str(), |it| it.0)
    }

    /// The query's pairs, decoded.
    pub fn query(&self) -> Vec<(String, String)> {
        let query = self.target.split_once('?').map_or("", |it| it.1);
        query
            .split('&')
            .filter(|it| !it.is_empty())
            .map(|pair| {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                (decoded(name), decoded(value))
            })
            .collect()
    }

    /// The query's value of `name`.
    pub fn get(&self, name: &str) -> Option<String> {
        self.query().into_iter().find(|it| it.0 == name).map(|it| it.1)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers.iter().find(|it| it.0 == name).map(|it| it.1.as_str())
    }
}

/// An answer: its status, its content's type, more headers, its body.
pub struct Answer {
    pub status: u16,
    pub kind: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn json(status: u16, body: impl Into<String>) -> Answer {
        Answer::of(status, "application/json", body.into().into_bytes())
    }

    pub fn of(status: u16, kind: impl Into<String>, body: Vec<u8>) -> Answer {
        Answer { status, kind: kind.into(), headers: Vec::new(), body }
    }
}

/// `%XX` and `+` as a query writes them.
pub fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'%' if at + 2 < bytes.len() => {
                let digit = |byte: u8| (byte as char).to_digit(16);
                match (digit(bytes[at + 1]), digit(bytes[at + 2])) {
                    (Some(high), Some(low)) => {
                        out.push(u8::try_from(high * 16 + low).unwrap_or(b'?'));
                        at += 3;
                        continue;
                    }
                    _ => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            byte => out.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The request on `connection`, and where to answer it.
pub fn read(connection: Connection) -> io::Result<(Request, Connection)> {
    let out = connection.try_clone()?;
    let mut reader = BufReader::new(connection);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut words = line.split_whitespace();
    let method = words.next().unwrap_or_default().to_owned();
    let target = words.next().unwrap_or_default().to_owned();
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    let length = headers
        .iter()
        .find(|it| it.0 == "content-length")
        .and_then(|it| it.1.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok((Request { method, target, headers, body }, out))
}

/// `answer` written; a HEAD's without its body.
pub fn respond(out: &mut Connection, head_only: bool, answer: &Answer) {
    let mut head = format!(
        "HTTP/1.1 {} X\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        answer.status,
        answer.kind,
        answer.body.len()
    );
    for (name, value) in &answer.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let _ = out.write_all(head.as_bytes());
    if !head_only {
        let _ = out.write_all(&answer.body);
    }
    let _ = out.flush();
}

/// Text as JSON's string, quoted.
pub fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_is_decoded() {
        let request =
            Request { target: "/a/b?q=up%7Bjob%3D%22x%22%7D&n=1+2".into(), ..Request::default() };
        assert_eq!(request.path(), "/a/b");
        assert_eq!(request.get("q").as_deref(), Some(r#"up{job="x"}"#));
        assert_eq!(request.get("n").as_deref(), Some("1 2"));
        assert_eq!(decoded("100%"), "100%");
        assert_eq!(quoted("a\"b\n"), r#""a\"b\n""#);
    }
}
