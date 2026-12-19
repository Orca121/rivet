# Search Everywhere and the right editor group

Compare the [original search footer](../screenshots/original-ui/10-search-everywhere.png) with [Rivet](../screenshots/search-split/split-target.png).
The test used Windows, Git 2.56.1.windows.1, a dark theme and a 2880 × 1704 client area at 192 DPI.
Each run used a private repository and settings file.
See the [search fixture](../samples/project-tabs/project-sample.manifest.json) and [editor fixture](../samples/search-split/edit.manifest.json).

## Checks

The [indexed run](../samples/search-split/indexed.json) opened main.rs with Enter.
The probe then selected README.md and clicked Open In Right Split.
The [two editors](../screenshots/search-split/both-edited.png) held independent drafts.
The probe saved only the left file and compared both files with the expected bytes.
It cancelled [the exit prompt](../screenshots/search-split/right-guard.png), saved the right file and checked both files again.
HEAD and the Git index did not change.

| Action | Left width | Right width | Center layout |
| --- | ---: | ---: | --- |
| Open the right group | 497.5 | 497.5 | [Initial](../samples/search-split/split-initial.json) |
| [Drag the divider](../screenshots/search-split/resized.png) | 435 | 560 | [Resized](../samples/search-split/split-resized.json) |
| [Middle-click the last right tab](../screenshots/search-split/right-closed.png) | 995 | — | [Closed](../samples/search-split/split-closed.json) |

The [unindexed run](../samples/search-split/unindexed.json) passed 18 steps without creating a text index.
An earlier attempt stopped at the window size check. Another sent a query to the temporary editor before the search panel appeared.
The probe now checks the client size and the dark search tab strip before typing a query.

The [editor regression](../samples/search-split/editor.json) passed 28 steps, including close cancellation, draft order, save conflicts and scratch files.
The app suite passed 80 tests with four ignored. Formatting and the release build passed.
The test linker reported a corrupt .drectve section.
The local binary name comes from a workspace override. Use rebased-app.exe for the default target.
The tested executable SHA-256 was `53602B8B03D738FE9E9ACF3A41DF77AA59AFAD7C60F9628B0DAE240FEE7EFD94`.

## Reproduce

Run from native/rebased. Use the Windows SDK shader compiler and new output directories.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-app -- --test-threads=3
cargo build --release --locked --offline --target-dir target/verify -p rebased-app -j 4
cargo build --locked --offline --manifest-path evidence/tools/windows-frame/Cargo.toml --target-dir target/frame
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_search.py $exe target/verify-split-indexed --indexed --split
python -B evidence/tools/probe_search.py $exe target/verify-split-unindexed --split
python -B evidence/tools/probe_project_edit.py $exe target/verify-editor
```

## Limits

Opening the same document in another group moves the existing tab and its draft.
The session supports two groups. Open files do not persist across restarts.
The probe uses window messages. Shift+Enter, Alt+double-click and cross-group dragging still need interactive verification.
These results do not cover other platforms, performance or the full M5 gate.
