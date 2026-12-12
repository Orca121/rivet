# M5 terminal, GitLab writes and IntelliJ local history, 2026-12-12

Status: implemented on the Dock workspace branch; live GitLab writes need a
token and were not exercised against gitlab.com from this host.

## Terminal

The Console strip now has a third `Terminal` tab. It runs one command in the
repository directory, appends stdout and stderr to a bounded 400-line buffer,
strips ANSI escapes and reports a non-zero exit. `F2` or `Ctrl+T` opens the
command field. `REBASED_TERMINAL_COMMAND` runs one command at startup for
evidence and automation.

This is a command terminal. It is not a persistent PTY and does not implement
cursor addressing, resize events or interactive programs.

Screenshot: `evidence/screenshots/m5-terminal-2026-12-12.png` shows
`git log --oneline -3` in the Terminal tab.

## GitLab writes

`app/src/gitlab.rs` now has token-authenticated API writes through `curl`:

| Action | Endpoint | UI |
|---|---|---|
| Comment | `POST /projects/:id/merge_requests/:iid/notes` | `c` |
| Create | `POST /projects/:id/merge_requests` | `n`, title then body |
| Approve | `POST /projects/:id/merge_requests/:iid/approve` | `a` |
| Merge | `PUT /projects/:id/merge_requests/:iid/merge` | `p` |

Create uses the checked-out branch as source and `origin/HEAD` as target.
`GITLAB_TOKEN` is required for all writes. The request path is validated before
`curl` runs. Unit tests cover iid rejection; no live write was recorded.

## IntelliJ local history, tier 2

`core/src/intellij_history.rs` reads the original Local VCS files
`changes.storageRecordIndex` and `changes.storageData`. It decodes the indirect
record table, the change-set stream (version, id, nullable label, timestamp,
activity id, change count) and the path of content, create, rename, move and
label changes. It returns timestamps, labels and paths.

The reader was checked against the host store at
`C:\Users\patri\AppData\Local\JetBrains\IntelliJIdea2026.3\LocalHistory`
(one `External change` entry, workspace paths). Content bytes are VFS content
IDs and are not in this store; the reader does not import file content or
revert from it. Set `REBASED_INTELLIJ_HISTORY` to a LocalHistory directory and
the Local surface shows the imported change-set count and latest entry.

## Verification

```text
cargo build -p rebased-app          ok
cargo test -p rebased-app           17 passed, 1 ignored
cargo test -p rebased-core --lib    198 passed, 2 ignored
cargo fmt --check                   clean
```

## Remaining

- Terminal needs a real PTY for vim, ssh and progress redraw.
- GitLab writes need one live token run on a throwaway merge request.
- Tier 2 imports metadata only; content import needs the IntelliJ VFS content
  store.
