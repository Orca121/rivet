# Repository Guidelines

## Project Overview

- `Orca121/Rivet` is a fork of `DetachHead/rebased`, a standalone Git client built on the IntelliJ Platform.
- The original product is Kotlin and Java on Swing and JetBrains Runtime 25. It lives on `master` and stays the default release during the rewrite.
- The active work is a native Rust rewrite with no JVM, no JBR, no JNA and no JNI. It lives in `native/rebased/` and uses GPUI.
- `rewrite-guide.md` is the authoritative construction plan. It defines milestones M0 to M7, release gates and the MVP boundary.
- `docs/rust-migration/M0.md` mirrors the M0 record. Status lives in that file, not in the guide.
- The milestone branches are `m0` to `m3`. Each branch carries implementation and evidence. The `master` copy of the guide wins on conflict.

## Architecture & Data Flow

Two tracks share one repository:

- **JVM track**: `platform/`, `plugins/`, `java/`, `python/`, `native/` and the root Bazel build. The `.iml` files are the module source of truth.
- **Rust track**: `native/rebased/core` (models) and `native/rebased/app` (GPUI surfaces). Cargo builds it; Bazel does not.

Rust read path:

1. `app/src/main.rs` builds `GitPanel` and calls `RepositorySession`.
2. `core/src/repo.rs` opens the repository through `core/src/git_compat.rs`.
3. The `git-cli` adapter runs the host `git` executable and parses the output into models.
4. Models cover status, log, commit detail, diff, index, commit-graph, topology and a query index.

Rust write path:

- `core/src/write_ops.rs` drives commit, branch, merge, stage and unstage, remote, fetch, pull and push through the same `git` executable.
- Line and hunk staging builds a unified patch in Rust and applies it with `git apply`.

Key invariants:

- `core` has no `[dependencies]` and no UI import.
- Every Git call sets `GIT_OPTIONAL_LOCKS=0`.
- The UI layer does not parse Git output. All parsing stays in `core`.
- The Rust release must not load the JVM, JBR, JNA or JNI.

## Key Directories

| Path | Purpose |
|---|---|
| `native/rebased/core/src/` | UI-free models and the Git CLI adapter |
| `native/rebased/app/src/main.rs` | GPUI application and all surfaces |
| `native/rebased/evidence/` | Reports, raw samples, screenshots and fixture tools |
| `platform/`, `plugins/`, `java/`, `python/` | Original IntelliJ modules and plugins |
| `docs/rust-migration/` | M0 record, feature inventory and performance baseline |
| `build/` | JPS-to-Bazel generation and test runner scripts |
| `.agents/skills/` | Agent skills; read `INDEX.md` before a matching task |
| `.ai/` | Guide template, tool permissions and render scripts |

## Development Commands

Rust work runs from `native/rebased/`:

```bash
cargo test -p rebased-core --lib
cargo test -p rebased-core --lib repo::tests::      # one module
cargo test -p rebased-core --lib -- --exact repo::tests::open_reads_the_facts_of_a_worktree
cargo fmt --check
cargo check -p rebased-app
cargo deny check
cargo build --release -p rebased-app
```

Do not run `cargo update`. `gpui` is pinned to `=0.2.2`, and `vendor/xattr-0.2.3` is a deliberate patch.

JVM tests require a module and an FQN:

```bash
./tests.cmd --module <iml-name> --test <fully.qualified.ClassName>
./tests.cmd --module <iml-name> --test <FQN>#<method>
```

Build and format:

```bash
bazel build <target>
bazel run //:format.check
bazel run //:format
./build/jpsModelToBazelCommunityOnly.cmd
```

Register a changed module before regeneration:

```bash
bun build/jps-module.mjs register <path-to.iml> --fix-iml-eof
```

## Code Conventions & Common Patterns

