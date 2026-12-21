# Windows dropdown typography

All 20 dropdown call sites use the shared UI text size. This includes Log, Commit, tool windows and Settings.
The size applies during layout, prepaint and paint. The separate main menu also uses the UI font for its labels.

## Windows sample

The [capture record](../screenshots/native-ui/dropdowns/toolbar.json) identifies the binary, Git version, temporary repository and text bounds.
The test used a 2880 × 1704 window at 192 DPI. Each value gives the visible text width and height in physical pixels.

| Menu | Text | Light | Dark |
| --- | --- | --- | --- |
| Project | rivet | 48 × 19 | 48 × 20 |
| Branch | dev | 40 × 19 | 40 × 20 |
| Log branch filter | dev | 40 × 19 | 40 × 20 |
| Log view | Show References | 194 × 19 | 194 × 21 |
| Tools | Bookmarks | 125 × 19 | 125 × 19 |
| Commit view | Show Unversioned Files | 270 × 19 | 270 × 20 |
| Settings theme | Islands Dark | 138 × 19 | 138 × 19 |

The project and branch labels kept their toolbar widths. Dark menu text was one pixel taller than the toolbar text.
Arrow keys opened the branch submenu. Escape restored the workspace.
The new checks rejected a capture where the Log menu did not open.
The [layout test](../screenshots/native-ui/dropdowns/layout.json) selected Bottom and Right, checked the stored preview position and restored the compact view.
Both tests left their repositories unchanged.

An initial window probe timed out. The isolated run completed with a 14-second startup allowance.
These samples cover Rivet only. Other display scales and the paired Rebased test remain open.

## Context menus

Seven context menu entry points now share the dropdown text size. The six workspace menus were tested in light and dark themes.
The standalone component preview uses the same code but was not tested here.

The [old Log menu](../screenshots/native-ui/context/before-log.png) shows a delayed tooltip over the first action.
The [new Log menu](../screenshots/native-ui/context/log-light-log.png) shows the full action.
Escape dismissed each tested menu. Moving away and back [restored the tooltip](../screenshots/native-ui/context/log-light-hover.png).
The regression check rejected both old Log captures.

The [context record](../screenshots/native-ui/context/context.json) includes the release binary hash, fixture commit and text bounds.
The following widths use physical pixels at 192 DPI.

| Menu | Text | Previous width | Current width |
| --- | --- | ---: | ---: |
| Log | Copy Revision Number | 230 | 263 |
| Branch tree | Show in Git Log | 156 | 178 |
| Commit | Open in Editor | 145 | 166 |
| Project | New Directory | 142 | 163 |
| Editor tab | Close All Tabs | 138 | 158 |

Show Diff measured 111 pixels across Log, commit detail and Commit. The light theme test increased the UI size from 12 to 16.
The [context action](../screenshots/native-ui/context/log-light-size-16-log.png) then measured 147 pixels.
The [Show References dropdown item](../screenshots/native-ui/context/log-light-size-16-view.png) grew from 194 to 257 pixels.
The [dropdown regression run](../screenshots/native-ui/context/toolbar.json) reproduced the previous label bounds in both themes.
The test checked HEAD, index entries, status and the working tree diff after each run. All remained unchanged.

## Reproduction

Run from `native/rebased` with the Windows frame helper available. Use new output directories for each run.

```powershell
cargo fmt --check
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_toolbar.py target/verify/release/rivet.exe --dropdowns target/dropdowns --settle 14
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/dropdowns-layout --layout
python -B evidence/tools/probe_context.py target/verify/release/rivet.exe target/contexts --settle 14
```

Formatting and the release build passed. Windows denied access to the Git shell and editor in the restricted test run.
The full app suite passed 128 tests and ignored four under normal Windows permissions.
