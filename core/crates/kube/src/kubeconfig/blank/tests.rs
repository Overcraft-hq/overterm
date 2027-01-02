//! What is overwritten, held to the parser that reads the text afterwards.

use proptest::prelude::*;
use saphyr_parser::{Event, Parser, ScalarStyle};

use super::{SECRET, credentials};

fn blanked(text: &str) -> String {
    let mut bytes = text.as_bytes().to_vec();
    credentials(&mut bytes);
    String::from_utf8(bytes).expect("a letter of more than one byte is overwritten whole")
}

/// What the parser says of the first document, each with whether it is part of a
/// credential; `None` when it is no YAML.
fn said(text: &str) -> Option<Vec<(Said, bool)>> {
    let mut said = Vec::new();
    // Of each mapping (`Some`) and list that is open: whether a key comes next,
    // and whether the value of the key before is a credential.
    let mut open: Vec<Option<(bool, bool)>> = Vec::new();
    // How deep the credential begins that all of this is part of.
    let mut secret: Option<usize> = None;
    let mut parser = Parser::new_from_str(text);
    loop {
        let (event, _) = parser.next_event()?.ok()?;
        let what = match &event {
            Event::Scalar(text, style, ..) => Said::Text(text.to_string(), *style),
            Event::Alias(_) => Said::Alias,
            Event::MappingStart(..) => Said::Mapping,
            Event::SequenceStart(..) => Said::List,
            Event::MappingEnd | Event::SequenceEnd => {
                open.pop();
                secret = secret.filter(|depth| *depth < open.len());
                said.push((Said::End, secret.is_some()));
                if open.is_empty() {
                    return Some(said);
                }
                continue;
            }
            Event::DocumentEnd | Event::StreamEnd => return Some(said),
            _ => continue,
        };
        let mut is_secret = secret.is_some();
        let depth = open.len();
        if let Some(Some((is_key, follows))) = open.last_mut() {
            if *is_key {
                *follows = matches!(&what, Said::Text(key, _) if SECRET.contains(&&**key));
            } else if *follows {
                is_secret = true;
            }
            *is_key = !*is_key;
        }
        if matches!(what, Said::Mapping | Said::List) {
            if is_secret && secret.is_none() {
                secret = Some(depth);
            }
            open.push((what == Said::Mapping).then_some((true, false)));
        }
        let is_over = depth == 0 && !matches!(what, Said::Mapping | Said::List);
        said.push((what, is_secret));
        if is_over {
            return Some(said);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Said {
    Text(String, ScalarStyle),
    Alias,
    Mapping,
    List,
    End,
}

/// The same document is there afterwards, and nothing of a credential.
fn check(text: &str) -> Result<(), TestCaseError> {
    let after = blanked(text);
    prop_assert_eq!(after.len(), text.len());
    // What is no YAML is refused whole, before or after.
    let (Some(before), Some(now)) = (said(text), said(&after)) else { return Ok(()) };
    prop_assert_eq!(before.len(), now.len(), "another document:\n{}\n->\n{}", text, after);
    for ((before, is_secret), (now, _)) in before.iter().zip(&now) {
        match (before, now) {
            (Said::Text(before, style), Said::Text(now, now_style)) => {
                prop_assert_eq!(style, now_style);
                let is_gone = |letter: char| matches!(letter, 'x' | '#') || letter.is_whitespace();
                let is_gone = now.chars().all(is_gone) || super::super::is_null(now.as_bytes());
                prop_assert!(!is_secret || is_gone, "{} is left:\n{}\n->\n{}", now, text, after);
                prop_assert_eq!(before.is_empty(), now.is_empty(), "{}\n->\n{}", text, after);
            }
            _ => prop_assert_eq!(before, now, "{}\n->\n{}", text, after),
        }
    }
    Ok(())
}

/// Pieces that make YAML, and nearly make it.
fn piece() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        6 => prop::sample::select(vec!["\ntoken: ", "\n  token: ", "\n  value:", "\n    password: ", "token: ", "? token\n: "]),
        4 => prop::sample::select(vec!["token", "name", "value", "config", "a", "\"token\"", "'password'"]),
        4 => prop::sample::select(vec![": ", ":", ":\n", ":\n  ", ":\n    "]),
        4 => prop::sample::select(vec!["\n", "\n  ", "\n    ", "\n      ", "\r\n", "\n\n", " "]),
        2 => prop::sample::select(vec!["- ", "\n- ", "\n  - ", "? ", "-", "--profile", "--b=c", "--d"]),
        3 => prop::sample::select(vec!["{", "}", "[", "]", ", ", ","]),
        2 => prop::sample::select(vec!["|", ">", "|-\n", "|\n  ", ">2\n    ", "|+\n"]),
        2 => prop::sample::select(vec!["'", "\"", "''", "\\", "\"s3 #k\"", "'s3: k'"]),
        2 => prop::sample::select(vec!["&a ", "*a", "!t ", "!!str ", "#", " # ", "%", "@", "~"]),
        3 => prop::sample::select(vec!["s3cr3t", "k\n    y", "é", "s:k", "s#k", "1"]),
        1 => prop::sample::select(vec!["---", "...", "\n---\n", "\n...\n", "\t"]),
    ]
}

/// A document with some of its text replaced by such pieces, wherever they fall.
fn soup() -> impl Strategy<Value = String> {
    let changes = prop::collection::vec((any::<prop::sample::Index>(), 0..4usize, piece()), 0..12);
    (prop::option::of(node()), changes).prop_map(|(node, changes)| {
        let mut text = String::new();
        if let Some(node) = node {
            text += "user: ";
            node.write(&mut text, 0, false);
        }
        for (at, length, piece) in changes {
            let mut letters: Vec<_> = text.chars().collect();
            let at = at.index(letters.len() + 1);
            let end = (at + length).min(letters.len());
            letters.splice(at..end, piece.chars());
            text = letters.into_iter().collect();
        }
        text
    })
}

#[derive(Clone, Debug)]
enum Node {
    Text(String, u8),
    List(Vec<Node>, bool),
    Mapping(Vec<(String, u8, Node)>, bool),
}

fn node() -> impl Strategy<Value = Node> {
    let text =
        (prop::sample::select(vec!["s3cr3t", "s3 cr3t", "a:b", "a#b", "ü-1", "", "x\ny"]), 0..6u8)
            .prop_map(|(text, style)| Node::Text(text.into(), style));
    text.prop_recursive(4, 40, 4, |inner| {
        let key = prop::sample::select(vec![
            "token",
            "value",
            "config",
            "name",
            "env",
            "user",
            "client-key-data",
        ]);
        prop_oneof![
            (prop::collection::vec(inner.clone(), 0..4), any::<bool>())
                .prop_map(|(items, flow)| Node::List(items, flow)),
            (prop::collection::vec((key, 0..5u8, inner), 0..4), any::<bool>()).prop_map(
                |(fields, flow)| {
                    let fields =
                        fields.into_iter().map(|(key, style, node)| (key.into(), style, node));
                    Node::Mapping(fields.collect(), flow)
                }
            ),
        ]
    })
}

impl Node {
    /// Writes it as a value: behind its key or dash, whose column is `indent`.
    fn write(&self, out: &mut String, indent: usize, flow: bool) {
        let inner = " ".repeat(indent + 2);
        match self {
            Self::Text(text, style) => match style {
                0 => *out += &format!("'{}'", text.replace('\n', &format!("\n\n{inner}"))),
                1 => *out += &format!("\"{}\"", text.replace('\n', "\\n")),
                2 if !flow && !text.is_empty() => {
                    *out += &format!(
                        "|- # s3cr3t\n{inner}{}",
                        text.replace('\n', &format!("\n{inner}"))
                    );
                }
                3 if !flow && !text.is_empty() => {
                    *out += &format!(">\n{inner}{}\n", text.replace('\n', &format!("\n\n{inner}")));
                }
                4 => *out += &format!("&k '{}' # s3cr3t\n{inner}", text.replace('\n', " ")),
                _ if text.is_empty() => *out += "''",
                _ => *out += &text.replace('\n', &format!("\n{inner}")),
            },
            Self::List(items, is_flow) if flow || *is_flow || items.is_empty() => {
                *out += "[";
                for (at, item) in items.iter().enumerate() {
                    *out += if at > 0 { ", " } else { "" };
                    item.write(out, indent, true);
                }
                *out += "]";
            }
            Self::Mapping(fields, is_flow) if flow || *is_flow || fields.is_empty() => {
                *out += "{";
                for (at, (key, style, node)) in fields.iter().enumerate() {
                    *out += if at > 0 { ",\n   " } else { "" };
                    if *out.as_bytes().last().unwrap() == b' ' {
                        *out += &inner;
                    }
                    *out += &quoted(key, *style);
                    *out += ": ";
                    node.write(out, indent, true);
                }
                *out += "}";
            }
            Self::List(items, _) => {
                for item in items {
                    *out += &format!("\n{inner}- ");
                    item.write(out, indent + 2, false);
                }
            }
            Self::Mapping(fields, _) => {
                for (key, style, node) in fields {
                    *out += &format!("\n{inner}{}: ", quoted(key, *style));
                    node.write(out, indent + 2, false);
                }
            }
        }
    }
}

fn quoted(key: &str, style: u8) -> String {
    match style {
        0 => format!("\"{key}\""),
        1 => format!("'{key}'"),
        2 => format!("!!str {key}"),
        _ => key.to_owned(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 2000,
        failure_persistence: None,
        ..Default::default()
    })]

    #[test]
    fn nothing_of_a_credential_is_left_in_whatever_parses(text in soup()) {
        check(&text)?;
    }

    #[test]
    fn a_document_in_any_style_stays_the_same_but_for_its_credentials(node in node()) {
        let mut text = "user: ".to_owned();
        node.write(&mut text, 0, false);
        check(&text)?;
        prop_assert!(said(&text).is_some(), "the test writes YAML:\n{}", text);
        let after = blanked(&text);
        prop_assert!(said(&after).is_some(), "no YAML any more:\n{}\n->\n{}", text, after);
        for ((before, is_secret), (now, _)) in said(&text).unwrap().iter().zip(&said(&after).unwrap()) {
            prop_assert!(*is_secret || before == now, "{:?} changed:\n{}\n->\n{}", before, text, after);
        }
    }

    #[test]
    fn any_bytes_are_taken(mut bytes in prop::collection::vec(any::<u8>(), 0..200)) {
        let length = bytes.len();
        credentials(&mut bytes);
        prop_assert_eq!(bytes.len(), length);
    }
}

