# Windows Diff layout and navigation

30 December 2026. This is a focused Rivet check. Keep the paired acceptance run for the end of M5.

## Rebased reference

An isolated Rebased 1.1.24 profile opened the [reference file](../screenshots/m0-diff-workspace/original.png) at 192 DPI.
The original executable SHA-256 was `1b308fae4b2f2a83677666facb9a2071f88ca31144960cba25d360965c048fea`.
The screenshot SHA-256 is `6fcfcdc487f6c44285231938cd160cc5097121c646a3890aa5630dba76bf050b`.
A temporary keymap assigned F6 to Commit and F8 to Show Diff.
Open Commit, select the first file and show its changes.
The view showed three changes, expanded context, two inner gutters, outside scrollbars, inclusion controls and a file selector.
The background pointer test did not confirm a changed divider position or the settings popup in Rebased.
The window sizes differ. The extra long line in Rivet belongs to the second test file.
Both samples use commit `c7594d276c2e9b5b562706a016bced558e0d72a9` and the same working copy of `display.ini`.

The implementation uses these original sources.

- [DiffSplitter](../../../../platform/diff-impl/src/com/intellij/diff/tools/util/DiffSplitter.java) and [TwosideDiffViewer](../../../../platform/diff-impl/src/com/intellij/diff/tools/util/side/TwosideDiffViewer.java) describe the two panes.
- [SyncScrollSupport](../../../../platform/diff-impl/src/com/intellij/diff/tools/util/SyncScrollSupport.java) maps scroll positions between revisions.
- [TextDiffSettingsHolder](../../../../platform/diff-impl/src/com/intellij/diff/tools/util/base/TextDiffSettingsHolder.kt) and [editor settings](../../../../platform/diff-impl/src/com/intellij/diff/actions/impl/SetEditorSettingsActionGroup.kt) define display options.
- The [default keymap](../../../../platform/platform-resources/src/keymaps/$default.xml) defines the shortcuts.

## Changes and checks

[Dark](../samples/m0-diff-workspace-dark.json) and [Light](../samples/m0-diff-workspace-light.json) each record 38 frame hashes.
Each run started with a new repository and an isolated configuration.
Git reported the same HEAD, staged entries, working files and unstaged patch before and after each run.

1. Open [Commit Diff](../screenshots/m0-diff-workspace/dark-split.png). Verify the first visible line numbers and switch focus between panes.
2. Open [settings](../screenshots/m0-diff-workspace/dark-settings-key.png) by keyboard. Close with Escape. F7 and the rebound previous action must still work.
3. Drag the left scrollbar. Drag the divider [left](../screenshots/m0-diff-workspace/dark-drag-left.png) and right. Double-click to restore both widths.
4. Switch to [Unified](../screenshots/m0-diff-workspace/dark-unified.png) and back. Compare the keyboard menu with the mouse menu.
5. Scroll both sides. Disable synchronization and [scroll the right side](../screenshots/m0-diff-workspace/light-loose.png). The left text region stayed identical in both themes.
6. [Fold unchanged text](../screenshots/m0-diff-workspace/light-fold.png) and open one fold. Change files with the keyboard and toolbar.
7. Scroll horizontally, wrap a long line, align the changes and [narrow the right pane](../screenshots/m0-diff-workspace/dark-wrapped-drag.png).
8. Toggle numbers and whitespace. Check the independent [Log divider](../screenshots/m0-diff-workspace/dark-history-drag.png) and [Unified Log](../screenshots/m0-diff-workspace/light-history-unified.png).
9. [Restart](../screenshots/m0-diff-workspace/dark-restart.png) with the same profile and open the [source file](../screenshots/m0-diff-workspace/light-source.png) with F4.

| Measurement in logical pixels | Dark | Light |
|---|---:|---:|
| Initial divider | 902.5 | 902.5 |
| After left drag | 773 | 773 |
| After right drag | 993 | 993 |
| After double-click | 902.5 | 902.5 |
| After restart | 1055 | 1055 |
| Long line before wrap | 21 | 21 |
| Wrapped line | 105 | 105 |
| Wrapped line after drag | 147 | 147 |

The first layout previously used a zero-height viewport for the line numbers.
A new frame now uses the measured viewport. The keyboard popup also restores focus after dismissal.
The tool maps F5 to settings, F6 to previous difference, F8 and F9 to file navigation, and F11 to opposite pane.
The default bindings are Ctrl+Shift+D, Shift+F7, Alt+Shift+Right, Alt+Shift+Left and Ctrl+Shift+Tab.
The file viewer reads complete context for a selected file. The aggregate history view retains Git hunk boundaries.

## Reproduction

Use the capture helper from [merge navigation](m0-merge-navigation.md). Run in `native/rebased` with a 1440 × 852 logical client.
This machine names its local binary `rivet.exe`. Use the executable name from the active Cargo manifest.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo test --offline --locked -p rebased-core --lib -- viewer_keeps_full_context diff::tests:: keymap::tests:: settings::tests::
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_workspace.py $exe target/diff-dark dark
python -B evidence/tools/probe_diff_workspace.py $exe target/diff-light light
python -B evidence/tools/probe_m0.py --exe $exe --out target/diff-native --native
python -B evidence/tools/probe_m0.py --exe $exe --out target/diff-compat --compat
```

Formatting and release build passed. The application suite passed 153 tests and ignored four.
The selected core suite passed 36 tests. The test linker emitted the existing .drectve warning.
The [native](../samples/m0-diff-workspace-native.json) and [virtualized](../samples/m0-diff-workspace-compat.json) probes passed all five workspace views.
The first run used native 192 DPI. The second used Windows DPI virtualization for Rivet at 96 DPI.
Native 96 DPI, screen readers and other operating systems remain unverified.
The captures do not establish pixel parity, performance or milestone completion.
