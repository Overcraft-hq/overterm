//! `git stash list -z` with [`ARGUMENTS`]' format, led by an empty field as
//! the log is, so a subject holding a tab or a colon can't move a boundary.

pub const ARGUMENTS: [&str; 4] = ["stash", "list", "-z", "--format=%x00%gd%x00%H%x00%ar%x00%s"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stash {
    /// `stash@{0}`.
    pub reference: String,
    pub sha: String,
    pub relative: String,
    pub subject: String,
}

impl Stash {
    /// The number in its reference, for the one command that wants one.
    pub fn index(&self) -> Option<i64> {
        let open = self.reference.find('{')?;
        let close = self.reference.find('}')?;
        // A `}` before the `{` names no number (Swift's traps there).
        crate::int(self.reference.get(open + 1..close)?)
    }
}

pub fn parse(output: &str) -> Vec<Stash> {
    let fields: Vec<&str> = output.split('\0').collect();
    let mut stashes = Vec::new();
    let mut i = 0;
    while i + 4 < fields.len() {
        if !fields[i].is_empty() {
            i += 1;
            continue;
        }
        let f = &fields[i + 1..=i + 4];
        i += 5;
        if f[0].is_empty() {
            continue;
        }
        stashes.push(Stash {
            reference: f[0].to_owned(),
            sha: f[1].to_owned(),
            relative: f[2].to_owned(),
            subject: f[3].to_owned(),
        });
    }
    stashes
}
