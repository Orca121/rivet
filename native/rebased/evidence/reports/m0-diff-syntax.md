# Windows configuration file colors

31 December 2026. This check covers the native Rivet window.

The [reference Diff](../screenshots/m0-diff-workspace/original.png) shows colored INI keys. Rivet previously used its generic hash comment rules for these files.
Rivet now recognizes INI and Properties. Both accept an explicit language override.
The Diff viewer computes styles from the source line. It maps the visible spans to each wrapped row and its whitespace markers.

## Results

The [Dark](../samples/m0-diff-syntax-dark.json) and [Light](../samples/m0-diff-syntax-light.json) manifests contain seven captures each.
Both profiles used a 2880 × 1704 Windows client at 192 DPI. The Git index, unstaged patch, files and HEAD stayed unchanged.

- [Visible spaces](../screenshots/m0-diff-syntax/dark-spaces.png) kept the tab marker outside the key. Section headers and assignment values kept the foreground color.
- A long key covered three screen rows. [Resizing](../screenshots/m0-diff-syntax/dark-narrow.png) reflowed it to four. No key color entered the following value rows.
- [Unified](../screenshots/m0-diff-syntax/light-unified.png) and the [F4 editor](../screenshots/m0-diff-syntax/light-editor.png) both used the key color.
- The measured key colors were `#CF8E6D` for Islands Dark and `#0033B3` for Light.

The initial double-click check recorded zero selected pixels in both themes.
The word and selection assigned overlapping backgrounds. Rivet now removes the selected bytes from each difference background.
The [Dark](../screenshots/m0-diff-selection-colors/dark-word.png) and [Light](../screenshots/m0-diff-selection-colors/light-word.png) checks passed after the correction.
Each [Dark](../samples/m0-diff-selection-colors-dark.json) and [Light](../samples/m0-diff-selection-colors-light.json) selection run checked 15 frames. Both runs used the same release build as the syntax checks.

The Rust tests cover Unicode keys, escaped separators, comments, explicit plain text and tabs across wraps.
Properties has parser tests only. The Windows fixture exercises INI. Multiline property continuation and other platforms remain unverified.
The paired desktop review stays open for the last M5 stage.

## Reproduce

Use the [capture helper](m0-merge-navigation.md) in `native/rebased`. Select the local executable name.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib -j 3 -- language:: settings::tests:: --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_syntax.py $exe target/syntax-dark dark
python -B evidence/tools/probe_diff_syntax.py $exe target/syntax-light light
python -B evidence/tools/probe_diff_selection.py $exe target/selection-syntax-dark dark
python -B evidence/tools/probe_diff_selection.py $exe target/selection-syntax-light light
```

Formatting and the build passed. The targeted core suite passed 36 tests. The application suite passed 167 tests and skipped four.
