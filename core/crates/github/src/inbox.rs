//! The cross-repository pull request inbox (Swift's `PullRequestInbox`,
//! `PullRequestInboxRow`, `PullRequestInboxSeen`): what awaits your review,
//! your own pull requests, what mentions or is assigned to you — across every
//! repository, in one `gh api graphql` call of four aliased searches; the
//! answer's rows, and which are unread since you last looked.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value};

use crate::json::{
    self, DecodeError, Decoded, address, optional_bool, optional_int, optional_string,
};
use crate::pull_request::{GHOST, Mergeable, ReviewDecision};

/// Why a pull request is in the inbox; a row can be there for several. In
/// the order the inbox lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    ReviewRequested,
    Authored,
    Mentioned,
    Assigned,
}

impl Reason {
    pub const ALL: [Reason; 4] =
        [Reason::ReviewRequested, Reason::Authored, Reason::Mentioned, Reason::Assigned];

    /// Swift's raw value.
    pub fn name(self) -> &'static str {
        match self {
            Reason::ReviewRequested => "reviewRequested",
            Reason::Authored => "authored",
            Reason::Mentioned => "mentioned",
            Reason::Assigned => "assigned",
        }
    }

    /// The search's alias in the query.
    pub fn alias(self) -> &'static str {
        match self {
            Reason::ReviewRequested => "review",
            Reason::Authored => "mine",
            Reason::Mentioned => "mentioned",
            Reason::Assigned => "assigned",
        }
    }

    /// GitHub's qualifier: `review-requested:@me` counts a team of yours
    /// asked, not only you by name.
    pub fn qualifier(self) -> &'static str {
        match self {
            Reason::ReviewRequested => "review-requested:@me",
            Reason::Authored => "author:@me",
            Reason::Mentioned => "mentions:@me",
            Reason::Assigned => "assignee:@me",
        }
    }

    pub fn said(self) -> &'static str {
        match self {
            Reason::ReviewRequested => "Review requested",
            Reason::Authored => "Yours",
            Reason::Mentioned => "Mentioned",
            Reason::Assigned => "Assigned",
        }
    }
}

/// Where it looks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    All,
    /// `owner/name`s.
    Repositories(Vec<String>),
    Organizations(Vec<String>),
}

/// `CharacterSet.whitespaces`: spaces and tabs, no line ends.
fn is_blank(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn unique(names: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    names.into_iter().filter(|it| seen.insert(it.to_lowercase())).collect()
}

impl Scope {
    /// From the settings' words (`general.prInboxScope`,
    /// `general.prInboxOrgs`) and the open checkouts' repositories.
    pub fn from(setting: &str, organizations: &[String], checkouts: &[String]) -> Scope {
        match setting {
            "checkouts" => Scope::Repositories(checkouts.to_vec()),
            "orgs" => Scope::Organizations(organizations.to_vec()),
            _ => Scope::All,
        }
    }

    /// The search qualifiers it adds; none when it can't ask anything. A
    /// name that isn't GitHub's shape is left out, never put in a query.
    pub fn qualifiers(&self) -> Option<String> {
        let (names, prefix): (Vec<String>, &str) = match self {
            Scope::All => return Some(String::new()),
            Scope::Repositories(names) => {
                (unique(names.iter().filter(|it| is_repository(it)).cloned().collect()), "repo:")
            }
            Scope::Organizations(names) => (
                unique(
                    names
                        .iter()
                        .map(|it| it.trim_matches(is_blank).to_owned())
                        .filter(|it| is_owner(it))
                        .collect(),
                ),
                "org:",
            ),
        };
        (!names.is_empty())
            .then(|| names.iter().map(|it| format!("{prefix}{it}")).collect::<Vec<_>>().join(" "))
    }

    /// Said in the page's header.
    pub fn said(&self) -> String {
        match self {
            Scope::All => "all of GitHub".to_owned(),
            Scope::Repositories(names) if names.is_empty() => {
                "the open checkouts' repositories (none)".to_owned()
            }
            Scope::Repositories(names) => format!(
                "the open checkouts' {} repositor{}",
                names.len(),
                if names.len() == 1 { "y" } else { "ies" }
            ),
            Scope::Organizations(names) if names.is_empty() => {
                "the organisations listed (none)".to_owned()
            }
            Scope::Organizations(names) => names.join(", "),
        }
    }

    /// Why nothing is asked, when it isn't.
    pub fn nothing_to_ask(&self) -> Option<&'static str> {
        if self.qualifiers().is_some() {
            return None;
        }
        match self {
            Scope::All => None,
            Scope::Repositories(_) => Some(
                "No open checkout has a GitHub remote: open a tab in one, or widen the inbox in Settings ▸ General.",
            ),
            Scope::Organizations(_) => Some(
                "No organisation is listed for the inbox: add one in Settings ▸ General ▸ Pull Requests.",
            ),
        }
    }
}

