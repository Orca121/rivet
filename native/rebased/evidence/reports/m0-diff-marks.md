# Diff scrollbar markers on Windows

31 December 2026. The [original markup model](../../../../platform/platform-impl/src/com/intellij/openapi/editor/impl/EditorMarkupModelImpl.kt) uses visual line positions for its scrollbar.
A short document uses the editor line pitch. A longer document scales positions to the track.
A click moves the caret to the marked range and centers that location when space permits.
The [Rebased reference](../screenshots/m0-diff-workspace/original.png) shows a thin mark over the thumb.

## Implementation

The Rivet stripe previously filled a complete row on the scaled track for every single-line change.
It also stretched short documents and had no click target.
The new stripe draws a two-pixel logical minimum and uses the first and last visual lines of a range.
It uses the active editor pitch for short documents.
Clicking a mark selects that location. Dragging the thumb continues to scroll.
The pointer targets follow the visible changes, including soft wraps, hidden differences and separate Unified additions and removals.

## Results

The [Dark](../samples/m0-diff-marks-dark.json) and [Light](../samples/m0-diff-marks-light.json) manifests include 18 frame hashes each.
Both runs used a 2880 × 1704 client at 192 DPI and separate temporary profiles.
Both retained the original HEAD, staged entries, working files and unstaged patch.

1. F7 moves to the second change and then to the third. Click the [second mark](../screenshots/m0-diff-marks/dark-right-middle.png) in the right pane.
2. Press F7 again. Click the first left mark. Drag the thumb from the first mark onto the second. Verify ordinary scrolling.
3. Click the second left mark. Disable synchronization. Move from first to [last](../screenshots/m0-diff-marks/light-independent-last.png) on the right. The left text stays fixed.
4. Restore synchronization. Use Unified. Click the added and [removed](../screenshots/m0-diff-marks/dark-removed.png) marks in the middle change. Verify separate positions.
5. Switch back. [Fold unchanged lines](../screenshots/m0-diff-marks/light-folded-first.png). Click the first mark and check that F7 moves to the next change.

The first left, second right and second Unified removal targets matched the keyboard reference except for the caret.
Each caret measured 2 × 38 physical pixels. After folding, the first mark started three 21-pixel logical rows below the viewport top.
A single-line mark measured two logical pixels in both themes.

## Reproduction

Use the [capture helper](m0-merge-navigation.md) in `native/rebased` and the local executable name.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo check --offline --locked --tests -p rebased-app -j 3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_marks.py $exe target/marks-dark dark
python -B evidence/tools/probe_diff_marks.py $exe target/marks-light light
```

The build and format checks passed. The application suite passed 176 tests and skipped four.
The light workspace check passed all 38 frames after a temporary resize to 1024 × 720 and back before each launch sequence.
A separate dark run passed all 17 caret and selection frames.
One earlier workspace run saw a different client height after restart. The helper now measures and sizes only its own window.
The linker still reported the existing `.drectve` warning during tests.
This check excludes hover previews, paired acceptance and platforms outside Windows. Keep paired acceptance for the end of M5.
