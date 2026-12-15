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

![A pull request's conversation: a timeline of comments and reviews, with a review's inline thread selected, and a sidebar of reviewers and labels](docs/screenshots/conversation.png)

| | |
|---|---|
| ![The pull request list, with the checked-out branch's PR marked](docs/screenshots/list.png) | ![The o prompt with a pasted pull request link](docs/screenshots/open.png) |
| **The list.** Your branch's PR is marked. | **`o`** opens any PR from a pasted link. |
| ![A file's diff with review threads under their lines](docs/screenshots/diff.png) | ![Writing a comment on a range of diff lines](docs/screenshots/comment.png) |
| **Files changed.** Threads sit under their line. | **`v`, `c`** comment on a line or a range. |
| ![The merge box: review decision, each reviewer, checks and mergeability](docs/screenshots/merge-status.png) | ![The review picker: approve, request changes or comment](docs/screenshots/review.png) |
| **Merge status**, at the end of the conversation. | **`R`** approves, requests changes or comments. |

Screenshots use the built-in demo data (`gh-pr-viewer --demo`).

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

The screenshots above come from `--demo`. To regenerate them, run
`scripts/screenshots/run.sh`. It needs Python 3 with `pyte` and `Pillow`, and
Node with Playwright (Chromium). It drives the app in a pseudo-terminal and
writes `docs/screenshots/*.png`.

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

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in this project by you, as defined in the Apache-2.0 license,
shall be dual licensed as above, without any additional terms or conditions.