/// An owner (user or organisation) as GitHub allows it.
pub fn is_owner(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 39
        && !name.starts_with('-')
        && name.chars().all(|it| it.is_ascii_alphanumeric() || it == '-')
}

/// `owner/name`, each part GitHub's shape.
pub fn is_repository(name: &str) -> bool {
    let parts: Vec<&str> = name.split('/').collect();
    let [owner, repository] = parts.as_slice() else { return false };
    is_owner(owner)
        && !repository.is_empty()
        && repository.chars().count() <= 100
        && *repository != "."
        && *repository != ".."
        && repository.chars().all(|it| it.is_ascii_alphanumeric() || "-_.".contains(it))
}

/// Rows each search returns at most; GitHub's own cap is 100.
pub const PER_SEARCH: usize = 50;

/// The one query: the viewer, then a search a reason.
pub fn query() -> String {
    let searches: Vec<String> = Reason::ALL
        .iter()
        .map(|reason| {
            format!(
                "  {alias}: search(type: ISSUE, query: ${alias}, first: {PER_SEARCH}) {{ issueCount nodes {{ ...inboxPullRequest }} }}",
                alias = reason.alias()
            )
        })
        .collect();
    let variables: Vec<String> =
        Reason::ALL.iter().map(|it| format!("${}: String!", it.alias())).collect();
    format!(
        "query PullRequestInbox({}) {{\n  viewer {{ login }}\n{}\n}}\nfragment inboxPullRequest on PullRequest {{\n  id number title url isDraft updatedAt headRefName isCrossRepository\n  repository {{ nameWithOwner }}\n  author {{ login }}\n  reviewDecision mergeable mergeStateStatus\n  commits(last: 1) {{ nodes {{ commit {{ statusCheckRollup {{ state }} }} }} }}\n}}",
        variables.join(", "),
        searches.join("\n")
    )
}

/// One search's words: open pull requests for the reason, in the scope,
/// newest change first.
pub fn search(reason: Reason, qualifiers: &str) -> String {
    let mut words = vec!["is:pr", "is:open", "archived:false", reason.qualifier()];
    if !qualifiers.is_empty() {
        words.push(qualifiers);
    }
    words.push("sort:updated-desc");
    words.join(" ")
}

/// `gh`'s arguments for the whole inbox — one call; none when the scope
/// asks nothing.
pub fn arguments(scope: &Scope) -> Option<Vec<String>> {
    let qualifiers = scope.qualifiers()?;
    let mut arguments = vec![
        "api".to_owned(),
        "graphql".to_owned(),
        // mergeStateStatus (blocked, behind) is behind GitHub's preview header.
        "-H".to_owned(),
        "Accept: application/vnd.github.merge-info-preview+json".to_owned(),
        "-f".to_owned(),
        format!("query={}", query()),
    ];
    for reason in Reason::ALL {
        arguments.push("-f".to_owned());
        arguments.push(format!("{}={}", reason.alias(), search(reason, &qualifiers)));
    }
    Some(arguments)
}

/// A pull request's CI, from its head commit's rollup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ci {
    Passing,
    Failing,
    Pending,
    None,
}

impl Ci {
    fn of(rollup: Option<&str>) -> Ci {
        match rollup {
            Some("SUCCESS") => Ci::Passing,
            Some("FAILURE" | "ERROR") => Ci::Failing,
            Some("PENDING" | "EXPECTED") => Ci::Pending,
            _ => Ci::None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Ci::Passing => "passing",
            Ci::Failing => "failing",
            Ci::Pending => "pending",
            Ci::None => "none",
        }
    }

