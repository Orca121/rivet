# M0 GPUI kill-gate vertical slice

This workspace tests whether GPUI can host the four Rebased surfaces. It stays
under `native/rebased/`. It does not change the original IntelliJ or Rebased
code.

## Crate map

- `core` holds four data models and has no UI dependency. It holds the virtual
  log, the large file view, the text diff and the three-way merge.
- `app` renders the four surfaces with GPUI. It shows the log in two layouts,
  a 10 MB editor, a text diff and a three-way merge with conflict resolution.
- `core/src/bin/probe.rs` measures memory and frame times for the evidence.

## Dependency pin

`Cargo.toml` fixes `gpui` at `=0.2.2`. It disables default features. The app
adds a frozen feature list for each platform. `Cargo.lock` pins the checksum.
Do not run `cargo update` here.

## Gates

Run these commands from `native/rebased/`.

- `cargo test -p rebased-core` runs the data model tests.
- `cargo fmt --check` checks the format.
- `cargo tree -e features` prints the dependency tree.
- `cargo deny check` checks licences, advisories and bans.
- `cargo about generate -o evidence/reports/licences.html about.hbs` writes the licence report.
- `cargo build --release -p rebased-app` builds the release app.

Read `evidence/README.md` for the measurement method and the platform status.
Read `HOW_TO_REVIEW.md` for the review points.
