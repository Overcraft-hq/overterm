//! Addresses written as plain text: where one begins and ends, by Ghostty's
//! rules (its `config/url.zig`), for the kinds that are opened.

use std::ops::Range;

const SCHEMES: [&str; 3] = ["https://", "http://", "mailto:"];

/// The address at a place in a text without blanks.
pub fn around(text: &[char], at: usize) -> Option<Range<usize>> {
    let mut start = 0;
    while start <= at {
        match address(&text[start..]) {
            Some(length) if at < start + length => return Some(start..start + length),
            Some(length) => start += length,
            None => start += 1,
        }
    }
    None
}

/// What to open for it. Letters beyond ASCII are written as addresses write
/// them; a host is left for the browser to read.
pub fn uri(text: &[char]) -> String {
    let mut slashes = 0;
    let mut out = String::with_capacity(text.len());
    for &char in text {
        slashes += usize::from(char == '/');
        let host = text.first() == Some(&'h') && slashes == 2;
        if char.is_ascii() || host {
            out.push(char);
        } else {
            for byte in char.encode_utf8(&mut [0; 4]).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

/// How long the address a text begins with is.
fn address(text: &[char]) -> Option<usize> {
    let scheme = SCHEMES.iter().find_map(|scheme| {
        let same = scheme.chars().zip(text).filter(|(one, other)| one == *other).count();
        (same == scheme.len()).then_some(same)
    })?;
    let count = |from: usize, is: fn(char) -> bool| {
        text[from..].iter().take_while(|char| is(**char)).count()
    };
    let mut end = scheme;
    loop {
        if let Some(host) = six(&text[end..]) {
            end += host;
            continue;
        }
        let plain = count(end, plain);
        if plain == 0 {
            break;
        }
        end += plain;
        // One word in brackets is part of it, a bracket that was opened
        // before it isn't.
        if matches!(text.get(end), Some('(' | '[')) {
            let word = count(end + 1, word);
            if matches!(text.get(end + 1 + word), Some(')' | ']')) {
                end += word + 2;
            }
        }
    }
    // A sentence's own, not the address's.
    while end > scheme && matches!(text[end - 1], ',' | '.') {
        end -= 1;
    }
    (end > scheme).then_some(end)
}

fn word(char: char) -> bool {
    char.is_alphanumeric() || char == '_'
}

fn plain(char: char) -> bool {
    word(char) || "-.~:/?#@!$&*+,;=%".contains(char)
}

/// An IPv6 host in its brackets, and a port.
fn six(text: &[char]) -> Option<usize> {
    let digits = |from: usize, is: fn(&char) -> bool| {
        text.iter().skip(from).take_while(|char| is(char)).count()
    };
    let inside = digits(1, |char| char.is_ascii_hexdigit() || *char == ':');
    if text.first() != Some(&'[') || inside == 0 || text.get(inside + 1) != Some(&']') {
        return None;
    }
    let end = inside + 2;
    let port = if text.get(end) == Some(&':') { digits(end + 1, char::is_ascii_digit) } else { 0 };
    Some(if port > 0 { end + 1 + port } else { end })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every address in a line, as a pointer going over it finds them.
    fn all(line: &str) -> Vec<String> {
        let mut found = Vec::new();
        for text in line.split(' ') {
            let text: Vec<char> = text.chars().collect();
            let mut last = None;
            for at in 0..text.len() {
                let range = around(&text, at);
                if range.is_some() && range != last {
                    found.extend(range.clone().map(|range| text[range].iter().collect()));
                }
                last = range;
            }
        }
        found
    }

    #[test]
    fn addresses_end_where_ghosttys_do() {
        // Its own tests, of the kinds opened here.
        for (line, address) in [
            ("hello https://example.com world", "https://example.com"),
            ("https://example.com/foo(bar) more", "https://example.com/foo(bar)"),
            ("https://example.com/foo(bar)baz more", "https://example.com/foo(bar)baz"),
            ("Link inside (https://example.com) parens", "https://example.com"),
            ("Link period https://example.com. More text.", "https://example.com"),
            ("Link trailing comma https://example.com, more", "https://example.com"),
            ("Link in double quotes \"https://example.com\" and", "https://example.com"),
            ("Link in single quotes 'https://example.com' and", "https://example.com"),
            (
                "query https://example.com?query=1&other=2 and",
                "https://example.com?query=1&other=2",
            ),
            ("[mode 2027](https://github.com/a/b-c) for", "https://github.com/a/b-c"),
            ("dot.http://example.com", "http://example.com"),
            ("https://example.com/~user/?q=1#hash and", "https://example.com/~user/?q=1#hash"),
            ("square brackets https://example.com/[foo] and", "https://example.com/[foo]"),
            ("[https://example.com/docs/Too-Many.md]", "https://example.com/docs/Too-Many.md"),
            ("on :: port 8000 (http://[::]:8000/)", "http://[::]:8000/"),
            ("https://[2001:db8::1]:8080/path", "https://[2001:db8::1]:8080/path"),
            ("http://[::1]:3000", "http://[::1]:3000"),
            ("in markdown [link](http://[2001:db8::1]/docs)", "http://[2001:db8::1]/docs"),
            (
                "wiki/Rust_(video_game) https://a.b/Rust_(video_game)",
                "https://a.b/Rust_(video_game)",
            ),
            ("write mailto:test@example.com.", "mailto:test@example.com"),
            ("https://a.b/x...", "https://a.b/x"),
            ("<https://a.b/şoför/日本>", "https://a.b/şoför/日本"),
        ] {
            assert_eq!(all(line), [address], "{line}");
        }
        assert_eq!(all("https://a.b\"https://c.d\""), ["https://a.b", "https://c.d"]);
    }

    #[test]
    fn nothing_else_is_an_address() {
        for line in [
            "https://",
            "https://.",
            "http:/a.b",
            "example.com",
            "file:///bin/sh",
            "ssh://a.b",
            "javascript:alert(1)",
            "/tmp/x",
            "mailto:",
            "https:// a.b",
            "",
            "(((",
            "http://[zz]",
        ] {
            assert_eq!(all(line), [""; 0], "{line}");
        }
    }

    #[test]
    fn what_is_opened_is_what_is_shown() {
        let uri = |text: &str| uri(&text.chars().collect::<Vec<_>>());
        assert_eq!(uri("https://a.b/c%20d?e=f#g"), "https://a.b/c%20d?e=f#g");
        assert_eq!(uri("https://a.b/ş/x?ı"), "https://a.b/%C5%9F/x?%C4%B1");
        assert_eq!(uri("http://şoför.com/a"), "http://şoför.com/a");
        assert_eq!(uri("mailto:a@b.c?subject=ş"), "mailto:a@b.c?subject=%C5%9F");
    }

    #[test]
    fn a_long_text_is_read_in_no_time() {
        let text: Vec<char> = "https://[a(".chars().cycle().take(16_000).collect();
        let begun = std::time::Instant::now();
        for at in [0, 8_000, 15_999] {
            around(&text, at);
        }
        assert!(begun.elapsed().as_millis() < 500, "{:?}", begun.elapsed());
    }
}
