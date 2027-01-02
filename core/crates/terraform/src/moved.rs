//! A rename that a plan shows as a delete and a create (TF-N6), and the blocks that say
//! so: `moved` for a delete taken with a create of its type, `removed` with `destroy =
//! false` for a delete whose block is gone. They are only offered: a person presses
//! Write, and the block goes into the checkout's file as an edit of theirs. Nothing here
//! writes, and no agent asks for it.
//!
//! Read from the plan as it is shown: a value marked sensitive, or not known until it is
//! applied, is never compared. A pair whose type and every value known on both sides
//! agree is a rename; any other is "probably" one.

use std::collections::{BTreeMap, BTreeSet};

use overterm_command_line::quote::is_control;
use unicode_segmentation::UnicodeSegmentation;

use crate::address;
use crate::cause::Place;
use crate::plan::{Action, Plan, ResourceChange};
use crate::value::Value;

/// A delete and a create taken for one resource renamed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    /// The address that goes.
    pub from: String,
    /// The address that comes.
    pub to: String,
    pub kind: String,
    pub confidence: Confidence,
    /// What both sides know and agree on, by name.
    pub agreeing: Vec<String>,
    /// What both sides know and differ in, by name.
    pub differing: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confidence {
    /// The same type and provider, and every value both know agrees.
    Matches,
    /// The only delete and the only create of their type, but a value differs, or
    /// there is none to compare.
    Probably,
}

impl Confidence {
    pub fn word(self) -> &'static str {
        match self {
            Self::Matches => "matches",
            Self::Probably => "probably",
        }
    }
}

impl Pairing {
    /// What the row of `side`, one of its two addresses, says of it: `renamed to
    /// aws_s3_bucket.logs — type and 2 values match`.
    pub fn said(&self, side: &str) -> String {
        let (direction, other) = match side == self.from {
            true => ("renamed to", &self.to),
            false => ("renamed from", &self.from),
        };
        match self.confidence {
            Confidence::Matches => {
                let count = self.agreeing.len();
                let plural = if count == 1 { "" } else { "s" };
                format!("{direction} {other} — type and {count} value{plural} match")
            }
            Confidence::Probably => {
                let why = match self.differing.is_empty() {
                    true => "no known value to compare".to_owned(),
                    false => format!(
                        "differs in {}",
                        self.differing[..self.differing.len().min(4)].join(", ")
                    ),
                };
                format!("probably {direction} {other} — the only pair of its type; {why}")
            }
        }
    }

    /// The module both addresses are in, the root's `None`; nothing where they are in
    /// two.
    pub fn shared_module(&self) -> Option<Option<&str>> {
        let module = address::module(&self.from);
        (module == address::module(&self.to)).then_some(module)
    }
}

/// Where a block goes: a file of the checkout, above a line or at its end; and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Insertion {
    /// From the checkout's top.
    pub file: String,
    /// From 1; `None` at the end.
    pub line: Option<usize>,
    pub text: String,
}

impl Insertion {
    /// `text` with the block put in: above its line, which keeps its own indentation, or
    /// at the end after a line break of its own. With the line it begins on.
    pub fn put_into(&self, text: &str) -> (String, usize) {
        let mut lines: Vec<&str> = text.split('\n').collect();
        if let Some(line) = self.line.filter(|line| (1..=lines.len()).contains(line)) {
            let block = self.text.strip_suffix('\n').unwrap_or(&self.text);
            lines.splice(line - 1..line - 1, block.split('\n'));
            return (lines.join("\n"), line);
        }
        let base = match text.is_empty() || text.ends_with('\n') {
            true => text.to_owned(),
            false => format!("{text}\n"),
        };
        let start = base.split('\n').count() + usize::from(self.text.starts_with('\n'));
        (base + &self.text, start)
    }
}