- **Rust errors**: adapters return `Result<T, String>` with the Git stderr. `repo.rs` maps them to `RepoError`.
- **Rust tests**: each module owns a `#[cfg(test)] mod tests` with local `TempRepo` or `TempDir` helpers. Raw `git` output is the oracle.
- **Platform gates**: use `#[cfg(unix)]` or `#[cfg(windows)]` for file modes, symlinks and reserved names. Do not return early inside compiled code.
- **Git compatibility tests**: name them `gc_NNN_<behavior>`. Performance and milestone evidence uses `m1_`, `m2_` or `m3_` prefixes.
- **Dependency pins**: keep `gpui` exact. A new crate needs licence review and a `cargo deny` run.
- **JVM modules**: edit the `.iml`, never `.idea/modules.xml`. `BUILD.bazel` files are generated.
- **User strings**: put them in `*.properties` for localization.
- **Search tools**: prefer `ijproxy` for symbol and text search. Fall back to `./tools/rg.cmd` and `./tools/fd.cmd`. Do not use `find` or `grep` in shell pipelines.
- **Writing**: use ASD-STE100 Simplified Technical English. Keep sentences at or under 25 words. Put rationale in the commit message, not in a code comment.
- **Workspace isolation**: do not create a worktree or clone without an explicit request. Read `.ai/workspace-isolation.md` first.

## Important Files

| File | Role |
|---|---|
| `rewrite-guide.md` | Authoritative plan, milestones and gates |
| `docs/rust-migration/M0.md` | M0 baseline, matrices, status and review record |
| `docs/rust-migration/FEATURE_INVENTORY.json` | Machine-readable feature coverage |
| `docs/rust-migration/PERFORMANCE_BASELINE.json` | P0 to P12 scenario records |
| `native/rebased/core/src/lib.rs` | Crate module map and public re-exports |
| `native/rebased/core/src/repo.rs` | `RepositorySession`, the main read API |
| `native/rebased/core/src/write_ops.rs` | Write adapters |
| `native/rebased/app/src/main.rs` | GPUI entry point and surfaces |
| `native/rebased/evidence/README.md` | Measurement method and limits |
| `native/rebased/HOW_TO_REVIEW.md` | Review checklist for the M0 gate |
| `MODULE.bazel`, `.bazelrc`, `.bazelversion` | Bazel module pins and flags |
| `tests.cmd` | JVM test runner |

The root `AGENTS.md` was generated from `.ai/guide.md`. This revision is hand-maintained; keep `.ai/guide.md` in sync when the rules change.

## Runtime/Tooling Preferences

- **Rust**: stable toolchain 1.100.1 on this host. The default target is `x86_64-pc-windows-gnu`.
- **Bazel**: the JetBrains fork, launched through `bazel.cmd`. Do not call a system Bazel.
- **JVM**: JBR 25 for runtime; the build sets Java language level 25.
- **Git**: 2.45 or later for reftable tests. Tests skip a feature when the host Git is older.
- **Windows**: release build of `rebased-app` needs `fxc.exe` from the Windows SDK. This host lacks it, so Windows release builds are blocked.
- **No JVM in Rust**: a JVM, JBR, JNA or JNI dependency fails the boundary gate.

## Testing & QA

- **Rust suite**: 158 tests in total. The `core` library holds 145; two are `cfg(unix)` only, so Windows runs 143. `probe` holds 9 and `app` holds 4.
- **JVM suite**: run with `tests.cmd`. Modules listed in `build/bazel-migrated-test-modules.txt` use `bazel test` instead.
- **Golden data**: IntelliJ tests read fixtures under `plugins/*/testData`. Resolve them with `TestDataUtil.basePath`.
- **Evidence**: keep raw samples in `native/rebased/evidence/samples/`, reports in `reports/`, and captures in `screenshots/`.
- **Fixtures**: `evidence/tools/build_fixture.py` writes a deterministic repository and a manifest. Use the manifest in every report.
- **Gates**: a performance claim needs the original and Rust on the same machine, repository copy and Git version. A reported slowness is the baseline; do not rerun it to confirm.
- **Completion**: do not claim an M0 to M7 exit condition without a command and a result. Mark an untested platform as untested.
