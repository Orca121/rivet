# Rebased native (Rust) workspace

This workspace is the native rewrite of Rebased. It stays under
`native/rebased/` and does not change the original IntelliJ or Rebased code.
The original JVM application remains the default release until M6.

## Crate map

- `core` has no UI dependency. It holds the Git CLI adapter, the repository
  read session, the write adapters, the query index, the local history store,
  the text index, the shelf, the bookmarks and the multi-repository log.
- `app` renders the GPUI surfaces: welcome and clone, status, log, commit,
  diff, merge, branches, stash, shelf, blame, file history, search, rebase,
  project view, local history, bookmarks, tags, credentials, settings, multi
  repository, GitHub pull requests and read-only GitLab merge requests.
- `app/src/github.rs` uses the `gh` CLI for pull requests. It does not store a
  token. `core/src/bin/probe.rs` measures memory and frame times.

## Current status

The M0 to M4 milestones are recorded in `docs/rust-migration/`. M5 is in
progress. Per-feature evidence is in `evidence/reports/`; open limits are in
each report. The GitHub surface is a functional panel, not a replica of the
original GitHub tool window.

## Dependency pin

`Cargo.toml` fixes the `gpui` package to `gpui-kit =0.13.0` with the
`gpui-pre`, `component` and `assets` features. `Cargo.lock` pins the checksum.
Do not run `cargo update` here without a dependency review.

## Gates

Run these commands from `native/rebased/`.

- `cargo test -p rebased-core --lib` runs 190 tests; one network test is
  ignored by default.
- `cargo test -p rebased-app` runs 11 tests; the GitLab network test is
  ignored by default.
- `cargo fmt --check` checks the format.
- `cargo tree -e features` prints the dependency tree.
- `cargo deny check` checks licences, advisories and bans.
- `cargo about generate -o evidence/reports/licences.html about.hbs` writes the licence report.
- `cargo build --release -p rebased-app` builds the release app.

Read `evidence/README.md` for the measurement method and the platform status.
Read `HOW_TO_REVIEW.md` for the review points.
