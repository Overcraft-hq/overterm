//! Resources made outside Terraform, brought in with `import` blocks (TF-N5): a state
//! changes only through blocks, planned and applied.
//!
//! `terraform query -json` (Terraform 1.14 and later) runs a root's `list` blocks and
//! says each resource it finds on a line of its own ([`crate::stream`]); with
//! `-generate-config-out` the resource block Terraform makes for it rides on that line.
//! Of it are read the list's address, the type, the name the provider shows, the
//! identity's plain values and that block, masked ([`mask`]); every attribute of the
//! object found is passed over unread.
//!
//! Of those a person ticks this makes the text: an `import { to, identity }` and its
//! resource block for each, under names none of the root's blocks has, for the root's
//! `imports.tf`. It is put there only on that person's press, as an edit of theirs, and
//! never for an agent. Saved, a plan shows them as imports.

use std::collections::{BTreeMap, BTreeSet};

use unicode_segmentation::UnicodeSegmentation;

use crate::json::Json;
use crate::moved::Insertion;
use crate::names;
use crate::read::Reader;
use crate::state::State;
use crate::value::Value;

/// What a masked attribute's `null` says.
pub const MASKED_NOTE: &str = "# sensitive: left out by Overterm — set it before you plan";

/// Where the blocks go, in the root's folder.
pub const FILE_NAME: &str = "imports.tf";

/// The longest generated block that is read.
const LONGEST_CONFIG: usize = 256 << 10;
/// How much of an identity is read.
const MOST_IDENTITY: usize = 32;
/// The longest text of an identity that is written.
const LONGEST_VALUE: usize = 1_024;

/// One resource that a `list` block found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The list block's address: `list.aws_instance.all`.
    pub list: String,
    /// The type it would be imported as.
    pub kind: String,
    /// What the provider calls it.
    pub display_name: String,
    /// The identity, by its attributes' names. Only a text, a number and a bool are
    /// written; anything else, or a value that may be a secret, is why it isn't.
    pub identity: Vec<(String, Value)>,
    /// The name the generated block gave it.
    pub suggested_name: Option<String>,
    /// The generated block, masked.
    pub config: Option<String>,
    /// The attributes whose values the mask left out, in order.
    pub masked: Vec<String>,
    /// Why it can't be written.
    pub refusal: Option<&'static str>,
}

impl Found {
    /// Its type and identity: one resource, whichever list found it.
    pub fn id(&self) -> String {
        let values = self.identity.iter().map(|(name, value)| format!("{name}={}", said(value)));
        std::iter::once(self.kind.clone()).chain(values).collect::<Vec<_>>().join("\0")
    }

    /// `id = i-0abc, region = eu-west-1`: its row's second line.
    pub fn identity_line(&self) -> String {
        let values = self.identity.iter().map(|(name, value)| format!("{name} = {}", said(value)));
        values.collect::<Vec<_>>().join(", ")
    }

    /// The line `list_resource_found` holds, `list` and `kind` as the stream reads them.
    pub(crate) fn read(body: &Json, reader: &Reader, list: String, kind: String) -> Self {
        let mut refusal = None;
        let mut refuse = |why: &'static str| {
            refusal.get_or_insert(why);
        };
        if !is_identifier(&kind) {
            refuse("its type isn't a plain name");
        }
        let mut identity = Vec::new();
        let fields = match body.field("identity") {
            Some(Json::Object(fields)) => Some(fields),
            _ => None,
        };
        for (name, value) in fields.into_iter().flatten().take(MOST_IDENTITY) {
            let name = first(&reader.text(&name.0), 128);
            if !is_identifier(&name) {
                refuse("an identity attribute's name isn't a plain one");
                continue;
            }
            let value = match value {
                Json::Null => continue,
                Json::Bool(is_so) => Value::Bool(*is_so),
                // A value of a secret's name isn't kept, let alone written.
                Json::Number(_) | Json::Text(_) if names::is_secret(&name) => {
                    refuse("its identity holds what looks like a secret");
                    Value::Sensitive
                }
                Json::Number(number) => Value::Number((*number).to_owned()),
                Json::Text(text) => {
                    let shown = reader.text(text);
                    // Written as it is or not at all: what the scrub hides never goes in a file.
                    if shown != **text || text.graphemes(true).count() > LONGEST_VALUE {
                        refuse("its identity holds what looks like a secret");
                    }
                    if quoted(text).is_none() {
                        refuse("its identity holds characters an HCL string can't");
                    }
                    Value::Text(first(&shown, LONGEST_VALUE))
                }
                Json::List(_) | Json::Object(_) => {
                    refuse("its identity isn't plain values");
                    Value::Unknown
                }
            };
            identity.push((name, value));
        }
        if identity.is_empty() {
            refuse("no identity came with it");
        }
        let generated = body.field("config").and_then(Json::text);
        let generated = generated.filter(|text| !text.is_empty() && text.len() <= LONGEST_CONFIG);
        let made = generated.map(|text| mask(text, |line| reader.text(line)));
        let header = made.as_ref().and_then(|made| header(&made.text));
        let (config, masked, suggested_name) = match (made, header) {
            (Some(made), Some((of, name))) if of == kind => {
                (Some(made.text), made.masked, Some(name))
            }
            _ => (None, Vec::new(), None),
        };
        let display_name = body.field("display_name").and_then(Json::text).unwrap_or_default();
        Self {
            list,
            kind,
            display_name: first(&reader.text(display_name), 256),
            identity,
            suggested_name,
            config,
            masked,
            refusal,
        }
    }
}

