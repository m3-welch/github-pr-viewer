//! Everything the plugin asks of GitHub goes through the `gh` CLI, via the
//! [`Runner`] trait so tests can substitute canned output.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{anyhow, bail, Context, Result};
use serde_json::json;

use crate::diff::Side;
use crate::model::{
    from_json, parse_thread_page, PrDetail, PrSummary, PullRequest, RepoId, LIST_FIELDS,
    THREADS_QUERY, VIEW_FIELDS,
};

pub trait Runner: Send + Sync {
    /// Run `gh <args>`, optionally feeding `stdin`, and return stdout.
    fn run(&self, args: &[String], stdin: Option<&str>) -> Result<String>;
}

/// Runs the real `gh` binary in `dir`.
pub struct GhCli {
    pub bin: String,
    pub dir: Option<PathBuf>,
}

impl GhCli {
    pub fn new(dir: Option<PathBuf>) -> Self {
        let bin = std::env::var("GHPR_GH")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "gh".into());
        GhCli { bin, dir }
    }
}

impl Runner for GhCli {
    fn run(&self, args: &[String], stdin: Option<&str>) -> Result<String> {
        let mut cmd = Command::new(&self.bin);
        cmd.args(args)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_PAGER", "cat")
            .env("NO_COLOR", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(d) = &self.dir {
            cmd.current_dir(d);
        }
        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                anyhow!(
                    "`{}` not found. Install the GitHub CLI (https://cli.github.com) and run `gh auth login`.",
                    self.bin
                )
            } else {
                anyhow!("could not run {}: {e}", self.bin)
            }
        })?;
        if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
            pipe.write_all(input.as_bytes())?;
        }
        let out = child.wait_with_output()?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let err = if err.is_empty() {
                String::from_utf8_lossy(&out.stdout).trim().to_string()
            } else {
                err
            };
            bail!(
                "gh {}: {}",
                args.first().map(String::as_str).unwrap_or(""),
                err
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

fn s<I: IntoIterator<Item = T>, T: Into<String>>(it: I) -> Vec<String> {
    it.into_iter().map(Into::into).collect()
}

/// Which PRs the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListState {
    Open,
    Closed,
    Merged,
    All,
}

impl ListState {
    pub fn arg(self) -> &'static str {
        match self {
            ListState::Open => "open",
            ListState::Closed => "closed",
            ListState::Merged => "merged",
            ListState::All => "all",
        }
    }
    pub fn next(self) -> Self {
        match self {
            ListState::Open => ListState::Merged,
            ListState::Merged => ListState::Closed,
            ListState::Closed => ListState::All,
            ListState::All => ListState::Open,
        }
    }
}

pub fn resolve_repo(r: &dyn Runner) -> Result<RepoId> {
    let out = r.run(&s(["repo", "view", "--json", "nameWithOwner"]), None)?;
    let v: serde_json::Value = serde_json::from_str(out.trim())?;
    v.get("nameWithOwner")
        .and_then(|n| n.as_str())
        .and_then(RepoId::parse)
        .ok_or_else(|| anyhow!("gh repo view returned no nameWithOwner"))
}

/// The PR for the checked-out branch, if any. Only meaningful when gh runs
/// in the repository's checkout (gh refuses a bare `pr view` with `-R`).
pub fn current_branch_pr(r: &dyn Runner) -> Option<u64> {
    let out = r.run(&s(["pr", "view", "--json", "number"]), None).ok()?;
    let v: serde_json::Value = serde_json::from_str(out.trim()).ok()?;
    v.get("number").and_then(|n| n.as_u64())
}

pub fn list_prs(r: &dyn Runner, repo: &RepoId, state: ListState) -> Result<Vec<PrSummary>> {
    let out = r.run(
        &s([
            "pr",
            "list",
            "-R",
            &repo.full(),
            "--state",
            state.arg(),
            "--limit",
            "100",
            "--json",
            LIST_FIELDS,
        ]),
        None,
    )?;
    from_json(&out)
}

