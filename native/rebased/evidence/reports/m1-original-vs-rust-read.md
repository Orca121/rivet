# Original versus Rust read behaviour

Date: 2026-12-07 (Asia/Shanghai).

Oracle commit: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

The original JVM IDE cannot run on this host. See
[original-runtime-blocker.md](./original-runtime-blocker.md). This note compares
the sparse original sources with the Rust read adapter. It does not compare
runtime output. A JVM differential stays open.

The Rust adapter is `native/rebased/core/src/git_compat.rs` and
`native/rebased/core/src/repo.rs`. It drives the host Git CLI `2.47.3`. Every
read sets `GIT_OPTIONAL_LOCKS=0`.

## Worktree (GC-013)

Original source:

- `plugins/git4idea/backend/src/repo/GitWorkingTreeHolderImpl.kt` keeps a
  `MutableStateFlow<Collection<GitWorkingTree>>`. `readWorkingTreesFromGit`
  calls `Git.getInstance().listWorktrees(repository)`.
- `plugins/git4idea/backend/src/repo/GitRepositoryFiles.java` separates
  `rootDir`, `mainDir`, and `worktreeDir`. For a linked work tree, `mainDir` is
  `main_repo/.git` and `worktreeDir` is
  `main_repo/.git/worktrees/<name>`.
- `plugins/git4idea/backend/src/repo/GitWorktreeUpdateListener.kt` reloads the
  list when another project updates a matching root.

The `Git.listWorktrees` implementation is outside the sparse tree. The API dump
lists `listWorktrees(git4idea.repo.GitRepository):java.util.List`. The exact CLI
arguments of the original call stay unconfirmed.

Rust adapter:

- `list_worktrees` runs `git worktree list --porcelain` and parses `worktree`,
  `HEAD`, `branch`, `bare`, `detached`, `locked`, and `prunable`.
- `RepositorySession::open` on a linked work tree reads status and log through
  `git -C <linked path>`. The session does not model the two administrative
  directories of `GitRepositoryFiles`.
- `RepositorySession::worktrees` is an on-demand read. It has no background
  state flow and no cross-project update listener.

Match: the porcelain fields and the main-first order. Deferred: a state holder,
the administrative directory model, and a verified original argument list.

## Submodule (GC-014)

Original source:

- `plugins/git4idea/backend/src/repo/GitModulesFileReader.kt` loads
  `.gitmodules` with ini4j. Section regex: `submodule "(.*)"`, case
  insensitive. It requires both `path` and `url`. A partial section logs a
  warning and is skipped. The result is a set, so duplicate sections collapse.
- `plugins/git4idea/backend/src/repo/GitRepositoryImpl.kt` resolves
  `root/.gitmodules` and stores `GitModulesFileReader().read(...)` in
  `GitRepoInfo.submodules`.
- `GitSubmoduleInfo` has only `path` and `url`.

Rust adapter:

- `list_submodules` runs
  `git config -f <root>/.gitmodules --get-regexp '^submodule\..*\.(path|url)$'`.
  It requires path and URL, sorts by name, and returns a vector.
- `submodule_status` runs `git submodule status` without recursion. It reports
  the state character, object ID, path, and optional describe text.
- A bare repository returns an empty module list.

Match: the declaration fields, the path and URL requirement, and the skip of a
partial section. Difference: the Rust adapter adds the gitlink status read.
The original stores no status in `GitSubmoduleInfo`. Deferred: ini quoting and
multi-line values that ini4j accepts but `git config` may normalize. The tests
cover a normal nested fixture only.

## Multiple remotes (GC-020)

Original source:

- `plugins/git4idea/backend/src/repo/GitConfig.kt` `parseRemotes` reads remotes
  from `.git/config` only. It drops a remote with no URL. It applies
  `url.<base>.insteadOf` substitutions to fetch URLs and to push URLs.
  `GitRemote` keeps name, URL list, push URL list, fetch specs, and push spec.
- `GitRepositoryImpl.readRepoInfo` stores `config.parseRemotes()`.

Rust adapter:

- `list_remotes` runs `git remote -v` and returns `(name, url, direction)`.
  It does not model fetch specs or push specs.

Match: multiple remotes and separate fetch and push URLs. Difference: the
original applies `insteadOf` itself and keeps one object per remote. The Rust
adapter reports the lines of the Git CLI. The host Git applies its own URL
rules, but the exact parity of `git remote -v` with `GitConfig.parseRemotes`
is not proven. Deferred: a differential on a repository with `insteadOf` and
multiple push URLs, when the original IDE can run.

## Partial clone and promisor remote (GC-011)

Original support is unconfirmed in the sparse sources this session. No
partial-clone reader appears under `plugins/git4idea/backend/src/repo/`.

Rust adapter:

- `detect_partial_clone` reads `extensions.partialClone`,
  `remote.<name>.promisor`, and `remote.<name>.partialclonefilter` from the
  local config.
- Host Git `2.47.3` does not support `rev-parse --is-partial`. It echoes the
  unknown option with exit 0, so the adapter does not call it.

This is a Rust-only detection. It has no original differential.

## Alternates (GC-009)

Original support is unconfirmed in the sparse sources this session.

Rust adapter:

- `alternates_file` runs
  `git rev-parse --git-path objects/info/alternates`.
- `detect_alternates` returns `None` for an absent or empty file and otherwise
  returns each non-empty line unchanged.

This is a Rust-only detection. It has no original differential.

## Read-only repository (GC-043)

Original support is unconfirmed in the sparse sources this session.

Rust adapter:

- Every Git read sets `GIT_OPTIONAL_LOCKS=0`.
- A fixture with the owner write bit cleared still serves `status` and `log`
  on this host. The test restores the bits before cleanup and skips the root
  user.

This is a Rust-only check. It has no original differential.

## Missing objects (GC-012)

Original support is unconfirmed in the sparse sources this session.

Rust adapter:

- A missing commit or blob returns `RepoError::Git` with the Git stderr. The
  session does not substitute an empty result.
- A partial clone test removes the promisor remote, then reads a missing blob.
  The read returns an error. The test does not pretend the blob is present.

This is a Rust-only check. It has no original differential.

## Differential tests added this increment

All tests compare the adapter with raw `git` output on a temporary fixture:

- `gc_013_worktree_list_and_linked_session_match_git_cli`
- `gc_014_submodule_list_and_status_match_git_cli`
- `gc_011_partial_clone_detects_promisor_and_reads_bare_log`
- `gc_009_alternates_match_the_shared_clone`
- `gc_020_multiple_remotes_match_git_remote_verbose`
- `gc_012_missing_objects_return_an_error`
- `gc_043_read_only_work_tree_reads_status_and_log`

Command: `cargo test -p rebased-core`. Result: pass, 59 core tests and 9 probe
tests.

## Open items

- No JVM run. Each comparison above is source reading plus a Git CLI
  differential.
- The original `listWorktrees` and partial-clone behaviour still need a source
  read outside the current sparse set.
- The Rust adapter has no write, index, or merge feature for these rows.
