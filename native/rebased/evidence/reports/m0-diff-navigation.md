# Diff caret movement and selection at viewport edges

31 December 2026. This Windows check covers the Rivet viewer.

## Interaction

The [original editor](../../../../platform/platform-impl/src/com/intellij/openapi/editor/actions/EditorActionUtil.java) scrolls by whole visual rows on Page Up and Page Down.
The caret also crosses a partially visible row. Rivet uses the measured height of the active Diff pane.
Up and Down retain the target column across short lines and soft wraps.
A selection can span a fold. Copy uses source bytes even when the display contains padding or whitespace markers.

The first test exposed an exit on upward selection.
GPUI measured an extra row for list width. That row had no screen position.
Rivet now reads the text position during painting. The pane handles scrolling separately.
The second test found an extra horizontal offset after Home. Text layout and caret placement now use the same margin.

## Windows checks

Use the [Dark](../samples/m0-diff-navigation-dark.json) and [Light](../samples/m0-diff-navigation-light.json) manifests for the binary, fixture, frame hashes and pixel counts.
Each run uses a temporary Git repository, a new profile and a 2880 × 1704 client at 192 DPI.

1. Press in the right pane. Move just below it. Release partway down and compare the viewport after a second capture.
2. Drag to the [lower edge](../screenshots/m0-diff-navigation/dark-below.png) and back to the first row. Check both sides and the selection.
3. Open the next file. Drag past the [right edge](../screenshots/m0-diff-navigation/light-right.png) and then past the divider.
4. Click in the long line. Press End and Home. Check that the short lines return to the original horizontal position.
5. Enable soft wrapping. Press [Down](../screenshots/m0-diff-navigation/dark-down.png), Up, Page Down and Page Up. Check the caret column and the return position.
6. Switch to [Unified](../screenshots/m0-diff-navigation/light-unified-below.png). Select across the lower edge again.

Both themes passed all checks across 17 frames each.
The text area had zero changed pixels after release and after the page round trip.
The separate dark workspace run passed its 38 frames, including divider movement and restart.
The fixtures kept the same HEAD, index, working files and unstaged patch.

## Reproduce

Run in `native/rebased` with the [capture helper](m0-merge-navigation.md). Use the local executable name.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_navigation.py $exe target/navigation-dark dark
python -B evidence/tools/probe_diff_navigation.py $exe target/navigation-light light
python -B evidence/tools/probe_diff_workspace.py $exe target/navigation-workspace dark
```

Formatting and the release build passed. Application tests passed 173 cases and skipped four.
The test linker emitted the existing `.drectve` warning.
Rust tests covered modifier keys, Unicode, folds and alignment gaps. Window input used the target window without global modifier changes.
The paired Rebased run stays open for the end of M5. Other operating systems and native 96 DPI remain untested.
