//! Runs the built binary against a fake `herdr` and a fake `gh` (shell
//! scripts that log their argv), so no real herdr or GitHub is needed.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_gh-pr-viewer");

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ghpr-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    // The real path: on macOS the temp dir is under /var, a symlink to
    // /private/var, and a child shell's $PWD reports the resolved path.
    fs::canonicalize(&d).unwrap()
}

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, format!("#!/bin/sh\n{body}")).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn run(envs: &[(&str, &str)], args: &[&str]) -> Output {
    let mut c = Command::new(BIN);
    c.args(args);
    for v in [
        "HERDR_ENV",
        "HERDR_PLUGIN_CONTEXT_JSON",
        "HERDR_PLUGIN_ACTION_ID",
        "HERDR_PLUGIN_CLICKED_URL",
        "GHPR_URL",
        "GHPR_DIR",
        "FAKE_BRANCH_PR",
    ] {
        c.env_remove(v);
    }
    for (k, v) in envs {
        c.env(k, v);
    }
    c.output().unwrap()
}

fn fake_herdr(dir: &Path) -> (PathBuf, PathBuf) {
    let log = dir.join("herdr.log");
    let bin = script(
        dir,
        "herdr",
        &format!("printf '%s\\n' \"$@\" > '{}'\n", log.display()),
    );
    (bin, log)
}