    pub fn said(self) -> &'static str {
        match self {
            Ci::Passing => "Passing",
            Ci::Failing => "Failing",
            Ci::Pending => "Running",
            Ci::None => "—",
        }
    }
}

/// One pull request of the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// GitHub's node id: what "last looked" is kept by.
    pub id: String,
    /// `owner/name`.
    pub repository: String,
    pub number: i64,
    pub title: String,
    pub author: String,
    pub url: Option<String>,
    pub is_draft: bool,
    /// GitHub's `updatedAt`, as it said it.
    pub updated_at: String,
    pub review_decision: Option<ReviewDecision>,
    pub ci: Ci,
    pub mergeable: Option<Mergeable>,
    /// `mergeStateStatus`: BLOCKED, BEHIND, CLEAN, DIRTY, UNSTABLE…
    pub merge_state: Option<String>,
    /// Its head branch.
    pub branch: String,
    pub cross_repository: bool,
    pub reasons: BTreeSet<Reason>,
}

impl Row {
    /// Seconds since 1970; the earliest of all when it isn't a date.
    fn updated(&self) -> i64 {
        json::date(&self.updated_at).unwrap_or(i64::MIN)
    }

    /// Its first reason: the group it is listed in.
    pub fn section(&self) -> Reason {
        self.reasons.first().copied().unwrap_or(Reason::Mentioned)
    }

    /// The reasons, in order, as words.
    pub fn why(&self) -> String {
        self.reasons.iter().map(|it| it.said()).collect::<Vec<_>>().join(", ")
    }

    pub fn review_said(&self) -> &'static str {
        match self.review_decision {
            Some(ReviewDecision::Approved) => "Approved",
            Some(ReviewDecision::ChangesRequested) => "Changes requested",
            Some(ReviewDecision::ReviewRequired) => "Review required",
            None => "—",
        }
    }

    pub fn mergeable_said(&self) -> &'static str {
        match self.mergeable {
            Some(Mergeable::Mergeable) => "Yes",
            Some(Mergeable::Conflicting) => "Conflicts",
            Some(Mergeable::Unknown) | None => "—",
        }
    }

    /// Where it stands, one phrase — what "which of mine are blocked,
    /// failing or ready" asks.
    pub fn standing(&self) -> &'static str {
        let state = self.merge_state.as_deref();
        if self.is_draft {
            return "Draft";
        }
        if self.mergeable == Some(Mergeable::Conflicting) {
            return "Conflicts";
        }
        if self.ci == Ci::Failing {
            return "CI failing";
        }
        if self.review_decision == Some(ReviewDecision::ChangesRequested) {
            return "Changes requested";
        }
        if self.review_decision == Some(ReviewDecision::Approved)
            && self.mergeable == Some(Mergeable::Mergeable)
            && self.ci != Ci::Pending
            && state != Some("BLOCKED")
            && state != Some("BEHIND")
        {
            return "Ready to merge";
        }
        if state == Some("BEHIND") {
            return "Behind its base";
        }
        if state == Some("BLOCKED") {
            return if self.review_decision == Some(ReviewDecision::ReviewRequired) {
                "Waiting for review"
            } else {
                "Blocked"
            };
        }
        if self.ci == Ci::Pending {
            return "CI running";
        }
        if self.review_decision == Some(ReviewDecision::ReviewRequired) {
            return "Waiting for review";
        }
        "Open"
    }

    /// Something stands in its way.
    pub fn is_blocked(&self) -> bool {
        matches!(
            self.standing(),
            "Conflicts" | "CI failing" | "Changes requested" | "Blocked" | "Behind its base"
        )
    }

    /// What a screen reader and the scenarios read.
    pub fn said(&self, unread: bool) -> String {
        let mut parts = vec![
            format!("{} #{}", self.repository, self.number),
            self.title.clone(),
            format!("by {}", self.author),
            self.why(),
            self.standing().to_owned(),
        ];
        if self.review_decision.is_some() {
            parts.push(format!("review: {}", self.review_said().to_lowercase()));
        }
        if self.ci != Ci::None {
            parts.push(format!("CI {}", self.ci.said().to_lowercase()));
        }
        if unread {
            parts.push("unread".to_owned());
        }
        parts.join(", ")
    }
}

