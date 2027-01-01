# Navigate across files in Diff

1 January 2027. Windows, 192 DPI, 2880 × 1704 client.
The [original settings page](../screenshots/m0-project-context/original-diff.base.png) shows the context slider and the next file option.
The [settings source](../../../../platform/diff-impl/src/com/intellij/diff/settings/DiffSettingsConfigurable.kt) binds both controls.
The [request processor](../../../../platform/diff-impl/src/com/intellij/diff/impl/DiffRequestProcessor.java) checks the direction before it opens a different file.

## Behavior

F7 and Shift+F7 move through changes. The toolbar arrows use the same path.
At a boundary, the first command shows a [hint below](../screenshots/m0-diff-crossing/dark-hint.png) or a [hint above](../screenshots/m0-diff-crossing/light-back-hint.png).
Repeat that command to enter the next file at its first change or the previous file at its last change.
Escape cancels the hint. A different direction or target requires a new confirmation.
The combined Git Log view stays on that view at its boundary.
In a [single file](../screenshots/m0-diff-crossing/dark-log-next.png), page navigation takes precedence over file navigation.
A unit test checks the last page of a 4,501-row Diff.

Open Tools > Diff & Merge from Settings or the Diff gear.
The [context slider](../screenshots/m0-diff-crossing/light-settings.png) accepts 1, 2, 4 or 8 lines and Disable.
Drag the thumb, click a label or use the arrow keys, Home and End.
A slider change updates both the worktree and Log preferences. Other changes preserve separate viewer values.
[Disable](../screenshots/m0-diff-crossing/dark-disabled.png) keeps all context visible. Select a count to [restore folding](../screenshots/m0-diff-crossing/light-fold-one.png).
The next file checkbox controls difference navigation. Explicit file commands still work when the checkbox is clear.

## Checks

```powershell
cargo fmt --check
cargo test --locked --offline -p rebased-core --lib -j 3 -- viewer_keeps_full_context diff_selection:: diff::tests:: keymap::tests:: settings::tests:: --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_crossing.py $exe target/cross-dark dark
python -B evidence/tools/probe_diff_crossing.py $exe target/cross-light light
python -B evidence/tools/probe_diff_workspace.py $exe target/cross-workspace light
```

Format and release build passed. The focused core suite passed 42 tests. The application suite passed 192 tests and skipped four.
The test linker emitted its existing `.drectve` warning.
The [Dark](../samples/m0-diff-crossing-dark.json) and [Light](../samples/m0-diff-crossing-light.json) manifests each contain 46 frame hashes.
Both record the same temporary Git fixture, executable and final Git state.
The fixture maps previous difference to F6, settings to F5 and manual file navigation to F8 and F9.
Both runs checked Cancel, save, restart, manual navigation and folding.
The separate workspace regression passed all 38 frames, including splitter drags, mode changes and restart.
This check covers the slider and next file checkbox. The history and merge options need separate checks.
Native 96 DPI, other platforms and the paired M5 session remain open.
