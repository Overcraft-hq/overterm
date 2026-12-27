//! What must not be read in a text somebody else wrote: credentials, and what
//! signs in to an address.
//!
//! A server, a cluster or a plugin says what it likes, and what it says often
//! quotes what it failed on. Before that is drawn, logged, spoken or given to an
//! agent, it goes through [`excerpt`].
//!
//! What has the look of a credential is found: by its own shape (a private key,
//! a JWT, the tokens of those who mark theirs), by the name before it
//! (`password=`), and by looking like nothing else (thirty-two characters of
//! base64). A password that stands in a sentence like any word of it is not:
//! "the answer was hunter22". Where a text may have one, say what it means in
//! words of our own and leave the text out.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

pub mod url;

/// What stands where a credential was. Always as long, so it doesn't say how
/// long that was.
pub const MASK: &str = "••••••";

/// What may be shown of `text`: nothing of a credential, no address's userinfo,
/// no space around it, and at most `most` characters, the last an `…` where more
/// came.
pub fn excerpt(text: &str, most: usize) -> String {
    let text = text.trim();
    // A bound on the work. What is cut in two there can't be known for what it
    // was, so the text ends where a word does.
    const LONGEST: usize = 64 * 1024;
    let (start, was_cut) = match text.len() > LONGEST {
        true => {
            let start = &text[..text.floor_char_boundary(LONGEST)];
            (&start[..start.rfind(char::is_whitespace).unwrap_or(0)], true)
        }
        false => (text, false),
    };
    let shown = scrub(&url::without_credentials(start)).trim().to_owned();
    if shown.len() <= most && !was_cut {
        return shown;
    }
    match shown.char_indices().nth(most.saturating_sub(1)) {
        Some((at, _)) if was_cut || shown[at..].chars().nth(1).is_some() => {
            format!("{}…", &shown[..at])
        }
        _ if was_cut => shown + "…",
        _ => shown,
    }
}

/// `text` with every credential in it masked that can be told for one.
pub fn scrub(text: &str) -> Cow<'_, str> {
    let mut out = Cow::Borrowed(text);
    for (shape, instead) in SHAPES.iter() {
        let masked = match shape.replace_all(&out, instead) {
            Cow::Owned(masked) => masked,
            Cow::Borrowed(_) => continue,
        };
        out = Cow::Owned(masked);
    }
    match without_blobs(&out) {
        Some(masked) => Cow::Owned(masked),
        None => out,
    }
}

