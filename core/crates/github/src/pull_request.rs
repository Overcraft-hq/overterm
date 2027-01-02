//! A pull request as `gh` answers for it (Swift's `PullRequestSummary`,
//! `CheckSummary`, `Check`, `PullRequestDetail`, `ReviewThread`, `GH`): the
//! worktree list's rows, CI's checks, the Pull Request pane, inline review
//! threads.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Map, Value};

use crate::json::{
    self, DecodeError, Decoded, address, int, optional_bool, optional_int, optional_list,
    optional_login, optional_string, string,
};

/// Where a pull request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Open,
    Draft,
    Merged,
    Closed,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Open => "open",
            State::Draft => "draft",
            State::Merged => "merged",
            State::Closed => "closed",
        }
    }

    /// Open or a draft: still going somewhere.
    pub fn is_live(self) -> bool {
        matches!(self, State::Open | State::Draft)
    }
}

/// GitHub's verdict over the reviews.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewDecision {
    Approved,
    ChangesRequested,
    ReviewRequired,
}

impl ReviewDecision {
    pub fn raw(self) -> &'static str {
        match self {
            ReviewDecision::Approved => "APPROVED",
            ReviewDecision::ChangesRequested => "CHANGES_REQUESTED",
            ReviewDecision::ReviewRequired => "REVIEW_REQUIRED",
        }
    }

    pub(crate) fn from_raw(raw: &str) -> Option<ReviewDecision> {
        [ReviewDecision::Approved, ReviewDecision::ChangesRequested, ReviewDecision::ReviewRequired]
            .into_iter()
            .find(|it| it.raw() == raw)
    }
}

/// Whether it merges cleanly; GitHub works it out lazily, so `Unknown` is common.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mergeable {
    Mergeable,
    Conflicting,
    Unknown,
}

impl Mergeable {
    pub fn raw(self) -> &'static str {
        match self {
            Mergeable::Mergeable => "MERGEABLE",
            Mergeable::Conflicting => "CONFLICTING",
            Mergeable::Unknown => "UNKNOWN",
        }
    }

    pub(crate) fn from_raw(raw: &str) -> Option<Mergeable> {
        [Mergeable::Mergeable, Mergeable::Conflicting, Mergeable::Unknown]
            .into_iter()
            .find(|it| it.raw() == raw)
    }
}

/// A pull request as the worktree list and title bar show it: from one
/// `gh pr list --json …` per repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub number: i64,
    pub title: String,
    pub branch: String,
    pub state: State,
    pub url: Option<String>,
    pub checks: CheckSummary,
    /// The head commit — a merged one's says which commit was merged.
    pub head_oid: Option<String>,
    /// Who opened it (a login).
    pub author: Option<String>,
    pub review_decision: Option<ReviewDecision>,
    pub mergeable: Option<Mergeable>,
    /// The people asked to review it (logins) — a team asked is not a person.
    pub review_requested: Vec<String>,
    /// From a fork (unknown counts as one): checked out detached through
    /// `gh`, never as a branch of this repository.
    pub cross_repository: bool,
    /// The branch it goes into; none where gh didn't say.
    pub base: Option<String>,
}

/// `gh pr list` fields [`Summary::parse_list`] reads: the review and merge
/// fields come in the same call, nothing more is asked a row.
pub const LIST_FIELDS: &str = "number,title,headRefName,headRefOid,isCrossRepository,baseRefName,state,isDraft,url,statusCheckRollup,author,reviewDecision,reviewRequests,mergeable";

/// `gh pr view` fields [`Detail::parse`] reads.
pub const VIEW_FIELDS: &str = "number,title,headRefName,headRefOid,isCrossRepository,baseRefName,state,isDraft,url,statusCheckRollup,body,author,additions,deletions,changedFiles,comments,reviews";

/// The Pull Requests list's group titles.
pub const NEEDS_YOUR_REVIEW: &str = "Needs your review";
pub const YOURS: &str = "Yours";
pub const OTHERS: &str = "Others";

