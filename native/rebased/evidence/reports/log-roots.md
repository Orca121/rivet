# POST-020 Multi-repository history in Git Log

Open **Log** and choose **Paths**. In narrow layouts, open the filter menu and choose **Paths**.
The Roots section lists recent repositories. Select another root to include it or use **All Repositories**.
Ctrl-click a repository to see only that repository. Choose **Current Repository Only** to return to the workspace log.
When a path filter is active, choosing a root clears that path filter and shows the chosen root.

The [Log toolbar](../../app/src/log_view.rs), [commit graph](../../app/src/log_rows.rs) and [details](../../app/src/log_detail.rs) serve both single and combined history.
The [root filter](../../app/src/multi.rs) replaces the separate list and its Show Log and Load More buttons.
The stripe at the start of a row identifies its repository. Click it to show or hide names. Hover to see the path.
The branch, user, date, path and text controls apply to combined history.
Selecting a row reads files, details, containing branches and the diff from its repository. It keeps the current workspace open.

## Git behavior

The [reader](../../core/src/multi_repo.rs) takes a snapshot of the starting revisions for each selected repository.
It merges queues by author time. It respects the Git order within each repository.
Scrolling near the last visible records requests up to 100 additional commits.
Refresh reads new starting revisions. Cancel stops further reads after the current Git call.
Changing filters discards stale results. The app uses native Git.

The [previous Windows report](combined-history.md) describes the retired standalone list.
The [reference toolbar](../../../../platform/vcs-log/impl/src/com/intellij/vcs/log/ui/filter/StructureFilterPopupComponent.java) groups roots with paths.
The [reference renderer](../../../../platform/vcs-log/impl/src/com/intellij/vcs/log/ui/table/NewUiRootCellRenderer.kt) draws stripes for adjacent rows from the same root.

## Checks

Use the [Project fixture](../samples/project-tabs/project-sample.manifest.json) and three repositories from the [probe](../tools/probe_multi.py).
Each extra repository contains 34 commits. Its file name and contents identify the repository.
Run in `native/rebased` with a fresh output directory.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib repo::tests:: -j 2 -- --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/roots --repositories
```

## Windows results

The [sample](../samples/log-roots.json) records a 2880 × 1704 window at 192 DPI.

1. Open [Paths](../screenshots/log-roots/paths.png) and select all four roots. Check the [combined graph](../screenshots/log-roots/combined.png).
2. Select [canvas](../screenshots/log-roots/detail.png). Click its stripe to [expand names](../screenshots/log-roots/names.png).
3. Select [beacon](../screenshots/log-roots/other-root.png). Verify that its file list differs from canvas.
4. Collapse names and scroll past the first 100 rows to the [Project commit](../screenshots/log-roots/last.png).
5. [Exclude beacon](../screenshots/log-roots/filtered-roots.png) and verify the remaining colors. Return to [one repository](../screenshots/log-roots/single.png).

The checks passed. HEAD and status were unchanged in all four repositories. The Project index and working diff were unchanged.
The repository suite passed 50 tests. The app suite passed 145 tests and skipped four external checks.
Formatting and the release build passed. The desktop shortcut targeted the tested executable.
SHA-256 `7780C1ED32733E5BAD15D8507CE7BA19497B584821A4B274E08A6440E4E621A7`.

## Refresh and Diff on Windows

The [second run](../samples/log-root-diff.json) used the same four fixtures and commands with a new output directory.
The detail pane now shows a color marker and repository name before the parent path.
Hover over that row to see the full path.

1. Select [beacon in row 2](../screenshots/log-root-diff/other-root.png). [Refresh](../screenshots/log-root-diff/refreshed.png) keeps the selected row, file and scroll position.
2. Double-click `beacon.txt`. The [Diff header](../screenshots/log-root-diff/diff.png) identifies beacon. The two sides show revisions 33 and 34.
3. Press Escape. The [Log](../screenshots/log-root-diff/returned.png) still shows the beacon commit and file.
4. Scroll to the end. Select [atlas in row 102](../screenshots/log-root-diff/late.png) and [refresh again](../screenshots/log-root-diff/late-refresh.png). Row 103 stays visible.

All checks passed and Git state stayed unchanged. The app suite passed 145 tests and skipped four external checks.
Formatting and the release build passed. The desktop shortcut targets the tested executable.
SHA-256 `DD10CE42897D1DE59ED4B937C717A73E38F103990DFE5F7D656E6B1E6ED2DADD`.

Refresh reads the previously loaded row count, with a minimum of 100.
It restores selected commits by repository and object ID if they remain in those rows.

## Scope

Roots come from the recent list, which holds up to ten entries.
The combined view limits selection to one repository at a time. It disables history rewrites from combined rows.
Jump searches loaded rows. Linked hosting actions remain local to the single-repository view.
Multi-root writes, S7 measurements and the paired Rebased comparison remain open.
