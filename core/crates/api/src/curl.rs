//! A cURL command — as a browser's "Copy as cURL" writes it, or a README —
//! made into a request (Swift's `CurlParser`).

use crate::bru::{BruFile, Pair};
use crate::import::{percent_decode, pretty_if_json, trim_spaces};
use crate::request::{AuthMode, BodyMode, METHODS};
use crate::url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    NotCurl,
    NoUrl,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Problem::NotCurl => "That isn't a curl command.",
            Problem::NoUrl => "The curl command has no URL.",
        })
    }
}

impl std::error::Error for Problem {}

const TAKES_VALUE: &[&str] = &[
    "-X",
    "--request",
    "-H",
    "--header",
    "-d",
    "--data",
    "--data-raw",
    "--data-binary",
    "--data-ascii",
    "--data-urlencode",
    "-F",
    "--form",
    "-u",
    "--user",
    "-A",
    "--user-agent",
    "-e",
    "--referer",
    "-b",
    "--cookie",
    "--url",
    "-o",
    "--output",
    "-m",
    "--max-time",
    "--connect-timeout",
    "-x",
    "--proxy",
    "-w",
    "--write-out",
];

fn takes_value(word: &str) -> bool {
    TAKES_VALUE.contains(&word)
}

fn header(value: &str) -> Option<Pair> {
    let colon = value.find(':')?;
    Some(Pair::new(trim_spaces(&value[..colon]), trim_spaces(&value[colon + 1..])))
}

/// The host and the decoded path of an address, as `URL(string:)` gives them.
fn host_and_path(address: &str) -> (Option<String>, String) {
    url::host_and_path(address).unwrap_or((None, String::new()))
}

pub fn parse(command: &str) -> Result<BruFile, Problem> {
    let words = tokenize(command);
    if !words.first().is_some_and(|it| it == "curl" || it.ends_with("/curl")) {
        return Err(Problem::NotCurl);
    }
    let mut method: Option<String> = None;
    let mut address: Option<String> = None;
    let mut headers: Vec<Pair> = Vec::new();
    let mut data: Vec<String> = Vec::new();
    let mut form: Vec<Pair> = Vec::new();
    let mut user: Option<String> = None;
    let mut as_query = false;
    let mut index = 1;
    while index < words.len() {
        let mut word = words[index].clone();
        let mut value: Option<String> = None;
        if word.starts_with("--")
            && let Some(equals) = word.find('=')
        {
            value = Some(word[equals + 1..].to_owned());
            word.truncate(equals);
        } else if word.chars().count() > 2 && word.starts_with('-') && !word.starts_with("--") {
            let prefix: String = word.chars().take(2).collect();
            if takes_value(&prefix) {
                // -XPOST, -HAccept:…
                value = Some(word[prefix.len()..].to_owned());
                word = prefix;
            }
        }
        if takes_value(&word) && value.is_none() {
            index += 1;
            value = Some(words.get(index).cloned().unwrap_or_default());
        }
        let given = value.clone().unwrap_or_default();
        match word.as_str() {
            "-X" | "--request" => method = value.map(|it| it.to_lowercase()),
            "-H" | "--header" => headers.extend(value.as_deref().and_then(header)),
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-ascii" => data.push(given),
            "--data-urlencode" => {
                // Its value is given unencoded: `name=a+b&c` is one field
                // whose value is "a+b&c". Encoded here, so it reads back so.
                match given.find('=') {
                    Some(equals) => data.push(format!(
                        "{}={}",
                        &given[..equals],
                        url::form_encode(&given[equals + 1..])
                    )),
                    None => data.push(url::form_encode(&given)),
                }
            }
            "-F" | "--form" => {
                if let Some(equals) = given.find('=') {
                    let key = &given[..equals];
                    let mut field = given[equals + 1..].to_owned();
                    if let Some(path) = field.strip_prefix('@') {
                        field = format!("@file({path})");
                    }
                    form.push(Pair::new(key, field));
                }
            }
            "-u" | "--user" => user = value,
            "-A" | "--user-agent" => headers.push(Pair::new("User-Agent", given)),
            "-e" | "--referer" => headers.push(Pair::new("Referer", given)),
            "-b" | "--cookie" => headers.push(Pair::new("Cookie", given)),
            "--url" => address = value,
            "-G" | "--get" => as_query = true,
            "-I" | "--head" => method = Some("head".into()),
            _ => {
                if !word.starts_with('-') && address.is_none() {
                    address = Some(word);
                }
            }
        }
        index += 1;
    }
    let mut address = match address {
        Some(it) if !it.is_empty() => it,
        _ => return Err(Problem::NoUrl),
    };
    let joined = data.join("&");
    if as_query && !joined.is_empty() {
        address.push(if address.contains('?') { '&' } else { '?' });
        address.push_str(&joined);
    }
    let verb = method.unwrap_or_else(|| {
        if (!data.is_empty() && !as_query) || !form.is_empty() { "post" } else { "get" }.into()
    });
    let (host, path) = host_and_path(&address);
    let last = path.split('/').rfind(|it| !it.is_empty()).map(str::to_owned);
    let title =
        format!("{} {}", verb.to_uppercase(), last.or(host).unwrap_or_else(|| "request".into()));
    let method = if METHODS.contains(&verb.as_str()) { verb.as_str() } else { "get" };
    let mut file = BruFile::new_request(&title, method, &address, 1);
    file.set_pairs("params:query", url::query_pairs(&address), false);
    file.set_pairs("params:path", Vec::new(), false);
    file.set_auth_mode(AuthMode::None);
    if let Some(user) = user {
        let parts = split_once_omitting_empty(&user, ':');
        let name = parts.first().copied().unwrap_or("");
        let password = parts.get(1).copied().unwrap_or("");
        file.set_auth_mode(AuthMode::Basic);
        file.set_auth(
            AuthMode::Basic,
            vec![Pair::new("username", name), Pair::new("password", password)],
        );
    }
    let kind = headers
        .iter()
        .find(|it| it.key.to_lowercase() == "content-type")
        .map(|it| it.value.to_lowercase())
        .unwrap_or_default();
    if !form.is_empty() {
        file.set_body_mode(BodyMode::MultipartForm);
        file.set_pairs("body:multipart-form", form, false);
    } else if !joined.is_empty() && !as_query {
        let trimmed = joined.trim();
        if kind.contains("json") || trimmed.starts_with('{') || trimmed.starts_with('[') {
            file.set_body_mode(BodyMode::Json);
            file.set_body(BodyMode::Json, Some(&pretty_if_json(trimmed)));
            headers.retain(|it| {
                !(it.key.to_lowercase() == "content-type"
                    && it.value.to_lowercase() == "application/json")
            });
        } else if (kind.is_empty() || kind.contains("x-www-form-urlencoded"))
            && trimmed.contains('=')
        {
            file.set_body_mode(BodyMode::FormUrlEncoded);
            file.set_pairs("body:form-urlencoded", form_pairs(trimmed), false);
            headers.retain(|it| it.key.to_lowercase() != "content-type");
        } else if kind.contains("xml") {
            file.set_body_mode(BodyMode::Xml);
            file.set_body(BodyMode::Xml, Some(trimmed));
        } else {
            file.set_body_mode(BodyMode::Text);
            file.set_body(BodyMode::Text, Some(trimmed));
        }
    }
    file.set_pairs("headers", headers, false);
    Ok(file)
}

