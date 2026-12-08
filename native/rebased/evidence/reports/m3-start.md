# M3 start — write adapters

Date: 2026-12-08 (Asia/Shanghai).

Status 2026-12-09: the write scope is complete. See
[m3-closeout-2026-12-09.md](./m3-closeout-2026-12-09.md). P7 and P8 stay
blocked on the original baseline.

Host: Linux engineering box. Git `2.47.3`. No live remote network calls in
these tests.

## Scope started

Module `core/src/write_ops.rs` drives the Git CLI for:

| Area | API | Notes |
|---|---|---|
| Commit | `create_commit` | `git commit -m` from the index |
| Branches | `list_branches`, `create_branch`, `switch_branch` | local `refs/heads` only |
| Merge | `merge_branch`, `abort_merge`, `conflicted_paths` | `git merge` with `-m` or `--no-edit`, `git merge --abort`, `git diff --diff-filter=U` |
| Staging | `stage_path`, `unstage_path`, `stage_patch` | path add / restore staged / `git apply --cached` |
| Remote | `remote_add`, `remote_list` | local config only |
| Credentials / SSH | `detect_credential_ssh` | helper names, `core.sshCommand`, `SSH_AUTH_SOCK` presence, `~/.ssh` file names — no helper secret read, no SSH network |

`merge_branch` returns `MergeResult` with a `MergeStatus` value, an optional
`oid`, and the conflicted paths. The four status values are `fast_forward`,
`created_commit`, `already_up_to_date`, and `conflicts`. A conflict leaves the
unmerged index in place. `abort_merge` clears that state.

`RepositorySession` exposes thin wrappers for the same operations, including
`merge_branch`, `abort_merge`, and `conflicted_paths`. `lib.rs` re-exports the
new functions, `MergeStatus`, and `MergeResult`. The crate already exports the
three-way merge model as `MergeResult`, so the write type is exported as
`WriteMergeResult` to avoid a name clash.

Stash and interactive rebase are not started. They do not block M3.

## Write UI surfaces

`app/src/main.rs` adds the M3 write surfaces:

| Surface | Key | Actions |
|---|---|---|
| `Status (git)` | `1` | `s` stages the selected path, `u` unstages it, `c` commits the index with the write message |
| `Diff (write)` | `4` | `t` toggles the unstaged (default) and the staged diff. Up/Down move a cursor. Space toggles one Added/Removed line. `h` selects the changed lines of the hunk. `s` stages the selection in the unstaged diff. `u` unstages the selection in the staged diff. An empty selection acts on the hunk at the cursor. |
| `Merge (git)` | `5` | Lists local branches, Enter merges the selected branch, `a` aborts the merge |

The Diff (write) surface parses the current mode with `diff::paged_hunks`. It
keeps a flat row list plus a row-to-hunk map. A selected row has a blue
background. The cursor row has a stronger blue background. The header shows
the mode (`unstaged` or `staged`), the path, the cursor row, and the selected
line count. The key hint line shows `t` and the action for the current mode.

The staging path uses `stage_patch`. The unstaging path uses `unstage_patch`.
New helpers in `core/src/write_ops.rs` build and apply the patches:

| API | Role |
|---|---|
| `unstaged_unified_diff(repo, path)` | Runs `git diff --no-ext-diff --no-color -- path` (index to work tree) |
| `cached_unified_diff(repo, path)` | Runs `git diff --cached --no-ext-diff --no-color -- path` (HEAD to index) |
| `worktree_unified_diff(repo, path)` | Runs `git diff --no-ext-diff --no-color HEAD -- path` and keeps staged and unstaged changes |
| `unified_patch_for_hunk(path, hunk)` | Builds `diff --git` / `---` / `+++` / `@@` plus all hunk lines |
| `unified_patch_for_selected_lines(path, hunk, selected)` | Keeps selected added lines, turns unselected removed lines into context, drops unselected added lines, and recalculates the `@@` counts |
| `unified_unstage_patch_for_selected_lines(path, hunk, selected)` | Keeps selected lines, turns unselected added lines into context, drops unselected removed lines, and keeps the HEAD and index start rows |
| `unstage_patch(repo, patch)` | Runs `git apply --cached --reverse -` and reports the same error shapes as `stage_patch` |