pub fn view_pr(r: &dyn Runner, repo: &RepoId, number: u64) -> Result<PrDetail> {
    let out = r.run(
        &s([
            "pr".to_string(),
            "view".into(),
            number.to_string(),
            "-R".into(),
            repo.full(),
            "--json".into(),
            VIEW_FIELDS.into(),
        ]),
        None,
    )?;
    let pr: PullRequest = from_json(&out).context("parsing gh pr view output")?;
    let mut warnings = Vec::new();

    let threads = match review_threads(r, repo, number) {
        Ok(t) => t,
        Err(e) => {
            warnings.push(format!("review threads unavailable: {e}"));
            Vec::new()
        }
    };
    let diff = match r.run(
        &s([
            "pr".to_string(),
            "diff".into(),
            number.to_string(),
            "-R".into(),
            repo.full(),
            "--color".into(),
            "never".into(),
        ]),
        None,
    ) {
        Ok(d) => d,
        Err(e) => {
            warnings.push(format!("diff unavailable: {e}"));
            String::new()
        }
    };
    Ok(PrDetail {
        pr,
        threads,
        diff,
        warnings,
    })
}

pub fn review_threads(
    r: &dyn Runner,
    repo: &RepoId,
    number: u64,
) -> Result<Vec<crate::model::ReviewThread>> {
    let mut all = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..20 {
        let mut args = s([
            "api".to_string(),
            "graphql".into(),
            "-f".into(),
            format!("query={THREADS_QUERY}"),
            // -f keeps owner/name strings even when they look like numbers.
            "-f".into(),
            format!("owner={}", repo.owner),
            "-f".into(),
            format!("name={}", repo.name),
            "-F".into(),
            format!("number={number}"),
        ]);
        if let Some(c) = &cursor {
            args.push("-f".into());
            args.push(format!("cursor={c}"));
        }
        let page = parse_thread_page(&r.run(&args, None)?)?;
        all.extend(page.threads);
        match page.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    Ok(all)
}

/// Which kind of review `gh pr review` submits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewKind {
    Approve,
    RequestChanges,
    Comment,
}

impl ReviewKind {
    pub fn label(self) -> &'static str {
        match self {
            ReviewKind::Approve => "Approve",
            ReviewKind::RequestChanges => "Request changes",
            ReviewKind::Comment => "Comment",
        }
    }
    pub fn body_required(self) -> bool {
        !matches!(self, ReviewKind::Approve)
    }
}

/// A change the user asked to make on GitHub. Each one is shown in full
/// and confirmed before [`execute`] runs it.
#[derive(Debug, Clone, PartialEq)]
pub enum Write {
    /// A comment on the PR conversation.
    Comment { body: String },
    /// Submit a review.
    Review { kind: ReviewKind, body: String },
    /// A new single-comment review thread on a diff line (or line range).
    LineComment {
        commit_id: String,
        path: String,
        line: u64,
        side: Side,
        start: Option<(u64, Side)>,
        body: String,
    },
    /// Reply to an existing review thread (by the REST id of its first comment).
    Reply { comment_id: u64, body: String },
    /// Resolve or unresolve a review thread (GraphQL node id).
    Resolve { thread_id: String, resolve: bool },
}

impl Write {
    pub fn describe(&self, repo: &RepoId, number: u64) -> String {
        let pr = format!("{}#{}", repo.full(), number);
        match self {
            Write::Comment { .. } => format!("Comment on {pr}"),
            Write::Review { kind, .. } => format!("Submit review on {pr}: {}", kind.label()),
            Write::LineComment {
                path, line, start, ..
            } => match start {
                Some((s, _)) => format!("Comment on {path}:{s}-{line} in {pr}"),
                None => format!("Comment on {path}:{line} in {pr}"),
            },
            Write::Reply { .. } => format!("Reply to review thread in {pr}"),
            Write::Resolve { resolve: true, .. } => format!("Resolve conversation in {pr}"),
            Write::Resolve { resolve: false, .. } => format!("Unresolve conversation in {pr}"),
        }
    }

    pub fn body(&self) -> &str {
        match self {
            Write::Comment { body }
            | Write::Review { body, .. }
            | Write::LineComment { body, .. }
            | Write::Reply { body, .. } => body,
            Write::Resolve { .. } => "",
        }
    }

