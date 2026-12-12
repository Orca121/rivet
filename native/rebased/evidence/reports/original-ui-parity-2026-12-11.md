# Original UI baseline and parity matrix, 2026-12-11

This report freezes the original UI at the installed Rebased 1.1.24 build and
lists the gap to the Rust GPUI client. The product is earlier than the 1.1.25
asset named in `BASELINE_DEBT.md`; see `original-p4-2026-12-11.md`.

## Capture environment

| Item | Value |
|---|---|
| Product | Rebased 1.1.24, build `263.7307.SNAPSHOT` |
| Executable SHA-256 | `1b308fae4b2f2a83677666facb9a2071f88ca31144960cba25d360965c048fea` |
| Host | Windows 11, x64, physical 2880 by 1800, Windows scale 200 percent |
| Window capture | 2880 by 1704 physical, about 1440 by 852 logical |
| Theme | default dark |
| Repository | `D:\m0-baseline\fixtures\p4-repo`, except the merge captures |
| Merge fixture | `D:\m0-baseline\fixtures\ui-merge`, conflict left unresolved |

## Screenshot manifest

| File | State |
|---|---|
| `01-welcome.png` | Welcome page, recent projects, version footer |
| `02-status.png` | Commit tool window: Changes and Log side by side |
| `03-log-editor.png` | Log opened in the editor area |
| `04-log-toolwindow.png` | Log tool window, branch pane, details and Git console |
| `05-commit-detail.png` | Log table with a commit selected and the details pane |
| `06-commit-dialog.png` | Commit panel: changes tree, Amend, message, Commit and Push |
| `07-branches.png` | Branch popup and context menu, Git console visible |
| `08-diff.png` | Repository Diff editor: side-by-side with gutter |
| `09-merge-conflict.png` | Conflicted file with the unresolved-conflict banner |
| `09-merge-editor.png` | Merge Revisions dialog: Local, Result, Remote, conflict actions |
| `10-search-everywhere.png` | Search Everywhere with All, Files, Symbols, Actions and Text tabs |
| `11-settings.png` | Settings, Version Control, Log page |
| `12-terminal.png` | Built-in Terminal tool window at the repository root |

## Product shape

The original is an IntelliJ shell with a Git tool window, not a set of
full-window pages:

- top bar: project selector, branch, update, run and search/settings icons
- left tool-window stripe
- bottom status bar
- Git tool window: Commit pane, Log table, commit details, Git console
- editor tabs: Repository Diff and file editors

## Parity matrix

Severity: **P1** blocks daily use; **P2** blocks visual parity; **P3** polish.

| Area | Original | Rust now | Gap |
|---|---|---|---|
| Shell | IntelliJ chrome, tool-window stripe, status bar | Custom surface tab rows | P1/P2. Need a shell layer before page work |
| Welcome | Recent projects, actions, version footer | Text list and key hints | P2 |
| Status/Commit | Commit pane beside Log: Changes tree, checkboxes, Amend, message, Commit/Push, console | Separate Status full-window list and Commit surface | P1. Commit pane and console are absent |
| Log | Table with graph, Author/Date/Hash columns, branch tree, filters, toolbar | Simplified list; `/` filter; no graph/columns | P1/P2. Needs table model and graph column |
| Commit detail | Right details pane with metadata and files | Commit detail/diff surfaces | P2. Layout and metadata differ |
| Diff | Side-by-side editor with gutter and change arrows | Unified text panel | P1/P2. Needs side-by-side viewer |
| Merge | Three-pane Merge Revisions dialog, Apply Left/Right, Apply Changes | Stacked text with Accept ours/theirs/base | P1. Needs three panes and conflict navigation |
| Branches | Branch tree popup with actions | Branches list surface | P2 |
| Search Everywhere | Tabs All/Files/Symbols/Actions/Text, include non-project | Ranked single list | P2 |
| Settings | IntelliJ settings tree and per-page controls | Three custom toggles | P2. Needs tree and Git/Log page |
| Terminal | Built-in PTY terminal, Local tab | Absent | P1, blocked on a PTY dependency |
| Git console | Command log inside Git tool window | Absent | P2 |
| Editor tabs | File tabs and diff tabs | Demo editor only | P2 |

**Pixel parity is not met.** The Rust client is a functional set of surfaces
with a different shell.

## Suggested order

1. **Shell**: top bar, left stripe, bottom status bar, resizable content host.
2. **Git tool window**: Commit pane + Log table + details + Git console. This
   covers Status, Log, Commit and commit detail in one layout.
3. **Side-by-side Diff** with shared row model and gutter.
4. **Merge Revisions** three-pane dialog.
5. **Branches, Settings, Search Everywhere** page parity.
6. **Terminal** after the PTY dependency and licence review.
7. Welcome, editor tabs and polish.

## Next evidence

- Extract the original icons and colour tokens from the Rebased installation
  before shell work, so parity does not use guessed assets.
- Capture the Rust client at the same 200 percent scale and window size for
  side-by-side comparison.

## First shell pass, 2026-12-11

Implemented in `app/src/main.rs`:

- top bar with project, branch, search, settings and GitHub entry
- left tool-window stripe with Git, Project, Branches, Log, Search, Bookmarks and Settings
- bottom status bar with branch, Git, change count and repository path
- Status now renders a Git workspace: Commit pane, Log table, details and a
  Git console in one layout
- window starts at 1440 by 900 logical; captured at 200 percent scale as
  2910 by 1830 physical

Screenshot: `evidence/screenshots/rust-shell-2026-12-11.png`.

Remaining gaps in this pass:

