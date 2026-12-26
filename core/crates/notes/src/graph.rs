//! The vault as a graph: notes are dots, links the lines between them, laid
//! out so that linked notes stand together. The same vault gives the same
//! picture every time.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::f64::consts::PI;

use overterm_text::Cancel;

use crate::index::Index;
use crate::names::{self, Order};
use crate::vault;

/// Which notes are in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown<'a> {
    /// Only the notes around this one, so many links away.
    pub around: Option<(&'a str, usize)>,
    /// Notes with no link too.
    pub unlinked: bool,
    /// What links name and nobody has written yet too.
    pub unwritten: bool,
}

impl Default for Shown<'_> {
    fn default() -> Self {
        Self { around: None, unlinked: true, unwritten: false }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    /// Between two nodes, once whichever way they link.
    pub edges: Vec<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The note's path; of one not written yet, the name links give it.
    pub path: String,
    pub is_written: bool,
    /// How many others it is linked with, those not shown too.
    pub links: usize,
    pub x: f64,
    pub y: f64,
}

impl Node {
    pub fn name(&self) -> &str {
        if self.is_written { vault::title(&self.path) } else { &self.path }
    }

    /// The vault's folder it is in; empty at the top, and for a note not
    /// written yet.
    pub fn folder(&self) -> &str {
        let folder = self.path.split_once('/').filter(|_| self.is_written);
        folder.map_or("", |(folder, _)| folder)
    }

    /// What it is, for who can't see it.
    pub fn spoken(&self) -> String {
        let place = match self.folder() {
            _ if !self.is_written => ", not written yet".to_owned(),
            "" => String::new(),
            folder => format!(", in {folder}"),
        };
        let links = if self.links == 1 { "link" } else { "links" };
        format!("{}{place}, {} {links}", self.name(), self.links)
    }
}

/// A note, or a name that isn't one yet.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Place<'a> {
    Note(&'a str),
    /// As it is looked up, so that two spellings are one.
    Name(String),
}