    /// The gh argv and stdin that perform this write.
    pub fn command(&self, repo: &RepoId, number: u64) -> (Vec<String>, Option<String>) {
        let n = number.to_string();
        let full = repo.full();
        match self {
            Write::Comment { body } => (
                s(["pr", "comment", &n, "-R", &full, "--body-file", "-"]),
                Some(body.clone()),
            ),
            Write::Review { kind, body } => {
                let flag = match kind {
                    ReviewKind::Approve => "--approve",
                    ReviewKind::RequestChanges => "--request-changes",
                    ReviewKind::Comment => "--comment",
                };
                let mut args = s(["pr", "review", &n, "-R", &full, flag]);
                if body.trim().is_empty() {
                    (args, None)
                } else {
                    args.extend(s(["--body-file", "-"]));
                    (args, Some(body.clone()))
                }
            }
            Write::LineComment {
                commit_id,
                path,
                line,
                side,
                start,
                body,
            } => {
                let mut payload = json!({
                    "body": body,
                    "commit_id": commit_id,
                    "path": path,
                    "line": line,
                    "side": side.api(),
                });
                if let Some((sl, ss)) = start {
                    payload["start_line"] = json!(sl);
                    payload["start_side"] = json!(ss.api());
                }
                (
                    s([
                        "api".to_string(),
                        "--method".into(),
                        "POST".into(),
                        format!("repos/{full}/pulls/{n}/comments"),
                        "--input".into(),
                        "-".into(),
                    ]),
                    Some(payload.to_string()),
                )
            }
            Write::Reply { comment_id, body } => (
                s([
                    "api".to_string(),
                    "--method".into(),
                    "POST".into(),
                    format!("repos/{full}/pulls/{n}/comments/{comment_id}/replies"),
                    "--input".into(),
                    "-".into(),
                ]),
                Some(json!({ "body": body }).to_string()),
            ),
            Write::Resolve { thread_id, resolve } => {
                let m = if *resolve {
                    "resolveReviewThread"
                } else {
                    "unresolveReviewThread"
                };
                (
                    s([
                        "api".to_string(),
                        "graphql".into(),
                        "-f".into(),
                        format!(
                            "query=mutation($id:ID!){{{m}(input:{{threadId:$id}}){{thread{{id isResolved}}}}}}"
                        ),
                        "-f".into(),
                        format!("id={thread_id}"),
                    ]),
                    None,
                )
            }
        }
    }
}

pub fn execute(r: &dyn Runner, repo: &RepoId, number: u64, w: &Write) -> Result<()> {
    if w.body().trim().is_empty() {
        match w {
            Write::Resolve { .. } => {}
            Write::Review { kind, .. } if !kind.body_required() => {}
            _ => bail!("the comment is empty"),
        }
    }
    let (args, stdin) = w.command(repo, number);
    let out = r.run(&args, stdin.as_deref())?;
    // GraphQL mutations report errors with exit status 0 on some gh versions.
    if matches!(w, Write::Resolve { .. }) {
        let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap_or_default();
        if let Some(e) = v
            .get("errors")
            .and_then(|e| e.as_array())
            .filter(|e| !e.is_empty())
        {
            bail!(
                "{}",
                e[0].get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("GraphQL error")
            );
        }
    }
    Ok(())
}

/// Open the PR in the browser.
pub fn open_in_browser(r: &dyn Runner, repo: &RepoId, number: u64) -> Result<()> {
    r.run(
        &s([
            "pr".to_string(),
            "view".into(),
            number.to_string(),
            "-R".into(),
            repo.full(),
            "--web".into(),
        ]),
        None,
    )
    .map(|_| ())
}

#[cfg(test)]
pub mod stub {
    use super::*;
    use std::sync::Mutex;

    /// Answers by the first rule whose needle appears in the joined argv.
    pub struct Stub {
        pub rules: Vec<(String, Result<String, String>)>,
        pub calls: Mutex<Vec<(Vec<String>, Option<String>)>>,
    }

