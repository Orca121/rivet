# Windows Diff text selection

31 December 2026, local time. This check covers the native Rivet window.

## Corrections

Clicking the Diff body gave focus to a child control. The original key handler required focus on the main window itself.
The first keyboard check left 18,616 selected pixels after Escape.
The Diff panes now track their own focus. Menus handle their keys before the code view.

The debug build also identified a duplicate hover style on the active tool window button.
Active stripe buttons and primary buttons now choose their interaction colors once.
The application test constructs each variant with GPUI debug assertions enabled.

## What to check

1. Click the second setting in the right pane. Press Right. Check that the caret moves one character.
2. [Select two lines](../screenshots/m0-diff-selection/dark-forward.png). Press Escape once. All highlighted pixels must disappear.
3. Double-click a word. Use the [context menu](../screenshots/m0-diff-selection/dark-menu.png) to select all. Press Escape again.
4. Drag backwards in the left pane. Check that the selection stays on that side.
5. In [Unified](../screenshots/m0-diff-selection/light-unified-selected.png), drag from a removed line to an added line.
6. Open the long file and enable soft wrapping. Select across wraps. [Show whitespace](../screenshots/m0-diff-selection/dark-visible-spaces.png) with the selection active.

The [Dark](../samples/m0-diff-selection-dark.json) and [Light](../samples/m0-diff-selection-light.json) manifests contain the fixture, binary, frame hashes, changed caret bounds and highlight counts.
Both used a 2880 × 1704 client at 192 DPI. Each run captured 15 frames. The debug build also passed the dark selection checks.
The fixtures kept their original HEAD, index, files and unstaged patch.

The copy commands share the source selection logic.
Tests checked source bytes, including tabs, blank lines, Chinese text, emoji, reversed selection and aligned rows.
The window checks left the system clipboard untouched. They do not verify clipboard delivery to another application.
Selection applies to the loaded page. Screen readers and other platforms remain untested.
Keep the paired Rebased review for the end of M5.

## Reproduce

Use the [capture helper](m0-merge-navigation.md) from `native/rebased`. Use the local executable name.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked -p rebased-app -j 3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_selection.py target/debug/rivet.exe target/selection-debug dark
python -B evidence/tools/probe_diff_selection.py $exe target/selection-dark dark
python -B evidence/tools/probe_diff_selection.py $exe target/selection-light light
python -B evidence/tools/probe_diff_inclusion.py $exe target/selection-inclusion dark
```

Formatting and the Windows builds passed. The application suite passed 158 tests and skipped four.