impl Graph {
    /// The nodes on a spiral, to be laid out.
    pub fn new(index: &Index, shown: &Shown<'_>) -> Self {
        let mut linked: BTreeMap<Place<'_>, BTreeSet<Place<'_>>> = BTreeMap::new();
        let mut spelled: BTreeMap<String, &str> = BTreeMap::new();
        for path in index.notes() {
            for (link, target) in index.links(path) {
                let target = match target {
                    Some(target) if target == path || index.note(target).is_none() => continue,
                    Some(target) => Place::Note(target),
                    None if !shown.unwritten || link.target.is_empty() => continue,
                    None => {
                        let key = names::key(&link.target);
                        spelled.entry(key.clone()).or_insert(&link.target);
                        Place::Name(key)
                    }
                };
                linked.entry(target.clone()).or_default().insert(Place::Note(path));
                linked.entry(Place::Note(path)).or_default().insert(target);
            }
        }
        let places: Vec<Place<'_>> = if let Some((around, links)) = shown.around {
            let mut kept = BTreeSet::from([Place::Note(around)]);
            let mut last = kept.clone();
            for _ in 0..links.max(1) {
                let next = last.iter().filter_map(|place| linked.get(place)).flatten();
                last = next.filter(|place| !kept.contains(place)).cloned().collect();
                if last.is_empty() {
                    break;
                }
                kept.extend(last.iter().cloned());
            }
            kept.into_iter().collect()
        } else {
            let notes = index.notes().map(Place::Note);
            let notes = notes.filter(|place| shown.unlinked || linked.contains_key(place));
            notes.chain(spelled.keys().cloned().map(Place::Name)).collect()
        };
        let numbers: BTreeMap<&Place<'_>, usize> = places.iter().zip(0..).collect();
        let edges = places.iter().enumerate().flat_map(|(at, place)| {
            let others = linked.get(place).into_iter().flatten();
            others
                .filter_map(|other| numbers.get(other))
                .filter_map(move |other| (at < *other).then_some((at, *other)))
        });
        let edges = edges.collect();
        let nodes = places.iter().enumerate().map(|(at, place)| {
            // The golden angle: spread, and no two in one place.
            let angle = at as f64 * PI * (3.0 - 5.0_f64.sqrt());
            let radius = 12.0 * (at as f64 + 1.0).sqrt();
            let (path, is_written) = match place {
                Place::Note(path) => (*path, true),
                Place::Name(name) => (spelled[name], false),
            };
            Node {
                path: path.to_owned(),
                is_written,
                links: linked.get(place).map_or(0, BTreeSet::len),
                x: radius * angle.cos(),
                y: radius * angle.sin(),
            }
        });
        Self { nodes: nodes.collect(), edges }
    }

    /// Moves the nodes to their places: every two push apart, linked ones
    /// pull together. It takes its time, so not on the interface's thread;
    /// false when it was cancelled, and the places are none yet.
    ///
    /// Fruchterman and Reingold's, with fewer steps the more nodes there are,
    /// since each step looks at every two of them.
    pub fn lay_out(&mut self, cancel: &Cancel) -> bool {
        const IDEAL: f64 = 46.0;
        let count = self.nodes.len();
        if let [only] = &mut self.nodes[..] {
            (only.x, only.y) = (0.0, 0.0);
        }
        if count < 2 {
            return true;
        }
        let least = if count > 3_000 { 12 } else { 40 };
        let steps = (30_000_000 / (count * count)).clamp(least, 400);
        let mut heat = 60.0_f64;
        let mut x: Vec<f64> = self.nodes.iter().map(|node| node.x).collect();
        let mut y: Vec<f64> = self.nodes.iter().map(|node| node.y).collect();
        let (mut by_x, mut by_y) = (vec![0.0; count], vec![0.0; count]);
        for _ in 0..steps {
            by_x.fill(0.0);
            by_y.fill(0.0);
            for at in 0..count {
                if at % 256 == 0 && cancel.is_cancelled() {
                    return false;
                }
                let (push_x, push_y) = push(
                    x[at],
                    y[at],
                    [&x[at + 1..], &y[at + 1..]],
                    IDEAL * IDEAL,
                    [&mut by_x[at + 1..], &mut by_y[at + 1..]],
                );
                by_x[at] += push_x;
                by_y[at] += push_y;
            }
            for &(a, b) in &self.edges {
                let (far_x, far_y) = (x[a] - x[b], y[a] - y[b]);
                let force = far_x.hypot(far_y).max(0.01) / IDEAL;
                by_x[a] -= far_x * force;
                by_y[a] -= far_y * force;
                by_x[b] += far_x * force;
                by_y[b] += far_y * force;
            }
            for at in 0..count {
                // To the middle, or the unlinked would drift away.
                by_x[at] -= x[at] * 0.08;
                by_y[at] -= y[at] * 0.08;
                let length = by_x[at].hypot(by_y[at]).max(0.01);
                let step = length.min(heat);
                x[at] += by_x[at] / length * step;
                y[at] += by_y[at] / length * step;
            }
            heat = (heat * 0.97).max(1.0);
        }
        for (node, (x, y)) in self.nodes.iter_mut().zip(x.into_iter().zip(y)) {
            (node.x, node.y) = (x, y);
        }
        true
    }

    /// The nodes whose name has `query` in it, case and accents aside: those
    /// that begin with it first, then the most linked.
    pub fn find(&self, query: &str) -> Vec<usize> {
        let query = names::plain(query.trim());
        if query.is_empty() {
            return Vec::new();
        }
        let found = self.nodes.iter().enumerate().filter_map(|(at, node)| {
            let place = names::plain(node.name()).find(&query)?;
            Some((place > 0, Reverse(node.links), &node.path, at))
        });
        let mut found: Vec<_> = found.collect();
        found.sort();
        found.into_iter().map(|(.., at)| at).collect()
    }

    /// The vault's folders that have a colour of their own, the fullest
    /// first. Notes at the top are in none.
    pub fn folders(&self, most: usize) -> Vec<&str> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for node in self.nodes.iter().filter(|node| !node.folder().is_empty()) {
            *counts.entry(node.folder()).or_default() += 1;
        }
        let mut folders: Vec<_> = counts.into_iter().collect();
        folders.sort_by_cached_key(|(folder, count)| (Reverse(*count), Order::of(folder)));
        folders.into_iter().take(most).map(|(folder, _)| folder).collect()
    }

    /// The middle of some nodes; None of none.
    pub fn middle(&self, of: &[usize]) -> Option<(f64, f64)> {
        let nodes: Vec<&Node> = of.iter().filter_map(|at| self.nodes.get(*at)).collect();
        let count = nodes.len() as f64;
        let sum = |place: fn(&Node) -> f64| nodes.iter().map(|node| place(node)).sum::<f64>();
        (!nodes.is_empty()).then(|| (sum(|node| node.x) / count, sum(|node| node.y) / count))
    }

    /// The nodes a screen reader is given, not thousands of them: the note
    /// that is open, those `found`, then the most linked.
    pub fn reading_order(&self, open: Option<&str>, found: &[usize], most: usize) -> Vec<usize> {
        let is_open = |node: &Node| node.is_written && Some(&*node.path) == open;
        let mut linked: Vec<usize> = (0..self.nodes.len()).collect();
        linked.sort_by_key(|at| Reverse(self.nodes[*at].links));
        let mut seen = HashSet::new();
        let all = self.nodes.iter().position(is_open).into_iter().chain(found.iter().copied());
        all.chain(linked).filter(|at| seen.insert(*at)).take(most).collect()
    }
}

/// How the others push the one at `x`, `y`, and it them. Four at a time, so
/// that the processor takes them at once.
fn push(x: f64, y: f64, others: [&[f64]; 2], force: f64, pushed: [&mut [f64]; 2]) -> (f64, f64) {
    const LANES: usize = 4;
    let ([xs, ys], [by_x, by_y]) = (others, pushed);
    let (mut sum_x, mut sum_y) = ([0.0; LANES], [0.0; LANES]);
    let chunks = xs.chunks(LANES).zip(ys.chunks(LANES));
    let pushed = by_x.chunks_mut(LANES).zip(by_y.chunks_mut(LANES));
    for ((xs, ys), (by_x, by_y)) in chunks.zip(pushed) {
        let count = xs.len();
        let is_whole = [count, ys.len(), by_x.len(), by_y.len()] == [LANES; 4];
        let mut one = |lane: usize| {
            let (far_x, far_y) = (x - xs[lane], y - ys[lane]);
            let force = force / (far_x * far_x + far_y * far_y).max(0.01);
            sum_x[lane] += far_x * force;
            sum_y[lane] += far_y * force;
            by_x[lane] -= far_x * force;
            by_y[lane] -= far_y * force;
        };
        if is_whole { (0..LANES).for_each(&mut one) } else { (0..count).for_each(&mut one) }
    }
    (sum_x.iter().sum(), sum_y.iter().sum())
}
