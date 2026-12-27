//! What the new-page view and ⌘K read in what was typed (Swift's
//! `BrowserStartView`, its pure parts): a bare port as one of the tab's
//! servers, and whether a query is plainly an address.

/// Foundation's `CharacterSet.whitespaces`: a tab and Unicode's space separators.
pub(crate) fn is_space(c: char) -> bool {
    matches!(
        c,
        ' ' | '\t' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// `text` without the spaces at its ends, as `trimmingCharacters(in: .whitespaces)`.
pub(crate) fn trimmed(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Swift's `Character.isNumber`, as near as Rust says it: any digit or
/// numeral, not only ASCII's.
fn is_number(c: char) -> bool {
    c.is_numeric()
}

/// A bare port typed into the address — `:51` — as one of the tab's
/// servers: the one on exactly that port, else the only one whose port
/// starts with it. None when it isn't a bare port or names none, or
/// several; [`crate::links::url_from_typed`] then reads `:5173` as
/// localhost's.
pub fn server_for_typed(typed: &str, ports: &[u16]) -> Option<u16> {
    let digits = trimmed(typed).strip_prefix(':')?;
    if digits.is_empty() || !digits.chars().all(is_number) {
        return None;
    }
    let mut unique: Vec<u16> = ports.to_vec();
    unique.sort_unstable();
    unique.dedup();
    if let Ok(exact) = digits.parse::<u16>()
        && unique.contains(&exact)
    {
        return Some(exact);
    }
    let starting: Vec<u16> =
        unique.into_iter().filter(|it| it.to_string().starts_with(digits)).collect();
    if starting.len() == 1 { Some(starting[0]) } else { None }
}

/// Whether what was typed is a bare port: `:5173`.
pub fn is_bare_port(typed: &str) -> bool {
    trimmed(typed)
        .strip_prefix(':')
        .is_some_and(|digits| !digits.is_empty() && digits.chars().all(is_number))
}

/// Whether ⌘K's query is plainly an address, so its first row opens it: a
/// scheme's (`https://…`), localhost's, a bare port, an IPv4 address, or
/// `www.` — never a word or a file name that merely has a dot.
pub fn looks_like_address(typed: &str) -> bool {
    let text = trimmed(typed);
    if text.is_empty() || text.contains(' ') {
        return false;
    }
    if is_bare_port(text) {
        return true;
    }
    let lower = text.to_lowercase();
    let count = lower.chars().count();
    if ["http://", "https://", "file://"].iter().any(|it| lower.starts_with(it)) && count > 8 {
        return true;
    }
    if lower == "localhost" || lower.starts_with("localhost:") || lower.starts_with("localhost/") {
        return true;
    }
    if lower.starts_with("www.") && count > 5 {
        return true;
    }
    // Swift's `split` leaves out empty pieces: the first that isn't.
    let host = lower.split('/').find(|it| !it.is_empty()).unwrap_or(&lower);
    let address = host.split(':').find(|it| !it.is_empty()).unwrap_or(host);
    let octets: Vec<&str> = address.split('.').collect();
    octets.len() == 4
        && octets.iter().all(|it| it.parse::<i64>().is_ok_and(|it| (0..=255).contains(&it)))
}
