# GitHub PR Viewer: spec

A herdr plugin that shows GitHub pull requests in a pane, laid out like the
PR page on github.com, using only the `gh` CLI for data and writes.

## Requirements (as asked)

1. A herdr TUI plugin for viewing GitHub PRs.
2. Mimic the web PR screen: conversation, comments, approval statuses, etc.
3. Use the `gh` CLI, not direct API calls or tokens.
4. Let the user leave new comments.
5. *If possible*: use the TTT editor ("ttt plugin") to view changed files and
   comment directly from the code.

## Decisions

| Topic | Decision |
|-------|----------|
| Language | Rust + ratatui, like the reference plugins. |
| Build | `cargo build --release --locked` on `herdr plugin install`; panes and actions run `target/release/gh-pr-viewer`. A prebuilt-binary install can come later. |
| Platforms | Linux and macOS. |
| Data | `gh pr list/view/diff --json …` and `gh api graphql` (review threads: resolved/outdated state, positions and REST ids for replies). All calls go through the `Runner` trait (`src/gh.rs`). |
| Writes | `gh pr comment`, `gh pr review`, `gh api …/pulls/N/comments` (line or line-range comment), `…/comments/ID/replies`, and the `resolveReviewThread`/`unresolveReviewThread` mutations. Every write is shown in full and needs `y`; bodies go through stdin, never argv. A failed write reopens the composer with the text. |
| Line comments | In the plugin's own diff view (Files changed tab). A row maps to `(line, side)`: added/context → RIGHT/new line, deleted → LEFT/old line. `v` marks a range within one hunk. |
| Async | gh runs on worker threads; results come back over a channel, so the UI never blocks. |
| herdr | Panes `viewer` (split) and `viewer-popup` (popup); actions `open`, `open-popup`, `open-url`; a link handler routes Ctrl+click on `github.com/…/pull/N` to `open-url`. Actions are headless, so they call `herdr plugin pane open` with `--cwd` and `--env GHPR_DIR=` (worktree → focused pane cwd → workspace cwd). |
| Start | No PR given: the checked-out branch's PR (`gh pr view --json number`, asked alongside the repo so the list never flashes first), else the open-PR list. If the branch's PR won't load, the list. A PR given (argument, `GHPR_URL`, link click) wins. |
| Other PRs | `o` takes a URL, `OWNER/REPO#N` or `#N`. The app moves to another repository only once its PR has loaded, so a bad link leaves you where you were; `Esc` then lists that repository. The header shows `OWNER/REPO#N` from 60 columns. |
| Storage | None yet; nothing writes to the plugin root. |

## TTT integration (requirement 5)

Research (TTT at `eugenioenko/ttt@63dda37`, herdr 0.9.5 docs):

- herdr has no plugin-to-plugin dependencies. "Depending on" TTT can only mean
  detecting the `ttt` binary at runtime and pointing the user to
  `herdr plugin install eugenioenko/ttt/herdr-plugin` when it is missing.
- TTT can already open a PR's changed files: `ttt [.] https://github.com/O/R/pull/N`
  (diff review surface). It does not show the conversation, reviews or checks,
  and it cannot post comments.
- TTT's Lua plugin API can run allowlisted binaries (`gh`), read the active
  file, cursor and selection, add palette commands, keybindings and right-click
  items, open dialogs, and publish diagnostics. So a companion TTT plugin can
  post line comments and show existing review comments as squiggles.
- Limit: in TTT's PR diff tab, plugins see only hunks (`editor.diff()`), not
  the cursor line. Commenting from TTT therefore needs the PR branch checked
  out locally (real file buffer), and should warn when the local file differs
  from the PR head commit.

Status: **deferred**. v0.1 ships the herdr plugin with its own diff view and
line commenting. Planned next:

1. Hand-off: a key that opens the current file/line in TTT (`ttt path:line`)
   or the whole PR in TTT's review view, in a herdr tab.
2. A companion TTT plugin (`ttt-plugin/` in this repo): "Comment on line or
   selection" and review comments shown as diagnostics.

## Open questions

- Pending (draft) reviews: line comments are posted immediately, as GitHub's
  "Add single comment". Batching them into one review needs the
  `addPullRequestReview` flow.
- Very large PRs: `gh pr diff` fails above GitHub's diff limit. The Files tab
  then falls back to the file list with a status-line warning.
- Not yet checked against a live herdr session (built and tested against the
  0.9.5 docs, a fake `herdr` and a fake `gh`).
