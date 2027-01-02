//! A plan as lines of one height, so that only those in view are drawn: a line for each row,
//! under it why, and once it is opened each attribute before and after. What is secret in the
//! plan is masked already, by where it was read.

use std::collections::BTreeSet;

use overterm_terraform::cause::{self, Chains};
use overterm_terraform::difference::{Attributes, Line as Text};
use overterm_terraform::plan::{Plan, ResourceChange};
use overterm_terraform::rows::{Id, Row, Section, Shown, rows};
use overterm_terraform::said::{cut, escaped};
use overterm_terraform::used_by;
use overterm_terraform::value::Value;

use crate::page::ago;
use crate::plan::Used;

/// Of a value on its line, and of a long text's line.
pub(crate) const LONG: usize = 120;
/// So many of those that use one thing are named.
const USERS: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Danger,
    Careful,
    Good,
    Plain,
    Quiet,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Title(&'static str),
    Row {
        id: Id,
        sign: char,
        address: String,
        count: usize,
        what: String,
        tone: Tone,
        is_open: bool,
    },
    /// One that can't be opened.
    Said {
        sign: char,
        text: String,
        tone: Tone,
    },
    /// Under its row: why, or what it is made of.
    Under {
        text: String,
        tone: Tone,
    },
}

/// The rows that match `shown`, with those opened that are in `open`.
pub(crate) fn lines(
    plan: &Plan,
    shown: &Shown,
    chains: &Chains,
    used: &Used,
    open: &BTreeSet<Id>,
) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut section = None;
    for row in rows(plan, shown, chains) {
        if section.replace(row.section) != Some(row.section) {
            lines.push(Line::Title(title(row.section)));
        }
        let (id, count) = (row.id(), row.count());
        let is_open = open.contains(&id);
        lines.push(Line::Row {
            id,
            sign: row.sign(plan),
            address: row.address(plan),
            count,
            what: row.what(plan),
            tone: tone(row.section),
            is_open,
        });
        let why = row.change().map(|it| chains.get(it)).filter(|it| !it.is_empty());
        lines.extend(why.map(|links| Line::Under { text: cause::said(links), tone: Tone::Quiet }));
        if is_open {
            if let Some(change) = row.changes(plan).next().filter(|_| row.section == Section::Risky)
            {
                users(plan, change, used, &mut lines);
            }
            opened(plan, &row, &mut lines);
        }
    }
    lines
}

fn title(section: Section) -> &'static str {
    match section {
        Section::Drift => "Changed outside Terraform",
        Section::Risky => "Destroyed, replaced or forgotten",
        Section::Actions => "Invoked",
        Section::Changes => "Created and updated",
        Section::Moved => "Moved",
        Section::Imported => "Imported",
        Section::Reads => "Read during apply",
    }
}

fn tone(section: Section) -> Tone {
    match section {
        Section::Risky => Tone::Danger,
        Section::Drift | Section::Actions => Tone::Careful,
        Section::Changes => Tone::Good,
        Section::Moved | Section::Imported | Section::Reads => Tone::Plain,
    }
}

/// Who uses what goes: in the code, in the state where that was read lately, and in the
/// checkout's other roots.
fn users(plan: &Plan, change: &ResourceChange, used: &Used, lines: &mut Vec<Line>) {
    let mut under = |text: String, tone| lines.push(Line::Under { text, tone });
    let mut named = |all: Vec<String>, says: &str| {
        for one in all.iter().take(USERS) {
            under(format!("{says} {one}"), Tone::Careful);
        }
        if let more @ 1.. = all.len().saturating_sub(USERS) {
            under(format!("{says} {more} more"), Tone::Careful);
        }
        all.is_empty()
    };
    let is_unused = named(used_by::in_code(plan, change), "used by");
    let roots = used.roots.iter().map(|root| escaped(root).into_owned()).collect();
    named(roots, "this root’s state is read by");
    let state = used.state.as_ref().and_then(|(read, at)| Some((read.state.as_ref()?, at)));
    let in_state = state.map(|(state, at)| {
        let says = format!("in the state, read {}", at.elapsed().map(ago).unwrap_or_default());
        let depends = used_by::in_state(state, change);
        (named(depends, &format!("{says}, on it depends")), says)
    });
    if is_unused {
        under("nothing in its module’s code uses it".to_owned(), Tone::Quiet);
    }
    match in_state {
        Some((true, says)) => under(format!("{says}, nothing depends on it"), Tone::Quiet),
        Some((false, _)) => {}
        None => {
            let text = "what depends on it in the state isn’t known: State reads that";
            under(text.to_owned(), Tone::Quiet);
        }
    }
}

fn opened(plan: &Plan, row: &Row, lines: &mut Vec<Line>) {
    let mut under = |text: String, tone| lines.push(Line::Under { text, tone });
    // Of equal ones each has its name, and the first what is changed in all.
    if row.count() > 1 {
        for change in row.changes(plan) {
            under(escaped(&change.address).into_owned(), Tone::Plain);
        }
    }
    let Some(change) = row.changes(plan).next().filter(|_| row.section != Section::Reads) else {
        return;
    };
    let attributes = Attributes::of(change);
    for one in &attributes.changed {
        let said = |value: Option<&Value>| value.map_or("—".to_owned(), |it| it.said(LONG));
        let forces = if one.forces { "   forces it" } else { "" };
        let tone = if one.forces { Tone::Careful } else { Tone::Plain };
        match &one.lines {
            Some(parts) => {
                under(format!("{}:{forces}", one.path), tone);
                for part in parts {
                    let (sign, text, tone) = match part {
                        Text::Same(it) => (' ', &**it, Tone::Quiet),
                        Text::Gone(it) => ('-', &**it, Tone::Danger),
                        Text::New(it) => ('+', &**it, Tone::Good),
                        Text::Gap => (' ', "…", Tone::Quiet),
                    };
                    under(format!("  {sign} {}", cut(&escaped(text), LONG)), tone);
                }
            }
            None => {
                let (before, after) = (said(one.before), said(one.after));
                under(format!("{}: {before} → {after}{forces}", one.path), tone);
            }
        }
    }
    if attributes.are_more {
        under("and more that isn’t shown".to_owned(), Tone::Quiet);
    }
    if attributes.unchanged > 0 {
        under(format!("{} unchanged", attributes.unchanged), Tone::Quiet);
    }
}