    impl Stub {
        pub fn new(rules: Vec<(&str, Result<&str, &str>)>) -> Self {
            Stub {
                rules: rules
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v.map(String::from).map_err(String::from)))
                    .collect(),
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    impl Runner for Stub {
        fn run(&self, args: &[String], stdin: Option<&str>) -> Result<String> {
            self.calls
                .lock()
                .unwrap()
                .push((args.to_vec(), stdin.map(String::from)));
            let joined = args.join(" ");
            for (needle, out) in &self.rules {
                if joined.contains(needle.as_str()) {
                    return out.clone().map_err(|e| anyhow!(e));
                }
            }
            bail!("stub: no rule for `gh {joined}`")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::stub::Stub;
    use super::*;

    fn repo() -> RepoId {
        RepoId::parse("acme/rocket").unwrap()
    }

    #[test]
    fn line_comment_payload() {
        let w = Write::LineComment {
            commit_id: "abc".into(),
            path: "src/lib.rs".into(),
            line: 12,
            side: Side::Right,
            start: Some((10, Side::Right)),
            body: "nit: \"quote\"".into(),
        };
        let (args, stdin) = w.command(&repo(), 7);
        assert_eq!(
            args,
            vec![
                "api",
                "--method",
                "POST",
                "repos/acme/rocket/pulls/7/comments",
                "--input",
                "-"
            ]
        );
        let v: serde_json::Value = serde_json::from_str(&stdin.unwrap()).unwrap();
        assert_eq!(v["line"], 12);
        assert_eq!(v["side"], "RIGHT");
        assert_eq!(v["start_line"], 10);
        assert_eq!(v["body"], "nit: \"quote\"");
        assert_eq!(v["commit_id"], "abc");
    }

    #[test]
    fn approve_without_body_sends_no_body_flag() {
        let w = Write::Review {
            kind: ReviewKind::Approve,
            body: "  ".into(),
        };
        let (args, stdin) = w.command(&repo(), 7);
        assert_eq!(
            args,
            vec!["pr", "review", "7", "-R", "acme/rocket", "--approve"]
        );
        assert!(stdin.is_none());
    }

    #[test]
    fn empty_comment_is_refused_before_running_gh() {
        let stub = Stub::new(vec![]);
        let err = execute(&stub, &repo(), 7, &Write::Comment { body: " \n".into() }).unwrap_err();
        assert!(err.to_string().contains("empty"));
        assert!(stub.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn comment_goes_through_stdin() {
        let stub = Stub::new(vec![("pr comment", Ok(""))]);
        execute(
            &stub,
            &repo(),
            7,
            &Write::Comment {
                body: "LGTM; $HOME `x`".into(),
            },
        )
        .unwrap();
        let calls = stub.calls.lock().unwrap();
        assert_eq!(
            calls[0].0,
            vec![
                "pr",
                "comment",
                "7",
                "-R",
                "acme/rocket",
                "--body-file",
                "-"
            ]
        );
        assert_eq!(calls[0].1.as_deref(), Some("LGTM; $HOME `x`"));
    }

    #[test]
    fn resolve_graphql_errors_are_reported() {
        let stub = Stub::new(vec![("graphql", Ok(r#"{"errors":[{"message":"nope"}]}"#))]);
        let err = execute(
            &stub,
            &repo(),
            7,
            &Write::Resolve {
                thread_id: "T1".into(),
                resolve: true,
            },
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "nope");
    }

    #[test]
    fn gh_errors_propagate() {
        let stub = Stub::new(vec![("pr list", Err("HTTP 404: Not Found"))]);
        let err = list_prs(&stub, &repo(), ListState::Open).unwrap_err();
        assert!(err.to_string().contains("404"));
    }

    #[test]
    fn thread_pagination_follows_cursor() {
        let p1 = r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"pageInfo":{"hasNextPage":true,"endCursor":"C1"},"nodes":[{"id":"T1","path":"a","comments":{"nodes":[]}}]}}}}}"#;
        let p2 = r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"pageInfo":{"hasNextPage":false,"endCursor":null},"nodes":[{"id":"T2","path":"b","comments":{"nodes":[]}}]}}}}}"#;
        let stub = Stub::new(vec![("cursor=C1", Ok(p2)), ("graphql", Ok(p1))]);
        let threads = review_threads(&stub, &repo(), 7).unwrap();
        assert_eq!(
            threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["T1", "T2"]
        );
    }
}
