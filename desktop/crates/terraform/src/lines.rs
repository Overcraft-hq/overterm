//! A plan as lines of one height, so that only those in view are drawn: a line for each row,
//! under it why, and once it is opened each attribute before and after. What is secret in the
//! plan is masked already, by where it was read.

use std::collections::BTreeSet;

use overterm_terraform::cause::{self, Chains};
use overterm_terraform::difference::{Attributes, Line as Text};
use overterm_terraform::plan::Plan;
use overterm_terraform::rows::{Id, Row, Section, Shown, rows};
use overterm_terraform::said::{cut, escaped};
use overterm_terraform::value::Value;

/// Of a value on its line, and of a long text's line.
const LONG: usize = 120;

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
    /// Under its row: why, or what it is made of.
    Under {
        text: String,
        tone: Tone,
    },
}

/// The rows that match `shown`, with those opened that are in `open`.
pub(crate) fn lines(plan: &Plan, shown: &Shown, chains: &Chains, open: &BTreeSet<Id>) -> Vec<Line> {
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
