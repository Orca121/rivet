# Shared editor typography on Windows

The merge editor used the shell size and a fixed family. Commit messages ignored editor line spacing.
The shared GPUI style reads the effective editor family, size, ligatures and spacing.
It applies to Project, Commit, Diff, Merge, the editor and scheme previews, and the M0 samples.
The terminal keeps its own measured grid. The shell keeps its own font.

## Reproduction

Run from native/rebased. Set REBASED_FRAME to the Windows capture helper. Use a new output directory for each run.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
cargo build --release --locked --offline --target-dir target/verify -p rebased-app -j 4
python -B evidence/tools/probe_conflict.py target/verify/release/rivet.exe target/merge-type-light light --typography
python -B evidence/tools/probe_conflict.py target/verify/release/rivet.exe target/merge-type-dark dark --typography
```

This workspace uses the local rivet.exe binary name. Use rebased-app.exe with the default manifest.
The probe creates a disposable repository and a private profile. It adds three identical lines before a text conflict.
Each pane should show two intervals of 36 logical pixels for size 18 and spacing 1.5.
Rivet rounds the product of the size, the base factor of 1.35 and the spacing.

The previous Windows executable had SHA256 `03931BE0E1CCEC1E6EB5B0B7F190BBF3EB2CD6CE5655939F794CEC26B9E3B0B3`.
The light capture at 192 DPI measured 15 logical pixels for all six intervals.
The first runs encountered an incomplete frame and a capture timeout. The probe now waits for the recovery button.
It retries failed captures without repeating any Git action.

## Windows results

The new executable had SHA256 `F63B1BA80BAAAB9C50B127CF05422E7EA90A5F15A761D45F1AA1EDBFE0CE8E51`.
The client measured 2880 by 1704 pixels at 192 DPI. Both runs used Git 2.56.1.windows.1.
The manifests record the generated fixture HEAD, original file hash and expected result.

| Capture | Left | Result | Right |
|---|---|---|---|
| [Previous light](../screenshots/native-ui/m0-typography/before-light.png) | 15, 15 | 15, 15 | 15, 15 |
| [Light](../screenshots/native-ui/m0-typography/light.png) and [manifest](../screenshots/native-ui/m0-typography/light.json) | 36, 36 | 36, 36 | 36, 36 |
| [Dark](../screenshots/native-ui/m0-typography/dark.png) and [manifest](../screenshots/native-ui/m0-typography/dark.json) | 36, 36 | 36, 36 | 36, 36 |

Both runs accepted the left side and canceled. The work tree and unmerged index entries stayed unchanged.
After reopening, the probe accepted the right side and applied the resolution. The file and index matched the topic branch. HEAD stayed unchanged.

`cargo fmt --check` passed. With CARGO_PROFILE_TEST_DEBUG=0, `cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3` passed 127 tests and skipped four.
The skipped tests need GitLab, paired history stores, the S2 fixture or original settings.
These checks cover Rivet only. They do not establish visual parity with Rebased or close M0.
