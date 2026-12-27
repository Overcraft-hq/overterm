//! The filter's words the server answers: `label:`, `field:` and `node:`.
//!
//! A row is only cells, so what it is labelled with is asked of the server,
//! which then sends only those rows: of a namespace's thousands, the few.
//!
//! ```text
//! label:app=web,tier=fe        app=web,tier=fe
//! -label:app=web               app!=web
//! -label:app                   !app
//! field:status.phase!=Running  status.phase!=Running
//! node:worker-1                spec.nodeName=worker-1
//! ```
//!
//! A word the server would refuse is refused here and asks nothing. So is `not
//! (a and b)`, which no selector can say: `-label:a=1,b=2`.

use std::fmt;

use crate::filter::{Filter, Key, Term};

/// What a list is asked for with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Selectors {
    pub label: Option<String>,
    pub field: Option<String>,
}

/// `label app=web, field status.phase=Running`; nothing for none.
impl fmt::Display for Selectors {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let label = self.label.iter().map(|label| ("label", label));
        for (at, (what, said)) in
            label.chain(self.field.iter().map(|field| ("field", field))).enumerate()
        {
            write!(f, "{}{what} {said}", if at == 0 { "" } else { ", " })?;
        }
        Ok(())
    }
}

impl Selectors {
    /// What `filter` asks of the server, and its words that ask for nothing
    /// the server has, as they were typed.
    pub fn read(filter: &Filter) -> (Self, Vec<String>) {
        let (mut labels, mut fields, mut refused) = (Vec::new(), Vec::new(), Vec::new());
        for term in filter.terms() {
            let (name, asked, read) = match term.key {
                Key::Label => ("label", &mut labels, requirements(term, label)),
                Key::Field => ("field", &mut fields, requirements(term, field)),
                Key::Node => ("node", &mut fields, node(term)),
                _ => continue,
            };
            match read {
                Some(mut requirements) => asked.append(&mut requirements),
                None => refused.push(format!(
                    "{}{name}:{}",
                    if term.negated { "-" } else { "" },
                    term.raw
                )),
            }
        }
        let joined = |asked: Vec<String>| Some(asked.join(",")).filter(|asked| !asked.is_empty());
        (Self { label: joined(labels), field: joined(fields) }, refused)
    }
}

fn requirements(term: &Term, read: fn(&str, bool) -> Option<String>) -> Option<Vec<String>> {
    let parts = term.raw.split(',');
    if term.negated && term.raw.contains(',') {
        return None;
    }
    parts.map(|part| read(part, term.negated)).collect()
}

/// `a=b`, `a==b` and `a!=b`, as key, whether they are to be equal, and value.
fn compared(part: &str) -> Option<(&str, bool, &str)> {
    let split = |sign| part.split_once(sign);
    let unequal = split("!=").map(|(key, value)| (key, false, value));
    unequal.or_else(|| split("==").or_else(|| split("=")).map(|(key, value)| (key, true, value)))
}

fn label(part: &str, negated: bool) -> Option<String> {
    if let Some((key, equal, value)) = compared(part) {
        let sign = if equal != negated { "=" } else { "!=" };
        return (is_label(key) && (value.is_empty() || is_name(value)))
            .then(|| format!("{key}{sign}{value}"));
    }
    // That it has the label, whatever its value; or that it hasn't.
    let (key, without) = part.strip_prefix('!').map_or((part, false), |key| (key, true));
    is_label(key).then(|| format!("{}{key}", if without == negated { "" } else { "!" }))
}

fn field(part: &str, negated: bool) -> Option<String> {
    let (key, equal, value) = compared(part)?;
    let is_part = |name: &str| {
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    };
    let sign = if equal != negated { "=" } else { "!=" };
    (key.split('.').all(is_part) && is_field_value(value)).then(|| format!("{key}{sign}{value}"))
}

fn node(term: &Term) -> Option<Vec<String>> {
    let name = &term.raw;
    let sign = if term.negated { "!=" } else { "=" };
    (is_field_value(name) && !name.contains('|'))
        .then(|| vec![format!("spec.nodeName{sign}{name}")])
}

/// Nothing that means something in a selector, and no longer than a name.
fn is_field_value(value: &str) -> bool {
    value.len() <= 253 && !value.contains(|c: char| ",=!\\".contains(c) || c.is_whitespace())
}

