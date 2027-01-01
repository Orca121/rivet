# Result gutter and merge input validation on Windows

1 January 2027. Reference behavior comes from the original [Diff & Merge settings](../screenshots/m0-project-context/original-diff.base.png)
and the [line status colors](../../../../platform/diff-impl/src/com/intellij/openapi/diff/LineStatusMarkerColorScheme.kt).
The standalone [palette probe](../tools/inventory/Appearance.java) read [four colors per scheme](../samples/m0-merge-gutter-appearance.json) from Rebased 1.1.24 in a temporary profile.

## Result editor

Settings > Tools > Diff & Merge controls the result gutter. The default is on.
Settings > Editor > Color Scheme > General can override the four colors in each scheme.
The gutter uses complete lines and UTF-8 byte offsets. An empty mark shows the boundary of a deletion.
For a very large edit set, the bounded line comparison can show one enclosing change.
The comparison runs on changes to the draft or the scheme. Cursor motion alone does not recompute the marks.

## Checks

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
python -B evidence/tools/inventory/collect.py D:/software/detachhead/Rebased target/merge-palette.json --appearance
cargo fmt --check
cargo check --offline --locked --tests -p rebased-app -j 3
cargo test --locked --offline -p rebased-core --lib -j 3 -- line_changes:: write_ops::conflict:: settings::tests:: keymap::tests:: --test-threads=3
cargo test --locked --offline -p rebased-core --lib -j 3 -- merge::tests:: line_changes:: write_ops::conflict:: m3_apply_conflict_checks --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_conflict.py $exe target/gutter-dark dark --keyboard
python -B evidence/tools/probe_conflict.py $exe target/gutter-light light --keyboard
python -B evidence/tools/probe_conflict.py $exe target/gutter-off light --keyboard --no-gutter
```

The first focused core suite passed 48 tests. The application suite passed 210 tests and skipped four.
Format, check and release build passed. The test linker emitted its existing `.drectve` warning.
Each Windows run below used a new repository, two diff3 conflicts and 192 DPI. Each recorded 30 frames.

| Run | Center marker before typing | Center marker after typing | Outer markers |
|---|---:|---:|---:|
| [Dark](../samples/m0-merge-gutter-dark.json) | 0 | 252 | 0 |
| [Light](../samples/m0-merge-gutter-light.json) | 0 | 252 | 0 |
| [Light, gutter off](../samples/m0-merge-gutter-off-light.json) | 0 | 0 | 0 |

The table counts pixels of the exact modified-line color. The three editor widths exclude the outer tool stripes.
Compare the [initial document](../screenshots/m0-merge-gutter/dark-reopened.png) and [typed character](../screenshots/m0-merge-gutter/dark-manual.png).
The same edit in Light shows the [enabled](../screenshots/m0-merge-gutter/light-manual.png) and [disabled](../screenshots/m0-merge-gutter-off/light-manual.png) states.

Undo, redo, pane focus and discard checks passed. Cancellation preserved the original file and all index stages.
Apply and Stage kept the manual edit and both requested side choices. HEAD did not change.

## Input validation for the next editor revision

The second core suite passed 14 tests, including a native Git fixture.
The model verifies the working content against stage 1, both sides and all conflict blocks before offering an ancestor preview.
The tests cover insertions, deletions, adjacent edits, rebase order, diff3, CRLF, Unicode and edits across several blocks.
The screenshots above cover the earlier marker-based editor. They do not verify the three-way preview.
Native 96 DPI, other platforms and paired M5 acceptance remain open.