/// Foundation's `caseInsensitiveCompare(_:) == .orderedSame`.
fn same_ignoring_case(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

impl Summary {
    /// A bare one, for whoever builds a list by hand.
    pub fn new(number: i64, title: &str, branch: &str, state: State) -> Summary {
        Summary {
            number,
            title: title.to_owned(),
            branch: branch.to_owned(),
            state,
            url: None,
            checks: CheckSummary::default(),
            head_oid: None,
            author: None,
            review_decision: None,
            mergeable: None,
            review_requested: Vec::new(),
            cross_repository: true,
            base: None,
        }
    }

    /// Somebody asked `login` to review it.
    pub fn asks(&self, login: Option<&str>) -> bool {
        login.is_some_and(|login| {
            self.review_requested.iter().any(|it| same_ignoring_case(it, login))
        })
    }

    fn by(&self, me: &str) -> bool {
        self.author.as_deref().is_some_and(|author| same_ignoring_case(author, me))
    }

    /// The Pull Requests list's three groups, in this order, each newest
    /// first: those asking you for a review, yours, the rest. Without a
    /// login, one unnamed group.
    pub fn grouped(
        list: &[Summary],
        me: Option<&str>,
    ) -> Vec<(Option<&'static str>, Vec<Summary>)> {
        let mut sorted = list.to_vec();
        sorted.sort_by_key(|it| std::cmp::Reverse(it.number));
        let Some(me) = me else {
            return if sorted.is_empty() { Vec::new() } else { vec![(None, sorted)] };
        };
        let pick = |keep: &dyn Fn(&Summary) -> bool| -> Vec<Summary> {
            sorted.iter().filter(|it| keep(it)).cloned().collect()
        };
        let asked = pick(&|it| it.asks(Some(me)) && !it.by(me));
        let yours = pick(&|it| it.by(me));
        let others = pick(&|it| !it.by(me) && !it.asks(Some(me)));
        [(NEEDS_YOUR_REVIEW, asked), (YOURS, yours), (OTHERS, others)]
            .into_iter()
            .filter(|(_, list)| !list.is_empty())
            .map(|(title, list)| (Some(title), list))
            .collect()
    }

    /// Two lists as one, each pull request once (the first list's), newest first.
    pub fn merged(first: &[Summary], second: &[Summary]) -> Vec<Summary> {
        let mut seen = HashSet::new();
        let mut list: Vec<Summary> =
            first.iter().chain(second).filter(|it| seen.insert(it.number)).cloned().collect();
        list.sort_by_key(|it| std::cmp::Reverse(it.number));
        list
    }

    /// The pull request to show per head branch: an open one over a merged
    /// or closed one, then the first listed (gh lists newest first).
    pub fn by_branch(list: &[Summary]) -> BTreeMap<String, Summary> {
        let mut result: BTreeMap<String, Summary> = BTreeMap::new();
        for pr in list {
            match result.get(&pr.branch) {
                None => {
                    result.insert(pr.branch.clone(), pr.clone());
                }
                Some(existing) if pr.state.is_live() && !existing.state.is_live() => {
                    result.insert(pr.branch.clone(), pr.clone());
                }
                Some(_) => {}
            }
        }
        result
    }

    /// `gh pr list --json` [`LIST_FIELDS`].
    pub fn parse_list(output: &[u8]) -> Result<Vec<Summary>, DecodeError> {
        let value = json::parse(output)?;
        json::array(&value, "a list")?.iter().map(|it| Ok(Gh::decode(it)?.summary())).collect()
    }
}

/// What a check rollup says of CI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overall {
    None,
    Passing,
    Failing,
    Pending,
}

impl Overall {
    pub fn name(self) -> &'static str {
        match self {
            Overall::None => "none",
            Overall::Passing => "passing",
            Overall::Failing => "failing",
            Overall::Pending => "pending",
        }
    }
}

/// Where CI stands, from a status check rollup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckSummary {
    pub passed: usize,
    pub failed: usize,
    pub pending: usize,
    /// The ones that failed, as the rollup listed them.
    pub failing: Vec<Check>,
}

