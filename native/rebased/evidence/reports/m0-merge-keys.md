# Keyboard focus in the merge editor

29 December 2026. The [Windows manifest](../samples/m0-merge-keys.json) records the executable, fixture, configuration, Git version and frame hashes.
The test ran at 2880 × 1704 and 192 DPI. It used a temporary repository with two diff3 blocks.

## Reproduction

Run from `native/rebased` with the Windows capture helper from the [merge navigation test](m0-merge-navigation.md).
The local build uses `rivet.exe`. A default checkout uses `rebased-app.exe`.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --locked --offline -p rebased-core --lib -j 3 -- keymap:: settings::tests::m5_keymap write_ops::conflict:: --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_conflict.py target/verify/release/rivet.exe target/merge-keys dark --keyboard
```

## Results

F7 left the first block visible on the previous build. The merge handler returned before it reached difference navigation.
The [default keymap](../../../../platform/platform-resources/src/keymaps/$default.xml) supplies these Windows bindings.

| Action | Default | Window test |
|---|---|---|
| Next difference | F7 | F7 |
| Previous difference | Shift+F7 | F6 |
| Accept left | Ctrl+Alt+R | F8 |
| Accept right | Ctrl+Alt+A | F9 |
| Focus opposite pane | Ctrl+Shift+Tab | F11 |

The probe opened the editor by mouse. It used the private bindings above to avoid sending modifier keys to other applications.
The window showed a single focus underline under Result, [Incoming Changes](../screenshots/m0-merge-keys/focus-right.png), [Local Changes](../screenshots/m0-merge-keys/focus-left.png) and Result again.
Typing in the outer panes left the result unchanged.
The [manual edit](../screenshots/m0-merge-keys/manual.png) added an exclamation mark before the first conflict.
F8 on that line left the conflict intact. The probe then accepted the second local change and the first incoming change.
[The result](../screenshots/m0-merge-keys/right.png) retained the exclamation mark. The probe clicked Apply and Stage.
The worktree and index matched the expected bytes. No unmerged stages remained and HEAD stayed unchanged.

Formatting and the release build passed. Eight targeted core tests and 148 application tests passed. Four application tests were ignored.
The tests cover default chord lookup, reassignment, removal, settings round trips and cursor boundaries.
The application test linker reported the existing .drectve warning.
This run did not exercise physical modifier combinations, assistive technology or the original application.
Keep the paired review at the end of M5.
