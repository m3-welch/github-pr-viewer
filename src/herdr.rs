//! herdr integration: environment, plugin context, and the actions that open
//! the viewer pane. Every variable is optional; empty means unset.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{bail, Result};
use serde_json::Value;

pub const DEFAULT_PLUGIN_ID: &str = "m3-welch.github-pr-viewer";

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.trim().is_empty())
}

/// The subset of `HERDR_PLUGIN_CONTEXT_JSON` this plugin uses.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Context {
    pub checkout_path: Option<String>,
    pub focused_pane_cwd: Option<String>,
    pub workspace_cwd: Option<String>,
    pub focused_pane_id: Option<String>,
    pub clicked_url: Option<String>,
}

impl Context {
    pub fn parse(json: &str) -> Context {
        let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
        let get = |ptr: &str| {
            v.pointer(ptr)
                .and_then(|x| x.as_str())
                .map(str::to_string)
                .filter(|s| !s.trim().is_empty())
        };
        Context {
            checkout_path: get("/worktree/checkout_path"),
            focused_pane_cwd: get("/focused_pane_cwd"),
            workspace_cwd: get("/workspace_cwd"),
            focused_pane_id: get("/focused_pane_id"),
            clicked_url: get("/clicked_url"),
        }
    }

    pub fn from_env() -> Context {
        let mut c = env("HERDR_PLUGIN_CONTEXT_JSON")
            .map(|j| Context::parse(&j))
            .unwrap_or_default();
        if c.clicked_url.is_none() {
            c.clicked_url = env("HERDR_PLUGIN_CLICKED_URL");
        }
        c
    }

    /// Directory to run gh in: worktree, then focused pane, then workspace.
    pub fn project_dir(&self) -> Option<String> {
        self.checkout_path
            .clone()
            .or_else(|| self.focused_pane_cwd.clone())
            .or_else(|| self.workspace_cwd.clone())
    }
}

pub fn herdr_bin() -> String {
    env("HERDR_BIN_PATH").unwrap_or_else(|| "herdr".into())
}

pub fn plugin_id() -> String {
    env("HERDR_PLUGIN_ID").unwrap_or_else(|| DEFAULT_PLUGIN_ID.into())
}

/// Directory the viewer pane works in. `GHPR_DIR` is set by the open actions;
/// inside a pane without it, fall back to the context, then the process cwd
/// (unless that is the plugin root, which is never the user's project).
pub fn pane_dir(explicit: Option<String>) -> Option<PathBuf> {
    let from_ctx = || Context::from_env().project_dir();
    let dir = explicit.or_else(|| env("GHPR_DIR")).or_else(from_ctx);
    if let Some(d) = dir {
        return Some(PathBuf::from(d));
    }
    let cwd = std::env::current_dir().ok()?;
    let root = env("HERDR_PLUGIN_ROOT").map(PathBuf::from);
    if root.as_deref() == Some(cwd.as_path()) {
        None
    } else {
        Some(cwd)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenKind {
    /// Split to the right of the focused pane.
    Split,
    /// Popup over the session.
    Popup,
}

/// argv for `herdr plugin pane open` that starts the viewer.
pub fn open_args(kind: OpenKind, ctx: &Context, url: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "plugin".into(),
        "pane".into(),
        "open".into(),
        "--plugin".into(),
        plugin_id(),
    ];
    match kind {
        OpenKind::Split => {
            a.extend(["--entrypoint".into(), "viewer".into()]);
            a.extend(["--placement".into(), "split".into()]);
            a.extend(["--direction".into(), "right".into()]);
            if let Some(p) = &ctx.focused_pane_id {
                a.extend(["--target-pane".into(), p.clone()]);
            }
        }
        OpenKind::Popup => {
            a.extend(["--entrypoint".into(), "viewer-popup".into()]);
        }
    }
    if let Some(dir) = ctx.project_dir() {
        a.extend(["--cwd".into(), dir.clone()]);
        a.extend(["--env".into(), format!("GHPR_DIR={dir}")]);
    }
    if let Some(u) = url {
        a.extend(["--env".into(), format!("GHPR_URL={u}")]);
    }
    a.push("--focus".into());
    a
}

/// Run an action (`open`, `open-popup`, `open-url`). Actions are headless,
/// so they hand off to a pane entrypoint, which herdr runs with a terminal.
pub fn run_action(action: &str) -> Result<()> {
    let ctx = Context::from_env();
    let (kind, url) = match action {
        "open" => (OpenKind::Split, None),
        "open-popup" => (OpenKind::Popup, None),
        "open-url" => {
            let Some(u) = ctx.clicked_url.clone() else {
                bail!("open-url needs a clicked GitHub pull request URL");
            };
            if crate::model::parse_pr_url(&u).is_none() {
                bail!("not a GitHub pull request URL: {u}");
            }
            (OpenKind::Split, Some(u))
        }
        other => bail!("unknown action `{other}` (expected open, open-popup or open-url)"),
    };
    let args = open_args(kind, &ctx, url.as_deref());
    let out = Command::new(herdr_bin())
        .args(&args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| anyhow::anyhow!("could not run herdr ({}): {e}", herdr_bin()))?;
    if !out.status.success() {
        bail!(
            "herdr plugin pane open failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

/// For `--print-context`.
pub fn describe_env() -> String {
    let vars = [
        "HERDR_ENV",
        "HERDR_BIN_PATH",
        "HERDR_SOCKET_PATH",
        "HERDR_PLUGIN_ID",
        "HERDR_PLUGIN_ROOT",
        "HERDR_PLUGIN_STATE_DIR",
        "HERDR_PLUGIN_ENTRYPOINT_ID",
        "HERDR_PLUGIN_ACTION_ID",
        "HERDR_WORKSPACE_ID",
        "HERDR_PANE_ID",
        "HERDR_PLUGIN_CLICKED_URL",
        "HERDR_PLUGIN_CONTEXT_JSON",
        "GHPR_DIR",
        "GHPR_URL",
        "GHPR_GH",
    ];
    let mut s = String::new();
    for v in vars {
        s.push_str(&format!("{v}={}\n", std::env::var(v).unwrap_or_default()));
    }
    s.push_str(&format!("resolved dir: {:?}\n", pane_dir(None)));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_prefers_worktree() {
        let c = Context::parse(
            r#"{"worktree":{"checkout_path":"/w"},"focused_pane_cwd":"/p","workspace_cwd":"/ws","focused_pane_id":"p1","extra":1}"#,
        );
        assert_eq!(c.project_dir().as_deref(), Some("/w"));
        let c = Context::parse(r#"{"focused_pane_cwd":"","workspace_cwd":"/ws"}"#);
        assert_eq!(c.project_dir().as_deref(), Some("/ws"));
        assert_eq!(Context::parse("not json"), Context::default());
    }

    #[test]
    fn split_args() {
        let c = Context {
            focused_pane_cwd: Some("/proj".into()),
            focused_pane_id: Some("p_3".into()),
            ..Default::default()
        };
        let a = open_args(OpenKind::Split, &c, Some("https://github.com/a/b/pull/1")).join(" ");
        assert!(
            a.contains("--entrypoint viewer --placement split --direction right --target-pane p_3")
        );
        assert!(a.contains("--cwd /proj --env GHPR_DIR=/proj"));
        assert!(a.contains("--env GHPR_URL=https://github.com/a/b/pull/1"));
        let a = open_args(OpenKind::Popup, &Context::default(), None).join(" ");
        assert!(a.contains("--entrypoint viewer-popup"));
        assert!(!a.contains("--cwd"));
    }
}
