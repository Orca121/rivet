# Go to Line and Column on Windows

1 January 2027. Reference code in the original platform covers the [action](../../../../platform/platform-impl/src/com/intellij/ide/actions/GotoLineAction.java),
[input syntax](../../../../platform/platform-impl/src/com/intellij/ide/util/GotoLineNumberDialog.java) and
[editor behavior](../../../../platform/platform-impl/src/com/intellij/ide/util/EditorGotoLineNumberDialog.java).

## Scope

Use Ctrl+G or [Navigate](../screenshots/m0-diff-goto/light-menu.png) in a source file, a worktree Diff or a commit Diff.
The [Diff context menu](../screenshots/m0-diff-goto/light-context.png) opens the same [dialog](../screenshots/m0-diff-goto/dark-dialog.png).
It selects the current line and column. Enter confirms the new position. Escape restores focus without moving the caret.

- Enter a line, a line and column, or a column alone. Both numbers start at one.
- Use signed line distances for relative movement. Within a Diff page, a collapsed block counts as one step.
- A direct jump can [expand one block](../screenshots/m0-diff-goto/dark-open-fold.png). Wrapped continuations and alignment gaps have no line number.
- Columns follow tab stops. A caret stays on a UTF-8 boundary. Out-of-range positions move to the closest available position.
- A jump records a history entry. Back and Forward return to the original side, line and column.

A split view counts text on its own side. Unified counts both versions. Neither view counts file and hunk headers.
A partial patch counts displayed lines. These numbers can differ from the source file.
Across page boundaries, relative distances use document lines outside the current page.
A jump into a [large commit](../screenshots/m0-diff-goto/dark-page-three.png) scans the patch and loads the destination page.

## Checks

```powershell
cargo fmt --check
cargo check --offline --locked --tests -p rebased-app -j 3
cargo test --locked --offline -p rebased-core --lib -j 3 -- diff_page_tests:: diff_selection:: viewer_keeps_full_context keymap::tests:: settings::tests:: --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_goto.py $exe target/goto-dark dark
python -B evidence/tools/probe_diff_goto.py $exe target/goto-light light
```

Format, check and release build passed. Core passed 53 focused tests. The application passed 206 tests and skipped four.
The test linker showed its existing `.drectve` warning.
The [Dark](../samples/m0-diff-goto-dark.json) and [Light](../samples/m0-diff-goto-light.json) runs each recorded 75 frames at 192 DPI.
The fixture binds Go to Line, Back and Forward to F1, F12 and F10. Unit tests check Ctrl+G.
Each run compared 20 coordinate fields with independently typed values and checked 23 pairs of image regions.
The field comparison excludes the blinking caret. The probe checks the window and Git state in a disposable repository.

1. Reject `0:4`. Cancel with Escape and the Cancel button. Check both menus.
2. Jump to `26:5`, then `:12`, then `+21`. Navigate back twice and forward once.
3. Test the opposite side, folded lines, Unified and a wrapped line. Check tabs, a Chinese character and an emoji.
4. Jump to [source line 3201](../screenshots/m0-diff-goto/light-source-line.png). Move up three lines. Restore the previous position.
5. Move between lines 3201 and 4305 in the commit. Check both history directions and the first and last positions.

Both runs kept HEAD, the index, the working patch and the files unchanged.
Native 96 DPI, other platforms and paired M5 acceptance remain open.
