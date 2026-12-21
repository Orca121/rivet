# Reader Mode on Windows

Settings > Editor > Reader Mode now has separate controls for font ligatures and increased line height.
Reader Mode starts off. Read-only text previews in Project use the active editor face and the enabled reader options.
The [original provider](../../../../platform/lang-impl/src/com/intellij/codeInsight/actions/ReaderModeProviders.kt) applies a line spacing factor of 1.2.
Rivet applies this factor before rounding and preserves ligatures enabled by the selected editor font.

## Window checks

The [probe](../tools/probe_settings.py) used the [Project fixture](../samples/project-tabs/project-sample.manifest.json) and a private settings file.
It added identical Rust text in a read-only file and a writable file. It measured three lines of highlighted text at 192 DPI.
The [record](../samples/settings-reader.json) gives the client size, fixture commit and line distances in logical pixels.

| Window | Line distance |
| --- | ---: |
| [Read-only after Apply and Cancel](../screenshots/settings-reader/reader-source-0.png) | 25 |
| [Writable file with Reader Mode on](../screenshots/settings-reader/writable.png) | 21 |
| [Read-only after restart](../screenshots/settings-reader/reader-source-1.png) | 25 |
| [Read-only after disabling Reader Mode](../screenshots/settings-reader/reader-disabled.png) | 21 |

The probe searched for `reader ligatures` and clicked both disabled options. [Neither option changed](../screenshots/settings-reader/reader-on.png).
The [draft](../screenshots/settings-reader/reader-draft.png) showed the selected settings before Apply. Cancel discarded a later change.
The [preview header link](../screenshots/settings-reader/reader-link.png) reopened Reader Mode. Disabling it preserved both preferences.
File bytes, HEAD, index entries, Git status and the tracked diff stayed unchanged.

The test covers native Windows text previews. Library detection, documentation rendering, warning visibility, visual formatting and paired Rebased checks remain open.

## Reproduction

Run from `native/rebased` with a new output directory.

```powershell
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib settings::tests:: -j 2
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/reader --reader
```

The settings suite passed 26 tests. The app suite passed 129 tests and ignored four.
The test build emitted a linker warning about a corrupt .drectve at the end of a definition file.
The release build succeeded.
