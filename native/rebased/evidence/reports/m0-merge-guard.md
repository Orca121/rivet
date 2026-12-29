# Leaving an edited merge

29 December 2026. The Windows probes ran in temporary repositories. Each manifest records the fixture, binary hash and screenshot hashes.

## Reproduction

Use the Windows capture helper from [merge navigation](m0-merge-navigation.md). Run these commands in `native/rebased`.
This local build uses `rivet.exe`. Use `rebased-app.exe` with the default checkout.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_conflict.py $exe target/guard-dark dark --keyboard
python -B evidence/tools/probe_conflict.py $exe target/guard-light light --typography
python -B evidence/tools/probe_m0.py --exe $exe --out target/guard-native --native
python -B evidence/tools/probe_m0.py --exe $exe --out target/guard-compat --compat
```

## Results

The [dark run](../samples/m0-merge-guard.json) used two conflicts. Escape closed an unchanged result without a prompt.
After a local choice, Edit → Undo restored the [three highlights](../screenshots/m0-merge-guard/undo.png). Redo returned to the remaining conflict.
Restore Original and the Project tool window both requested confirmation. Enter and Escape kept the edits.
Tab moved the focus outline between [Discard](../screenshots/m0-merge-guard/discard-focused.png) and [Keep Editing](../screenshots/m0-merge-guard/keep-focused.png).
After discard, the original bytes and unmerged entries were unchanged.
The [close request](../screenshots/m0-merge-guard/exit.png) also kept a manual edit after Escape.
Apply and Stage preserved that edit and both choices. The worktree and index matched. HEAD stayed unchanged.

The [light run](../samples/m0-merge-guard-light.json) checked the [dialog](../screenshots/m0-merge-guard/light.png), cancellation and application with an 18 px editor font.
All three panes measured between 35.5 and 36 logical pixels per line.

The [native](../samples/m0-merge-guard-native.json) and [virtualized](../samples/m0-merge-guard-compat.json) runs opened the two Log layouts, Diff, the file reader and Merge.
Windows used 192 DPI. The second run used DPI virtualization for the application.
The M key previously inserted a letter before the first marker. Result now receives focus on the next frame.
Both runs checked the [initial conflict](../screenshots/m0-merge-guard/open-key.png), preview, confirmation and discard.
The probe counts rows with a band of highlight pixels. This excludes isolated edges from DPI interpolation.
The file, unmerged index entries and HEAD stayed unchanged.

Formatting and the release build passed. The application suite passed 148 tests and ignored four. The linker reported the existing .drectve warning.
Repository switching, screen readers and other operating systems remain untested. Compare both applications at the end of M5.
