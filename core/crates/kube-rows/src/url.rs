//! Addresses without what signs in to them.

use std::borrow::Cow;

/// `url` without its whole userinfo: `https://user:token@host/x` is
/// `https://host/x`, whatever the scheme. A userinfo has no `/`, `?` or `#`
/// (RFC 3986), so the host ends at the first of them, and all is cut up to the
/// last `@` before it: a password with an `@` of its own goes too. The short
/// form of ssh (`git@host:org/repo`) names a user, never a secret, and stays.
pub fn without_userinfo(url: &str) -> Cow<'_, str> {
    let Some((scheme, rest)) = url.split_once("://") else { return Cow::Borrowed(url) };
    let known =
        scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.bytes().all(in_scheme);
    let host = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    match host.rfind('@') {
        Some(at) if known => Cow::Owned(format!("{scheme}://{}", &rest[at + 1..])),
        _ => Cow::Borrowed(url),
    }
}

/// A text without the userinfo of any address in it: a message may name
/// several, and a token needs no `:`. An `@` later in a path stays.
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
        let userinfo = &rest[..rest
            .find(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace())
            .unwrap_or(rest.len())];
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
            ("not a://url@x", "not a://url@x"),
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
        ] {
            assert_eq!(without_credentials(text), without);
        }
    }
}
