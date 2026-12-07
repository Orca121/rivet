# Git compatibility adapter on Linux

Date: 2026-12-07 (Asia/Shanghai).

Oracle commit for the original sources: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

## Host

Command: `git --version`
Result: `git version 2.47.3`

## Scope

New module: `native/rebased/core/src/git_compat.rs`.

The module is the adapter named `git-cli`. It uses `std::process::Command` only. The core crate stays free of dependencies. The module does not link `gix`.

Implemented detection:

- `GitVersion::parse` for the original Java version pattern. Missing groups become 0. The suffix is ignored.
- `host_git_version` with `git --version`.
- `specialty_available` for the eight version gates that the Git compatibility matrix uses.
- `detect_ref_format` with `git rev-parse --show-ref-format`.
- `extensions.refStorage` with `git config --get extensions.refStorage`.
- `detect_object_format` with `git rev-parse --show-object-format`.
- `detect_repo` returns `RepoGitFacts`.
- `init_repo` creates test fixtures with optional `--ref-format=` and `--object-format=`.
- `init_bare_repo` creates bare test fixtures with the same optional formats.
- `migrate_ref_format` migrates a repository across refs backends with `git refs migrate`.

## Matrix status

Detection covers these GC rows:

| Row | Detection |
|---|---|
| GC-001 refs backend files | `--show-ref-format` |
| GC-002 refs backend reftable | `--show-ref-format` and `extensions.refStorage` |
| GC-003 object format SHA-1 | `--show-object-format` |
| GC-004 object format SHA-256 | `--show-object-format` |

The adapter does not verify full original support. The write paths are scaffolding only. Full original-versus-Rust behavioural differentials wait for M1/M3.

## Tests

Command: `cargo test -p rebased-core --lib git_compat`
Result: pass. 9 tests, 0 failed.

The tests compare the adapter output with raw `git` output for the same commands. The default `files`/`sha1` repository is always tested. The `reftable` test runs when Git is 2.45.0 or later and `git init --ref-format=reftable` succeeds. The `sha256` test runs when `git init --object-format=sha256` succeeds. A fixture that the host cannot create is skipped, so older Git keeps a green suite. The ref-format migration test (`GC-006 write`) skips when `git refs migrate` is unavailable; it retries with an initial commit when an empty repository migration fails.

Command: `cargo test -p rebased-core`
Result: pass. 29 core tests and 9 probe tests (3 suites, 38 tests).

Command: `cargo fmt --check`
Result: clean.

## Write adapter scaffolding

Date: 2026-12-07 (Asia/Shanghai).

The write adapter `git-cli` now scaffolds the Git compatibility matrix fixtures through the Git CLI. It does not reimplement repository writes in Rust. These rows have a `git-cli` write adapter, marked scaffold:

| Row | Write adapter (`git-cli`, scaffold) |
|---|---|
| GC-005 write refs backend reftable | `init_repo(dir, Some("reftable"), None)` |
| GC-006 write migrate refs backend | `migrate_ref_format(repo, "reftable")` |
| GC-007 write SHA-256 with reftable | `init_repo(dir, Some("reftable"), Some("sha256"))` |
| GC-008 write bare repository | `init_bare_repo(dir, None, None)` |

The write tests are self-differential only: each compares post-write detection from the adapter with raw `git rev-parse` on the same repository. They do not claim original-versus-Rust behavioural parity. Original-versus-Rust differentials remain open for M1/M3.

## Extended detection helpers

Date: 2026-12-07 (Asia/Shanghai).

Oracle commit for the original sources: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

Additional `git-cli` detectors in `core/src/git_compat.rs`:

- `is_bare_repository` with `git rev-parse --is-bare-repository`.
- `is_shallow_repository` with `git rev-parse --is-shallow-repository`, falling back to `<git-dir>/shallow` on Git before 2.15.
- `list_attributes` with `git check-attr -a -- <path>`, returning `(attribute, value)` pairs.
- `sparse_checkout_list` with `git config --bool core.sparseCheckout` and `git sparse-checkout list`. It returns `None` when sparse checkout is disabled.
- `ls_files` with `git ls-files` for tracked-path checks.
- `RepoGitFacts` now carries `bare` and `shallow`, filled by `detect_repo`.

Matrix status: detection and fixture scaffolding only. These entries make no original-versus-Rust behavioural claim; those differentials remain open for M1/M3.

| Row | Detection |
|---|---|
| GC-008 bare repository | `is_bare_repository`, `RepoGitFacts::bare` |
| GC-015 sparse checkout | `sparse_checkout_list` |
| GC-026 attributes | `list_attributes` |
| GC-027 filters | `list_attributes`; `CAT_FILE_SUPPORTS_FILTERS` gate and `git cat-file --filters` smoke call |
| GC-029 textconv | `list_attributes`; `CAT_FILE_SUPPORTS_TEXTCONV` gate and `git cat-file --textconv` smoke call |
| GC-036 unicode paths | `ls_files`; fixture commits `你好.txt` |
| GC-039 symlinks | `git ls-files -s` fixture assertion of mode `120000` |
| shallow clone (detection) | `is_shallow_repository`, `RepoGitFacts::shallow` |

Tests are self-differential against raw Git CLI output only. Unsupported host features skip without failing: `--depth 1` clone, sparse checkout, symlinks, reftable, SHA-256, and refs migration.

Commands and results:

- `cargo fmt --check`: clean.
- `cargo test -p rebased-core --lib git_compat`: 15 passed, 0 failed (the 9 existing tests plus 6 new tests).
- `cargo test -p rebased-core`: 35 core tests and 9 probe tests, all passed.

## Remaining M1 read fixtures

Date: 2026-12-07 (Asia/Shanghai).

New `git-cli` detectors in `core/src/git_compat.rs`:

- `replace_refs` with `git for-each-ref --format=%(refname) %(objectname) refs/replace/`.
  The result is backend-neutral for `files` and `reftable`.
- `detect_fsmonitor` with `git config --get core.fsmonitor`. It returns `None`
  when the key is absent and the raw value otherwise.

`RepositorySession::commit_count` uses `git rev-list --count <start>` so a
surface can show the total and its residency limit.

New differential tests compare the adapter with raw Git CLI output on the same
fixture:

| Row | Fixture | Assertion |
|---|---|---|
| GC-017 replace refs | Commit `A`, a tree-compatible replacement commit `B`, `git replace A B` | `replace_refs` matches `for-each-ref`; `session.log` reads `B`; `git --no-replace-objects log` reads `A` |
| GC-021 fsmonitor | `core.fsmonitor` set to `true`, then to a hook path | `detect_fsmonitor` matches `git config --get` |
| GC-028 CRLF | `*.txt text eol=crlf`, then a two-commit history | `filtered_blob` matches `git cat-file --filters` and contains CRLF; the parsed diff matches `git diff` |
| GC-037 long paths | 22 nested path segments, over 260 bytes | status and log read; `ls_files` keeps the path; `filtered_blob` reads it |
| GC-041 corrupt objects | Loose blob and loose commit overwritten with a short invalid object | `filtered_blob`, `text_diff`, `log` and `commit_detail` return `RepoError::Git` |
| GC-042 lock files | Stale `.git/index.lock` plus an untracked file | `status` and `log` still read because the adapter sets `GIT_OPTIONAL_LOCKS=0` |

GC-040 Windows reserved names was open at this date. The section "Closed
read-only rows" below records the later classification test.

Commands and results:

- `cargo test -p rebased-core`: 67 core tests and 9 probe tests passed; 0 failed.
- `cargo test -p rebased-core --lib git_compat`: 17 passed, 0 failed.
- `cargo fmt --check`: clean.

These tests compare the adapter to the system Git CLI only. They do not claim
original-versus-Rust parity, and the original IDE remains unavailable.

## Closed read-only rows

Date: 2026-12-08 (Asia/Shanghai).

New `git-cli` detectors in `core/src/git_compat.rs`. The index reader in
`core/src/index.rs` parses the `.git/index` file directly, so it does not need
a Git child for the extension table.

- `read_index` and `detect_index` parse the index header, the entries and the
  extension table. `IndexFacts` reports the summary only.
- `detect_sparse_index` reads the `sdir` extension.
- `grafts_file` parses `<git-dir>/info/grafts`.
- `ref_namespaces` reads `refs/namespaces/` with `git for-each-ref`.
- `detect_untracked_cache` reads `core.untrackedCache` and the `UNTR`
  extension.
- `detect_racy_index` counts entries whose modification second equals the
  index file modification second.
- `detect_lfs` reads `filter=lfs` paths from `git check-attr` and the `git lfs`
  extension from `git lfs version`.
- `case_collisions` groups index paths by lowercase form.
- `windows_reserved_paths` and `is_windows_reserved_path` classify tracked
  paths. This host cannot test the Windows file system.
- `index_executable_paths` reports mode `100755` entries.

| Row | Fixture | Assertion |
|---|---|---|
| GC-016 sparse index | `git sparse-checkout init --cone --sparse-index` | `detect_sparse_index` matches `git ls-files --sparse`; the listing keeps the directory entry |
| GC-018 grafts | `info/grafts` with one graft line | `grafts_file` matches the parentage that `git log --format=%P` reports |
| GC-019 ref namespace | Two refs under `refs/namespaces/` | `ref_namespaces` matches `git for-each-ref refs/namespaces/` |
| GC-022 untracked cache | `core.untrackedCache` true, then a status run | `detect_untracked_cache` matches the config value and finds the `UNTR` extension |
| GC-023 racy index | Add and status in the same second | `detect_racy_index` reports the entries and status stays correct |
| GC-024 index extensions | Committed, sparse and untracked fixtures | `detect_index` lists `TREE`, `sdir` and `UNTR` where the fixture has them |
| GC-025 Git LFS | `.gitattributes` with `filter=lfs` | `detect_lfs` matches `git check-attr`; the host has no `git-lfs` runtime, so the runtime check reports absence |
| GC-038 case collisions | `README.md` and `readme.md` both tracked | `case_collisions` matches the lowercased `git ls-files` groups |
| GC-040 Windows reserved names | Tracked path `aux.txt` | `windows_reserved_paths` classifies the path; the Windows checkout path is untested |
| GC-044 permission changes | `chmod +x` on a tracked file | `index_executable_paths` and `status` report the mode change, and `git status --porcelain=v1` agrees |

Row GC-045 stays `blocked_host_simulation`. A full file system is not safe to
create on this host, so no disk-full test runs.

Commands and results:

- `cargo test -p rebased-core`: 81 core tests and 9 probe tests passed; 0 failed.
- `cargo test -p rebased-core --lib git_compat`: 27 passed, 0 failed.
- `cargo fmt --check`: clean.

These tests compare the adapter to the system Git CLI only. They do not claim
original-versus-Rust parity, and the original IDE remains unavailable.