/// Swift's `split(separator:maxSplits: 1)`: empty pieces left out, so a
/// leading separator is skipped before the one split.
fn split_once_omitting_empty(text: &str, separator: char) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0;
    for (at, c) in text.char_indices() {
        if c != separator {
            continue;
        }
        if at > start {
            pieces.push(&text[start..at]);
            start = at + c.len_utf8();
            break;
        }
        start = at + c.len_utf8();
    }
    if start < text.len() {
        pieces.push(&text[start..]);
    }
    pieces
}

/// `a=1&b=x%20y` → pairs, decoded.
pub fn form_pairs(text: &str) -> Vec<Pair> {
    let decode =
        |part: &str| percent_decode(&part.replace('+', " ")).unwrap_or_else(|| part.to_owned());
    text.split('&')
        .filter(|it| !it.is_empty())
        .map(|part| match part.split_once('=') {
            Some((key, value)) => Pair::new(decode(key), decode(value)),
            None => Pair::new(decode(part), ""),
        })
        .collect()
}

/// Words as a POSIX shell splits them: quotes, backslashes, `$'…'`, line
/// continuations. A CRLF is one character, as Swift counts it, so one
/// between words joins them.
pub fn tokenize(command: &str) -> Vec<String> {
    let text = command.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut chars: Vec<&str> = Vec::new();
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        let size = if rest.starts_with("\r\n") { 2 } else { c.len_utf8() };
        chars.push(&rest[..size]);
        rest = &rest[size..];
    }
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut index = 0;
    while index < chars.len() {
        match chars[index] {
            " " | "\t" | "\n" | "\r" => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                }
                in_word = false;
            }
            "'" => {
                in_word = true;
                index += 1;
                while index < chars.len() && chars[index] != "'" {
                    word.push_str(chars[index]);
                    index += 1;
                }
            }
            "\"" => {
                in_word = true;
                index += 1;
                while index < chars.len() && chars[index] != "\"" {
                    if chars[index] == "\\"
                        && index + 1 < chars.len()
                        && matches!(chars[index + 1], "\"" | "\\" | "$" | "`" | "\n")
                    {
                        index += 1;
                    }
                    word.push_str(chars[index]);
                    index += 1;
                }
            }
            "$" if index + 1 < chars.len() && chars[index + 1] == "'" => {
                in_word = true;
                index += 2;
                while index < chars.len() && chars[index] != "'" {
                    if chars[index] == "\\" && index + 1 < chars.len() {
                        index += 1;
                        word.push_str(match chars[index] {
                            "n" => "\n",
                            "t" => "\t",
                            "r" => "\r",
                            other => other,
                        });
                    } else {
                        word.push_str(chars[index]);
                    }
                    index += 1;
                }
            }
            "\\" => {
                in_word = true;
                if index + 1 < chars.len() {
                    index += 1;
                    word.push_str(chars[index]);
                }
            }
            other => {
                in_word = true;
                word.push_str(other);
            }
        }
        index += 1;
    }
    if in_word {
        words.push(word);
    }
    words
}
