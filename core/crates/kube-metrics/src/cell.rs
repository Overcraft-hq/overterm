//! A row's number, or a dash that says why there is none.

use std::fmt;
use std::time::Duration;

use overterm_kube_rows::row::Id;
use overterm_kube_rows::time;
use overterm_kube_rows::wire::Now;

use crate::asked::{LIST_PODS, Measured, Shown};
use crate::polls::{Polls, Reading, Sample};
use crate::usage::{self, Usage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    Cpu,
    Memory,
}

/// What a list shows of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Number {
        measure: Measure,
        /// By which the list is sorted: cores or bytes.
        of: f64,
        /// Of a node, how much that is of what its pods may take, in percent.
        percent: Option<i64>,
    },
    /// Why.
    None(String),
    /// It is asked for.
    Waiting,
}

/// An older answer isn't shown as what is used now.
const OLD: Duration = Duration::from_secs(75);

/// `250m`, `3920m (98%)`, `—`.
impl fmt::Display for Cell {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::None(_) => f.write_str("—"),
            Self::Waiting => f.write_str("…"),
            Self::Number { measure, of, percent } => {
                f.write_str(&measure.said(*of))?;
                percent.map_or(Ok(()), |percent| write!(f, " ({percent}%)"))
            }
        }
    }
}

impl Measure {
    pub fn of(self, usage: Usage) -> f64 {
        match self {
            Self::Cpu => usage.cpu,
            Self::Memory => usage.memory,
        }
    }

    pub fn said(self, number: f64) -> String {
        match self {
            Self::Cpu => usage::cpu(number),
            Self::Memory => usage::memory(number),
        }
    }
}

impl Reading {
    /// Why it isn't to be shown, where it isn't.
    fn why_not(&self, now: Now) -> Option<String> {
        if self.refusal.is_some() {
            return self.refusal.clone();
        }
        let problem = self.problem.as_ref();
        let Some(at) = self.at.filter(|_| self.sample.is_some()) else {
            return problem.map(|why| format!("Usage couldn't be read: {why}"));
        };
        let age = now.since.saturating_sub(at);
        (age > OLD).then(|| {
            let ago = time::said(age.as_secs() as i64);
            let why = problem.map(|why| format!(": {why}")).unwrap_or_default();
            format!("Usage not read for {ago}{why}")
        })
    }
}

impl Polls {
    /// What the list `shown` has in the row of `id`.
    pub fn cell(&self, shown: &Shown, id: Id, measure: Measure, now: Now) -> Cell {
        if let Some(why) = self.stopped() {
            return Cell::None(why.into());
        }
        if let Some(why) = self.is_measured().why() {
            return Cell::None(why.into());
        }
        let readings = self.readings(shown);
        // Of several namespaces each has its own.
        let at = match shown {
            Shown::Pods { namespaces, .. } if readings.len() > 1 => {
                let is_it = |name: &String| Some(&**name) == id.namespace;
                namespaces.iter().position(is_it)
            }
            _ => Some(0),
        };
        let reading = at.and_then(|at| readings.get(at));
        let Some(reading) = reading.filter(|_| self.is_measured() == Measured::Yes) else {
            return Cell::Waiting;
        };
        if let Some(why) = reading.why_not(now) {
            return Cell::None(why);
        }
        let number = |usage: Usage, total: Option<Usage>| {
            let of = measure.of(usage);
            let percent = usage::percent(of, total.map(|total| measure.of(total)));
            Cell::Number { measure, of, percent }
        };
        match &reading.sample {
            Some(Sample::Pods(pods)) => match pods.get(&id.to_owned()) {
                Some(pod) => number(pod.usage(), None),
                None => Cell::None(
                    "metrics-server has no sample of this pod yet: it looks at those that run."
                        .into(),
                ),
            },
            Some(Sample::Nodes(nodes)) => {
                let Some(node) = nodes.get(id.name) else {
                    return Cell::None("metrics-server has no sample of this node.".into());
                };
                let room = match readings.get(1).and_then(|rooms| rooms.sample.as_ref()) {
                    Some(Sample::Rooms(rooms)) => rooms.get(id.name),
                    _ => None,
                };
                number(node.usage, room.and_then(|room| room.allocatable))
            }
            _ => Cell::Waiting,
        }
    }

    /// What a list says of all its numbers: why there are none, that they are old, or that
    /// some may not be read.
    pub fn note(&self, shown: &Shown, now: Now) -> Option<String> {
        if let Some(why) = self.stopped().or(self.is_measured().why()) {
            return Some(why.into());
        }
        let readings = self.readings(shown);
        // Several namespaces that refuse are one sentence.
        if let Shown::Pods { namespaces, .. } = shown
            && readings.len() > 1
        {
            let refused = namespaces.iter().zip(&readings);
            let refused = refused.filter(|(_, reading)| reading.refusal.is_some());
            let refused: Vec<_> = refused.map(|(name, _)| &**name).collect();
            if !refused.is_empty() {
                let names = refused.join(", ");
                return Some(format!(
                    "metrics-server answered 403: you can't {LIST_PODS} in {names}."
                ));
            }
            return readings.iter().find_map(|reading| reading.why_not(now));
        }
        readings.first()?.why_not(now)
    }
}