/// The plan's deletes taken with its creates: by type and provider, those whose known
/// values agree one to one; of what is left of a type, its lone delete and lone create,
/// "probably". One that two others could be taken with is left alone, never guessed.
pub fn pairs(plan: &Plan) -> Vec<Pairing> {
    /// Each delete is compared with each create of its type: a plan's hundred of one
    /// type is no rename anybody asked about.
    const MOST: usize = 2_500;
    let managed = |change: &&ResourceChange| !change.is_data && is_writable(&change.address);
    /// Of a type and provider, its deletes and its creates.
    type Group<'p> = (Vec<&'p ResourceChange>, Vec<&'p ResourceChange>);
    let mut groups: BTreeMap<(&str, &str), Group> = BTreeMap::new();
    for change in plan.changes.iter().filter(managed) {
        let group = groups.entry((&change.kind, &change.provider)).or_default();
        match change.action {
            Action::Delete => group.0.push(change),
            Action::Create if change.import.is_none() => group.1.push(change),
            _ => {}
        }
    }
    let mut pairs = Vec::new();
    for (deletes, creates) in groups.into_values() {
        if deletes.is_empty() || creates.is_empty() || deletes.len() * creates.len() > MOST {
            continue;
        }
        let compared: Vec<Vec<Comparison>> = deletes
            .iter()
            .map(|delete| {
                creates.iter().map(|create| compare(&delete.before, &create.after)).collect()
            })
            .collect();
        let (mut paired_deletes, mut paired_creates) = (BTreeSet::new(), BTreeSet::new());
        for (d, row) in compared.iter().enumerate() {
            let mut matching = (0..row.len()).filter(|c| row[*c].matches());
            let (Some(c), None) = (matching.next(), matching.next()) else { continue };
            // One to one: no other delete matches that create.
            if compared.iter().filter(|other| other[c].matches()).count() != 1 {
                continue;
            }
            paired_deletes.insert(d);
            paired_creates.insert(c);
            pairs.push(pairing(deletes[d], creates[c], &row[c], Confidence::Matches));
        }
        let left = |count: usize, paired: &BTreeSet<usize>| -> Vec<usize> {
            (0..count).filter(|at| !paired.contains(at)).collect()
        };
        let (left_deletes, left_creates) =
            (left(deletes.len(), &paired_deletes), left(creates.len(), &paired_creates));
        if let ([d], [c]) = (&*left_deletes, &*left_creates)
            && paired_deletes.is_empty()
        {
            pairs.push(pairing(deletes[*d], creates[*c], &compared[*d][*c], Confidence::Probably));
        }
    }
    pairs.sort_by(|a, b| a.from.cmp(&b.from));
    pairs
}

fn pairing(
    delete: &ResourceChange,
    create: &ResourceChange,
    compared: &Comparison,
    confidence: Confidence,
) -> Pairing {
    let sorted = |names: &[String]| {
        let mut names = names.to_vec();
        names.sort();
        names
    };
    Pairing {
        from: delete.address.clone(),
        to: create.address.clone(),
        kind: delete.kind.clone(),
        confidence,
        agreeing: sorted(&compared.agreeing),
        differing: sorted(&compared.differing),
    }
}

#[derive(Default)]
struct Comparison {
    agreeing: Vec<String>,
    differing: Vec<String>,
}

impl Comparison {
    fn matches(&self) -> bool {
        !self.agreeing.is_empty() && self.differing.is_empty()
    }
}

/// The create's known values of its own against the delete's. One that is null, sensitive
/// or unknown anywhere in it, on either side, isn't compared.
fn compare(before: &Option<Value>, after: &Option<Value>) -> Comparison {
    let (Some(Value::Object(_)), Some(Value::Object(new))) = (before, after) else {
        return Comparison::default();
    };
    let mut compared = Comparison::default();
    for (name, value) in new.iter().filter(|(_, value)| is_comparable(value)) {
        let Some(old) = before.as_ref().and_then(|before| before.field(name)) else { continue };
        if !is_comparable(old) {
            continue;
        }
        match old == value {
            true => compared.agreeing.push(name.clone()),
            false => compared.differing.push(name.clone()),
        }
    }
    compared
}

fn is_comparable(value: &Value) -> bool {
    match value {
        Value::Null | Value::Sensitive | Value::Unknown => false,
        Value::Bool(_) | Value::Number(_) | Value::Text(_) => true,
        Value::List(items) => items.iter().all(is_comparable),
        Value::Object(fields) => fields.iter().all(|(_, field)| is_comparable(field)),
    }
}

/// The deletes that a `removed` block can keep where they are: of the root module, whose
/// block is gone from the configuration, and taken with no create. By the address, each
/// with its own without keys: `removed` takes none.
pub fn removable(plan: &Plan, paired: &[Pairing]) -> BTreeMap<String, String> {
    let taken: BTreeSet<&str> = paired.iter().map(|pairing| &*pairing.from).collect();
    plan.changes
        .iter()
        .filter(|change| {
            !change.is_data
                && change.action == Action::Delete
                && change.module.is_none()
                && change.reason.as_deref() == Some("delete_because_no_resource_config")
                && !taken.contains(&*change.address)
        })
        .map(|change| (change.address.clone(), format!("{}.{}", change.kind, change.name)))
        .filter(|(_, bare)| is_writable(bare))
        .collect()
}

