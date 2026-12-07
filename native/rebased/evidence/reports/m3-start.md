# M3 start — write adapters

Date: 2026-12-08 (Asia/Shanghai).

Host: Linux engineering box. Git `2.47.3`. No live remote network calls in
these tests.

## Scope started

Module `core/src/write_ops.rs` drives the Git CLI for:

| Area | API | Notes |
|---|---|---|
| Commit | `create_commit` | `git commit -m` from the index |
| Branches | `list_branches`, `create_branch`, `switch_branch` | local `refs/heads` only |
| Staging | `stage_path`, `unstage_path`, `stage_patch` | path add / restore staged / `git apply --cached` |
| Remote | `remote_add`, `remote_list` | local config only |
| Credentials / SSH | `detect_credential_ssh` | helper names, `core.sshCommand`, `SSH_AUTH_SOCK` presence, `~/.ssh` file names — no helper secret read, no SSH network |

`RepositorySession` exposes thin wrappers for the same operations, including
`unstage_path`.

Stash and interactive rebase are not started. They do not block M3.

## Tests (fresh run)

```
cargo test -p rebased-core --lib write_ops::
```

Three tests passed on 2026-12-08 after a fresh rebuild:

- `create_commit_branch_and_remote`
- `stage_patch_applies_one_hunk_to_index`
- `detect_credential_ssh_is_local_only`

## Still open for M3

- Local merge / conflict listing adapters
- Diff/Merge write UI surfaces
- Broader write matrix rows vs original
- Fetch / pull / push (need approved network fixtures)
- Full credential helper exercise without copying secrets
- P7 / P8 latency gates vs original (`blocked_original_baseline` until a host can run the original)

No formal M3 exit is claimed.
