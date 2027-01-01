# Editor navigation history on Windows

1 January 2027. The original [Diff & Merge panel](../screenshots/m0-project-context/original-diff.base.png) shows the three history choices.
[DiffVirtualFileBase](../../../../platform/diff-impl/src/com/intellij/diff/editor/DiffVirtualFileBase.kt) defines which open and closed editors can enter history.
[IdeDocumentHistoryImpl](../../../../platform/platform-impl/src/com/intellij/openapi/fileEditor/impl/IdeDocumentHistoryImpl.kt) removes invalid entries.
The [registry](../../../../platform/util/resources/misc/registry.properties) sets the history size to 150.

## Scope

Use [Navigate](../screenshots/m0-diff-history/light-navigate.png) or Ctrl+Alt+Left and Ctrl+Alt+Right to move through recent editors.
Windows mouse buttons 4 and 5 provide the same navigation. Alt+Left and Alt+Right still cycle tabs.
The keymap lists Back and Forward under Navigate.

Choose a [history policy](../screenshots/m0-diff-history/dark-choice-always.png) under Settings > Tools > Diff & Merge.

- Until the diff is closed is the default. Closing a Diff removes its entries from both directions.
- Always allows reopening a [closed Diff](../screenshots/m0-diff-history/dark-reopen-log.png) if the target is still available.
- Never omits Diff editors. The user can return to a source editor or an editor Log without revisiting the Diff.

Rivet keeps up to 150 places in each direction for the current repository and window.
Each place identifies an editor, a worktree Diff or a commit Diff. An active Log in the editor area also counts as a place.
Returning to a source editor restores its line and character. Diff locations retain a row and a side.
Reusing the same Diff viewport preserves the selection and scroll position.
An earlier build centered the row again on the selected side. That moved the change when the two sides had different row counts.
Commit navigation checks the repository and full object ID. It also restores the parent, file and row page.
A filtered commit outside the loaded window can be skipped if its saved row now refers to another commit.
Navigation does not change filters or write Git state. Only the preference survives a restart.

## Checks

```powershell
cargo fmt --check
cargo test --locked --offline -p rebased-core --lib -j 3 -- settings::tests:: keymap::tests:: --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_history.py $exe target/history-dark dark
python -B evidence/tools/probe_diff_history.py $exe target/history-light light
```

The core suite passed 40 focused tests. The application suite passed 199 tests and skipped four.
Format and release build passed. The test linker emitted its existing `.drectve` warning.
The [Dark](../samples/m0-diff-history-dark.json) and [Light](../samples/m0-diff-history-light.json) manifests each record 49 frame hashes at 192 DPI.
The fixture maps Back, Forward and Close Editor to F1, F12 and F10. Unit tests check the default chords.
The probe sends input only to Rivet. Both runs preserved HEAD, files, index and working patch.

1. Select the left side at the second change. Open the [source](../screenshots/m0-diff-history/light-source.png) with F4.
2. Return by keyboard and [mouse](../screenshots/m0-diff-history/dark-mouse-back.png). Check the same Diff body and the source position.
3. Close a second worktree Diff. Check that Back skips it under the default policy.
4. Visit two files in a commit. Check Back and Forward. Verify the Settings dialog blocks a mouse Back event.
5. Save Always. Close the commit Diff and restore both the Diff and the previous file.
6. Cancel a draft change. Save Never. Return to [Log](../screenshots/m0-diff-history/light-skip-new.png), then the source, with the menu and the keyboard.
7. Restart the application. Verify the saved policy and the absence of a Forward destination for the excluded Diff.

Paired M5 acceptance, native 96 DPI and other platforms remain open.