/// `moved { from = … to = … }`: the addresses as the module both are in has them, written
/// in its code; or whole, in the root module's.
pub fn moved_block(pairing: &Pairing, module: Option<&str>) -> Option<String> {
    let local = |address: &'_ str| match module {
        None => Some(address.to_owned()),
        Some(module) => address.strip_prefix(module)?.strip_prefix('.').map(str::to_owned),
    };
    let (from, to) = (local(&pairing.from)?, local(&pairing.to)?);
    (is_writable(&from) && is_writable(&to))
        .then(|| format!("moved {{\n  from = {from}\n  to   = {to}\n}}\n"))
}

/// `removed { from = … lifecycle { destroy = false } }`, which Terraform 1.7 reads first.
pub fn removed_block(address: &str) -> Option<String> {
    (is_writable(address) && !address.contains('[')).then(|| {
        format!("removed {{\n  from = {address}\n\n  lifecycle {{\n    destroy = false\n  }}\n}}\n")
    })
}

/// Where a pairing's `moved` block goes: above the new block, in the module both are in;
/// else in the root module, above the new block when it is the root's, or above the
/// module's call it is under. `blocks` are where the root's blocks begin, by their address
/// without keys ([`crate::cause::Sources::places`]); `None` where that one isn't among
/// them.
pub fn moved_insertion(pairing: &Pairing, blocks: &BTreeMap<String, Place>) -> Option<Insertion> {
    let block = |address: &str| blocks.get(&address::without_keys(address));
    let above = |place: &Place, text: String| Insertion {
        file: place.file.clone(),
        line: Some(place.line),
        text: text + "\n",
    };
    if let Some(module) = pairing.shared_module() {
        let place = block(&pairing.to)?;
        return Some(above(place, moved_block(pairing, module)?));
    }
    let text = moved_block(pairing, None)?;
    let anchor = match address::module(&pairing.to) {
        None => block(&pairing.to),
        // `module.a["k"].module.b.x.y`: the root's call is `module.a`.
        Some(_) => block(&pairing.to.splitn(3, '.').take(2).collect::<Vec<_>>().join(".")),
    };
    Some(above(anchor?, text))
}

/// Where a `removed` block goes: at the end of the root's `main.tf`, else of the first of
/// its files a block is in.
pub fn removed_insertion(
    address: &str,
    root: &str,
    blocks: &BTreeMap<String, Place>,
) -> Option<Insertion> {
    let text = removed_block(address)?;
    let prefix = if root.is_empty() { String::new() } else { format!("{root}/") };
    let files: BTreeSet<&str> = blocks
        .values()
        .map(|place| &*place.file)
        .filter(|file| file.strip_prefix(&prefix).is_some_and(|rest| !rest.contains('/')))
        .collect();
    let is_main = |file: &&&str| file.ends_with("/main.tf") || **file == "main.tf";
    let file = files.iter().find(is_main).or_else(|| files.first())?;
    Some(Insertion { file: (*file).to_owned(), line: None, text: format!("\n{text}") })
}

/// Whether an address can be written into HCL as it is: names, and keys that are numbers
/// or plain texts in quotes, with no escape, template or line break.
pub fn is_writable(address: &str) -> bool {
    if !(3..=512).contains(&address.graphemes(true).count()) {
        return false;
    }
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let (mut rest, mut steps) = (address, 0);
    while !rest.is_empty() {
        if !rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            return false;
        }
        rest = rest.trim_start_matches(is_name);
        steps += 1;
        if let Some(after) = rest.strip_prefix('[') {
            let Some(close) = after.find(']') else { return false };
            let key = &after[..close];
            let is_plain = match key.strip_prefix('"') {
                Some(quoted) => quoted.strip_suffix('"').is_some_and(|inner| {
                    !inner.chars().any(|c| c == '"' || c == '\\' || is_control(c))
                        && !inner.contains("${")
                        && !inner.contains("%{")
                }),
                None => !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_digit()),
            };
            if !is_plain {
                return false;
            }
            rest = &after[close + 1..];
        }
        if rest.is_empty() {
            break;
        }
        match rest.strip_prefix('.') {
            Some(after) if !after.is_empty() => rest = after,
            _ => return false,
        }
    }
    steps >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_goes_above_its_line_or_at_the_end() {
        let above = Insertion { file: "a.tf".into(), line: Some(2), text: "x\n".into() };
        assert_eq!(above.put_into("a\nb\n"), ("a\nx\nb\n".to_owned(), 2));
        let end = Insertion { line: None, text: "\nremoved {}\n".into(), ..above };
        assert_eq!(end.put_into("a"), ("a\n\nremoved {}\n".to_owned(), 3));
    }

    #[test]
    fn only_plain_addresses_are_written() {
        assert!(is_writable("module.net[\"eu-1\"].aws_subnet.a[0]"));
        for address in ["a.b[\"${x}\"]", "a..b", "a.b.", "ab", "a.b[\"x\u{202E}\"]"] {
            assert!(!is_writable(address), "{address}");
        }
    }
}
