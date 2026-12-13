# Native UI controls and Windows capture

13 December 2026. Native commit `c1739bc5274331af0cac99b9e02249126ca9dbd4`.
The preview uses no Git repository. It runs without the settings file.
[Capture metadata](../screenshots/native-ui/controls/capture.json) contains the binary SHA-256, Git version, client bounds and DPI.

## Commands and results

Run from `native/rebased` with the Windows SDK shader compiler available.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo build --release --locked --offline -p rebased-app -j 4
cargo test --locked --offline -p rebased-app -- --test-threads=4
cargo build --locked --offline --manifest-path evidence/tools/windows-frame/Cargo.toml --target-dir target/frame
cargo deny --manifest-path evidence/tools/windows-frame/Cargo.toml --config deny.toml --locked --offline check
$env:REBASED_FRAME=(Resolve-Path 'target/frame/debug/rebased-frame.exe').Path
python -B evidence/tools/probe_ui.py --out target/preview-check --scenarios controls --themes dark light
```

The application build and format checks passed. The app suite passed 41 tests and ignored four.
The GNU linker printed its existing directive warning.
The helper passed the four cargo-deny checks with the workspace policy.
It uses `windows =0.61.3` under MIT or Apache-2.0. The application workspace already pins this version.
Its separate lockfile and executable keep the capture API out of the product.

The direct client capture stopped when another window covered the preview. PrintWindow returned a black frame.
The window capture helper checks the PID and title before requesting one D3D frame from Windows Graphics Capture.
The probe excludes window borders and saves the client area only.
Set `REBASED_FRAME` to use this path on Windows, including when the test window is covered.
Without that variable the probe requires the test window in the foreground.

## Evidence at 192 DPI

The client measured 1580 × 1040 physical pixels, or 790 × 520 logical pixels.
The preview shows a text field, check box, toolbar actions, selected and inactive rows, and a disabled button.

| Initial state | After Tab and Enter |
|---|---|
| [Dark](../screenshots/native-ui/controls/controls-dark.png) | [Light with keyboard focus](../screenshots/native-ui/controls/controls-dark-tab-enter.png) |
| [Light](../screenshots/native-ui/controls/controls-light.png) | [Dark with keyboard focus](../screenshots/native-ui/controls/controls-light-tab-enter.png) |

The four background samples passed. The button changed the theme in each direction and retained its focus outline.
The dark and light content backgrounds measured `#191A1C` and `#FFFFFF`.
The original dark editor Log supplies the dark reference.
An original light capture, the other DPI settings and operating systems still need comparison.
Static state samples cannot verify pointer or accessibility behavior.
