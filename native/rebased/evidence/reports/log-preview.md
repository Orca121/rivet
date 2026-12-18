# Git Log display and merge preview

Windows, Git 2.56.1.windows.1, 192 DPI, 2880 × 1704 client pixels.
The local build used the existing binary name override to produce rivet.exe.
Use the executable name from the current checkout.

## Reproduce

Run in native/rebased with the Windows SDK shader compiler available.
Use a new output directory for each capture.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --workspace --offline --locked --no-fail-fast -- --test-threads=3
cargo build --release --locked --offline -p rebased-app -j 4
cargo build --locked --offline --manifest-path evidence/tools/windows-frame/Cargo.toml --target-dir target/frame
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/release/rivet.exe target/check-log-preview --log
```

The first parallel run timed out in the terminal session test. That test passed alone.
The three-thread run passed 65 app tests, 225 core tests and five probe tests. Six tests were ignored.
The release build used a separate output directory. The app test build emitted a linker directive warning.

## Fixture and checks

The probe creates an isolated repository and configuration. The merge object is 278f6bb7d808dd2f70e9e08009d488f14ab744da.
The merge has a 2001 author date and a 2023 committer date.
The first parent comparison adds feature.txt. The second adds main-only.txt.
The core test gc_204 checks each path list against Git and rejects invalid parent selections.

The probe checks settings across two launches. It compares captured regions for the file list, diff and splitter movement.
It compares HEAD, staged entries, status and unstaged differences before and after the run.
The output directory contains result.json and the window captures.

## Limits

This check covers the dark theme at one scale. It does not certify visual parity or milestone completion.
The merge view selects one parent at a time. It does not show all parent groups together.
The issue hover delay and GPG signature column remain outside this check.
