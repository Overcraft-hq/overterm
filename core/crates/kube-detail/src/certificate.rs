//! An X.509 certificate as a TLS Secret's `tls.crt` holds it (PEM, the leaf first, then
//! its chain): who it is for, who signed it, the names it covers and when it is good, as
//! cert-manager's and Freelens's panels say it.
//!
//! It is read with a DER reader of its own, from the `CERTIFICATE` blocks only: a key that
//! found its way into `tls.crt` is never decoded, and `tls.key` is never handed here at
//! all. What is handed here is text a person asked to see, and nothing of it is kept: the
//! certificate is public, its words are all that come out. Every read is bounded by the
//! bytes it was given; no signature is checked.

use base64::Engine as _;
use base64::alphabet::STANDARD as ALPHABET;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};

/// Within as many seconds of its end a certificate is said to run out soon: cert-manager
/// renews a 90-day one two thirds through.
pub const SOON: i64 = 30 * DAY;

const DAY: i64 = 86_400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificate {
    /// `C=US, O=Acme, CN=web.acme.example`, in the certificate's order.
    pub subject: String,
    /// The subject's first `CN`.
    pub common_name: Option<String>,
    pub issuer: String,
    /// `DNS:web.acme.example`, `IP:10.0.0.12`, `email:…`, `URI:…`.
    pub names: Vec<String>,
    /// Seconds since 1970.
    pub not_before: i64,
    pub not_after: i64,
    pub is_ca: bool,
}

/// How a certificate stands at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Validity {
    Valid,
    /// Within [`SOON`] of its end: whole days left.
    Soon(i64),
    Expired,
    NotYet,
}

impl Certificate {
    pub fn is_self_signed(&self) -> bool {
        self.subject == self.issuer
    }

    /// At `now`, in seconds since 1970.
    pub fn validity(&self, now: i64) -> Validity {
        if now < self.not_before {
            return Validity::NotYet;
        }
        if now >= self.not_after {
            return Validity::Expired;
        }
        let left = self.not_after - now;
        if left <= SOON { Validity::Soon(left / DAY) } else { Validity::Valid }
    }

    /// Every certificate in a PEM text, in order; blocks of any other kind (a private key,
    /// parameters) are passed over unread, and so is one that isn't a certificate.
    pub fn all(pem: &str) -> Vec<Self> {
        const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
        const END: &str = "-----END CERTIFICATE-----";
        let mut found = Vec::new();
        let mut rest = pem;
        while let Some(start) = rest.find(BEGIN) {
            let after = &rest[start + BEGIN.len()..];
            let Some(stop) = after.find(END) else { break };
            if let Some(der) = base64(&after[..stop]) {
                found.extend(Self::read(&der));
            }
            rest = &after[stop + END.len()..];
        }
        found
    }

    /// One DER certificate; `None` when it isn't one.
    pub fn read(der: &[u8]) -> Option<Self> {
        let (outer, _) = node(der)?;
        let parts = children(outer.content).filter(|_| outer.tag == 0x30)?;
        let tbs = parts.first().filter(|it| it.tag == 0x30)?;
        let mut fields = children(tbs.content)?;
        // The version, [0], is left out of a v1 one.
        if fields.first().is_some_and(|it| it.tag == 0xA0) {
            fields.remove(0);
        }
        // Serial, signature's algorithm, issuer, validity, subject, key.
        let is_shaped = fields.len() >= 6
            && fields[0].tag == 0x02
            && [2, 3, 4].into_iter().all(|at| fields[at].tag == 0x30);
        if !is_shaped {
            return None;
        }
        let validity = children(fields[3].content).filter(|it| it.len() == 2)?;
        let (not_before, not_after) = (time(&validity[0])?, time(&validity[1])?);
        let (issuer, _) = name(&fields[2]);
        let (subject, common_name) = name(&fields[4]);
        let mut certificate = Certificate {
            subject,
            common_name,
            issuer,
            names: Vec::new(),
            not_before,
            not_after,
            is_ca: false,
        };
        // Extensions, [3]: after the key, and the unique ids where there are any.
        let entries = fields[6..]
            .iter()
            .find(|it| it.tag == 0xA3)
            .and_then(|it| children(it.content))
            .and_then(|it| it.first().copied())
            .filter(|it| it.tag == 0x30)
            .and_then(|it| children(it.content));
        for entry in entries.into_iter().flatten() {
            let Some(items) = children(entry.content) else { continue };
            let (Some(id), Some(value)) = (items.first(), items.last()) else { continue };
            if id.tag != 0x06 || value.tag != 0x04 {
                continue;
            }
            match oid(id.content).as_str() {
                "2.5.29.17" => certificate.names = alternative_names(value.content),
                // BasicConstraints: SEQUENCE { cA BOOLEAN DEFAULT FALSE, … }.
                "2.5.29.19" => {
                    let flag = node(value.content)
                        .and_then(|(it, _)| children(it.content))
                        .and_then(|it| it.first().copied())
                        .filter(|it| it.tag == 0x01);
                    if let Some(flag) = flag {
                        certificate.is_ca = flag.content.first().is_some_and(|it| *it != 0);
                    }
                }
                _ => {}
            }
        }
        Some(certificate)
    }
}

