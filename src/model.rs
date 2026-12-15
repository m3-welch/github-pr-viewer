//! Data parsed from `gh` output. Every field is optional or defaulted so that
//! new or missing fields in a future `gh` release never break parsing.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Actor {
    pub login: String,
    #[serde(rename = "is_bot", alias = "isBot")]
    pub is_bot: bool,
}

impl Actor {
    pub fn name(&self) -> &str {
        if self.login.is_empty() {
            "ghost"
        } else {
            &self.login
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Label {
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct IssueComment {
    pub id: String,
    pub author: Option<Actor>,
    pub author_association: String,
    pub body: String,
    pub created_at: String,
    pub is_minimized: bool,
    pub minimized_reason: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Review {
    pub id: String,
    pub author: Option<Actor>,
    pub author_association: String,
    pub body: String,
    pub submitted_at: String,
    /// APPROVED, CHANGES_REQUESTED, COMMENTED, DISMISSED, PENDING
    pub state: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct CommitAuthor {
    pub login: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Commit {
    pub oid: String,
    pub message_headline: String,
    pub message_body: String,
    pub authored_date: String,
    pub committed_date: String,
    pub authors: Vec<CommitAuthor>,
}

impl Commit {
    pub fn short_oid(&self) -> &str {
        &self.oid[..self.oid.len().min(7)]
    }
    pub fn author_name(&self) -> String {
        match self.authors.first() {
            Some(a) if !a.login.is_empty() => a.login.clone(),
            Some(a) if !a.name.is_empty() => a.name.clone(),
            _ => "unknown".into(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    pub additions: u64,
    pub deletions: u64,
}

/// One entry of `statusCheckRollup`: either a CheckRun or a StatusContext.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Check {
    #[serde(rename = "__typename")]
    pub typename: String,
    // CheckRun
    pub name: String,
    pub workflow_name: String,
    pub status: String,
    pub conclusion: String,
    pub details_url: String,
    pub started_at: String,
    pub completed_at: String,
    // StatusContext
    pub context: String,
    pub state: String,
    pub target_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CheckState {
    Success,
    Failure,
    Pending,
    Skipped,
    Neutral,
}

impl Check {
    pub fn display_name(&self) -> String {
        let name = if self.name.is_empty() {
            &self.context
        } else {
            &self.name
        };
        if self.workflow_name.is_empty() {
            name.clone()
        } else {
            format!("{} / {}", self.workflow_name, name)
        }
    }

    pub fn url(&self) -> &str {
        if self.details_url.is_empty() {
            &self.target_url
        } else {
            &self.details_url
        }
    }

    pub fn state(&self) -> CheckState {
        if !self.state.is_empty() && self.typename != "CheckRun" {
            return match self.state.as_str() {
                "SUCCESS" => CheckState::Success,
                "FAILURE" | "ERROR" => CheckState::Failure,
                _ => CheckState::Pending,
            };
        }
        if self.status != "COMPLETED" && !self.status.is_empty() {
            return CheckState::Pending;
        }
        match self.conclusion.as_str() {
            "SUCCESS" => CheckState::Success,
            "SKIPPED" => CheckState::Skipped,
            "NEUTRAL" => CheckState::Neutral,
            "" => CheckState::Pending,
            _ => CheckState::Failure, // FAILURE, CANCELLED, TIMED_OUT, ACTION_REQUIRED, STARTUP_FAILURE, STALE
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct CheckSummary {
    pub success: usize,
    pub failure: usize,
    pub pending: usize,
    pub skipped: usize,
}

impl CheckSummary {
    pub fn of(checks: &[Check]) -> Self {
        let mut s = CheckSummary::default();
        for c in checks {
            match c.state() {
                CheckState::Success => s.success += 1,
                CheckState::Failure => s.failure += 1,
                CheckState::Pending => s.pending += 1,
                CheckState::Skipped | CheckState::Neutral => s.skipped += 1,
            }
        }
        s
    }
    pub fn total(&self) -> usize {
        self.success + self.failure + self.pending + self.skipped
    }
    pub fn overall(&self) -> Option<CheckState> {
        if self.total() == 0 {
            None
        } else if self.failure > 0 {
            Some(CheckState::Failure)
        } else if self.pending > 0 {
            Some(CheckState::Pending)
        } else {
            Some(CheckState::Success)
        }
    }
}

/// A requested reviewer: a user (`login`) or a team (`name`/`slug`).
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct ReviewRequest {
    #[serde(rename = "__typename")]
    pub typename: String,
    pub login: String,
    pub name: String,
    pub slug: String,
}

impl ReviewRequest {
    pub fn display(&self) -> String {
        if !self.login.is_empty() {
            self.login.clone()
        } else if !self.slug.is_empty() {
            format!("@{}", self.slug)
        } else {
            self.name.clone()
        }
    }
}

/// `gh pr view --json <VIEW_FIELDS>`
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub url: String,
    /// OPEN, CLOSED, MERGED
    pub state: String,
    pub is_draft: bool,
    pub author: Option<Actor>,
    pub base_ref_name: String,
    pub head_ref_name: String,
    pub head_ref_oid: String,
    pub created_at: String,
    pub updated_at: String,
    pub merged_at: String,
    pub closed_at: String,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
    /// APPROVED, CHANGES_REQUESTED, REVIEW_REQUIRED or ""
    pub review_decision: String,
    /// MERGEABLE, CONFLICTING, UNKNOWN
    pub mergeable: String,
    /// CLEAN, BLOCKED, BEHIND, DIRTY, DRAFT, HAS_HOOKS, UNKNOWN, UNSTABLE
    pub merge_state_status: String,
    pub labels: Vec<Label>,
    pub assignees: Vec<Actor>,
    pub review_requests: Vec<ReviewRequest>,
    pub latest_reviews: Vec<Review>,
    pub reviews: Vec<Review>,
    pub comments: Vec<IssueComment>,
    pub commits: Vec<Commit>,
    pub files: Vec<ChangedFile>,
    pub status_check_rollup: Vec<Check>,
}

pub const VIEW_FIELDS: &str = "number,title,body,url,state,isDraft,author,baseRefName,headRefName,\
headRefOid,createdAt,updatedAt,mergedAt,closedAt,additions,deletions,changedFiles,reviewDecision,\
mergeable,mergeStateStatus,labels,assignees,reviewRequests,latestReviews,reviews,comments,commits,\
files,statusCheckRollup";

/// `gh pr list --json <LIST_FIELDS>`
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct PrSummary {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub is_draft: bool,
    pub author: Option<Actor>,
    pub head_ref_name: String,
    pub base_ref_name: String,
    pub updated_at: String,
    pub review_decision: String,
    pub additions: u64,
    pub deletions: u64,
    pub labels: Vec<Label>,
    pub status_check_rollup: Vec<Check>,
}

pub const LIST_FIELDS: &str =
    "number,title,state,isDraft,author,headRefName,baseRefName,updatedAt,\
reviewDecision,additions,deletions,labels,statusCheckRollup";

// ---- review threads (GraphQL) ----

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ReviewRef {
    pub id: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ThreadComment {
    pub id: String,
    pub database_id: u64,
    pub author: Option<Actor>,
    pub body: String,
    pub created_at: String,
    pub diff_hunk: String,
    pub pull_request_review: Option<ReviewRef>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ReviewThread {
    pub id: String,
    pub is_resolved: bool,
    pub is_outdated: bool,
    pub path: String,
    pub line: Option<u64>,
    pub start_line: Option<u64>,
    pub original_line: Option<u64>,
    /// LEFT or RIGHT
    pub diff_side: String,
    #[serde(deserialize_with = "nodes")]
    pub comments: Vec<ThreadComment>,
}

impl ReviewThread {
    pub fn display_line(&self) -> Option<u64> {
        self.line.or(self.original_line)
    }
    pub fn location(&self) -> String {
        match (self.start_line, self.display_line()) {
            (Some(s), Some(e)) if s != e => format!("{}:{}-{}", self.path, s, e),
            (_, Some(l)) => format!("{}:{}", self.path, l),
            _ => self.path.clone(),
        }
    }
    pub fn created_at(&self) -> &str {
        self.comments
            .first()
            .map(|c| c.created_at.as_str())
            .unwrap_or("")
    }
    pub fn review_id(&self) -> Option<&str> {
        self.comments
            .first()
            .and_then(|c| c.pull_request_review.as_ref())
            .map(|r| r.id.as_str())
            .filter(|s| !s.is_empty())
    }
}

fn nodes<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either<T> {
        Conn {
            #[serde(default = "Vec::new")]
            nodes: Vec<T>,
        },
        List(Vec<T>),
    }
    Ok(match Option::<Either<T>>::deserialize(d)? {
        Some(Either::Conn { nodes }) => nodes,
        Some(Either::List(v)) => v,
        None => Vec::new(),
    })
}

/// Remove `null` object members recursively so `#[serde(default)]` applies to
/// them (gh prints `null` for unset timestamps, conclusions and so on).
pub fn strip_nulls(v: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match v {
        Value::Object(m) => Value::Object(
            m.into_iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k, strip_nulls(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.into_iter().map(strip_nulls).collect()),
        other => other,
    }
}

/// Parse gh JSON output tolerantly.
pub fn from_json<T: serde::de::DeserializeOwned>(s: &str) -> anyhow::Result<T> {
    let v: serde_json::Value = serde_json::from_str(s.trim())?;
    Ok(serde_json::from_value(strip_nulls(v))?)
}

/// One page of the review-threads GraphQL query.
#[derive(Debug, Default)]
pub struct ThreadPage {
    pub threads: Vec<ReviewThread>,
    pub next_cursor: Option<String>,
}

pub fn parse_thread_page(json: &str) -> anyhow::Result<ThreadPage> {
    let v = strip_nulls(serde_json::from_str(json.trim())?);
    if let Some(errs) = v.get("errors").and_then(|e| e.as_array()) {
        if !errs.is_empty() && v.pointer("/data/repository/pullRequest").is_none() {
            let msg = errs
                .iter()
                .filter_map(|e| e.get("message").and_then(|m| m.as_str()))
                .collect::<Vec<_>>()
                .join("; ");
            anyhow::bail!("GraphQL error: {msg}");
        }
    }
    let rt = v
        .pointer("/data/repository/pullRequest/reviewThreads")
        .ok_or_else(|| anyhow::anyhow!("unexpected GraphQL response: no reviewThreads"))?;
    let threads: Vec<ReviewThread> =
        serde_json::from_value(rt.get("nodes").cloned().unwrap_or_default()).unwrap_or_default();
    let has_next = rt
        .pointer("/pageInfo/hasNextPage")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let next_cursor = if has_next {
        rt.pointer("/pageInfo/endCursor")
            .and_then(|c| c.as_str())
            .map(String::from)
    } else {
        None
    };
    Ok(ThreadPage {
        threads,
        next_cursor,
    })
}

pub const THREADS_QUERY: &str = "query($owner:String!,$name:String!,$number:Int!,$cursor:String){\
repository(owner:$owner,name:$name){pullRequest(number:$number){\
reviewThreads(first:50,after:$cursor){pageInfo{hasNextPage endCursor}\
nodes{id isResolved isOutdated path line startLine originalLine diffSide \
comments(first:100){nodes{id databaseId author{login} body createdAt diffHunk pullRequestReview{id}}}}}}}}";

/// Everything shown for one PR.
#[derive(Debug, Clone, Default, Serialize)]
pub struct PrDetail {
    pub pr: PullRequest,
    pub threads: Vec<ReviewThread>,
    pub diff: String,
    /// Non-fatal problems while loading (for example the diff was too large).
    pub warnings: Vec<String>,
}

/// `owner/name`
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepoId {
    pub owner: String,
    pub name: String,
}

impl RepoId {
    pub fn parse(s: &str) -> Option<RepoId> {
        let s = s.trim().trim_end_matches('/');
        let s = s
            .strip_prefix("https://github.com/")
            .or_else(|| s.strip_prefix("http://github.com/"))
            .or_else(|| s.strip_prefix("github.com/"))
            .unwrap_or(s);
        let mut it = s.split('/');
        let owner = it.next()?.trim();
        let name = it.next()?.trim().trim_end_matches(".git");
        if owner.is_empty() || name.is_empty() {
            return None;
        }
        Some(RepoId {
            owner: owner.into(),
            name: name.into(),
        })
    }
    pub fn full(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

/// Parse `https://github.com/OWNER/REPO/pull/N[/...]`.
pub fn parse_pr_url(url: &str) -> Option<(RepoId, u64)> {
    let rest = url
        .trim()
        .strip_prefix("https://github.com/")
        .or_else(|| url.trim().strip_prefix("http://github.com/"))?;
    let parts: Vec<&str> = rest.split(['/', '?', '#']).collect();
    if parts.len() < 4 || parts[2] != "pull" {
        return None;
    }
    let n: u64 = parts[3].parse().ok()?;
    let repo = RepoId::parse(&format!("{}/{}", parts[0], parts[1]))?;
    Some((repo, n))
}

/// A pull request as a person types or pastes it: a github.com URL,
/// `OWNER/REPO#N`, `#N` or `N`. The repo is `None` when not given.
pub fn parse_pr_ref(s: &str) -> Option<(Option<RepoId>, u64)> {
    let s = s.trim();
    if let Some((r, n)) = parse_pr_url(s) {
        return Some((Some(r), n));
    }
    if let Some((repo, n)) = s.split_once('#') {
        let n = n.trim().parse().ok()?;
        let repo = repo.trim();
        if repo.is_empty() {
            return Some((None, n));
        }
        if repo.contains(char::is_whitespace) || repo.matches('/').count() != 1 {
            return None;
        }
        return Some((Some(RepoId::parse(repo)?), n));
    }
    Some((None, s.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pr_refs() {
        let r = |s| parse_pr_ref(s).map(|(r, n)| (r.map(|r| r.full()), n));
        assert_eq!(
            r(" https://github.com/acme/rocket/pull/42 "),
            Some((Some("acme/rocket".into()), 42))
        );
        assert_eq!(r("octo/cli#7"), Some((Some("octo/cli".into()), 7)));
        assert_eq!(r("#12"), Some((None, 12)));
        assert_eq!(r("12"), Some((None, 12)));
        for bad in [
            "",
            "abc",
            "#",
            "a/b/c#1",
            "octo#1",
            "https://github.com/acme/rocket/issues/4",
        ] {
            assert_eq!(r(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn parses_pr_urls() {
        let (r, n) = parse_pr_url("https://github.com/acme/rocket/pull/42/files#diff-1").unwrap();
        assert_eq!(r.full(), "acme/rocket");
        assert_eq!(n, 42);
        assert!(parse_pr_url("https://github.com/acme/rocket/issues/42").is_none());
        assert!(parse_pr_url("https://example.com/acme/rocket/pull/42").is_none());
    }

    #[test]
    fn repo_id_forms() {
        assert_eq!(RepoId::parse("acme/rocket").unwrap().full(), "acme/rocket");
        assert_eq!(
            RepoId::parse("https://github.com/acme/rocket.git")
                .unwrap()
                .full(),
            "acme/rocket"
        );
        assert!(RepoId::parse("acme").is_none());
    }

    #[test]
    fn check_states() {
        let run = |status: &str, conclusion: &str| Check {
            typename: "CheckRun".into(),
            status: status.into(),
            conclusion: conclusion.into(),
            ..Default::default()
        };
        assert_eq!(run("COMPLETED", "SUCCESS").state(), CheckState::Success);
        assert_eq!(run("IN_PROGRESS", "").state(), CheckState::Pending);
        assert_eq!(run("COMPLETED", "CANCELLED").state(), CheckState::Failure);
        assert_eq!(run("COMPLETED", "SKIPPED").state(), CheckState::Skipped);
        let ctx = Check {
            typename: "StatusContext".into(),
            state: "PENDING".into(),
            ..Default::default()
        };
        assert_eq!(ctx.state(), CheckState::Pending);
    }

    #[test]
    fn thread_page_errors_surface() {
        let err = parse_thread_page(r#"{"errors":[{"message":"Could not resolve"}]}"#)
            .unwrap_err()
            .to_string();
        assert!(err.contains("Could not resolve"));
    }
}
