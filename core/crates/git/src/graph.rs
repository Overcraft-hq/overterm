//! Where each commit sits in the graph gutter, and what connects to what
//! (Swift's `GraphLayout`). Given the commits in the order listed, a lane is
//! a column some commit is expected in: a commit takes the lowest lane
//! waiting for it, else the lowest free one; its first parent inherits the
//! lane, the others take lanes of their own. A lane nobody waits in is free
//! again at once.

use crate::log::Commit;

/// A line crossing a row: its lane at the row's top and at its bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
}

/// One commit's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub sha: String,
    /// Where its dot sits.
    pub lane: usize,
    /// Lines passing without touching the dot.
    pub through: Vec<Edge>,
    /// Lanes above that end at this dot: its children.
    pub incoming: Vec<usize>,
    /// Lanes below the dot goes on into: its parents.
    pub outgoing: Vec<usize>,
    /// How many lanes are in play here.
    pub width: usize,
}

/// The rows for `commits`. Past `max_lanes`, the gutter's budget, lanes are
/// drawn on the last one: the graph stops being exact rather than widening
/// without end.
pub fn rows<'a>(commits: impl IntoIterator<Item = &'a Commit>, max_lanes: usize) -> Vec<Row> {
    rows_of(
        commits.into_iter().map(|commit| (commit.sha.as_str(), commit.parents.as_slice())),
        max_lanes,
    )
}

/// [`rows`] from each commit's sha and parents.
pub fn rows_of<'a, P: AsRef<str> + 'a>(
    commits: impl IntoIterator<Item = (&'a str, &'a [P])>,
    max_lanes: usize,
) -> Vec<Row> {
    let cap = max_lanes.max(1);
    let clamp = |lane: usize| lane.min(cap - 1);
    let claim_free = |lanes: &mut Vec<Option<String>>| match lanes.iter().position(Option::is_none)
    {
        Some(free) => free,
        None => {
            lanes.push(None);
            lanes.len() - 1
        }
    };
    let occupied =
        |lanes: &[Option<String>]| lanes.iter().rposition(Option::is_some).map_or(0, |at| at + 1);
    // What each lane waits for; `None` is free.
    let mut lanes: Vec<Option<String>> = Vec::new();
    let mut rows = Vec::new();
    for (sha, parents) in commits {
        let before = lanes.clone();
        let expecting: Vec<usize> =
            (0..before.len()).filter(|lane| before[*lane].as_deref() == Some(sha)).collect();
        let lane = match expecting.first() {
            Some(lane) => *lane,
            None => claim_free(&mut lanes),
        };
        // Every other lane waiting for it is spent here.
        for spent in expecting.iter().skip(1) {
            lanes[*spent] = None;
        }
        let mut outgoing = Vec::new();
        match parents.first() {
            Some(first) => {
                lanes[lane] = Some(first.as_ref().to_owned());
                outgoing.push(lane);
            }
            // A root: the lane ends.
            None => lanes[lane] = None,
        }
        for parent in parents.iter().skip(1) {
            let parent = parent.as_ref();
            match lanes.iter().position(|waiting| waiting.as_deref() == Some(parent)) {
                Some(waiting) => outgoing.push(waiting),
                None => {
                    let free = claim_free(&mut lanes);
                    lanes[free] = Some(parent.to_owned());
                    outgoing.push(free);
                }
            }
        }
        let through = (0..before.len())
            .filter(|lane| before[*lane].is_some() && !expecting.contains(lane))
            .map(|lane| Edge { from: clamp(lane), to: clamp(lane) })
            .collect();
        rows.push(Row {
            sha: sha.to_owned(),
            lane: clamp(lane),
            through,
            incoming: expecting.iter().map(|lane| clamp(*lane)).collect(),
            outgoing: outgoing.into_iter().map(clamp).collect(),
            width: cap.min(occupied(&before).max(occupied(&lanes)).max(lane + 1)),
        });
    }
    rows
}

/// The widest row: the gutter is one width for the whole list.
pub fn width(rows: &[Row]) -> usize {
    rows.iter().map(|row| row.width).max().unwrap_or(1)
}
