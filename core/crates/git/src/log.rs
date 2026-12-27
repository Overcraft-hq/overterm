//! The log, as Overgit lists it: `git log -z` with [`FORMAT`], each commit led
//! by an empty field so a body's newlines can't be taken for a boundary.

/// The fields, NUL-separated: a message can hold newlines and tabs, never a NUL.
pub const FORMAT: &str =
    "--format=%x00%H%x00%h%x00%P%x00%an%x00%ae%x00%at%x00%ar%x00%D%x00%s%x00%b";

/// The arguments for the newest `limit` commits; `all_refs` walks every
/// branch and tag; `skip` leaves out the newest, for an older page.
pub fn arguments(limit: usize, all_refs: bool, skip: usize) -> Vec<String> {
    let mut arguments: Vec<String> =
        ["log", "-z", "--no-show-signature", "--date-order", "--decorate=full"]
            .iter()
            .map(|it| (*it).to_owned())
            .collect();
    arguments.push(format!("--max-count={}", limit.max(1)));
    if skip > 0 {
        arguments.push(format!("--skip={skip}"));
    }
    arguments.push(FORMAT.to_owned());
    arguments.push(if all_refs { "--all" } else { "HEAD" }.to_owned());
    arguments
}

/// What a ref is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefKind {
    Head,
    Branch,
    Remote,
    Tag,
}

impl RefKind {
    pub fn name(self) -> &'static str {
        match self {
            RefKind::Head => "head",
            RefKind::Branch => "branch",
            RefKind::Remote => "remote",
            RefKind::Tag => "tag",
        }
    }
}

/// A ref riding a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitRef {
    pub kind: RefKind,
    /// The short name: `main`, `origin/main`, `v1.2.0`.
    pub name: String,
    /// Whether HEAD points here.
    pub head: bool,
}

/// One commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub short: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    /// Unix seconds; 0 when git's didn't read.
    pub date: i64,
    /// As git says it: "2 days ago".
    pub relative: String,
    pub subject: String,
    pub body: String,
    pub refs: Vec<CommitRef>,
}

impl Commit {
    pub fn is_merge(&self) -> bool {
        self.parents.len() > 1
    }
}

/// What [`arguments`] prints: each commit an empty field, then [`FORMAT`]'s ten.
pub fn parse(output: &str) -> Vec<Commit> {
    let fields: Vec<&str> = output.split('\0').collect();
    let mut commits = Vec::new();
    let mut i = 0;
    while i + 10 < fields.len() {
        if !fields[i].is_empty() {
            i += 1;
            continue;
        }
        let f = &fields[i + 1..=i + 10];
        i += 11;
        if f[0].is_empty() {
            continue;
        }
        commits.push(Commit {
            sha: f[0].to_owned(),
            short: f[1].to_owned(),
            parents: f[2].split(' ').filter(|it| !it.is_empty()).map(str::to_owned).collect(),
            author: f[3].to_owned(),
            email: f[4].to_owned(),
            date: crate::seconds(f[5]),
            relative: f[6].to_owned(),
            subject: f[8].to_owned(),
            body: f[9].trim().to_owned(),
            refs: decorations(f[7]),
        });
    }
    commits
}

/// `%D` under `--decorate=full`:
/// `HEAD -> refs/heads/main, refs/remotes/origin/main, tag: refs/tags/v1`.
pub fn decorations(decoration: &str) -> Vec<CommitRef> {
    decoration
        .split(',')
        .filter(|it| !it.is_empty())
        .filter_map(|item| {
            let mut name = item.trim_matches(|c: char| c == ' ' || c == '\t');
            if name.is_empty() {
                return None;
            }
            if name == "HEAD" {
                return Some(CommitRef {
                    kind: RefKind::Head,
                    name: "HEAD".to_owned(),
                    head: true,
                });
            }
            let mut head = false;
            if let Some(rest) = name.strip_prefix("HEAD -> ") {
                head = true;
                name = rest;
            }
            // git writes `tag: ` before a tag even with the full name.
            name = name.strip_prefix("tag: ").unwrap_or(name);
            let made =
                |kind, name: &str, head| Some(CommitRef { kind, name: name.to_owned(), head });
            if let Some(branch) = name.strip_prefix("refs/heads/") {
                return made(RefKind::Branch, branch, head);
            }
            if let Some(remote) = name.strip_prefix("refs/remotes/") {
                return made(RefKind::Remote, remote, head);
            }
            if let Some(tag) = name.strip_prefix("refs/tags/") {
                return made(RefKind::Tag, tag, false);
            }
            made(RefKind::Branch, name, head)
        })
        .collect()
}
