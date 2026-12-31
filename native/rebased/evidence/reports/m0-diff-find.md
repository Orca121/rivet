# Find in the Windows Diff editor

1 January 2027. The platform [editor search session](../../../../platform/lang-impl/src/com/intellij/find/EditorSearchSession.java) defines the controls and result count.
The platform [live preview](../../../../platform/lang-impl/src/com/intellij/find/impl/livePreview/EditorLivePreviewPresentation.kt) reads the editor search colors and draws a rounded outline around the current result.
The [controller](../../../../platform/lang-impl/src/com/intellij/find/impl/livePreview/LivePreviewController.java) sets the initial limit to 10,000.

## Scope

Open Find from Edit, the text context menu or Ctrl+F.
Use Enter, Shift+Enter, Up and Down in the field. F3 and Shift+F3 also work after Escape returns focus to the text.
The keymap can assign Find, Find Next and Find Previous. An existing F3 assignment takes precedence.
Ctrl+F in Git Log still opens the revision jump.

Search uses the active revision in split mode. Unified searches both kinds of lines.
A single-line selection fills the field. A multi-line selection sets the initial scope.
Matching uses the original text, including tabs, and skips filenames, hunk headers, alignment gaps and wrapping artifacts.
A match inside a fold opens that section.
The selected result has an outline. The other results use the active Diff scheme.
Click a result mark on the outside scrollbar to select that occurrence.

Rivet uses its existing Rust regular expression engine. Java-specific expressions such as lookaround and backreferences remain unsupported.
Empty matches have no selectable text and are skipped. A paged history Diff searches the loaded page.
The bar spans the Diff panel so both revisions keep the same vertical origin.
The platform attaches its search component to an editor header.
Final paired acceptance remains open for M5.

## Evidence

The [appearance collector](../tools/inventory/Appearance.java) read [eight schemes and eight visible themes](../samples/m0-diff-find-appearance.json) from Rebased 1.1.24 with a temporary profile.
The application embeds the resulting colors. The Java collector runs separately from Rivet.
The test used a temporary repository, a local config and the Windows capture helper.
The [Dark](../samples/m0-diff-find-dark.json) and [Light](../samples/m0-diff-find-light.json) manifests each record 45 frame hashes and Git state.
Both used a 2880 × 1704 client at 192 DPI before the narrow window steps.
Both ended with unchanged files, index, working patch and HEAD.

1. Find `visible` in the right revision. Check [62 markers](../screenshots/m0-diff-find/light-matches.png) and no marks on the left.
2. Down, Enter and the next button move the selection by 21 logical pixels. Up and the previous button return to the same text.
3. Close the field. F3 moves to the next result. Double-click `active` and open Find from the context menu.
4. Check case, whole words, invalid input and a [regular expression](../screenshots/m0-diff-find/dark-regex.png). Restrict the scope to a single word and then restore it.
5. Click the last result marker. F3 wraps from 62 to 1. Drag a range and [check three results](../screenshots/m0-diff-find/dark-in-range.png).
6. Switch sides. The left side and [Unified](../screenshots/m0-diff-find/light-unified-both.png) show 64 results each.
7. Find `column_48` in folded text. Move to result eight on a long line. Turn on [soft wraps](../screenshots/m0-diff-find/dark-soft-wrap.png) and check its new row.
8. Open and dismiss the overflow commands. At [545 logical pixels](../screenshots/m0-diff-find/light-tiny.png), check all four navigation and scope controls.
9. Open the commit Diff from Git Log. Verify [128 results](../screenshots/m0-diff-find/light-history.png) across the two files. Close Find and continue with F3.

The window probe binds Find to F1 and Find Previous to F12 in its isolated profile.
It sends messages to the fixture window. It does not change the system modifier state or read the clipboard.
Unit tests cover the default shortcut mappings, UTF-8 ranges, multi-line expressions, selection bounds, the match limit, theme overrides and overlapping colors.

## Reproduction

Run from `native/rebased`. Use the [capture helper](m0-merge-navigation.md), the installed reference directory and the local executable name.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
python -B evidence/tools/inventory/collect.py D:/software/detachhead/Rebased target/find-palette.json --appearance
cargo fmt --check
cargo check --offline --locked --tests -p rebased-app -j 3
cargo test --locked --offline -p rebased-core --lib -j 3 -- keymap::tests:: settings::tests:: --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_find.py $exe target/find-light light
python -B evidence/tools/probe_diff_find.py $exe target/find-dark dark
```

Format, check and release build passed. The focused core tests passed 37 cases. The application suite passed 186 tests and skipped four.
The test linker still emitted its existing `.drectve` warning.
The independent regression runs passed 19 inclusion, 25 toolbar and 18 change marker frames.
Other platforms and native 96 DPI remain untested.
