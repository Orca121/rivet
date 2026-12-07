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