/// An identity's value as its row says it.
fn said(value: &Value) -> &str {
    match value {
        Value::Text(text) | Value::Number(text) => text,
        Value::Bool(true) => "true",
        Value::Bool(false) => "false",
        _ => "?",
    }
}

/// The first `most` characters of `text`, as a person counts them.
fn first(text: &str, most: usize) -> String {
    text.graphemes(true).take(most).collect()
}

/// A generated block, masked, and the attributes it left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Masked {
    pub text: String,
    /// In order, each once.
    pub masked: Vec<String>,
}

/// `hcl` with every attribute whose name is a secret's (as an agent is kept from it), or
/// one of whose lines `scrub` changes, set to `null` with [`MASKED_NOTE`] — a value over
/// several lines (a heredoc, an object, a list) left out whole — and every other line
/// that `scrub` changes scrubbed.
pub fn mask(hcl: &str, scrub: impl Fn(&str) -> String) -> Masked {
    let (mut out, mut masked) = (Vec::new(), BTreeSet::new());
    let mut lines = hcl.split('\n');
    while let Some(line) = lines.next() {
        let Some((indent, name, value)) = attribute(line) else {
            out.push(scrub(line));
            continue;
        };
        // The value's lines: a heredoc's to its marker, brackets' to their close.
        let mut whole = vec![line];
        if let Some(marker) = heredoc_marker(value) {
            for next in lines.by_ref() {
                whole.push(next);
                if next.trim_matches(is_space) == marker {
                    break;
                }
            }
        } else {
            let mut depth = bracket_depth(value);
            while depth > 0
                && let Some(next) = lines.next()
            {
                whole.push(next);
                depth += bracket_depth(next);
            }
        }
        if names::is_secret_to_agents(name) || whole.iter().any(|line| scrub(line) != *line) {
            masked.insert(name.to_owned());
            out.push(format!("{indent}{name} = null {MASKED_NOTE}"));
        } else {
            out.extend(whole.into_iter().map(str::to_owned));
        }
    }
    Masked { text: out.join("\n"), masked: masked.into_iter().collect() }
}

/// What a line's start may be made of, as Swift's `whitespaces` has it: a tab, or a
/// space of any width.
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// `  name = value`: its indentation, name and value.
fn attribute(line: &str) -> Option<(&str, &str, &str)> {
    let rest = line.trim_start_matches([' ', '\t']);
    let indent = &line[..line.len() - rest.len()];
    let after =
        rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    let name = &rest[..rest.len() - after.len()];
    if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        return None;
    }
    let after = after.trim_start_matches([' ', '\t']);
    let value = after.strip_prefix('=').filter(|value| !value.starts_with('='))?;
    Some((indent, name, value.trim_matches(is_space)))
}

fn heredoc_marker(value: &str) -> Option<&str> {
    let rest = value.strip_prefix("<<")?.trim_start_matches(['-', '~']);
    let after = rest.trim_start_matches(|c: char| c.is_alphabetic() || c.is_numeric() || c == '_');
    let marker = &rest[..rest.len() - after.len()];
    (!marker.is_empty()).then_some(marker)
}