/// Base64 with whatever isn't of its alphabet left out, as Foundation's
/// `ignoreUnknownCharacters` reads it: what follows the padding that ends the last group
/// is passed over, and the bits a last group has to spare may be anything.
fn base64(text: &str) -> Option<Vec<u8>> {
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &ALPHABET,
        GeneralPurposeConfig::new()
            .with_decode_allow_trailing_bits(true)
            .with_decode_padding_mode(DecodePaddingMode::RequireNone),
    );
    let kept: String =
        text.chars().filter(|it| it.is_ascii_alphanumeric() || "+/=".contains(*it)).collect();
    let (data, padding) =
        kept.split_once('=').map_or((kept.as_str(), None), |(data, rest)| (data, Some(rest)));
    let is_whole = match (data.len() % 4, padding) {
        (0, None) => true,
        // Only more padding after whole groups, and some groups before it.
        (0, Some(rest)) => !data.is_empty() && rest.bytes().all(|it| it == b'='),
        (2, Some(rest)) => rest.starts_with('='),
        (3, Some(_)) => true,
        _ => false,
    };
    is_whole.then(|| LENIENT.decode(data).ok()).flatten()
}

/// The names of a Name's attributes that are said by name; any other by its OID.
const ATTRIBUTES: [(&str, &str); 9] = [
    ("2.5.4.3", "CN"),
    ("2.5.4.6", "C"),
    ("2.5.4.7", "L"),
    ("2.5.4.8", "ST"),
    ("2.5.4.10", "O"),
    ("2.5.4.11", "OU"),
    ("2.5.4.5", "serialNumber"),
    ("1.2.840.113549.1.9.1", "emailAddress"),
    ("0.9.2342.19200300.100.1.25", "DC"),
];

/// A Name: SEQUENCE of SET of SEQUENCE { OID, string }, and its first `CN`.
fn name(node: &Node) -> (String, Option<String>) {
    let mut parts = Vec::new();
    let mut common_name = None;
    let sets = children(node.content).unwrap_or_default();
    for set in sets.iter().filter(|it| it.tag == 0x31) {
        for pair in children(set.content).unwrap_or_default() {
            let Some(items) = children(pair.content) else { continue };
            let [id, value] = items[..] else { continue };
            if id.tag != 0x06 {
                continue;
            }
            let id = oid(id.content);
            let value = string(&value).unwrap_or_default();
            if id == "2.5.4.3" && common_name.is_none() {
                common_name = Some(value.clone());
            }
            let title = ATTRIBUTES.iter().find(|it| it.0 == id).map_or(id.as_str(), |it| it.1);
            parts.push(format!("{title}={value}"));
        }
    }
    (parts.join(", "), common_name)
}

/// UTCTime (`YYMMDDHHMM[SS]Z`, from 50 the 1900s) or GeneralizedTime
/// (`YYYYMMDDHHMM[SS][.fff]Z`), in seconds since 1970. A field past its end rolls over
/// into the next, as Foundation's calendar takes it.
fn time(node: &Node) -> Option<i64> {
    if node.tag != 0x17 && node.tag != 0x18 {
        return None;
    }
    let text = String::from_utf8_lossy(node.content);
    let text = text.strip_suffix('Z')?;
    let mut text: Vec<char> = text.split('.').next().unwrap_or_default().chars().collect();
    if node.tag == 0x17 {
        if text.len() != 12 && text.len() != 10 {
            return None;
        }
        let year: i64 = text[..2].iter().collect::<String>().parse().ok()?;
        let century = if year < 50 { "20" } else { "19" };
        text.splice(0..0, century.chars());
    }
    if text.len() == 12 {
        text.extend(['0', '0']);
    }
    if text.len() != 14 || !text.iter().all(|it| it.is_numeric()) {
        return None;
    }
    // A digit of another script is a number that is none.
    let number = |from: usize, to: usize| -> i64 {
        text[from..to].iter().collect::<String>().parse().unwrap_or(0)
    };
    let (year, month) = (number(0, 4), number(4, 6));
    let (year, month) = (year + (month - 1).div_euclid(12), (month - 1).rem_euclid(12) + 1);
    let days = days_from_civil(year, month) + number(6, 8) - 1;
    Some(days * DAY + number(8, 10) * 3_600 + number(10, 12) * 60 + number(12, 14))
}

