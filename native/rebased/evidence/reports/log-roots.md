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

Refresh reads the previously indexed row count, with a minimum of 100.
It restores selected commits by repository and object ID within the refreshed page.

## Jump across pages on Windows

Open the search icon in the Log toolbar. Enter a hash, branch or tag. Escape cancels the search.
The search tries the selected repository first, then the remaining repositories in filter order.
Parent and child actions stay in the selected repository.
The reader uses the existing filters and starting revisions. It checks the target ID again before changing the selection.

The [navigation check](../samples/log-root-jump.json) uses the same Project fixture and three repositories with 704 commits each.
Run both Windows checks after the build above. Use a different output directory for each run.

```powershell
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/log-navigation --repository-jump
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/log-regression --repositories
```

1. Start with 100 rows. Enter `98A73B556260` to select [beacon at row 2,111](../screenshots/log-root-jump/deep.png).
2. Enter `first-atlas` to select [the tag at row 2,112](../screenshots/log-root-jump/tag.png).
3. Press Left to select [the child](../screenshots/log-root-jump/child.png) at row 2,109. Press Right to [return to its parent](../screenshots/log-root-jump/parent.png).
4. [Refresh](../screenshots/log-root-jump/deep-refresh.png) and enter `main`. The [selected tip](../screenshots/log-root-jump/tip.png) belongs to atlas.
5. Press Home, [End](../screenshots/log-root-jump/end.png) and [Home](../screenshots/log-root-jump/back-home.png). Check the selected rows, files and repository markers.

Both checks passed at 192 DPI. All four repositories retained their HEAD and status.
The repository suite passed 51 tests. The app suite passed 145 and skipped four external checks.
Formatting and the release build passed. The desktop shortcut targets the tested executable.
SHA-256 `004E8E9C8E5342C5A704D8B2C8683D884F93B4E4FD82CDADCB227013E59B71CE`.

The table and selection each keep up to 2,000 summaries. The merged order stores one repository index per traversed row.
The reader also buffers records per repository. Deep jumps can still traverse earlier pages. This check does not measure S7 memory or latency.

## Scope

Roots come from the recent list, which holds up to ten entries.
The combined view limits selection to one repository at a time. It disables history rewrites from combined rows.
Linked hosting actions remain local to the single-repository view.
[New Branch and New Tag](log-references.md) use the repository of the selected commit.
Batch writes across roots, S7 measurements and the paired Rebased comparison remain open.
