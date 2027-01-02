//! Where a text quotes a manifest.
//!
//! What failed to build or to be applied is quoted in the error, and that may be
//! a Secret, whose values under names of their own no masking knows. So a text
//! ends where a manifest begins, before it is cut or put on one line: on one line
//! it isn't found any more.
//!
//! Of a message one field at the start of a line is enough ([`without`]): it loses
//! some words at worst. A cell may be anything, `data: 3 keys` too, and is a
//! person's to read, so there it takes more (`of_cell`).

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

/// Said in its place.
const OMITTED: &str = "… manifest omitted";

/// At the start of a line, of a line that is quoted (`\n`), in JSON, whose quotes
/// may be quoted too, or as Go prints it (`data:map[pin:…]`). `block`, `object`
/// and `map`: there is more under it.
static MANIFEST: LazyLock<Regex> = LazyLock::new(|| {
    let field = "apiVersion|kind|data|stringData|binaryData|metadata";
    // Whatever ends one: a cell comes as the server wrote it.
    let end = r"[\r\n\u{85}\u{2028}\u{2029}]|\\r\\n|\\r|\\n";
    // Two more begin one, as they do for Swift.
    let line = format!(r"(?:^|{end}|[\x0b\x0c])[ \t]*");
    let full = r"\{\s*[^}\s]";
    let map = r"map\[[^\]]";
    let pattern = [
        format!(r"{line}(?:-[ \t]+)?(?<line>{field}):(?<block>[ \t]*(?:{end}|{full}))?"),
        format!("{line}---"),
        format!(r#"(?:\{{\s*)?\\*"(?:{field})\\*"\s*:(?<object>\s*(?:{full}|{map}))?"#),
        format!(r"(?-u:\b)(?:{field}):(?<map>{map})"),
        // Some bytes of it, from anywhere in it.
        r"(?<bytes>error found in #\d+ byte of)".into(),
    ];
    Regex::new(&pattern.join("|")).expect("a pattern")
});

/// What none of them is without, which is found much sooner.
static MAY_BE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("apiVersion|kind|[dD]ata|---|error found in #").expect("a pattern")
});

/// `text`, a message, up to where a manifest begins.
pub fn without(text: &str) -> Cow<'_, str> {
    match MANIFEST.find(text) {
        Some(found) => Cow::Owned(before(text, found.start())),
        None => Cow::Borrowed(text),
    }
}

/// The same of a cell, where it surely is one: a field with more under it
/// (`data:` and another line, `"metadata":{…`), or two that each begin a line. A
/// reference to an object, `{"apiVersion":"apps/v1","kind":"Deployment",…}`, is
/// none. `None` for a cell that stays as it is.
pub(crate) fn of_cell(text: &str) -> Option<String> {
    // None of them is without one of these, and few of ten thousand rows have one.
    const NEEDED: [char; 10] =
        ['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}', '"', '\\', '#', '[', '{'];
    if !text.contains(NEEDED) || !MAY_BE.is_match(text) {
        return None;
    }
    let mut begins = None;
    let mut line = None;
    for found in MANIFEST.captures_iter(text) {
        let at = *begins.get_or_insert(found.get_match().start());
        let field = found.name("line").map(|field| field.as_str());
        let is_second = field.is_some() && line.is_some_and(|line| Some(line) != field);
        let is_sure = ["block", "object", "map", "bytes"].iter().any(|of| found.name(of).is_some());
        if is_sure || is_second {
            return Some(before(text, at));
        }
        line = line.or(field);
    }
    None
}

