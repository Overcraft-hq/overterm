//! Addresses without what signs in to them.

use std::borrow::Cow;

/// `url`, all of which is one address, without its whole userinfo:
/// `https://user:token@host/x` is `https://host/x`, whatever the scheme. A
/// userinfo has no `/`, `?` or `#` (RFC 3986), so the host ends at the first
/// of them, and all is cut up to the last `@` before it: a password with an
/// `@` or a space of its own goes too. What doesn't start with a scheme
/// (`1https://…`) is read as a text first ([`without_credentials`]), then its
/// first host cut all the same. The short form of ssh (`git@host:org/repo`)
/// names a user, never a secret, and stays. The Swift app's rule
/// (`GitRemoteURL.withoutUserinfo`), the same.
pub fn without_userinfo(url: &str) -> Cow<'_, str> {
    let Some(at) = url.find("://") else { return Cow::Borrowed(url) };
    let scheme = url[..at].trim_start_matches(char::is_whitespace);
    let is_scheme = scheme.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
        && scheme.bytes().all(in_scheme);
    if is_scheme {
        return without_first_userinfo(url);
    }
    match without_credentials(url) {
        Cow::Borrowed(text) => without_first_userinfo(text),
        Cow::Owned(text) => Cow::Owned(without_first_userinfo(&text).into_owned()),
    }
}

/// The host after the first `://` cut at its last `@`, whatever stands before.
fn without_first_userinfo(url: &str) -> Cow<'_, str> {
    let Some((before, rest)) = url.split_once("://") else { return Cow::Borrowed(url) };
    let host = &rest[..rest.find(AFTER_HOST).unwrap_or(rest.len())];
    match host.rfind('@') {
        Some(at) => Cow::Owned(format!("{before}://{}", &rest[at + 1..])),
        None => Cow::Borrowed(url),
    }
}

/// A text without the userinfo of any address in it: a message may name
/// several, and a token needs no `:`. An `@` later in a path stays.
///
/// An address ends at a space, unless what is before the space can be no host:
/// then it is a password with a space in it, which is what a program complains
/// of that couldn't read the address. The tests say what is still left.
pub fn without_credentials(text: &str) -> Cow<'_, str> {
    if !text.contains("://") || !text.contains('@') {
        return Cow::Borrowed(text);
    }
    let mut out = String::new();
    let mut taken = 0;
    let mut from = 0;
    while let Some(found) = text[from..].find("://") {
        let colon = from + found;
        from = colon + 3;
        let scheme = text.as_bytes()[..colon].iter().rev().take_while(|b| in_scheme(**b));
        if !scheme.into_iter().any(u8::is_ascii_alphabetic) {
            continue;
        }
        let rest = &text[from..];
        let whole = &rest[..rest.find(AFTER_HOST).unwrap_or(rest.len())];
        let word = whole.split(char::is_whitespace).next().unwrap_or(whole);
        let userinfo = if word.contains('@') || may_be_host(word) { word } else { whole };
        if let Some(at) = userinfo.rfind('@') {
            out.push_str(&text[taken..from]);
            from += at + 1;
            taken = from;
        }
    }
    if taken == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[taken..]);
    Cow::Owned(out)
}

const AFTER_HOST: [char; 3] = ['/', '?', '#'];

/// Whether `word` may be a host, with a port or without: a port has no letters.
fn may_be_host(word: &str) -> bool {
    let port = word.split_once(':').map_or("", |(_, port)| port);
    word.starts_with('[') || !port.contains(char::is_alphabetic)
}

fn in_scheme(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_loses_its_whole_userinfo() {
        for (url, without) in [
            ("https://user:token@h.example/x", "https://h.example/x"),
            ("https://token@h.example", "https://h.example"),
            ("https://user:p@ss@h.example/x@y", "https://h.example/x@y"),
            ("https://user:to ken@h.example/x", "https://h.example/x"),
            ("oci://robot:s3cr3t@h.example/charts", "oci://h.example/charts"),
            ("git@h.example:org/repo", "git@h.example:org/repo"),
            ("https://h.example/users/jane@h.example", "https://h.example/users/jane@h.example"),
            ("see a://url@x", "see a://x"),
            ("", ""),
        ] {
            assert_eq!(without_userinfo(url), without);
        }
    }

    #[test]
    fn a_text_loses_every_addresses_userinfo() {
        for (text, without) in [
            (
                "clone 'https://u:t@h.example/a' and ssh://git@h.example/b",
                "clone 'https://h.example/a' and ssh://h.example/b",
            ),
            ("1://u@h", "1://u@h"),
            ("a1://u@h", "a1://h"),
            (
                "see https://h.example/users/jane@h.example",
                "see https://h.example/users/jane@h.example",
            ),
            ("x://a://u:p@h", "x://a://h"),
            ("ş://u@h é://ü:ö@h", "ş://u@h é://ü:ö@h"),
            ("https://ü:ö@h", "https://h"),
            ("https://", "https://"),
            ("a@b", "a@b"),
            // A port, and a host in brackets, are no password.
            ("https://h.example:8080 for jane@x", "https://h.example:8080 for jane@x"),
            ("\"https://h.example:8080\": ask jane@x", "\"https://h.example:8080\": ask jane@x"),
            ("https://h.example: ask jane@x", "https://h.example: ask jane@x"),
            ("https://[fd00::1]:8080 for jane@x", "https://[fd00::1]:8080 for jane@x"),
        ] {
            assert_eq!(without_credentials(text), without);
        }
    }
}