`RepositorySession` adds `unstaged_unified_diff`, `cached_unified_diff`,
`stage_hunk_from_worktree`, `stage_lines_from_worktree`,
`unstage_hunk_from_index`, and `unstage_lines_from_index`. The staging methods
read the index to work-tree diff, so an earlier staged hunk does not shift the
line numbers of the next patch. The unstaging methods read the HEAD to index
diff and apply the patch in reverse. An empty line selection or an
out-of-range index returns `RepoError::Format`, so the UI acts on the hunk at
the cursor instead.


Tab cycles `Status`, `Commit log`, `Commit diff`, `Diff (write)`,
`Merge (git)`, and back to `Status`. Escape returns from a write surface to
`Status`. The Status header shows the last write note. The Merge surface shows
the merge note and the conflicted paths. It offers no network operation.

`RepositorySession::worktree_diff_lines` reads `git diff HEAD -- path` and
parses the result with `RepoDiff`. The diff covers staged and unstaged changes.
A unit test covers both states.

Screenshots of the write surfaces may follow.

## Tests (fresh run)

```
cargo test -p rebased-core --lib write_ops::
```

Ten tests passed on 2026-12-08 after a fresh rebuild:

- `create_commit_branch_and_remote`
- `stage_patch_applies_one_hunk_to_index`
- `detect_credential_ssh_is_local_only`
- `clean_merge_reports_outcome`
- `conflicting_merge_reports_paths_and_abort_restores_head`
- `unstage_path_clears_the_index_entry`
- `stage_path_update_only_skips_untracked`
- `create_commit_rejects_empty_message`
- `create_branch_rejects_invalid_names`
- `repository_session_write_wrappers_round_trip`

The merge tests cover a created merge commit with `-m`, an
`already_up_to_date` merge, a fast-forward merge, conflict path reporting, and
`abort_merge` restoring clean HEAD.

```
cargo test -p rebased-core --lib
```
145 tests passed; 0 failed on 2026-12-08. The line and hunk staging and
unstaging tests are:

- `stage_hunk_from_worktree_stages_one_of_two_hunks`
- `stage_lines_from_worktree_stages_one_change_of_a_hunk`
- `stage_lines_from_worktree_rejects_an_empty_selection`
- `session_stages_a_hunk_from_the_worktree`
- `unstage_hunk_from_index_restores_one_of_two_hunks`
- `unstage_lines_from_index_restores_one_change_of_a_hunk`
- `unstage_lines_from_index_handles_one_selected_line`
- `unstage_lines_from_index_rejects_an_empty_or_out_of_range_selection`
- `session_stages_then_unstages_the_same_hunk`

The stage tests change two hunks of a 24-line file: one hunk inserts a line and
another hunk replaces a line. The test stages one hunk, then asserts that
`git show :path` and `git diff --cached` hold only that hunk. It stages the
remaining hunk next, so the diff shrinks. One test stages one replacement in a
hunk that has two replacements. One test rejects an empty selection and an
out-of-range index.

The unstage tests stage the whole file, unstage one hunk, and assert the
remaining `git diff --cached` and index content. One test unstages one
replacement in a hunk that has two replacements. One test unstages a single
added line. One test rejects an empty selection, an out-of-range index, and a
missing hunk. The round-trip test stages a hunk and then unstages the same
hunk, so the cached diff for the path is empty and the work tree stays
changed.

```
cargo check -p rebased-app
```
Check completed. Cargo reported one unrelated future-incompatibility warning
for `proc-macro-error2 v2.0.1`.

## Still open for M3

- Screenshots of the write surfaces
- Broader write matrix rows vs original
- Fetch / pull / push (need approved network fixtures)
- Full credential helper exercise without copying secrets
- P7 / P8 latency gates vs original (`blocked_original_baseline` until a host can run the original)

No formal M3 exit is claimed.

## Write UI screenshots

Lavapipe functional shots for Status write hints, Diff (write), and Merge (git)
are listed in [m3-write-ui-screenshots.md](./m3-write-ui-screenshots.md).

## Line/hunk stage screenshots

Lavapipe shots of Diff (write) line and hunk selection staging are in
[m3-hunk-stage-screenshots.md](./m3-hunk-stage-screenshots.md).

## Line/hunk unstage screenshots

Screenshots of the staged mode and the `u` unstage action may follow. The
surface uses the same row, cursor, and selection model as staging.

## Staged unstage screenshots

Lavapipe shots of Diff (write) staged mode and hunk unstage are in
[m3-unstage-screenshots.md](./m3-unstage-screenshots.md).