/// What one answer says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub viewer: Option<String>,
    pub rows: Vec<Row>,
    /// Searches that matched more than they returned.
    pub truncated: Vec<Reason>,
}

/// Why the answer has no rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxError {
    /// It isn't GitHub's JSON.
    Decode(DecodeError),
    /// GitHub said why: its errors' messages.
    GraphQl(String),
}

/// An optional object field.
fn optional_object<'a>(
    object: &'a Map<String, Value>,
    key: &str,
) -> Decoded<Option<&'a Map<String, Value>>> {
    json::present(object, key).map(|it| json::object(it, key)).transpose()
}

fn decode_node(value: &Value, reason: Reason) -> Decoded<Option<Row>> {
    if value.is_null() {
        return Ok(None);
    }
    let node = json::object(value, "a node")?;
    let text = |key: &str| optional_string(node, key);
    let inner = |key: &str, field: &str| -> Decoded<Option<String>> {
        optional_object(node, key)?.map_or(Ok(None), |it| optional_string(it, field))
    };
    let (id, number, title, url) =
        (text("id")?, optional_int(node, "number")?, text("title")?, text("url")?);
    let (draft, updated_at, branch) =
        (optional_bool(node, "isDraft")?, text("updatedAt")?, text("headRefName")?);
    let cross_repository = optional_bool(node, "isCrossRepository")?;
    let (repository, author) = (inner("repository", "nameWithOwner")?, inner("author", "login")?);
    let (decision, mergeable, merge_state) =
        (text("reviewDecision")?, text("mergeable")?, text("mergeStateStatus")?);
    let mut rollup = None;
    if let Some(commits) = optional_object(node, "commits")? {
        let nodes = match json::present(commits, "nodes") {
            None => Vec::new(),
            Some(nodes) => json::array(nodes, "nodes")?
                .iter()
                .map(|it| -> Decoded<Option<String>> {
                    if it.is_null() {
                        return Ok(None);
                    }
                    let commit_node = json::object(it, "a commit node")?;
                    let Some(commit) = optional_object(commit_node, "commit")? else {
                        return Ok(None);
                    };
                    let Some(check) = optional_object(commit, "statusCheckRollup")? else {
                        return Ok(None);
                    };
                    optional_string(check, "state")
                })
                .collect::<Decoded<Vec<_>>>()?,
        };
        rollup = nodes.into_iter().last().flatten();
    }
    let (Some(id), Some(number), Some(repository), Some(updated_at)) =
        (id, number, repository, updated_at)
    else {
        return Ok(None);
    };
    Ok(Some(Row {
        id,
        repository,
        number,
        title: title.unwrap_or_default(),
        author: author.unwrap_or_else(|| GHOST.to_owned()),
        url: address(url),
        is_draft: draft.unwrap_or(false),
        updated_at,
        review_decision: decision.as_deref().and_then(ReviewDecision::from_raw),
        ci: Ci::of(rollup.as_deref()),
        mergeable: mergeable.as_deref().and_then(Mergeable::from_raw),
        merge_state,
        branch: branch.unwrap_or_default(),
        cross_repository: cross_repository.unwrap_or(true),
        reasons: BTreeSet::from([reason]),
    }))
}