/// Brackets opened less those closed, outside texts and before a comment.
fn bracket_depth(text: &str) -> isize {
    let (mut depth, mut is_quoted, mut is_escaped) = (0, false, false);
    for c in text.chars() {
        if is_quoted {
            match c {
                _ if is_escaped => is_escaped = false,
                '\\' => is_escaped = true,
                '"' => is_quoted = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => is_quoted = true,
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => depth -= 1,
            '#' => return depth,
            _ => {}
        }
    }
    depth
}

/// A generated block's `resource "type" "name" {` line: its type and name.
pub fn header(config: &str) -> Option<(String, String)> {
    let first = config.split('\n').find(|line| !line.is_empty())?;
    let words: Vec<&str> = first.split(' ').filter(|word| !word.is_empty()).collect();
    let ["resource", kind, name, "{"] = *words else { return None };
    let label = |word: &str| {
        let inner = word.strip_prefix('"')?.strip_suffix('"')?;
        is_identifier(inner).then(|| inner.to_owned())
    };
    Some((label(kind)?, label(name)?))
}

/// The address each of `found` is written under, by [`Found::id`]: by the generated
/// block's name where it has one, else the provider's name for it, else the list's; with
/// a number after any that `taken` (the root's blocks, `type.name`) or another of them has.
pub fn addresses(found: &[Found], taken: &BTreeSet<String>) -> BTreeMap<String, String> {
    let mut used = taken.clone();
    let mut addresses = BTreeMap::new();
    for item in found.iter().filter(|item| item.refusal.is_none()) {
        let id = item.id();
        if addresses.contains_key(&id) {
            continue;
        }
        let list = item.list.rsplit('.').find(|part| !part.is_empty()).unwrap_or_default();
        let base = item
            .suggested_name
            .clone()
            .or_else(|| name_from(&item.display_name))
            .or_else(|| name_from(list))
            .unwrap_or_else(|| "imported".to_owned());
        let mut candidate = format!("{}.{base}", item.kind);
        let mut number = 2;
        while used.contains(&candidate) {
            candidate = format!("{}.{base}_{number}", item.kind);
            number += 1;
        }
        used.insert(candidate.clone());
        addresses.insert(id, candidate);
    }
    addresses
}

/// A name as a resource's: in small letters, any run of what is no letter or digit one
/// `_`, a letter first, at most 60.
pub fn name_from(text: &str) -> Option<String> {
    let mut name = String::new();
    for c in text.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            name.push(c);
        } else if !name.is_empty() && !name.ends_with('_') {
            name.push('_');
        }
    }
    let name = name.trim_end_matches('_');
    if name.is_empty() {
        return None;
    }
    let name = match name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        true => name.to_owned(),
        false => format!("r_{name}"),
    };
    Some(name.chars().take(60).collect())
}

/// `import { to = … identity = { … } }`.
pub fn import_block(found: &Found, address: &str) -> Option<String> {
    if found.refusal.is_some() || found.identity.is_empty() {
        return None;
    }
    let width = found.identity.iter().map(|(name, _)| name.chars().count()).max().unwrap_or(0);
    let mut lines = Vec::new();
    for (name, value) in &found.identity {
        lines.push(format!("    {name:width$} = {}", hcl(value)?));
    }
    Some(format!("import {{\n  to = {address}\n  identity = {{\n{}\n  }}\n}}\n", lines.join("\n")))
}

