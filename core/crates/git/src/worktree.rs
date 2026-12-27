//! `git worktree list --porcelain`: blank-line separated records of
//! `key value` lines, the main worktree first.

/// One worktree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: String,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub bare: bool,
    pub detached: bool,
    pub locked: bool,
    pub prunable: bool,
    pub main: bool,
}

impl Worktree {
    /// What the interface calls it.
    pub fn display_name(&self) -> String {
        if let Some(branch) = &self.branch {
            return branch.clone();
        }
        if self.bare {
            return "(bare)".to_owned();
        }
        match &self.head {
            Some(head) => format!("({})", head.chars().take(7).collect::<String>()),
            None => self.path.rsplit('/').next().unwrap_or(&self.path).to_owned(),
        }
    }
}

/// The records; one without a path is passed over.
pub fn parse(porcelain: &str) -> Vec<Worktree> {
    let mut result: Vec<Worktree> = Vec::new();
    for record in porcelain.split("\n\n") {
        let (mut path, mut head, mut branch) = (None, None, None);
        let (mut bare, mut detached, mut locked, mut prunable) = (false, false, false, false);
        for line in record.split('\n').filter(|it| !it.is_empty()) {
            let mut parts = line.splitn(2, ' ').filter(|it| !it.is_empty());
            let key = parts.next().unwrap_or("");
            let value = parts.next().unwrap_or("").to_owned();
            match key {
                "worktree" => path = Some(value),
                "HEAD" => head = Some(value),
                "branch" => {
                    branch =
                        Some(value.strip_prefix("refs/heads/").map(str::to_owned).unwrap_or(value))
                }
                "bare" => bare = true,
                "detached" => detached = true,
                "locked" => locked = true,
                "prunable" => prunable = true,
                _ => {}
            }
        }
        let Some(path) = path else { continue };
        result.push(Worktree {
            path: file_path(&path),
            head,
            branch,
            bare,
            detached,
            locked,
            prunable,
            main: result.is_empty(),
        });
    }
    result
}

/// A path as a file URL's path says it: no trailing `/` but the root's.
fn file_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() && path.starts_with('/') { "/".to_owned() } else { trimmed.to_owned() }
}
