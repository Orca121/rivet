# External patch files in Commit

POST-016 has a native Windows path. Use the Commit context menu or View Options.
Create Patch uses the selected rows, including folders and changelists. Checkboxes continue to control staging.
Apply Patch is available from View Options even when the tracked list is empty.

The [dialog](../../app/src/changes/patch.rs) accepts a project-relative or absolute path and offers a file picker.
Enter opens a preview. Back returns to the path. Escape cancels before writing.
Click Create Patch or Apply Patch, or press Ctrl+Enter to confirm.
The preview uses the Diff background and the editor font. The text excerpt covers the first 12 KiB.
The [Git adapter](../../core/src/write_ops/patch.rs) keeps the original bytes for confirmation, including binary data.

- Export combines staged and unstaged changes relative to HEAD. A rename exports a deletion and an addition.
- Export checks the selected content again and creates a new file exclusively.
- Import checks applicability with Git, then compares the input bytes again at confirmation.
- Git applies the reviewed patch to the worktree. Rivet does not stage files or request partial application.
- Save open editors before applying. The dialog blocks import during unsaved edits and pending saves.

## Windows verification

The [probe](../tools/probe_settings.py) uses the [Project fixture](../samples/project-tabs/project-sample.manifest.json) with a private profile and Islands Dark at 192 DPI.
See the [result](../samples/external-patches.json) for the starting revision and checks.

| Action | Observed result |
| --- | --- |
| Right-click src/main.rs and select [Create Patch](../screenshots/external-patches/create-menu.png). | The [preview](../screenshots/external-patches/create.png) reports 181 added lines. Back keeps the path. |
| Export outside the repository. | All 6,061 bytes match Git's full binary diff for the selected file. HEAD, index entries, status and tracked diff stay unchanged. |
| Restore the fixture file from HEAD and use [View Options](../screenshots/external-patches/apply-menu.png). | Escape from preview leaves the clean tracked file intact. |
| Replace the patch after preview. | The [error](../screenshots/external-patches/stale-error.png) prevents writing. |
| Restore the original patch, [review](../screenshots/external-patches/apply.png) and confirm. | The [Commit tree](../screenshots/external-patches/applied.png) shows the unstaged file. Original bytes, Git state and both untracked files match. |

## Limits

Export requires HEAD and tracked files without conflicts. The patch size limit is 32 MiB.
The current route uses Git's default path mapping. The native picker and Ctrl+Enter need interactive checks.
The paired Rebased review, other platforms and performance checks remain open.

Formatting and the release build passed. The Git write suite passed 49 tests and skipped one network test.
The application suite passed 139 tests and skipped four. The Windows test build retained the existing linker warning about a corrupt .drectve.
The desktop shortcut targeted the tested release. Its SHA-256 was `3DDA32B8A5FEE5BCF3C4E6649F9B0316297F71A19E7D0ED52BA9CEEA229DD629`.

## Reproduction

Run from `native/rebased` with a fresh capture directory.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib write_ops:: -j 2 -- --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/external-patches --patch
```
