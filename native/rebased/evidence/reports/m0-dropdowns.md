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
These samples cover Rivet only. Other display scales, context menus and the paired Rebased test remain open.

## Reproduction

Run from `native/rebased` with the Windows frame helper available. Use new output directories for each run.

```powershell
cargo fmt --check
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_toolbar.py target/verify/release/rivet.exe --dropdowns target/dropdowns --settle 14
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/dropdowns-layout --layout
```

Formatting and the release build passed. The app suite passed 128 tests and ignored four.