#[test]
fn open_action_splits_beside_the_focused_pane() {
    let d = tmpdir("open");
    let (herdr, log) = fake_herdr(&d);
    let ctx = r#"{"focused_pane_id":"p_7","focused_pane_cwd":"/src/proj","workspace_cwd":"/src","worktree":null}"#;
    let out = run(
        &[
            ("HERDR_BIN_PATH", herdr.to_str().unwrap()),
            ("HERDR_PLUGIN_ID", "m3-welch.github-pr-viewer"),
            ("HERDR_PLUGIN_CONTEXT_JSON", ctx),
        ],
        &["--action", "open"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let args: Vec<String> = fs::read_to_string(log)
        .unwrap()
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(
        args,
        [
            "plugin",
            "pane",
            "open",
            "--plugin",
            "m3-welch.github-pr-viewer",
            "--entrypoint",
            "viewer",
            "--placement",
            "split",
            "--direction",
            "right",
            "--target-pane",
            "p_7",
            "--cwd",
            "/src/proj",
            "--env",
            "GHPR_DIR=/src/proj",
            "--focus"
        ]
    );
}

#[test]
fn action_id_comes_from_the_environment_too() {
    let d = tmpdir("envaction");
    let (herdr, log) = fake_herdr(&d);
    let out = run(
        &[
            ("HERDR_BIN_PATH", herdr.to_str().unwrap()),
            ("HERDR_PLUGIN_ACTION_ID", "open-popup"),
        ],
        &[],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let args = fs::read_to_string(log).unwrap();
    assert!(args.contains("viewer-popup"));
    assert!(!args.contains("--cwd"), "no context, no cwd");
}

#[test]
fn link_click_opens_that_pull_request() {
    let d = tmpdir("url");
    let (herdr, log) = fake_herdr(&d);
    let url = "https://github.com/acme/rocket/pull/42/files";
    let out = run(
        &[
            ("HERDR_BIN_PATH", herdr.to_str().unwrap()),
            (
                "HERDR_PLUGIN_CONTEXT_JSON",
                &format!(r#"{{"clicked_url":"{url}","invocation_source":"link_click"}}"#),
            ),
        ],
        &["--action", "open-url"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(fs::read_to_string(log)
        .unwrap()
        .contains(&format!("GHPR_URL={url}")));
}

#[test]
fn action_errors_are_reported() {
    let d = tmpdir("fail");
    let herdr = script(&d, "herdr", "echo 'plugin is not linked' >&2\nexit 3\n");
    let out = run(
        &[("HERDR_BIN_PATH", herdr.to_str().unwrap())],
        &["--action", "open"],
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("plugin is not linked"));

    let out = run(
        &[(
            "HERDR_PLUGIN_CLICKED_URL",
            "https://github.com/a/b/issues/1",
        )],
        &["--action", "open-url"],
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not a GitHub pull request URL"));

    let out = run(&[], &["--action", "nope"]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown action"));
}

fn fake_gh(dir: &Path) -> PathBuf {
    let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let log = dir.join("gh.log");
    script(
        dir,
        "gh",
        &format!(
            r#"echo "$PWD :: $*" >> '{log}'
case "$*" in
  "repo view"*) echo '{{"nameWithOwner":"acme/rocket"}}' ;;
  "pr list"*) cat '{fx}/pr_list.json' ;;
  "pr view --json number")
    # The checked-out branch's PR: FAKE_BRANCH_PR, or none.
    if [ -n "$FAKE_BRANCH_PR" ]; then echo "{{\"number\":$FAKE_BRANCH_PR}}"
    else echo 'no pull requests found for branch "main"' >&2; exit 1; fi ;;
  "pr view 42"*) cat '{fx}/pr_view.json' ;;
  "pr diff 42"*) cat '{fx}/pr.diff' ;;
  "api graphql"*) cat '{fx}/review_threads.json' ;;
  *) echo "fake gh: unexpected $*" >&2; exit 1 ;;
esac
"#,
            log = log.display(),
            fx = fx.display()
        ),
    )
}

#[test]
fn dump_lists_prs_through_gh_in_the_project_dir() {
    let d = tmpdir("dumplist");
    let gh = fake_gh(&d);
    let proj = d.join("proj");
    fs::create_dir_all(&proj).unwrap();
    let out = run(
        &[
            ("GHPR_GH", gh.to_str().unwrap()),
            ("GHPR_DIR", proj.to_str().unwrap()),
        ],
        &["--dump"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(
        s.contains("#42     CHANGES_REQUESTED Retry failed requests"),
        "{s}"
    );
    assert!(
        out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let log = fs::read_to_string(d.join("gh.log")).unwrap();
    assert!(
        log.lines()
            .all(|l| l.starts_with(&format!("{} ::", proj.display()))),
        "{log}"
    );
}

#[test]
fn dump_pr_from_url() {
    let d = tmpdir("dumppr");
    let gh = fake_gh(&d);
    let out = run(
        &[
            ("GHPR_GH", gh.to_str().unwrap()),
            ("GHPR_DIR", d.to_str().unwrap()),
        ],
        &["--dump", "https://github.com/acme/rocket/pull/42"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(
        s.contains("#42 Retry failed requests with exponential backoff [OPEN]"),
        "{s}"
    );
    assert!(s.contains("threads: 4, files in diff: 4"), "{s}");
    assert!(s.contains("thread src/retry.rs:32 resolved=true"), "{s}");
    let log = fs::read_to_string(d.join("gh.log")).unwrap();
    assert!(!log.contains("repo view"), "the URL names the repo: {log}");
    assert!(log.contains("pr view 42 -R acme/rocket --json"));
}

#[test]
fn missing_gh_is_a_clear_error() {
    let d = tmpdir("nogh");
    let out = run(
        &[
            ("GHPR_GH", "/nonexistent/gh"),
            ("GHPR_DIR", d.to_str().unwrap()),
        ],
        &["--dump"],
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Install the GitHub CLI"));
}

#[test]
fn version_and_help() {
    let out = run(&[], &["--version"]);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        format!("gh-pr-viewer {}", env!("CARGO_PKG_VERSION"))
    );
    let out = run(&[], &["--help"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("--action NAME"));
}

#[test]
fn dump_opens_the_checked_out_branch_pr() {
    let d = tmpdir("dumpbranch");
    let gh = fake_gh(&d);
    let out = run(
        &[
            ("GHPR_GH", gh.to_str().unwrap()),
            ("GHPR_DIR", d.to_str().unwrap()),
            ("FAKE_BRANCH_PR", "42"),
        ],
        &["--dump"],
    );
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(s.starts_with("#42 Retry failed requests"), "{s}");
    let log = fs::read_to_string(d.join("gh.log")).unwrap();
    assert!(!log.contains("pr list"), "no list needed: {log}");
}

#[test]
fn dump_takes_an_owner_repo_ref() {
    let d = tmpdir("dumpref");
    let gh = fake_gh(&d);
    let out = run(
        &[
            ("GHPR_GH", gh.to_str().unwrap()),
            ("GHPR_DIR", d.to_str().unwrap()),
        ],
        &["--dump", "acme/rocket#42"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let log = fs::read_to_string(d.join("gh.log")).unwrap();
    assert!(log.contains("pr view 42 -R acme/rocket --json"), "{log}");
    assert!(!log.contains("repo view"), "the ref names the repo: {log}");

    let out = run(&[("GHPR_GH", gh.to_str().unwrap())], &["--dump", "acme#42"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("is not a pull request"));
}
