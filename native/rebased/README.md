# Rebased native (Rust) workspace

This workspace is the native rewrite of Rebased. It stays under
`native/rebased/` and does not change the original IntelliJ or Rebased code.
The original JVM application remains the default release until M6.

## UI reference

Start with the [UI reconstruction plan](../../docs/rust-migration/UI-PLAN.md).
Build shared controls and the workspace first. Verify Git Log before extending other surfaces.

Use the original Rebased application as the reference for JetBrains New UI
appearance and behavior. Keep its product-specific defaults, including the
Log in the editor area. Compare layout, spacing, icons and typography in both
themes. Check keyboard shortcuts, focus, selection and scroll position during
the same workflow in both applications. Use GPUI Kit components with the
Rebased theme and interaction rules.

Set `REBASED_START=controls` to open the component preview without a repository or settings file.
Set `REBASED_THEME=light` for a light preview, or use the theme button.
Use Tab and Shift+Tab to move between controls. Use Enter or Space to activate a focused button.
Right-click a sample row to check the menu. The application uses Ctrl+Tab to cycle through pages.

## Crate map

- `core` has no UI dependency. It holds the Git CLI adapter, the repository
  read session, the write adapters, the query index, the local history store,
  the text index, the shelf, the bookmarks and the multi-repository log.
- `app` renders the GPUI surfaces: welcome and clone, status, log, commit,
  diff, merge, branches, stash, shelf, blame, file history, search, rebase,
  project view, local history, bookmarks, tags, credentials, settings, multi
  repository, GitHub pull requests and GitLab merge requests.
- `app/src/github.rs` uses the `gh` CLI for pull requests. It does not store a
  token. `core/src/bin/probe.rs` measures memory and frame times.

## Native workflows

- Open Settings with 9. The Log setting selects an editor tab or a bottom tool window.
  Each mode saves its own panel positions, sizes and active tabs beside the settings file.
  Press 2 to reveal Log and 3 to open Diff. A branch click in Log filters history.
- Select Import Rebased settings to read the original options directory.
  Windows uses `%APPDATA%/detachhead/IdeaIC1.1/options`. Override it with `REBASED_IDEA_OPTIONS`.
  Supported values include Log placement, recognized themes and recent local Git repositories.
  Undo restores the entire native settings snapshot taken before import.
- In the Commit pane, Enter adds a line. The Commit button writes the index.
  Amend loads the previous message. Commit and Push prepares a separate review after a successful commit.
  Click the destination to cycle remotes. Push sends the reviewed object without force.
- GitLab uses curl with a header pipe. Public reads work without a token.
  Set `GITLAB_TOKEN` for authenticated requests. Rust parses the responses.
- Open Terminal in the console or press F2. F2 returns focus to the workspace.
  Shift+Page Up and Shift+Page Down scroll the terminal history. The shell
  persists across tab changes. Opening another repository ends the session.
- In Log, use Ctrl+click to toggle a row and Shift+click to select a range.
  Ctrl+A selects the loaded page. Details cover the first 50 selected commits.
- Search uses the indexing switch in Settings. Press I outside the query field
  to build an index. Opening Search refreshes an existing index in the background.
- For Local History migration, use copies of LocalHistory and caches/content.dat
  from the same closed IDE instance. Set REBASED_INTELLIJ_HISTORY to the copied
  directory and REBASED_INTELLIJ_VFS to the copied content.dat file.
  Press I in Local History to import revisions matching this repository path.
  Press I again to hide or restore that imported timeline. Left and Right
  switch files. Enter writes the selected revision to the work tree after
  a backup. Disabling the import does not undo work tree edits.

## Current status

See the [Windows review](evidence/reports/native-review-2026-12-13.md) for checks and gaps across M0 through M5.
The original JVM application remains the default. Full UI parity and matched performance measurements remain open.

## Dependency pin

`Cargo.toml` fixes the `gpui` package to `gpui-kit =0.13.0` with the
`gpui-pre`, `component` and `assets` features. `Cargo.lock` pins the checksum.
Do not run `cargo update` here without a dependency review.

## Gates

Run these commands from `native/rebased/`.

- `cargo test --locked --workspace` runs local tests. Some checks need explicit fixtures or network access.
- `cargo fmt --check` checks the format.
- `cargo tree -e features` prints the dependency tree.
- `cargo deny check` checks licences, advisories and bans.
- `cargo about generate -o evidence/reports/licences.html about.hbs` writes the licence report.
- `cargo build --release -p rebased-app` builds the release app.

Read `evidence/README.md` for the measurement method and the platform status.
Read `HOW_TO_REVIEW.md` for the review points.