fn before(text: &str, at: usize) -> String {
    match text[..at].trim() {
        "" => OMITTED.into(),
        before => format!("{before} {OMITTED}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As errors quote them, and what stays of each.
    const QUOTED: &[(&str, &str)] = &[
        ("\napiVersion: v1\nkind: Secret\nstringData:\n  pin: hunter22", ""),
        ("\n  apiVersion: v1\n  kind: Secret\n  data:\n    pin: hunter22", ""),
        ("\r\napiVersion: v1\r\nstringData:\r\n  pin: hunter22", ""),
        ("\u{2028}data:\u{2028}  pin: hunter22", ""),
        ("\u{85}kind: Secret\u{85}stringData: |\u{85}  pin: hunter22", ""),
        ("\n---\nkind: Secret\nstringData:\n  pin: hunter22", ""),
        ("\n- apiVersion: v1\n  stringData: {pin: hunter22}", ""),
        ("\nstringData: {pin: hunter22}", ""),
        ("\nmetadata:\n  annotations: {pin: hunter22}", ""),
        ("\nkind: Secret\nstringData: # its pin\n  pin: hunter22", ""),
        ("\nstringData: \t\n  pin: hunter22", ""),
        (r"\napiVersion: v1\nstringData:\n  pin: hunter22", ""),
        (r" \r\n  data:\r\n    pin: hunter22", ""),
        (r" \r  binaryData:\r    pin: hunter22", ""),
        ("\n{\"stringData\":{\"pin\":\"hunter22\"}}\nto:", ""),
        (r#" {"apiVersion":"v1","data":{"pin":"hunter22"}}"#, ""),
        (r#" {"spec":1, "stringData" : { "pin":"hunter22"}}"#, r#" {"spec":1,"#),
        (r#" "{\"data\":{\"pin\":\"hunter22\"}}""#, " \""),
        // As Go prints it.
        (r#" &{map["apiVersion":"v1" "data":map["pin":"hunter22"]]}"#, " &{map["),
        (" map[apiVersion:v1 data:map[pin:hunter22] kind:Secret]", " map[apiVersion:v1"),
        // Some bytes of it.
        (r#" error found in #10 byte of ...|{"pin":"hunter22"},"kind|..., bigger"#, ""),
        (" error found in #9 byte of ...|=hunter22|...", ""),
    ];

    #[test]
    fn a_text_ends_where_a_manifest_begins() {
        for (manifest, stays) in QUOTED {
            for before in ["", "it failed"] {
                let text = format!("{before}{manifest}");
                let left = format!("{before}{stays} {OMITTED}").trim_start().to_owned();
                assert_eq!(without(&text), left, "{text}");
                assert_eq!(of_cell(&text), Some(left), "{text}");
            }
        }
        // Two fields, whatever is between them.
        assert_eq!(of_cell("kind: Shop\n---\ndata: 3 keys").as_deref(), Some(OMITTED));
    }

    #[test]
    fn a_text_ends_where_swift_ends_it() {
        let text = |input: &serde_json::Value| input.as_str().expect("a text").to_owned();
        let load = |name| overterm_answers::load("kubernetes", name);
        load("manifest-message").check(|input| without(&text(input)).into());
        load("manifest-cell").check(|input| of_cell(&text(input)).into());
    }

    #[test]
    fn what_names_a_field_is_no_manifest() {
        for text in ["no matches for kind \"Shop\"", "bad metadata: x", "the data: none", "a -- b"]
        {
            assert_eq!(without(text), text);
        }
        for text in [
            "data: 3 keys",
            "kind:x",
            "kind: Secret",
            "data:",
            "data: {}",
            "metadata: ok, kind: ok",
            "kind: Role\nkind: ClusterRole",
            "ready\ndata: 3 keys",
            "---",
            "--- \nnone",
            "4 (2m ago)",
            "registry.acme.example:5000/acme/data:1.2",
            "kinds: 3, data: 7",
            r#"{"apiVersion":"apps/v1","kind":"Deployment","name":"web"}"#,
            r#"{"data":[{"secretKey":"pin"}],"metadata":{}}"#,
            r#"{"data":"3 keys"}"#,
            "map[data:map[] kind:Shop]",
            "Secret.data of type map[string][]uint8",
            "https://acme.example/kind:\n/data",
        ] {
            assert_eq!(of_cell(text), None, "{text}");
        }
        // Of a message one is enough.
        for text in ["kind: Secret", "metadata: x", "---", "data:"] {
            assert_eq!(without(text), OMITTED);
        }
        assert_eq!(
            without("first\nsecond\n--- \nkind: ConfigMap"),
            format!("first\nsecond {OMITTED}")
        );
    }
}