#[test]
fn a_credential_is_found_however_it_is_written() {
    let all = [
        "token: hunter22",
        "token: hunter22 # hunter22",
        "token: 'hunter22'",
        "'token': \"hunter22\"",
        "\"token\" : hunter22",
        "\"\\x74oken\": hunter22",
        "&a token: &b hunter22",
        "!!str token: !!str hunter22",
        "Token: hunter22",
        "token:\n  hunter22",
        "token:\n\n  hunter22\n  hunter22",
        "token: \"\n  hunter22\n\n hunter22\"",
        "token: |\n  hunter22\n\n  hunter22",
        "token: >-\n\n    hunter22\n\n  hunter22",
        "token: [hunter22, {hunter22: hunter22}]",
        "token:\n- hunter22\n- a: hunter22",
        "token:\n# hunter22\n  hunter22",
        "token: # hunter22\n  a: hunter22",
        "? token\n: hunter22",
        "? hunter22\n: hunter22",
        "{a: b, token: hunter22}",
        "{token: \"hunter22\", a: b}",
        "{\"token\":\"hunter22\",\"a\":\"b\"}",
        "{token: [hunter22,\nhunter22]}",
        "- token: hunter22",
        "- - token:\n      hunter22",
        "config:\n  a: hunter22\n  b:\n    c: hunter22",
        "env:\n- name: a\n  value: hunter22",
        "proxy-url: http://a:hunter22@b",
        "args: [--client-secret=hunter22]",
        "args:\n- \"--client-secret=hunter22\"",
        "args:\n- --client-secret\n- hunter22",
        "args: ['--client-secret', 'hunter22']",
        "token: hunter22\r\na: b",
        "token:\r  hunter22\ra: b",
        "token: |",
        "token:",
        "{token:[hunter22]}",
        "{token:{a: hunter22}}",
        "{\"token\"\n: hunter22}",
        "a: b\n  'c\ntoken: hunter22",
        "a: 'b''\n  c'\ntoken: hunter22",
        "a: [b, {c: d}]\ntoken: hunter22",
        "a: {b: |, token: hunter22}",
        // The tag's column isn't that of the key after its text.
        "a: !!str >\n  b\ntoken: hunter22",
        "a:\n  password:     !!str |\n    hunter22\n  \"token\": hunter22",
        "a\n---\ntoken: hunter22",
        "|\n  a\n---\ntoken: hunter22",
    ];
    for text in all {
        for text in [text.to_owned(), format!("{text}\n"), format!("---\n{text}\n...\n")] {
            let after = blanked(&text);
            assert!(!after.contains("hunter22"), "{text}\n->\n{after}");
        }
    }
    assert_eq!(blanked("\u{FEFF}token: hunter22"), "\u{FEFF}token: xxxxxxxx");
}