impl CheckSummary {
    pub fn of(checks: &[Check]) -> CheckSummary {
        let mut summary = CheckSummary::default();
        for check in checks {
            match check.state {
                CheckState::Success => summary.passed += 1,
                CheckState::Failure => {
                    summary.failed += 1;
                    summary.failing.push(check.clone());
                }
                CheckState::Pending => summary.pending += 1,
                CheckState::Skipped => {}
            }
        }
        summary
    }

    pub fn total(&self) -> usize {
        self.passed + self.failed + self.pending
    }

    /// Failing as soon as one fails; pending while any runs; else passing.
    pub fn overall(&self) -> Overall {
        if self.failed > 0 {
            Overall::Failing
        } else if self.pending > 0 {
            Overall::Pending
        } else if self.passed > 0 {
            Overall::Passing
        } else {
            Overall::None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    Success,
    Failure,
    Pending,
    Skipped,
}

impl CheckState {
    pub fn name(self) -> &'static str {
        match self {
            CheckState::Success => "success",
            CheckState::Failure => "failure",
            CheckState::Pending => "pending",
            CheckState::Skipped => "skipped",
        }
    }
}

/// One CI check: a GitHub Actions job (CheckRun) or a commit status
/// (StatusContext) — gh's rollup mixes both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
    pub url: Option<String>,
    /// The workflow a GitHub Actions job is of (`CI`); none for a status.
    pub workflow: Option<String>,
}

/// An address's path, as `URL.path` gives it.
fn url_path(url: &str) -> &str {
    let rest = match url.find("://") {
        Some(at) => {
            let after = &url[at + 3..];
            after.find(['/', '?', '#']).map_or("", |slash| &after[slash..])
        }
        None => url,
    };
    rest.find(['?', '#']).map_or(rest, |end| &rest[..end])
}

impl Check {
    /// A GitHub Actions job's run and job, from its address
    /// (`…/actions/runs/<run>/job/<job>`): what its log and a re-run are
    /// asked by. None for another CI's status.
    pub fn actions_job(&self) -> Option<(i64, Option<i64>)> {
        let parts: Vec<&str> =
            url_path(self.url.as_deref()?).split('/').filter(|it| !it.is_empty()).collect();
        let runs = parts.iter().position(|it| *it == "runs")?;
        if runs == 0 || parts[runs - 1] != "actions" || runs + 1 >= parts.len() {
            return None;
        }
        let run = whole(parts[runs + 1])?;
        let job = parts
            .iter()
            .position(|it| *it == "job")
            .and_then(|at| parts.get(at + 1))
            .and_then(|it| whole(it));
        Some((run, job))
    }
}

