# Git compatibility adapter on Linux

Date: 2026-12-07 (Asia/Shanghai).

Oracle commit for the original sources: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

## Host

Command: `git --version`
Result: `git version 2.47.3`

## Scope

New module: `native/rebased/core/src/git_compat.rs`.

The module is the read adapter named `git-cli`. It uses `std::process::Command` only. The core crate stays free of dependencies. The module does not link `gix`.

Implemented detection:

- `GitVersion::parse` for the original Java version pattern. Missing groups become 0. The suffix is ignored.
- `host_git_version` with `git --version`.
- `specialty_available` for the eight version gates that the Git compatibility matrix uses.
- `detect_ref_format` with `git rev-parse --show-ref-format`.
- `extensions.refStorage` with `git config --get extensions.refStorage`.
- `detect_object_format` with `git rev-parse --show-object-format`.
- `detect_repo` returns `RepoGitFacts`.
- `init_repo` creates test fixtures with optional `--ref-format=` and `--object-format=`.

## Matrix status

Detection only. The read adapter `git-cli` now covers these GC rows:

| Row | Detection |
|---|---|
| GC-001 refs backend files | `--show-ref-format` |
| GC-002 refs backend reftable | `--show-ref-format` and `extensions.refStorage` |
| GC-003 object format SHA-1 | `--show-object-format` |
| GC-004 object format SHA-256 | `--show-object-format` |

The adapter does not verify full original support. Write adapters stay open. Reftable migration and all write paths stay open. Full original-versus-Rust behavioural differentials wait for M1.

## Tests

Command: `cargo test -p rebased-core --lib git_compat`
Result: pass. 5 tests, 0 failed.

The tests compare the adapter output with raw `git` output for the same commands. The default `files`/`sha1` repository is always tested. The `reftable` test runs when Git is 2.45.0 or later and `git init --ref-format=reftable` succeeds. The `sha256` test runs when `git init --object-format=sha256` succeeds. A fixture that the host cannot create is skipped, so older Git keeps a green suite.

Command: `cargo test -p rebased-core`
Result: pass. 25 core tests and 9 probe tests.

Command: `cargo fmt --check`
Result: clean.
