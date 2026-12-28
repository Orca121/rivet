# How to review this slice

This file lists the review points for the M0 kill gate. Each point names the
command or the file that answers it.

## Dependency pin

- Check `Cargo.toml` for `gpui = "=0.2.2"`. No caret and no wildcard may appear.
- Check `Cargo.lock` for one `gpui` package at `0.2.2` with a checksum.
- Run `cargo tree -e features -p rebased-app`. Compare the tree with
  `evidence/reports/dependency-tree.txt`. Record every duplicate version.
- Run `git diff -- Cargo.lock` to detect an unreviewed crate addition.

## Licences

- Read `deny.toml`. The `allow` list must not grow without a note here.
- `MPL-2.0` is allowed since 2026-12-07 by an explicit decision. It is a
  file-level copyleft. Three crates reach `gpui` under it: `cbindgen` (build
  only), `dwrote` and `option-ext`. See `evidence/reports/licence-scan.md`.
- Read `evidence/reports/cargo-deny-linux.txt` (current Linux run) and
  `evidence/reports/cargo-about.html`. On Linux 2026-12-07, `cargo deny check`
  passes advisories, bans, licenses and sources after `serde_json` 1.0.157.
  `MPL-2.0` is allowed by decision for the three gpui-reachable crates.
  `cargo-about.html` was generated on Linux the same day.
- Read `evidence/reports/licence-scan.md` for the current findings.
- Read `evidence/reports/system-libraries.md`. It maps each sys crate to its
  system library. cargo-deny and cargo-about do not read system libraries.
- GPUI declares Apache-2.0. That fact alone does not pass this gate. Upstream
  issue zed-industries/zed#55470 concerns licence compatibility. Rescan the
  whole tree after every GPUI upgrade.

## Boundary

- Run `git status --porcelain`. Only `native/rebased/` and the untracked
  `gpui.json` may appear. The original IntelliJ and Rebased paths must not appear.
- Run `cargo tree -e normal`. No JVM, JBR, JNA or JNI crate may appear.
- The `core` crate has no `[dependencies]` in its manifest.

## Vertical slice

- Run the [Windows workspace probe](evidence/reports/m0-windows-views.md) with a fresh profile.
- Check the repository Log in the center and bottom docks. Both must show the graph, filters and Git history.
- Open a changed file from Commit. Check the file tabs, line numbers and both sides of the Git diff.
- Open a file over 10 MiB from Project. Check the byte count and last line against the fixture.
- Open a conflicted file. Preview a side and cancel. Check HEAD, the index stages and the worktree file.
- Run `cargo test -p rebased-core --lib -- project:: write_ops::conflict::` for reader and conflict tests.
- The synthetic frame benchmark has no repository panels. Its screenshots cannot verify the workspace.

## Evidence method

- Check `evidence/README.md`. It must name a release build, a sampling interval
  of 10 ms or less, the OS high-water marks and a separate GPU column.
- Read the raw samples in `evidence/samples/`. Do not accept a report that has
  no raw samples.
- Check the hardware and the build hash in each report.

## Input and accessibility

- Read `evidence/reports/input-methods.md` and
  `evidence/reports/accessibility.md`. They must give reproducible steps for
  CJK input, dead keys, the accessibility tree and keyboard navigation.
- Check that Windows, macOS and Linux are named. Mark any untested platform.

## Commit discipline

- Run `git log -1` and confirm this slice added no commit.
- Confirm no `git push` happened.
- Confirm `gpui.json` is untracked and empty.