/// A label's key: a name, with a domain and `/` before it or not.
fn is_label(key: &str) -> bool {
    let Some((domain, name)) = key.split_once('/') else { return is_name(key) };
    let is_end = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
    let bytes = domain.as_bytes();
    let is_domain =
        bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.".contains(b));
    is_name(name)
        && bytes.len() <= 253
        && is_domain
        && is_end(bytes.first())
        && is_end(bytes.last())
}

/// At most 63 letters, digits, `-`, `_` and `.`, a letter or digit at each end.
fn is_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    let is_end = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
    bytes.len() <= 63
        && bytes.iter().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(b))
        && is_end(bytes.first())
        && is_end(bytes.last())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> (Option<String>, Option<String>, Vec<String>) {
        let (Selectors { label, field }, refused) = Selectors::read(&Filter::new(text));
        (label, field, refused)
    }

    #[test]
    fn labels_are_asked_of_the_server_as_typed() {
        for (text, asked) in [
            ("label:app=web", "app=web"),
            ("l:app==web", "app=web"),
            ("label:app!=web", "app!=web"),
            ("-label:app=web", "app!=web"),
            ("-label:app!=web", "app=web"),
            ("label:app", "app"),
            ("-label:app", "!app"),
            ("label:!app", "!app"),
            ("-label:!app", "app"),
            ("label:App=Web", "App=Web"),
            ("label:app=web,tier=fe label:release", "app=web,tier=fe,release"),
            ("label:app.kubernetes.io/name=api", "app.kubernetes.io/name=api"),
            ("label:app=", "app="),
        ] {
            assert_eq!(read(text), (Some(asked.into()), None, vec![]), "{text}");
        }
        assert_eq!(read("web label:"), (None, None, vec![]));
        let long = format!("label:a={}", "v".repeat(64));
        for text in [
            "label:=x",
            "label:a=b=c",
            "label:a,",
            "-label:a=1,b=2",
            "label:-a",
            "label:Upper.Case/x=1",
            "label:/x",
            "label:a=ç",
            &long,
        ] {
            assert_eq!(read(text), (None, None, vec![text.into()]), "{text}");
        }
    }

    #[test]
    fn fields_are_asked_of_the_server_as_typed() {
        for (text, asked) in [
            ("field:status.phase=Running", "status.phase=Running"),
            ("f:spec.nodeName==node-1", "spec.nodeName=node-1"),
            ("field:status.phase!=Running", "status.phase!=Running"),
            ("-field:status.phase=Running", "status.phase!=Running"),
            ("-field:status.phase!=Running", "status.phase=Running"),
            (
                "field:status.phase=Running,spec.nodeName=n1 field:metadata.name=web-1",
                "status.phase=Running,spec.nodeName=n1,metadata.name=web-1",
            ),
            ("field:status.podIP=10.0.0.10", "status.podIP=10.0.0.10"),
            ("field:spec.nodeName=", "spec.nodeName="),
            ("node:worker-1", "spec.nodeName=worker-1"),
            ("-node:worker-1", "spec.nodeName!=worker-1"),
            (
                "node:worker-1 field:status.phase=Running",
                "spec.nodeName=worker-1,status.phase=Running",
            ),
        ] {
            assert_eq!(read(text), (None, Some(asked.into()), vec![]), "{text}");
        }
        for text in [
            "field:spec",
            "field:=x",
            "field:a=b=c",
            "field:a..b=c",
            "field:a=b,",
            "-field:a=1,b=2",
            "field:a=b!c",
            r"field:a=b\,c",
        ]
        .into_iter()
        .chain(["node:a=b", "node:a|b", "node:a,b"])
        {
            assert_eq!(read(text), (None, None, vec![text.into()]), "{text}");
        }
    }

    #[test]
    fn both_are_read_from_one_filter() {
        let (selectors, refused) = Selectors::read(&Filter::new(
            "web label:app=web field:status.phase=Running label:=x s:running",
        ));
        assert_eq!(selectors.to_string(), "label app=web, field status.phase=Running");
        assert_eq!(refused, ["label:=x"]);
        assert_eq!(Selectors::default().to_string(), "");
    }
}
