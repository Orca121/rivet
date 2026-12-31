# Diff toolbar and revision labels on Windows

31 December 2026. The [platform toolbar](../../../../platform/platform-impl/src/com/intellij/openapi/actionSystem/impl/ActionToolbarImpl.kt) hides complete actions when the available width runs out.
The expansion control uses the [platform chevron](../../../../platform/icons/src/PlatformIconMappings.json).
In Rivet, the editor previously clipped the buttons at the end of the row.
A narrow revision header could also lose the file checkbox.

## Implementation

Rivet measures the file, page and summary labels in the interface font.
When space runs out, the toolbar shows a short count or hides it.
The settings button stays visible while there is room for it and the chevron.
Point at the chevron or click it to open the command row.
Rivet places the row directly below the toolbar so the original controls stay accessible.
The platform places its popup over the toolbar.

The editor uses the current divider position to size each gutter.
It reduces padding and temporarily hides line numbers when the controls and text need the space.
The saved line number setting stays unchanged.
The file checkbox takes priority over revision text. Point at a narrow title for its full label.

## Results

The [Dark](../samples/m0-diff-toolbar-dark.json) and [Light](../samples/m0-diff-toolbar-light.json) manifests record 25 frames each at 192 DPI.
Both runs used temporary repositories and separate settings.
The client widths were 1440, 1024, 922, 860, 794, 710, 630 and 545 logical pixels.

1. [Narrow the window](../screenshots/m0-diff-toolbar/light-w794.png). Check the gear against the full toolbar at each width.
2. At 545, [include the file](../screenshots/m0-diff-toolbar/dark-tiny-included.png) and exclude it again. Check both index entries against native Git after each click.
3. Open the row and close it with Escape. Open the settings menu with F5 in the test profile.
4. [Hover over the chevron](../screenshots/m0-diff-toolbar/light-hover.png) and leave. Click to open the same commands and use the [file menu](../screenshots/m0-diff-toolbar/dark-files.png).
5. Switch to the next file and back. At 630, switch to Unified and back using the [expanded row](../screenshots/m0-diff-toolbar/dark-narrow-open.png).
6. Expand the window with the row open. The [restored toolbar](../screenshots/m0-diff-toolbar/light-restored.png), headers and checked source area match the initial pixels.

Both runs ended with unchanged HEAD, index, files and working patch.

## Reproduction

Use the [capture helper](m0-merge-navigation.md) in `native/rebased` and the local executable name.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_toolbar.py $exe target/bar-dark dark
python -B evidence/tools/probe_diff_toolbar.py $exe target/bar-light light
```

The format check and release build passed. The application suite passed 179 tests and skipped four.
The linker still reported the existing `.drectve` warning during tests.
Both workspace runs passed 38 frames, including drag, reset, history and restart.
The light inclusion run passed 19 frames. The dark selection run passed 17.
One earlier dark run timed out on restart. Its last frame was temporary, so the cause remains unknown.
The probe now retains that frame on timeout. The issue did not recur in the next two full runs.

This review covers Windows at 192 DPI. Paired acceptance remains scheduled for the end of M5.