/// `Int(_:)`: an optional sign and ASCII digits.
fn whole(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// One item of `statusCheckRollup`, as a check.
pub fn rollup_check(value: &Value) -> Result<Check, DecodeError> {
    let item = json::object(value, "a rollup item")?;
    let text = |key: &str| optional_string(item, key);
    let (name, status, conclusion) = (text("name")?, text("status")?, text("conclusion")?);
    let (details, workflow) = (text("detailsUrl")?, text("workflowName")?);
    let (context, status_state, target) = (text("context")?, text("state")?, text("targetUrl")?);
    let state = match conclusion.as_deref() {
        Some(conclusion) if !conclusion.is_empty() => match conclusion {
            "SUCCESS" => CheckState::Success,
            "SKIPPED" | "NEUTRAL" => CheckState::Skipped,
            _ => CheckState::Failure,
        },
        _ if status.as_deref().is_some_and(|it| it != "COMPLETED") => CheckState::Pending,
        _ => match status_state.as_deref() {
            Some("SUCCESS") => CheckState::Success,
            Some("PENDING" | "EXPECTED") | None => CheckState::Pending,
            Some(_) => CheckState::Failure,
        },
    };
    Ok(Check {
        name: name.or(context).unwrap_or_else(|| "check".to_owned()),
        state,
        url: address(details.or(target)),
        workflow: workflow.filter(|it| !it.is_empty()),
    })
}

/// A comment or a review summary in the pane's conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConversationKind {
    Comment,
    /// APPROVED, CHANGES_REQUESTED, COMMENTED, …
    Review(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationItem {
    pub id: String,
    pub author: String,
    pub body: String,
    /// Seconds since 1970.
    pub date: Option<i64>,
    pub kind: ConversationKind,
    pub url: Option<String>,
}

/// Everything the Pull Request pane shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detail {
    pub summary: Summary,
    pub body: String,
    pub author: String,
    pub base: String,
    pub additions: i64,
    pub deletions: i64,
    pub changed_files: i64,
    pub checks: Vec<Check>,
    /// Comments and review summaries, oldest first.
    pub conversation: Vec<ConversationItem>,
    /// From a fork (unknown counts as one).
    pub cross_repository: bool,
}

/// Who wrote it, when GitHub no longer knows: a deleted account.
pub const GHOST: &str = "ghost";

impl Detail {
    /// `gh pr view --json` [`VIEW_FIELDS`].
    pub fn parse(output: &[u8]) -> Result<Detail, DecodeError> {
        let pr = Gh::decode(&json::parse(output)?)?;
        let comments = pr.comments.iter().map(|it| ConversationItem {
            id: it.id.clone(),
            author: it.author.clone().unwrap_or_else(|| GHOST.to_owned()),
            body: it.body.clone(),
            date: it.created_at.as_deref().and_then(json::date),
            kind: ConversationKind::Comment,
            url: address(it.url.clone()),
        });
        // A review with neither text nor a verdict (only inline comments) is
        // shown by its threads, not as an empty entry.
        let reviews = pr
            .reviews
            .iter()
            .filter(|it| {
                !it.body.is_empty()
                    || matches!(it.state.as_deref(), Some("APPROVED" | "CHANGES_REQUESTED"))
            })
            .map(|it| ConversationItem {
                id: it.id.clone(),
                author: it.author.clone().unwrap_or_else(|| GHOST.to_owned()),
                body: it.body.clone(),
                date: it.submitted_at.as_deref().and_then(json::date),
                kind: ConversationKind::Review(
                    it.state.clone().unwrap_or_else(|| "COMMENTED".to_owned()),
                ),
                url: None,
            });
        let mut conversation: Vec<ConversationItem> = comments.chain(reviews).collect();
        conversation.sort_by_key(|it| it.date.unwrap_or(i64::MIN));
        Ok(Detail {
            summary: pr.summary(),
            body: pr.body.clone().unwrap_or_default(),
            author: pr.author.clone().unwrap_or_else(|| GHOST.to_owned()),
            base: pr.base.clone().unwrap_or_default(),
            additions: pr.additions.unwrap_or(0),
            deletions: pr.deletions.unwrap_or(0),
            changed_files: pr.changed_files.unwrap_or(0),
            checks: pr.rollup.clone(),
            conversation,
            cross_repository: pr.cross_repository.unwrap_or(true),
        })
    }
}

/// Which side of the diff a thread's line counts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewSide {
    /// The old file's: a removed line's.
    Left,
    /// The new file's.
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadComment {
    pub id: i64,
    pub author: String,
    pub body: String,
    pub date: Option<i64>,
}

/// Inline review comments on one line of one file: a root and its replies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewThread {
    /// The root comment's id — what a reply goes to.
    pub id: i64,
    pub path: String,
    /// None when the line is no longer in the diff (outdated).
    pub line: Option<i64>,
    /// The last lines of the diff hunk the thread is on.
    pub context: Vec<String>,
    pub comments: Vec<ThreadComment>,
    pub url: Option<String>,
    pub side: ReviewSide,
}

struct ReviewComment {
    id: i64,
    in_reply_to: Option<i64>,
    path: Option<String>,
    line: Option<i64>,
    body: String,
    user: Option<String>,
    created_at: Option<String>,
    html_url: Option<String>,
    diff_hunk: Option<String>,
    side: Option<String>,
}