/// The answer, as rows: each pull request once with every reason it came
/// for, review first, then yours, then the rest — each newest change first.
pub fn parse(output: &[u8]) -> Result<Answer, InboxError> {
    let value = json::parse(output).map_err(InboxError::Decode)?;
    let answer = json::object(&value, "an answer").map_err(InboxError::Decode)?;
    let decoded = (|| -> Decoded<Result<Answer, String>> {
        let errors = match json::present(answer, "errors") {
            None => None,
            Some(errors) => Some(
                json::array(errors, "errors")?
                    .iter()
                    .map(|it| optional_string(json::object(it, "an error")?, "message"))
                    .collect::<Decoded<Vec<_>>>()?,
            ),
        };
        let Some(body) = optional_object(answer, "data")? else {
            return Ok(Err(errors.map_or("GitHub's answer had no data.".to_owned(), |it| {
                it.into_iter().flatten().collect::<Vec<_>>().join(" ")
            })));
        };
        let viewer =
            optional_object(body, "viewer")?.map_or(Ok(None), |it| optional_string(it, "login"))?;
        let mut by_id: HashMap<String, Row> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        let mut truncated = Vec::new();
        let mut searches = Vec::new();
        for reason in Reason::ALL {
            let Some(search) = optional_object(body, reason.alias())? else { continue };
            let count = optional_int(search, "issueCount")?;
            let nodes = match json::present(search, "nodes") {
                None => Vec::new(),
                Some(nodes) => json::array(nodes, "nodes")?
                    .iter()
                    .map(|it| decode_node(it, reason))
                    .collect::<Decoded<Vec<_>>>()?,
            };
            searches.push((reason, count, nodes));
        }
        for (reason, count, nodes) in searches {
            if count.unwrap_or(0) > nodes.len() as i64 {
                truncated.push(reason);
            }
            for row in nodes.into_iter().flatten() {
                match by_id.get_mut(&row.id) {
                    Some(existing) => {
                        existing.reasons.insert(reason);
                    }
                    None => {
                        order.push(row.id.clone());
                        by_id.insert(row.id.clone(), row);
                    }
                }
            }
        }
        let rows: Vec<Row> = order.iter().filter_map(|id| by_id.remove(id)).collect();
        Ok(Ok(Answer { viewer, rows: sorted(rows), truncated }))
    })()
    .map_err(InboxError::Decode)?;
    decoded.map_err(InboxError::GraphQl)
}

/// Review first, then yours, then mentioned or assigned; each newest change
/// first.
pub fn sorted(rows: Vec<Row>) -> Vec<Row> {
    let mut rows = rows;
    rows.sort_by(|a, b| a.section().cmp(&b.section()).then_with(|| b.updated().cmp(&a.updated())));
    rows
}

/// When you last looked at each pull request: its id and the `updatedAt` it
/// had then — nothing of its content.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    pub seen: BTreeMap<String, String>,
}

/// The most kept: the oldest looked-at go first.
pub const SEEN_AT_MOST: usize = 2000;

impl Seen {
    /// Never looked at, or changed since.
    pub fn is_unread(&self, row: &Row) -> bool {
        let Some(looked) = self.seen.get(&row.id) else { return true };
        match (json::date(looked), json::date(&row.updated_at)) {
            (Some(then), Some(now)) => now > then,
            _ => *looked != row.updated_at,
        }
    }

    pub fn look_at(&mut self, rows: &[Row]) {
        for row in rows {
            self.seen.insert(row.id.clone(), row.updated_at.clone());
        }
        if self.seen.len() <= SEEN_AT_MOST {
            return;
        }
        let mut kept: Vec<(String, String)> = std::mem::take(&mut self.seen).into_iter().collect();
        kept.sort_by_key(|(_, updated)| std::cmp::Reverse(json::date(updated).unwrap_or(i64::MIN)));
        self.seen = kept.into_iter().take(SEEN_AT_MOST).collect();
    }

    /// The file's bytes: `{"seen":{…}}`, keys sorted.
    pub fn encoded(&self) -> String {
        let seen: Map<String, Value> = self
            .seen
            .iter()
            .map(|(id, updated)| (id.clone(), Value::String(updated.clone())))
            .collect();
        let mut object = Map::new();
        object.insert("seen".to_owned(), Value::Object(seen));
        // Foundation's encoder writes a slash escaped.
        Value::Object(object).to_string().replace('/', "\\/")
    }

    /// And back; a file that doesn't parse is none.
    pub fn decoded(bytes: Option<&[u8]>) -> Seen {
        let read = || -> Option<Seen> {
            let value = json::parse(bytes?).ok()?;
            let seen = value.as_object()?.get("seen")?.as_object()?;
            let seen = seen
                .iter()
                .map(|(id, it)| Some((id.clone(), it.as_str()?.to_owned())))
                .collect::<Option<_>>()?;
            Some(Seen { seen })
        };
        read().unwrap_or_default()
    }
}
