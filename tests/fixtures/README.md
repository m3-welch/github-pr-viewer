# Fixtures

Hand-written, made-up data (the `acme/rocket` repository and its users do not
exist) in the shapes `gh` 2.89 prints for:

| File | Command |
|------|---------|
| `pr_list.json` | `gh pr list --json <LIST_FIELDS>` |
| `pr_view.json` | `gh pr view 42 --json <VIEW_FIELDS>` |
| `review_threads.json` | `gh api graphql -f query=<THREADS_QUERY> ...` |
| `pr.diff` | `gh pr diff 42 --color never` |

The field lists and query are in `src/model.rs`. To refresh them from a real
PR, run those commands and replace names, bodies and URLs before committing.
`--demo` and the render snapshot tests read these files, with the clock fixed at
`2026-12-14T12:00:00Z`.
