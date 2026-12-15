# GitHub PR Viewer for herdr

Read and review GitHub pull requests in a [herdr](https://herdr.dev) pane, laid
out like the pull request page on github.com. Everything goes through the
[GitHub CLI](https://cli.github.com) (`gh`): no tokens to configure, and it
works with whatever account `gh` is logged in to.

- **Conversation**: a timeline of the description, comments, reviews with
  their inline threads (each in its own card, branching off its review;
  resolved threads collapsed, outdated ones marked), pushed commits,
  and the merge box (review decision, each reviewer's status, checks,
  mergeability). From 100 columns, a sidebar shows reviewers, assignees,
  labels and open conversations.
- **Commits**, **Checks** (with durations and the details URL, Ctrl+click-able
  in herdr) and **Files changed**.
- **Write back**: comment on the PR, submit a review (approve / request
  changes / comment), comment on a diff line or a line range, reply to a
  thread, resolve or unresolve it. Each write is shown and needs a `y` first.
- **Any PR, from anywhere**: press `o` and paste a link (or `OWNER/REPO#N`, or
  a number), or Ctrl+click a `github.com/…/pull/N` link in any herdr pane.

Status: 0.1.0. herdr ≥ 0.9.0 (checked against the 0.9.5 docs), Linux and
macOS.

```text
 Retry failed requests with exponential backoff acme/rocket#42
  Open  alice wants to merge 3 commits into main from alice/retry-backoff  +63 −6
  Conversation 8 │ Commits 3 │ Checks 5 │ Files changed 4   ✗
 ○ alice added 2 commits · 4d ago
 │     1a2b3c4 Add RetryPolicy with exponential backoff
 │     2b3c4d5 Route Client::send through the retry policy
 │
 ●─╭─ dave commented · 4d ago ─────────────────────────────────────────────────── Contributor ─╮
 │ │ This would fix the flaky `sync` job we see every Monday. Thanks for picking it up!        │
 │ ╰───────────────────────────────────────────────────────────────────────────────────────────╯
 │
 ±─╭─ bob requested changes · 3d ago ──────────────────────────────────────────────────────────╮
 │ │ Nice approach. Two things before this goes in: `jitter()` isn't defined anywhere, and the │
 │ │ delay can overflow for large attempt counts.                                              │
 │ ╰───────────────────────────────────────────────────────────────────────────────────────────╯
 ┣─────╭─ src/retry.rs:33 ─────────────────────────────────────────────────────────────────────╮
 ┃     │ +                Err(e) if attempt < self.attempts && e.is_retryable() => {           │
 ┃     │ +                    let delay = self.base_delay * 2u32.pow(attempt);                 │
 ┃     │ +                    tokio::time::sleep(delay + jitter()).await;                      │
 ┃     ├┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┤
 ┃     │ bob · 3d ago                                                                          │
 ┃     │ `jitter()` isn't defined anywhere in this crate, so this won't compile.               │
 ┃     ├┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┤
 ┃     │ alice · 3d ago                                                                        │
 ┃     │ Good catch, it was in my stash. Added it in 3c4d5e6.                                  │
 ┃     ╰─ a reply · x resolve ─────────────────────────────────────────────────────────────────╯
```

```text
 │     3c4d5e6 Cap the backoff delay
 │
 ●─╭─ alice commented · 19h ago ────────────────────────────────────────────────────── Member ─╮
 ┃ │ @bob pushed a fix for the overflow, and `jitter()` now lives in `retry.rs`. Could you     │
 ┃ │ take another look?                                                                        │
 ┃ ╰───────────────────────────────────────────────────────────────────────────────────────────╯

──── Merge status ──────────────────────────────────────────────────────────────────────────────
  ± Changes requested
    ✓ carol approved these changes · 3d ago
    ± bob requested changes · 3d ago · re-requested
    ○ @acme/core review requested
  ✗ Some checks were not successful
    3 successful, 1 failing, 1 in progress
  ○ Merging is blocked
  Assignees alice
  Labels  enhancement   networking
  https://github.com/acme/rocket/pull/42
```

Files changed → a file. Threads sit under their line; `c` comments on the
line under the cursor:

```text
 A src/retry.rs  +39 −0  file 4/4
         30 +             match f().await {
         31 +                 Err(e) if attempt < self.attempts && e.is_retryable() => {
         32 +                     let delay = self.base_delay * 2u32.pow(attempt);
             ▸ src/retry.rs:32  Resolved · 2 comments · Enter to show
         33 +                     tokio::time::sleep(delay + jitter()).await;
             ╭─ src/retry.rs:33 ──────────────────────────────────────────────────────────────╮
             │ bob · 3d ago                                                                   │
             │ `jitter()` isn't defined anywhere in this crate, so this won't compile.        │
             ├┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┤
             │ alice · 3d ago                                                                 │
             │ Good catch, it was in my stash. Added it in 3c4d5e6.                           │
             ╰─ a reply · x resolve ──────────────────────────────────────────────────────────╯
         34 +                     attempt += 1;
         35 +                 }
 ↑↓ lines · c comment · v range · a reply · x resolve · [ ] file · n/p hunk · Esc files
```

(Rendered from the built-in demo data, `gh-pr-viewer --demo`; regenerate with
`cargo test readme_shots -- --ignored --nocapture`.)

## Install

Requirements: herdr 0.9.0 or newer, `gh` logged in (`gh auth login`), and a
Rust toolchain (1.88 or newer). The plugin builds from source on install.

```sh
herdr plugin install m3-welch/github-pr-viewer
# or pin a version
herdr plugin install m3-welch/github-pr-viewer --ref 0.1.0
```

## Open it

```sh
herdr plugin action invoke m3-welch.github-pr-viewer.open        # split, right of the focused pane
herdr plugin action invoke m3-welch.github-pr-viewer.open-popup  # popup
```

The repository is taken from the active worktree, else the focused pane's
directory, else the workspace directory. Then:

- If the checked-out branch has a PR, that PR opens. `Esc` goes to the list.
- Otherwise, the list of the repository's open PRs.
- To look at any other PR, in this repository or another, press `o` and
  paste its link (`OWNER/REPO#N` and `#N` work too). It opens once it has
  loaded; `Esc` then lists that PR's repository. From a shell:
  `gh-pr-viewer https://github.com/OWNER/REPO/pull/N`.

Keybinding (herdr `config.toml`):

```toml
[[keys.command]]
key = "prefix+g"
type = "plugin_action"
command = "m3-welch.github-pr-viewer.open"
description = "pull requests"
```

Link clicks need herdr's `ui.mouse_capture` (the default).

## Keys

| Where | Key | Does |
|-------|-----|------|
| everywhere | `↑↓` / `j k`, `PgUp PgDn`, `g G` | move |
| | `r` | refresh from GitHub |
| | `o` | open a PR: paste a link, `OWNER/REPO#N` or `#N` |
| | `?` / `q` | help / quit |
| PR list | `Enter` | open |
| | `s` | open → merged → closed → all |
| PR | `Tab` `Shift+Tab` `1`–`4` | switch tab |
| | `Esc` | back (diff → files → list) |
| | `c` | comment on the PR (in a diff: on the cursor line) |
| | `R` | review: `a` approve, `r` request changes, `c` comment |
| | `a` | reply to the selected thread (each thread under a review is its own `j`/`k` stop; in a diff: the thread under the cursor) |
| | `x` | resolve / unresolve that thread |
| | `Enter` | show/hide resolved threads; open a file's diff |
| | `w` | open in the browser |
| diff | `v` | start/stop a line range, then `c` |
| | `n` / `p`, `[` / `]` | next/previous hunk, file |
| composer | `Ctrl+S` | done; then `y` sends, `n` keeps editing |
| | `Esc` | keeps the text; `Ctrl+C` discards it |

## How it works

| Shown | `gh` command |
|-------|--------------|
| list | `gh pr list --state … --json …` |
| PR | `gh pr view N --json …` |
| threads | `gh api graphql` (`reviewThreads`: resolved/outdated, lines, ids) |
| diff | `gh pr diff N` |

| Write | `gh` command |
|-------|--------------|
| comment | `gh pr comment N --body-file -` |
| review | `gh pr review N --approve/--request-changes/--comment [--body-file -]` |
| line comment | `gh api --method POST repos/O/R/pulls/N/comments --input -` (`line`, `side`, `start_line`, `commit_id` = head) |
| reply | `gh api --method POST repos/O/R/pulls/N/comments/ID/replies --input -` |
| resolve | `gh api graphql`, `resolveReviewThread` / `unresolveReviewThread` |

Bodies go through stdin, never the command line. gh runs on background
threads, so the UI never waits on the network. If a write fails, the composer
reopens with your text.

On a diff, added and context lines take comments on the new file (`RIGHT`),
deleted lines on the old one (`LEFT`). GitHub only accepts comments on lines
that are in the diff, and a range must stay inside one hunk. Line comments are
posted right away, like GitHub's "Add single comment".

## Troubleshooting

| Message | Fix |
|---------|-----|
| `` `gh` not found. Install the GitHub CLI … `` | Install gh, or set `GHPR_GH` to its path. |
| `gh repo: … not a git repository` / `no git remotes found` | The directory is not a GitHub checkout. Open the viewer from a pane inside one, or run `gh-pr-viewer -R OWNER/REPO`. |
| `HTTP 401` / `gh auth login` | Run `gh auth login`. |
| `review threads unavailable: …` | GraphQL failed; everything else still loads. Often a missing scope: `gh auth refresh -s repo`. |
| `diff unavailable: …` | The diff is over GitHub's size limit; the Files tab lists files without a diff. |
| `Not sent: … HTTP 422 …` on a line comment | That line is not in the PR's diff, or the PR changed since it loaded: press `r` and retry. |
| `herdr plugin pane open failed: …` | See `herdr plugin log list --plugin m3-welch.github-pr-viewer`. |
| `needs ≥40x10` | Make the pane bigger. |

## Develop

```sh
cargo build --release --locked
herdr plugin link .            # link never builds: build first
herdr plugin action invoke m3-welch.github-pr-viewer.open

cargo test                     # unit, render snapshots (insta), fake gh/herdr CLI tests
cargo run -- --demo            # sample data, no gh or network; writes are dropped
cargo run -- --dump [--json] [PR] [-R OWNER/REPO]   # print what would be shown (PR: URL, OWNER/REPO#N, N)
cargo run -- --print-context   # herdr env and the resolved directory
```

Snapshots live in `src/snapshots/`. After an intended UI change, run
`INSTA_UPDATE=always cargo test` and review the diff. Fixtures are described in
`tests/fixtures/README.md`. Design notes, and the plan for TTT editor
integration, are in [SPEC.md](SPEC.md).

## Release

1. Bump `version` in `herdr-plugin.toml` and `Cargo.toml` together (a test
   checks they match).
2. Tag the bare version on `main` (`0.1.1`, no `v`) and push the tag.
3. Give the repository the `herdr-plugin` topic so the marketplace lists it.
4. Recheck `min_herdr_version` if new herdr CLI flags or fields were used.
