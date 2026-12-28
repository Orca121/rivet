# Merge navigation in the Windows workspace

29 December 2026. This check covers Rivet on Windows. The paired Rebased review stays at the end of M5.
It excludes memory and process measurements.

## What changed

The old merge actions always replaced the first complete marker block.
Navigation now selects a conflict by its position in the edited result.
Accept Left and Accept Right replace that block only.
The result stays editable. Apply and Stage stays disabled while markers remain.
The outer panes highlight a side only when the text identifies a unique set of whole lines.

The first navigation run staged the correct bytes but showed only 29 of 147 logical pixels of the second conflict.
Moving the caret alone left the block below the viewport.
A fixed three-line offset then hid the first line in the large-type sample.
Rivet now uses the window height and editor line spacing to position the conflict.
The probe waits for a full seven-line highlight in the result pane before it accepts the frame.

## Evidence

The [dark manifest](../samples/m0-merge-navigation.json) and [light manifest](../samples/m0-merge-single.json) include the binary digest, fixture HEAD, file hash and Git version.
They also record frame hashes and the expected file contents. The links below retain selected original frames.

1. Open [the first conflict](../screenshots/m0-merge-navigation/conflict.png) in a temporary repository with two diff3 blocks.
2. Move to [the second conflict](../screenshots/m0-merge-navigation/second.png) and back. Accept the first local change and cancel with Escape.
3. Check the original worktree bytes and unmerged stages. Reopen the file and [accept the second local change first](../screenshots/m0-merge-navigation/second-left.png).
4. Check the worktree and stages again. Accept the first incoming change. [Review the result](../screenshots/m0-merge-navigation/right.png) and apply it.
5. Check that the index and file both contain `view = editor` and `panel = dock`. Check every unchanged line against Git.
6. Repeat with [one conflict and larger type](../screenshots/m0-merge-navigation/single-light.png). Accept the incoming side and compare the result with the topic blob.

## Reproduction

Run these commands from `native/rebased` with new output directories. The local manifest names the executable `rivet.exe`.
Use `rebased-app.exe` if the manifest uses the default target name.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo check --locked --offline -p rebased-core --bins -j 3
cargo test --locked --offline -p rebased-core --lib -j 3 -- file::tests:: project:: write_ops::conflict:: diff:: repo::tests::parsed_diff_lines_match_the_diff_surface log::tests:: --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
cargo build --locked --offline --manifest-path evidence/tools/windows-frame/Cargo.toml --target-dir target/frame
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_conflict.py target/verify/release/rivet.exe target/m0-nav-dark dark --multiple
python -B evidence/tools/probe_conflict.py target/verify/release/rivet.exe target/m0-nav-light light --typography
```

The cleanup removed the sample merge engine, line comparison algorithm and file generator.
The project reader, native Git patch parser and isolated scrolling benchmark remain.
The core tests cover UTF-8 text, CRLF, deletion, manual edits, malformed markers and reversed rebase sides.

## Results

Both runs passed at 2880 × 1704 and 192 DPI with Git 2.56.1.windows.1.
The dark sample showed 147 logical pixels of highlight at each of six checks.
The light sample showed 252 logical pixels. The three panes measured 35.5 to 36 logical pixels per line.
Both cancellations preserved the worktree and unmerged stages. Both resolutions removed the unmerged entries and left HEAD unchanged.

Formatting, core binary checks and the release build passed.
All 33 targeted core tests passed. The application suite passed 146 tests and ignored four.
The test build linker warned about a corrupt .drectve at the end of a definition file.