- Commit pane has one status list; no Changes/Unversioned folder trees.
- Log table has no graph column, column headers, branch pane or filter popups.
- The Log header spans the whole center column instead of the table width.
- Left stripe uses glyphs, not the original icons.
- Git console shows only the last note, not a command history.
- Buttons and border colours are approximations of the original theme.

## Second pass: status groups and log columns, 2026-12-11

Implemented:

- Commit pane splits tracked Changes from Unversioned Files.
- Log rows are one line with Subject, Author, Date and Hash columns and a
  column header.
- Subject, author and date are clipped to their column width.

Screenshot: `evidence/screenshots/rust-log-table-2026-12-11.png`.

Known gaps in this pass:

- Header and row columns are not pixel aligned yet; the scrollbar width and
  cell padding differ.
- Date shows only the day, not the time.
- The graph column is a flat marker, not the real lane graph.
- No column resizing, sorting, branch pane or filter popups.

## IntelliJ palette pass, 2026-12-11

The shell now uses colours sampled from the 1.1.24 screenshots:

| Token | Value | Use |
|---|---|---|
| app background | `#191a1c` | frame and commit pane |
| panel | `#26282c` | top bar, stripe, status bar, table header |
| log background | `#1d2336` | Log table |
| text | `#d1d3d9` | primary text |
| muted | `#8c8f95` | secondary text |
| border | `#40434a` | separators |
| selection | `#2a4371` | selected row |
| accent | `#3871e1` | primary action and active icon |

The sampled values match Jewel's New UI palette and OpenIDEA's `DESIGN.md`.
Screenshot: `evidence/screenshots/rust-shell-palette-2026-12-11.png`.

The header and row columns are still not aligned; the next pass takes the
column/box model from IntelliJ's table header and the OpenIDEA log CSS.

## Log alignment fix, 2026-12-12

Header and row cells now use identical widths and `flex_none`, so the Subject,
Author, Date and Hash columns line up. The date shows `YYYY-MM-DD` without
clipping. The Log table uses the sampled `#1d2336` background.

Screenshot: `evidence/screenshots/rust-log-aligned-2026-12-12.png`.

Still open: real graph lanes, column resizing, branch tree and filter popups.

## Log parent data, 2026-12-12

`CommitSummary` now carries the parent object IDs, read in the same `git log`
record as the author fields. This is the input the OpenIDEA lane algorithm
needs; the UI still draws a placeholder graph until the lane layout is ported.

## Graph lanes, 2026-12-12

`core/src/graph_lanes.rs` lays out lanes from the parent IDs in each commit.
`GraphRow` carries the node lane, color slot and live lane count. The Log uses
that row to draw a node and the other live lanes, so a merge shows two lanes
until the branches join. Tests cover linear history, a merge that joins, and a
root commit that frees its lane.

Screenshot: `evidence/screenshots/rust-graph-lanes-2026-12-12.png`.

The graph is still text glyphs, not curves; colors do not persist across rows
yet. The next step is a canvas path renderer with stable lane colors.

## Canvas graph and change tree, 2026-12-12

- The graph column is a GPUI canvas: lane lines, merge curves and a lane-coloured
  node per commit. `GraphRow` now carries the before/after lanes and parent
  lanes needed by the painter.
- Commit/Unversioned render as a collapsible directory tree with indentation,
  file counts and per-file selection. Directory state is cached and rebuilt
  after a refresh or toggle.
- A unit test covers directory grouping and expansion.

Screenshot: `evidence/screenshots/rust-graph-tree-2026-12-12.png`.

Still open: lane colours do not persist through filtering, graph hit targets,
file checkboxes are display-only, and untracked directories can arrive as one
Git entry unless `git status -uall` is used.

## Untracked files in the tree, 2026-12-12

`RepositorySession::status` now passes `--untracked-files=all`, so an untracked
directory appears as its files and the tree shows a real count. The existing
status test compares the same command. Screenshot:
`evidence/screenshots/rust-tree-uall-2026-12-12.png`.

## Functional change checkboxes, 2026-12-12

Each file row now reflects the index: a staged file is checked, an unstaged or
untracked file is empty. Clicking the checkbox calls `stage_path` or
`unstage_path`, records the result in the Git console note and refreshes the
tree. Screenshot: `evidence/screenshots/rust-tree-checkboxes-2026-12-12.png`.

## Side-by-side commit diff, 2026-12-12

The commit diff now renders two columns with independent old/new line numbers,
removed-line and added-line tints, and a divider. Contiguous removals and
additions are paired by index; a one-sided hunk leaves the other side empty.
A unit test checks pairing and line numbers.

Screenshot: `evidence/screenshots/rust-side-by-side-diff-2026-12-12.png`.

Hunk headers still appear as normal rows, and the write/staging diff keeps the
single-column view.

## Real merge stages, 2026-12-12

`RepositorySession::merge_versions` reads index stages 1/2/3 for a conflicted
path. Opening Merge loads the first conflict and renders Local (ours), Result
and Remote (theirs) with Accept Left/Right and Keep Base. The header shows the
path. A core test creates a real conflict and checks all three stages.

Screenshot: `evidence/screenshots/rust-merge-revisions-2026-12-12.png`.

Still open: applying a resolution writes only the in-memory model; the merge
dialog is an in-page panel, not a modal; no per-hunk conflict navigation.

## Window sizing, 2026-12-12

The window starts at 80 percent of the primary display and is centred, instead
of filling the screen. GPUI's Windows backend does not implement
`start_window_move`, so dragging uses the native Windows title bar. The 80
percent size leaves margins on all sides for that drag.

Screenshot: `evidence/screenshots/rust-windowed-2026-12-12.png`.
