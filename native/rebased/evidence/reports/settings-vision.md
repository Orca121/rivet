# Accessibility vision settings on Windows

The Vision group includes contrast scrollbars and red-green color adjustments.
Both start off. Each setting supports live preview, Apply, Cancel and restart.
Import reads CONTRAST_SCROLLBARS and the deuteranopia or protanopia values of COLOR_BLINDNESS from UISettings.

The Diff colors follow the [original scheme attributes](../../../../platform/platform-resources/src/DefaultColorSchemesManager.xml).
Explicit scheme overrides take priority. The High contrast scheme keeps its distinct Diff backgrounds.
Rivet uses teal for added files, purple for unversioned files and amber for conflicts when the adjustment is on.
This page covers visual options only. Screen reader and sound signal controls remain outside this change.

## Window checks

The [probe](../tools/probe_settings.py) used the [Project fixture](../samples/project-tabs/project-sample.manifest.json), private settings and a 2880 by 1704 window at 192 DPI.
The [vision record](../samples/settings-vision.json) contains color counts, the scrollbar color and the repository check.

| Action | Result |
| --- | --- |
| Search for contrast scrollbars. | The [initial preview](../screenshots/settings-vision/default.png) showed the standard thumb inside the frame. |
| Enable contrast scrollbars. | The [thumb](../screenshots/settings-vision/contrast.png) changed from 40434A to D1D3D9. Diff and status colors stayed the same. |
| Enable red-green support. | The [preview](../screenshots/settings-vision/adapted.png) used 29452E for additions and 453900 for conflicts. Neither switch reached disk before Apply. |
| Apply, disable both options and cancel. | The original preview returned before Cancel. The [working tree Diff](../screenshots/settings-vision/diff-0.png) kept the applied colors after Cancel. |
| Restart, then drag the scrollbar down. | Both settings survived. The [last row](../screenshots/settings-vision/dragged.png) showed the unversioned color. The working tree Diff retained 29452E. |

The [font check](../samples/settings-vision-font.json) scrolled the scheme preview on both axes and returned to the start.
Font controls stayed fixed. Both runs preserved HEAD, index entries, status and the tracked diff.
The window checks used Islands Dark. Light Diff fallback and custom colors have unit tests. The paired Rebased review remains open.

## Reproduction

Run from `native/rebased` with new capture directories.

```powershell
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib settings::tests:: -j 2
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/vision --vision
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/vision-font --font-scroll
```

Formatting and the release build passed. The settings suite passed 29 tests.
Windows denied two Git helper processes on the first application run. The final run passed 132 tests with four ignored.
The test build retained the existing linker warning about a corrupt .drectve at the end of a definition file.