/// The days from 1970 to the first of a month (Howard Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

/// GeneralNames, the kinds a TLS certificate carries.
fn alternative_names(content: &[u8]) -> Vec<String> {
    let names =
        node(content).filter(|(it, _)| it.tag == 0x30).and_then(|(it, _)| children(it.content));
    let said = |name: &Node| {
        let text = || String::from_utf8_lossy(name.content);
        Some(match name.tag {
            0x82 => format!("DNS:{}", text()),
            0x81 => format!("email:{}", text()),
            0x86 => format!("URI:{}", text()),
            0x87 => format!("IP:{}", address(name.content)),
            _ => return None,
        })
    };
    names.unwrap_or_default().iter().filter_map(said).collect()
}

/// IPv4 dotted, IPv6 as eight groups uncompressed; any other length in hex.
fn address(bytes: &[u8]) -> String {
    match bytes.len() {
        4 => bytes.iter().map(u8::to_string).collect::<Vec<_>>().join("."),
        16 => bytes
            .chunks(2)
            .map(|it| format!("{:x}", u16::from_be_bytes([it[0], it[1]])))
            .collect::<Vec<_>>()
            .join(":"),
        _ => bytes.iter().map(|it| format!("{it:02x}")).collect(),
    }
}

/// One DER node: single-byte tags and definite lengths only.
#[derive(Clone, Copy, Debug)]
struct Node<'a> {
    tag: u8,
    content: &'a [u8],
}

/// The first node, and what follows it.
fn node(bytes: &[u8]) -> Option<(Node<'_>, &[u8])> {
    let (&tag, rest) = bytes.split_first()?;
    if tag & 0x1F == 0x1F {
        return None;
    }
    let (&first, mut rest) = rest.split_first()?;
    let mut length = usize::from(first);
    if first & 0x80 != 0 {
        let count = usize::from(first & 0x7F);
        if !(1..=4).contains(&count) || rest.len() < count {
            return None;
        }
        let (digits, after) = rest.split_at(count);
        length = digits.iter().fold(0, |length, it| length << 8 | usize::from(*it));
        rest = after;
    }
    if rest.len() < length {
        return None;
    }
    let (content, rest) = rest.split_at(length);
    Some((Node { tag, content }, rest))
}

/// A constructed node's children; `None` when they don't add up.
fn children(content: &[u8]) -> Option<Vec<Node<'_>>> {
    let mut found = Vec::new();
    let mut rest = content;
    while !rest.is_empty() {
        let (node, next) = node(rest)?;
        found.push(node);
        rest = next;
    }
    Some(found)
}

/// Dotted; an arc too long for a number keeps its last 64 bits.
fn oid(content: &[u8]) -> String {
    let Some((&first, rest)) = content.split_first() else { return String::new() };
    let mut parts = vec![i64::from(first / 40), i64::from(first % 40)];
    let mut value: i64 = 0;
    for byte in rest {
        value = value.wrapping_shl(7) | i64::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            parts.push(value);
            value = 0;
        }
    }
    parts.iter().map(i64::to_string).collect::<Vec<_>>().join(".")
}

/// A directory string: UTF8, Printable, IA5, Numeric, Visible; Teletex as Latin-1; BMP.
fn string(node: &Node) -> Option<String> {
    match node.tag {
        0x0C | 0x13 | 0x16 | 0x12 | 0x1A => Some(String::from_utf8_lossy(node.content).into()),
        0x14 => Some(node.content.iter().map(|it| char::from(*it)).collect()),
        // A last byte that makes no pair is passed over.
        0x1E => {
            let units = node.content.as_chunks::<2>().0.iter().map(|it| u16::from_be_bytes(*it));
            char::decode_utf16(units).collect::<Result<String, _>>().ok()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