impl ReviewComment {
    fn decode(value: &Value) -> Decoded<ReviewComment> {
        let it = json::object(value, "a review comment")?;
        Ok(ReviewComment {
            id: int(it, "id")?,
            in_reply_to: optional_int(it, "in_reply_to_id")?,
            path: optional_string(it, "path")?,
            line: optional_int(it, "line")?,
            body: string(it, "body")?,
            user: optional_login(it, "user")?,
            created_at: optional_string(it, "created_at")?,
            html_url: optional_string(it, "html_url")?,
            diff_hunk: optional_string(it, "diff_hunk")?,
            side: optional_string(it, "side")?,
        })
    }
}

impl ReviewThread {
    /// `gh api repos/{owner}/{repo}/pulls/N/comments --paginate` → threads,
    /// by file then line. Pages come back as arrays back to back.
    pub fn parse(output: &[u8]) -> Result<Vec<ReviewThread>, DecodeError> {
        let mut comments = Vec::new();
        for page in pages(output)? {
            let value = json::parse(page)?;
            for comment in json::array(&value, "a page")? {
                comments.push(ReviewComment::decode(comment)?);
            }
        }
        let mut threads: HashMap<i64, Vec<&ReviewComment>> = HashMap::new();
        let mut order = Vec::new();
        for comment in &comments {
            let root = comment.in_reply_to.unwrap_or(comment.id);
            let thread = threads.entry(root).or_default();
            if thread.is_empty() {
                order.push(root);
            }
            thread.push(comment);
        }
        let mut list: Vec<ReviewThread> = order
            .into_iter()
            .filter_map(|id| {
                let all = threads.get(&id)?;
                let root = all.iter().find(|it| it.id == id).or_else(|| all.first())?;
                let hunk: Vec<String> = root
                    .diff_hunk
                    .as_deref()
                    .unwrap_or("")
                    .split('\n')
                    .map(str::to_owned)
                    .collect();
                let context = hunk[hunk.len().saturating_sub(4)..].to_vec();
                Some(ReviewThread {
                    id,
                    path: root.path.clone().unwrap_or_default(),
                    line: root.line,
                    context,
                    comments: all
                        .iter()
                        .map(|it| ThreadComment {
                            id: it.id,
                            author: it.user.clone().unwrap_or_else(|| GHOST.to_owned()),
                            body: it.body.clone(),
                            date: it.created_at.as_deref().and_then(json::date),
                        })
                        .collect(),
                    url: address(root.html_url.clone()),
                    side: if root.side.as_deref() == Some("LEFT") {
                        ReviewSide::Left
                    } else {
                        ReviewSide::Right
                    },
                })
            })
            .collect();
        list.sort_by(|a, b| match a.path.cmp(&b.path) {
            Ordering::Equal => a.line.unwrap_or(0).cmp(&b.line.unwrap_or(0)),
            other => other,
        });
        Ok(list)
    }
}

/// `--paginate` prints one JSON array per page, back to back: each page's
/// bytes. A value that isn't an array or an object never ends.
pub fn pages(output: &[u8]) -> Result<Vec<&[u8]>, DecodeError> {
    let mut pages = Vec::new();
    let mut rest = output;
    while let Some(start) = rest.iter().position(|it| !matches!(it, b' ' | b'\n' | b'\r' | b'\t')) {
        rest = &rest[start..];
        let end = end_of_value(rest).ok_or_else(|| json::wrong("unterminated JSON"))?;
        pages.push(&rest[..end]);
        rest = &rest[end..];
    }
    Ok(pages)
}