/// What a credential looks like, and what stands there instead: `${1}` is what
/// says what it was, and stays.
static SHAPES: LazyLock<Vec<(Regex, String)>> = LazyLock::new(|| {
    // The names of fields that hold one, as a kubeconfig, a plugin, a program's
    // environment and an address's query spell them. A name may have others
    // before it (`DB_PASSWORD`), but not grown together with it: `bypass`. In
    // JSON that is quoted in a text there are backslashes before the quotes.
    // Only spaces between the name and the value: in YAML what is on the next
    // line is another field.
    let field = r#"(?i)((?:^|[^a-z0-9_.-])(?:[a-z0-9_.-]*[_.-])?(?:(?:client|id|refresh|access|session|auth|bearer|security)?[_-]?token|client[_-]?key(?:[_-]data)?|(?:idp-)?certificate-authority-data|client-certificate-data|(?:client|app|api)?[_-]?secret(?:[_-]?(?:access[_-]?)?key)?|api[_-]?key|access[_-]?key|private[_-]?key|password|passwd|passphrase|pass|pwd|signature)\\*["']?[ \t]*[:=][ \t]*\\*"#;
    let armour = "[A-Z0-9 ]*(?:PRIVATE KEY|CERTIFICATE)(?: BLOCK)?-----";
    let shapes = [
        // To its end, or to the text's, where it was cut.
        (
            format!(r"(?s)(-----BEGIN {armour}).*?(-----END {armour}|\z)"),
            format!("${{1}} {MASK} ${{2}}"),
        ),
        (r"(?i)(\bbearer[ \t]+)[a-z0-9._~+/-]+=*".into(), format!("${{1}}{MASK}")),
        (
            r#"(?i)(\bauthorization\\*["']?[ \t]*[:=][ \t]*\\*["']?basic[ \t]+)[a-z0-9+/]+=*"#
                .into(),
            format!("${{1}}{MASK}"),
        ),
        // What a sign-in's page sends back.
        (r#"(?i)([?&](?:code|sig)=)[^\s"'&#]+"#.into(), format!("${{1}}{MASK}")),
        (r"\beyJ[A-Za-z0-9_-]{6,}(?:\.[A-Za-z0-9_-]*)*".into(), MASK.into()),
        (r"\b(?:AKIA|ASIA|AGPA|AIDA|AROA|ANPA)[A-Z0-9]{16}\b".into(), MASK.into()),
        (
            r"(^|[^A-Za-z0-9])(gh[pousr]_|github_pat_|xox[abeprs]-|glpat-|[rs]k_(?:live|test)_|ya29\.)[A-Za-z0-9._-]{8,}"
                .into(),
            format!("${{1}}${{2}}{MASK}"),
        ),
        // A quoted value to its last quote, spaces and all, or to the end of
        // the line where that is missing.
        (format!(r#"{field})"(?:[^"\\\n]|\\.)*"?"#), format!("${{1}}\"{MASK}\"")),
        (format!(r"{field})'(?:[^'\\\n]|''|\\.)*'?"), format!("${{1}}'{MASK}'")),
        (format!(r#"{field}["']?)[^\s"',;&]+"#), format!("${{1}}{MASK}")),
    ];
    let made = |(shape, instead): (String, _)| (Regex::new(&shape).expect("a pattern"), instead);
    shapes.into_iter().map(made).collect()
});

/// `text` with every run of base64 masked that is no word of any kind, if there
/// is one.
fn without_blobs(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let (mut taken, mut at) = (0, 0);
    while at < bytes.len() {
        let start = at;
        at += bytes[at..].iter().take_while(|byte| in_blob(**byte)).count();
        let end = at + bytes[at..].iter().take_while(|byte| **byte == b'=').count();
        // `NAME=value`: a name, however long it is.
        let is_name = end > at && bytes.get(end).is_some_and(|byte| in_blob(*byte));
        if !is_name && is_blob(&bytes[start..at]) {
            out.push_str(&text[taken..start]);
            out.push_str(MASK);
            taken = end;
        }
        at = end.max(start + 1);
    }
    (taken > 0).then(|| out + &text[taken..])
}

fn in_blob(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'_' | b'-')
}

/// Whether `run` is long enough to be a key, and mixed as only made-up bytes
/// are. A commit, a digest and a uid have no capitals, and a path begins with a
/// slash or is made of words: `Deployment/acme-web-7d9f8c`.
fn is_blob(run: &[u8]) -> bool {
    run.len() >= 32
        && run[0] != b'/'
        && !run.windows(2).any(|two| two == b"//")
        && run.iter().any(u8::is_ascii_uppercase)
        && run.iter().any(u8::is_ascii_lowercase)
        && run.iter().any(u8::is_ascii_digit)
        && !run.split(|byte| !byte.is_ascii_alphanumeric()).all(is_word)
}

/// Whether a person may have written it: `web2`, `Shop1`, `HTTP2`,
/// `StatefulSet`, or what a cluster puts after a name, `7d9f8c`. One random key
/// in thirty thousand is made of such words where it has thirty-two characters,
/// one in a million where it has forty-three.
fn is_word(piece: &[u8]) -> bool {
    let small = |byte: &u8| !byte.is_ascii_uppercase();
    if !piece.iter().any(u8::is_ascii_lowercase) {
        return true;
    }
    let mut rest = piece;
    loop {
        rest = &rest[rest.iter().take_while(|byte| small(byte)).count()..];
        match rest {
            [] => return true,
            [_, second, third, ..] if second.is_ascii_lowercase() && third.is_ascii_lowercase() => {
                rest = &rest[1..];
            }
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests;
