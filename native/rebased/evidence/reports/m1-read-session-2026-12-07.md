# M1 first read slice

Date: 2026-12-07 (Asia/Shanghai).

## Scope

New module: `native/rebased/core/src/repo.rs`.

The module adds a read-only repository session over the `git-cli` adapter. The core crate stays free of dependencies. The module does not link `gix`.

Implemented reads:

- `RepositorySession::open` accepts a work tree or a bare repository. A plain directory returns an error.
- `status` reads `git status --porcelain=v1 -z`. Rename and copy entries keep both paths.
- `log(skip, limit)` reads a page of commits with a NUL-separated format. An empty repository returns an empty vector.
- `commit_detail` reads the subject, body, parents, and changed paths of one commit.
- `text_diff` reads the text form of `git diff` for two revisions and an optional path.
- `text_diff_lines` parses the diff into the `DiffLine` model. `RepoDiff::parse` exposes the parsed form.

Every repository read sets `GIT_OPTIONAL_LOCKS=0` on the process. The shared
`run_git` helper of the session sets it for every call. Before the follow-up
commit, the shared `run_git` helper of `git_compat` did not set it. After that
commit, both helpers set the variable on every invocation.

The session resolves the log start from `HEAD`. When `HEAD` is unborn and a local branch exists, the session uses the first branch in name order. A bare repository that received a push to a non-default branch is still readable.

## Tests

Command: `cargo test -p rebased-core`
Result: pass. 47 core tests and 9 probe tests.

The new tests compare the adapter output with raw `git` output on temporary fixtures:

- open rejects a directory that is not a repository
- open reads the facts of a work tree
- status matches `git status --porcelain=v1 -z` and keeps a rename
- status of a bare repository is empty
- log pages match `git log` fields and order
- an empty repository has no log
- commit detail matches `git show` and `git cat-file -p`
- text diff matches `git diff` for a full diff and for one path
- parsed diff lines match `diff_lines` on the two blobs
- a reftable fixture reads status, log, and one commit (Git 2.45.0 or later)
- a SHA-256 fixture reads status and log (when the host supports the format)
- a bare fixture reads its log after a push

Command: `cargo fmt --check`
Result: clean.

## Limits

This slice is read-only. It does not claim the full M1 exit gates. It has no write session, no index operation, no merge, no submodule read, and no worktree read. Full original-versus-Rust behavioural differentials wait for later M1 work.