/// Where the value at `bytes`' start ends, strings and escapes respected.
fn end_of_value(bytes: &[u8]) -> Option<usize> {
    let (mut depth, mut in_string, mut escaped) = (0_i64, false, false);
    for (index, byte) in bytes.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                in_string = false;
            }
        } else {
            match byte {
                b'"' => in_string = true,
                b'[' | b'{' => depth += 1,
                b']' | b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(index + 1);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

struct Comment {
    id: String,
    author: Option<String>,
    body: String,
    created_at: Option<String>,
    url: Option<String>,
}

struct Review {
    id: String,
    author: Option<String>,
    body: String,
    state: Option<String>,
    submitted_at: Option<String>,
}

/// gh's pull request, as decoded: only what Overterm reads.
struct Gh {
    number: i64,
    title: String,
    head: String,
    head_oid: Option<String>,
    cross_repository: Option<bool>,
    state: String,
    draft: Option<bool>,
    url: Option<String>,
    rollup: Vec<Check>,
    base: Option<String>,
    body: Option<String>,
    author: Option<String>,
    additions: Option<i64>,
    deletions: Option<i64>,
    changed_files: Option<i64>,
    comments: Vec<Comment>,
    reviews: Vec<Review>,
    review_decision: Option<String>,
    review_requests: Vec<Option<String>>,
    mergeable: Option<String>,
}

fn decode_comment(value: &Value) -> Decoded<Comment> {
    let it = json::object(value, "a comment")?;
    Ok(Comment {
        id: string(it, "id")?,
        author: optional_login(it, "author")?,
        body: string(it, "body")?,
        created_at: optional_string(it, "createdAt")?,
        url: optional_string(it, "url")?,
    })
}

fn decode_review(value: &Value) -> Decoded<Review> {
    let it = json::object(value, "a review")?;
    Ok(Review {
        id: string(it, "id")?,
        author: optional_login(it, "author")?,
        body: string(it, "body")?,
        state: optional_string(it, "state")?,
        submitted_at: optional_string(it, "submittedAt")?,
    })
}

fn decode_request(value: &Value) -> Decoded<Option<String>> {
    let it: &Map<String, Value> = json::object(value, "a review request")?;
    optional_string(it, "login")
}

impl Gh {
    fn decode(value: &Value) -> Decoded<Gh> {
        let it = json::object(value, "a pull request")?;
        Ok(Gh {
            number: int(it, "number")?,
            title: string(it, "title")?,
            head: string(it, "headRefName")?,
            head_oid: optional_string(it, "headRefOid")?,
            cross_repository: optional_bool(it, "isCrossRepository")?,
            state: string(it, "state")?,
            draft: optional_bool(it, "isDraft")?,
            url: optional_string(it, "url")?,
            rollup: optional_list(it, "statusCheckRollup", rollup_check)?.unwrap_or_default(),
            base: optional_string(it, "baseRefName")?,
            body: optional_string(it, "body")?,
            author: optional_login(it, "author")?,
            additions: optional_int(it, "additions")?,
            deletions: optional_int(it, "deletions")?,
            changed_files: optional_int(it, "changedFiles")?,
            comments: optional_list(it, "comments", decode_comment)?.unwrap_or_default(),
            reviews: optional_list(it, "reviews", decode_review)?.unwrap_or_default(),
            review_decision: optional_string(it, "reviewDecision")?,
            review_requests: optional_list(it, "reviewRequests", decode_request)?
                .unwrap_or_default(),
            mergeable: optional_string(it, "mergeable")?,
        })
    }

    fn summary(&self) -> Summary {
        let state = match self.state.as_str() {
            "MERGED" => State::Merged,
            "CLOSED" => State::Closed,
            _ if self.draft == Some(true) => State::Draft,
            _ => State::Open,
        };
        Summary {
            number: self.number,
            title: self.title.clone(),
            branch: self.head.clone(),
            state,
            url: address(self.url.clone()),
            checks: CheckSummary::of(&self.rollup),
            head_oid: self.head_oid.clone(),
            author: self.author.clone(),
            review_decision: self.review_decision.as_deref().and_then(ReviewDecision::from_raw),
            mergeable: self.mergeable.as_deref().and_then(Mergeable::from_raw),
            review_requested: self.review_requests.iter().flatten().cloned().collect(),
            cross_repository: self.cross_repository.unwrap_or(true),
            base: self.base.clone().filter(|it| !it.is_empty()),
        }
    }
}
