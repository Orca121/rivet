# Windows M0 functional review on dev

28 December 2026. The [sample](../samples/m0-windows-views.json) contains the fixture manifest, conflict state, viewport records and PNG hashes.
The test ran Rivet only. The paired Rebased review stays at the end of M5.

## Window and scale

The desktop stayed at 192 DPI. Windows applied DPI virtualization to the test launch.
Rivet reported a 1920 × 1080 GPUI viewport and a scale factor of 1.0 for each view.
Windows reported 96 DPI for each test window.
Windows Graphics Capture returned a 3840 × 2160 client image after desktop scaling.
The saved files retain those client pixels. The capture helper excludes the window frame.

This checks layout and interaction at the requested GPUI scale.
It leaves native 96 DPI panel rendering, font rasterization and hardware performance unverified.
The probe collected no memory or process measurements.

## Views

| Sample | Result |
|---|---|
| [Log in editor](../screenshots/m0-windows/log-editor.png) | One million virtual rows. Wheel input changed the visible rows. |
| [Log in tool window](../screenshots/m0-windows/log-tool.png) | The dock appears below Diff. Wheel input changed the visible rows. |
| [Large editor](../screenshots/m0-windows/editor.png) | The editor read 10,485,787 bytes and 143,773 lines. Wheel input changed the visible rows. |
| [Plain Diff](../screenshots/m0-windows/diff.png) | Eight sample rows include CJK text, additions and deletions. |
| [Merge](../screenshots/m0-windows/merge.png) | Git produced a three-stage conflict. Accept Left changed the result preview. Escape closed it. |

The fixture builder created 32 commits and 12 files with Git 2.56.1.windows.1.
The probe added a common file and two divergent commits.
Both runs preserved HEAD, the three index stages and the conflicted file contents.
The Log views exercise the M0 virtual list. The M1 repository Log requires separate checks.
The interaction checks count changed pixels in fixed content regions. They do not measure scrolling speed.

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
python -B evidence/tools/probe_m0.py --exe target/verify/release/rivet.exe --out target/m0-win-5 --compat
python -B evidence/tools/inventory/test_registry.py
cargo deny --locked --offline check --hide-inclusion-graph
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
objdump -p target/verify/release/rivet.exe | Select-String 'DLL Name:'
```

The release built successfully. Its SHA-256 was `EBA84F55676FCFC70167C03992DE3544912E264585C6BDE90E0CDEA509631C0C`.
Formatting passed. The application suite passed 147 tests and ignored four. The linker warned about a corrupt .drectve at the end of a definition file.
The static import table had 49 entries. None contained java, jvm, jbr, jna or jni. Dynamic loading remains outside this check.
The offline dependency check passed advisories, bans, licenses and sources. Duplicate versions still produced warnings.
All four inventory tests passed. They cover the 4,258 registration snapshot, incomplete inputs, matrix entries and signature icon pairs.
The matrices contain 93 feature IDs, 45 Git compatibility IDs and 19 settings IDs.
These counts describe inventory coverage. Project-specific visibility and behavior still require review.
