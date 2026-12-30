# Include individual changes from the Windows Diff viewer

30 December 2026. This check used Rivet on Windows and a fresh local Git repository for each theme.

## Reference

The [Rebased capture](../screenshots/m0-diff-workspace/original.png) shows a checkbox for each change.
The file checkbox aligns with the right gutter.
The [original placement and counts](../../../../platform/vcs-impl/src/com/intellij/openapi/vcs/changes/actions/diff/lst/LocalTrackerDiffUtil.kt) determine the first line and the included count.
[VcsActions.xml](../../../../platform/vcs-impl/resources/META-INF/VcsActions.xml) declares the keyboard action without a default shortcut.
Rivet applies changes to the native Git index. The original changelist tracker stores exclusion state separately.

## Behavior

- Click a checkbox in the working file gutter. Only that contiguous change enters or leaves the Git index.
- A [partial file](../screenshots/m0-diff-inclusion/dark-partial.png) shows a minus in its title and in Commit.
- Click that file alone to include its remaining changes. Click again to exclude the entire file.
- A batch inclusion leaves earlier partial selections intact.
- The status omits the included count when all changes are included.
- Set **Include or Exclude Change in Commit** under Settings → Keymap → Diff to use the keyboard.
- The checkbox remains usable in [Unified](../screenshots/m0-diff-inclusion/dark-unified.png) and [without numbers](../screenshots/m0-diff-inclusion/light-without-numbers.png).

## Verification

Read the [Dark](../samples/m0-diff-inclusion-dark.json) and [Light](../samples/m0-diff-inclusion-light.json) manifests for the fixture, executable, captures and index versions.
Both runs used the 1440 × 852 logical client at 192 DPI.
Each run captured 19 frames. All 14 index comparisons passed in each theme.
The working files, HEAD and index entries matched the initial fixture when the app closed.

1. Open the first file. Include its first change, include the entire file, clear it and select its second change.
2. Scroll down. Press the temporary F3 binding twice. The visible code region must stay identical across both operations.
3. Drag the divider left. Include the first change. Switch to Unified and deselect both changes individually.
4. Switch back and press Home. Hide line numbers. Include and exclude a change. Check the file in Commit and clear it again.
5. Compare the staged file with the expected bytes after each operation. Check the second index entry and the working file.
6. Close the app. Compare HEAD, all staged entries, both working files and the unstaged patch with the initial state.

Run these commands from `native/rebased`. Use the [window capture helper](m0-merge-navigation.md).
Use the executable name from the local Cargo manifest.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib -- viewer_keeps_full_context diff_selection:: stage_patch unstage_patch stage_lines stage_hunk diff::tests:: keymap::tests:: settings::tests::
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_inclusion.py $exe target/inc-dark dark
python -B evidence/tools/probe_diff_inclusion.py $exe target/inc-light light
```

Formatting and the release build passed. The application suite passed 154 tests and skipped four. The focused core suite passed 47 tests.
The tests covered adjacent changes, blank lines, CRLF, missing final newlines, literal path characters, stale views and conflicting index contents.

## Limits

The gutter operates on complete text changes with a matching index. It does not support arbitrary line subsets or converted output.
New files, deleted files, mode changes and unmatched staged edits can lack individual checkboxes.
Index checks detect changes before writing. They do not lock the working file against concurrent editors.
Screen readers, other platforms and the final paired M5 run remain unverified.