#[test]
fn all_else_is_left_as_it_is() {
    let all = [
        "tokenFile: /run/token",
        "name: token",
        "- token\n- a",
        "a: token\nb: c",
        "a: b:token\nc: d",
        "a: \"token: b\"",
        "a: |\n  token: b\nc: d",
        "a: [token, b]",
        "installHint: |\n  # not a comment\n  brew install a\nc: d",
        "args: [--profile, acme, oidc-login, --profile=acme]",
        "client-certificate-data: Q0VSVA==",
        "a: b#c",
        "- a: b\n  c: d\n- e: f",
        "a: \"b\\\" token: c\"",
        "a: 'b'' token: c'",
        "args: [--verbose]\ncommand: aws",
        "args:\n- --verbose\ncommand: aws",
        "a: b\n  token\n  c",
        "{\"a\"\n: b}",
    ];
    for text in all {
        assert_eq!(blanked(text), text);
    }
    // What comes after a credential is no part of it.
    let after = blanked("- token: a\n  b: c\n- token:\n  - a\n  b: c\n- {token: a, b: c}\n");
    assert_eq!(after, "- token: x\n  b: c\n- token:\n  - x\n  b: c\n- {token: x, b: c}\n");
    assert_eq!(blanked("[--a=b, c, --d, e, f]"), "[--a=x, c, --d, x, f]");
    assert_eq!(blanked("token: 'a''b'"), "token: 'xxxx'");
    // Nor a comment that a text of four spaces ends before.
    let after = blanked("token: |4\n    a\n  # b\nc: d\n");
    assert_eq!(after, "token: |4\n    x\n  # x\nc: d\n");
}
