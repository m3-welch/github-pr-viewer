//! `--demo`: canned data from tests/fixtures, so the UI can be tried (and
//! screenshotted) without gh or network. Writes are accepted and dropped.

use anyhow::{bail, Result};

use crate::gh::Runner;

pub const PR_LIST: &str = include_str!("../tests/fixtures/pr_list.json");
pub const PR_VIEW: &str = include_str!("../tests/fixtures/pr_view.json");
pub const THREADS: &str = include_str!("../tests/fixtures/review_threads.json");
pub const DIFF: &str = include_str!("../tests/fixtures/pr.diff");
pub const NOW: &str = "2026-12-14T12:00:00Z";

pub struct DemoRunner;

impl Runner for DemoRunner {
    fn run(&self, args: &[String], _stdin: Option<&str>) -> Result<String> {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        match a.as_slice() {
            ["repo", "view", ..] => Ok(r#"{"nameWithOwner":"acme/rocket"}"#.into()),
            ["pr", "list", ..] => Ok(PR_LIST.into()),
            ["pr", "view", "--json", ..] => Ok(r#"{"number":42}"#.into()),
            ["pr", "view", n, ..] if a.contains(&"--web") => {
                bail!("demo mode: would open PR #{n} in the browser")
            }
            ["pr", "view", "42", ..] => Ok(PR_VIEW.into()),
            ["pr", "view", n, ..] => bail!("demo mode only has PR #42 (asked for #{n})"),
            ["pr", "diff", ..] => Ok(DIFF.into()),
            ["api", "graphql", ..] if a.iter().any(|x| x.contains("mutation")) => {
                Ok(r#"{"data":{}}"#.into())
            }
            ["api", "graphql", ..] => Ok(THREADS.into()),
            ["pr", "comment", ..] | ["pr", "review", ..] | ["api", "--method", "POST", ..] => {
                Ok(String::new())
            }
            _ => bail!("demo mode has no answer for `gh {}`", a.join(" ")),
        }
    }
}
