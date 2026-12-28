# Windows M0 functional review on dev

29 December 2026. The [native run](../samples/m0-windows-views-native.json) and [compatibility run](../samples/m0-windows-views.json) record the fixture, conflict state, viewport and PNG hashes.
The test ran Rivet only. The paired Rebased review stays at the end of M5.

## Why the 28 December screenshots were misleading

The previous probe opened the synthetic Log, a separate sample file and a fixed text diff.
They bypassed the workspace dock. The old checks accepted row counts and pixel changes on those pages.
The previous Merge used the real conflict model with three text areas.

The new probe opens the same repository Log as normal navigation.
It checks the active panel, actual dock placement and loaded Git rows.
It opens the changed file through Commit and the large file through Project.
Only the separate frame benchmark retains the synthetic million-row list.

## Window and scale

The desktop stayed at 192 DPI. The native maximized window measured 2880 × 1704 pixels, or 1440 × 852 at GPUI scale 2.0.
Windows applied DPI virtualization only to the compatibility run.
Rivet reported a 1920 × 1080 viewport at scale 1.0 for each compatibility view.
Windows reported 96 DPI for those windows. Windows Graphics Capture returned 3840 × 2160 client pixels after desktop scaling.
The saved files retain those client pixels. The capture helper excludes the window frame.

This checks layout and interaction at the requested GPUI scale.
It leaves native 96 DPI panel rendering, font rasterization and hardware performance unverified.
The probe collected no memory or process measurements.

## Views

| Native 192 DPI | Virtualized 96 DPI | Result |
|---|---|---|
| [Log in editor](../screenshots/m0-windows-native/log-editor.png) | [Center](../screenshots/m0-windows/log-editor.png) | The table loaded 163 commits, including the topic branch. Wheel input changed the rows. |
| [Log in tool window](../screenshots/m0-windows-native/log-tool.png) | [Bottom](../screenshots/m0-windows/log-tool.png) | The bottom dock shows the same history below a repository diff. Wheel input changed the rows. |
| [Project reader](../screenshots/m0-windows-native/editor.png) | [Reader](../screenshots/m0-windows/editor.png) | The file tab read 11,840,000 bytes and 160,000 lines. Wheel input changed the visible rows. |
| [Worktree Diff](../screenshots/m0-windows-native/diff.png) | [Diff](../screenshots/m0-windows/diff.png) | The Commit panel opened display.ini in a side-by-side view with CJK text and line numbers. |
| [Merge](../screenshots/m0-windows-native/merge.png) | [Merge](../screenshots/m0-windows/merge.png) | Accept Left changed the preview. Escape closed the three-pane editor. |

The fixture builder created 160 commits and 12 files with Git 2.56.1.windows.1.
The probe added a common file and two divergent commits.
Both runs preserved HEAD, the three index stages, the worktree diff and the conflicted file contents.
Project opens text up to 16 MiB in full. Files over 1 MiB remain read-only.
The reader test checks the last line. Larger files retain the bounded preview.
The interaction checks count changed pixels in fixed content regions. They do not measure scrolling speed.

The [light Merge run](../samples/m0-windows-merge-light.json) checked cancellation and applied the incoming resolution in a separate temporary repository.
Both the worktree and index matched the incoming blob. HEAD stayed unchanged.
The [three editors](../screenshots/m0-windows-native/merge-light.png) used 18 px text and 1.5 spacing. Measured line pitch ranged from 35.5 to 36 logical pixels.

## Reproduction

Run from `native/rebased` with the Windows SDK, Python and Pillow installed.
The local binary name override produced `rivet.exe`. Use `rebased-app.exe` with the tracked manifest.
Use a new capture directory for each run. Omit `--compat` on a native 96 DPI display.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
cargo build --locked --offline --manifest-path evidence/tools/windows-frame/Cargo.toml --target-dir target/frame
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_m0.py --exe target/verify/release/rivet.exe --out target/m0-work-native1 --native
python -B evidence/tools/probe_m0.py --exe target/verify/release/rivet.exe --out target/m0-work-3 --compat
python -B evidence/tools/probe_conflict.py target/verify/release/rivet.exe target/m0-work-conflict1 light --typography
python -B evidence/tools/inventory/test_registry.py
cargo deny --locked --offline check --hide-inclusion-graph
cargo test --offline --locked -p rebased-core --lib -j 2 -- project:: write_ops::conflict:: --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
objdump -p target/verify/release/rivet.exe | Select-String 'DLL Name:'
```

The release built successfully. Its SHA-256 was `456867FA7B81DAFFE4831849C4E2492366C2E259C30FF3F24DB83AE3605ACEEA`.
Formatting and all 17 targeted core tests passed. The application suite passed 146 tests and ignored four.
The reader check moved from the temporary sample page to the core project tests.
The linker warned about a corrupt .drectve at the end of a definition file.
The static import table had 49 entries. None contained java, jvm, jbr, jna or jni. Dynamic loading remains outside this check.
The offline dependency check passed advisories, bans, licenses and sources. Duplicate versions still produced warnings.
All four inventory tests passed. They cover the 4,258 registration snapshot, incomplete inputs, matrix entries and signature icon pairs.
The matrices contain 93 feature IDs, 45 Git compatibility IDs and 19 settings IDs.
These counts describe inventory coverage. Project-specific visibility and behavior still require review.