/// The generated block under `address`'s name; with none, a comment that it is still to
/// be written.
pub fn resource_block(found: &Found, address: &str) -> String {
    let name = address.split_once('.').map_or(address, |(_, name)| name);
    let mut lines: Vec<&str> =
        found.config.as_deref().map(|config| config.split('\n').collect()).unwrap_or_default();
    let Some(at) = lines.iter().position(|line| !line.trim_matches(is_space).is_empty()) else {
        return format!(
            "# resource \"{}\" \"{name}\" {{ … }}: no block came with it — write it, or plan \
             with -generate-config-out in a terminal.\n",
            found.kind
        );
    };
    let header = format!("resource \"{}\" \"{name}\" {{", found.kind);
    lines[at] = &header;
    let mut text = lines[at..].join("\n");
    while text.ends_with("\n\n") {
        text.pop();
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// The text written for `found`, those that can be in their order, each once; and the
/// address each went under, by [`Found::id`].
pub fn text(found: &[Found], taken: &BTreeSet<String>) -> (String, BTreeMap<String, String>) {
    let addresses = addresses(found, taken);
    let (mut parts, mut seen) = (Vec::new(), BTreeSet::new());
    for item in found {
        let id = item.id();
        let Some(address) = addresses.get(&id) else { continue };
        if !seen.insert(id) {
            continue;
        }
        let Some(block) = import_block(item, address) else { continue };
        let mut part = format!(
            "# {}: {}\n{block}\n{}",
            comment_line(&item.list),
            comment_line(&item.display_name),
            resource_block(item, address)
        );
        if !item.masked.is_empty() {
            part = format!("# Left out, set before planning: {}\n{part}", item.masked.join(", "));
        }
        parts.push(part);
    }
    (parts.join("\n"), addresses)
}

/// Where the blocks go: the root's `imports.tf`, at its end where it is, else a new one,
/// which the caller makes empty before it edits it.
pub fn insertion(root: &str, text: &str, file_exists: bool) -> Insertion {
    let file = if root.is_empty() { FILE_NAME.to_owned() } else { format!("{root}/{FILE_NAME}") };
    let head = "# From terraform query (Overterm): saved, a plan shows these as imports.\n";
    let before = if file_exists { "\n" } else { "" };
    Insertion { file, line: None, text: format!("{before}{head}\n{text}") }
}

/// Those of `found` that the root's state has already, by [`Found::id`]: a resource of
/// the same type whose `id` is the identity's. Only what the state says; with none,
/// nothing.
pub fn managed(found: &[Found], state: Option<&State>) -> BTreeMap<String, String> {
    let Some(state) = state else { return BTreeMap::new() };
    let mut by_id: BTreeMap<(&str, &str), &str> = BTreeMap::new();
    for resource in state.resources.iter().filter(|resource| !resource.is_data) {
        let id = resource.values.as_ref().and_then(|values| values.field("id"));
        if let Some(Value::Text(id)) =
            id.filter(|id| !matches!(id, Value::Text(id) if id.is_empty()))
        {
            by_id.entry((&resource.kind, id)).or_insert(&resource.address);
        }
    }
    let mut managed = BTreeMap::new();
    for item in found {
        let id = item.identity.iter().find(|(name, _)| name == "id").map(|(_, value)| value);
        let Some(Value::Text(id)) = id else { continue };
        if let Some(address) = by_id.get(&(&*item.kind, &**id)) {
            managed.insert(item.id(), (*address).to_owned());
        }
    }
    managed
}

/// A value in HCL: a text in quotes, a number, a bool; nothing for any other.
pub fn hcl(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) => quoted(text),
        Value::Number(number) => number
            .chars()
            .all(|c| c.is_numeric() || matches!(c, '.' | '-' | 'e' | 'E' | '+'))
            .then(|| number.clone()),
        Value::Bool(is_so) => Some(is_so.to_string()),
        _ => None,
    }
}

/// `text` as a text of HCL: `\` and `"` escaped, `${` and `%{` doubled. Nothing where it
/// holds a control or format character, or is too long.
pub fn quoted(text: &str) -> Option<String> {
    let is_unwritable = |c: char| {
        overterm_command_line::quote::is_control(c) && !matches!(c, '\u{2028}' | '\u{2029}')
    };
    if text.graphemes(true).count() > LONGEST_VALUE || text.chars().any(is_unwritable) {
        return None;
    }
    let escaped =
        text.replace('\\', "\\\\").replace('"', "\\\"").replace("${", "$${").replace("%{", "%%{");
    Some(format!("\"{escaped}\""))
}

/// A name as a block's label or an identity's attribute: ASCII letters, digits, `_` and
/// `-`, a letter or `_` first, at most 128.
pub fn is_identifier(text: &str) -> bool {
    (1..=128).contains(&text.chars().count())
        && text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A line for a comment: no line break, at most 120.
fn comment_line(text: &str) -> String {
    let is_break =
        |c: char| matches!(c, '\n' | '\r' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}');
    text.graphemes(true).take(120).map(|c| if c.chars().any(is_break) { " " } else { c }).collect()
}
