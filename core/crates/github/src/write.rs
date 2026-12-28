//! What Overterm writes on a pull request for the person (Swift's
//! `PullRequestWrite`, `PullRequestDraft`), each asked first, naming the
//! repository and the pull request: the `gh` line it runs, the question's
//! words; and a new pull request's title and body from its commits, as
//! `gh pr create --fill` makes them. Never an agent's.

/// How a pull request is merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

impl MergeMethod {
    pub const ALL: [MergeMethod; 3] =
        [MergeMethod::Merge, MergeMethod::Squash, MergeMethod::Rebase];

    pub fn name(self) -> &'static str {
        match self {
            MergeMethod::Merge => "merge",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "rebase",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            MergeMethod::Merge => "Create a Merge Commit",
            MergeMethod::Squash => "Squash and Merge",
            MergeMethod::Rebase => "Rebase and Merge",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write {
    Create {
        title: String,
        body: String,
        base: String,
        head: String,
        draft: bool,
    },
    /// A draft marked ready for review.
    Ready {
        number: i64,
    },
    Approve {
        number: i64,
        body: String,
    },
    /// A body is required: GitHub refuses a request for changes without one.
    RequestChanges {
        number: i64,
        body: String,
    },
    /// Merged only if its head is still `head` (`--match-head-commit`).
    Merge {
        number: i64,
        method: MergeMethod,
        head: Option<String>,
    },
    /// A workflow run's failed jobs run again.
    RerunFailed {
        run: i64,
    },
}

/// The question: its title, the line naming where it lands, what it does,
/// its button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub scope: String,
    pub detail: String,
    pub button: String,
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|it| (*it).to_owned()).collect()
}

impl Write {
    /// `gh`'s words; every value a word of its own, nothing through a shell.
    pub fn arguments(&self) -> Vec<String> {
        match self {
            Write::Create { title, body, base, head, draft } => {
                let mut all = words(&[
                    "pr", "create", "--title", title, "--body", body, "--base", base, "--head",
                    head,
                ]);
                if *draft {
                    all.push("--draft".to_owned());
                }
                all
            }
            Write::Ready { number } => words(&["pr", "ready", &number.to_string()]),
            Write::Approve { number, body } => {
                let mut all = words(&["pr", "review", &number.to_string(), "--approve"]);
                if !body.is_empty() {
                    all.extend(words(&["--body", body]));
                }
                all
            }
            Write::RequestChanges { number, body } => {
                words(&["pr", "review", &number.to_string(), "--request-changes", "--body", body])
            }
            Write::Merge { number, method, head } => {
                let mut all =
                    words(&["pr", "merge", &number.to_string(), &format!("--{}", method.name())]);
                if let Some(head) = head {
                    all.extend(words(&["--match-head-commit", head]));
                }
                all
            }
            Write::RerunFailed { run } => words(&["run", "rerun", &run.to_string(), "--failed"]),
        }
    }

    /// Why it can't be sent as it is, or none.
    pub fn problem(&self) -> Option<&'static str> {
        let blank = |text: &str| text.trim().is_empty();
        match self {
            Write::Create { title, base, head, .. } => {
                if blank(title) {
                    Some("A title, please.")
                } else if base
                    .trim_matches(|c: char| {
                        c.is_whitespace()
                            && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
                    })
                    .is_empty()
                {
                    Some("A base branch, please.")
                } else if base == head {
                    Some("The base is the branch itself.")
                } else {
                    None
                }
            }
            Write::RequestChanges { body, .. } if blank(body) => {
                Some("Say what should change: GitHub asks for it.")
            }
            _ => None,
        }
    }

    /// The question; `repository`: `acme/shop`, as the remote names it.
    pub fn question(&self, repository: &str) -> Question {
        let ask = |title: String, scope: String, detail: String, button: &str| Question {
            title,
            scope,
            detail,
            button: button.to_owned(),
        };
        match self {
            Write::Create { title, base, head, draft, .. } => ask(
                if *draft { "Open a draft pull request?" } else { "Open a pull request?" }
                    .to_owned(),
                format!("{repository} · {head} → {base}"),
                format!(
                    "“{title}”, opened on GitHub in your name{}.",
                    if *draft { " as a draft" } else { "" }
                ),
                if *draft { "Open Draft" } else { "Open Pull Request" },
            ),
            Write::Ready { number } => ask(
                format!("Mark #{number} ready for review?"),
                format!("{repository} · #{number}"),
                "Its reviewers are asked for a review.".to_owned(),
                "Mark Ready",
            ),
            Write::Approve { number, .. } => ask(
                format!("Approve #{number}?"),
                format!("{repository} · #{number}"),
                "An approving review, in your name.".to_owned(),
                "Approve",
            ),
            Write::RequestChanges { number, .. } => ask(
                format!("Request changes on #{number}?"),
                format!("{repository} · #{number}"),
                "A review asking for changes, in your name.".to_owned(),
                "Request Changes",
            ),
            Write::Merge { number, method, .. } => ask(
                format!("Merge #{number}?"),
                format!("{repository} · #{number}"),
                format!(
                    "{}, on GitHub — not undone from here. Only if its head is still the one shown.",
                    method.title()
                ),
                "Merge",
            ),
            Write::RerunFailed { run } => ask(
                "Run the failed jobs again?".to_owned(),
                format!("{repository} · run {run}"),
                "Its failed jobs run again on GitHub Actions.".to_owned(),
                "Re-run Failed Jobs",
            ),
        }
    }

    /// Whether its sheet is the critical one, Return on Cancel: a merge.
    pub fn destroys(&self) -> bool {
        matches!(self, Write::Merge { .. })
    }
}

/// One commit of a new pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftCommit {
    pub subject: String,
    pub body: String,
}

/// `commits` newest first: one commit, its subject and body; more, the
/// branch's name and the subjects listed, oldest first.
pub fn fill(commits: &[DraftCommit], branch: &str) -> (String, String) {
    if let [only] = commits {
        return (only.subject.clone(), only.body.trim().to_owned());
    }
    let body =
        commits.iter().rev().map(|it| format!("- {}", it.subject)).collect::<Vec<_>>().join("\n");
    (title(branch), body)
}

/// `feat/kupon-kodu` → `Kupon kodu`: the last part, its dashes spaces.
pub fn title(branch: &str) -> String {
    let last = branch.split('/').rfind(|it| !it.is_empty()).unwrap_or(branch);
    let words = last.replace(['-', '_'], " ");
    let mut characters = words.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

/// `git log --format=%s%x1f%b%x1e`'s records.
pub fn commits(log: &str) -> Vec<DraftCommit> {
    log.split('\u{1e}')
        .filter(|it| !it.is_empty())
        .filter_map(|record| {
            let (subject, body) =
                record.split_once('\u{1f}').map_or((record, None), |(s, b)| (s, Some(b)));
            let subject = subject.trim();
            (!subject.is_empty()).then(|| DraftCommit {
                subject: subject.to_owned(),
                body: body.map_or(String::new(), |it| it.trim().to_owned()),
            })
        })
        .collect()
}

/// The new pull request's number, from the address `gh pr create` prints.
pub fn number(created: &str) -> Option<i64> {
    for line in created.split('\n').filter(|it| !it.is_empty()).rev() {
        let Some(at) = line.find("/pull/") else { continue };
        let digits: String = line[at + 6..].chars().take_while(|it| it.is_numeric()).collect();
        if let Ok(number) = digits.parse() {
            return Some(number);
        }
    }
    None
}
