# Git file actions

POST-018 covers the [Git submenu](../screenshots/git-file-actions/add-actions.png) in Project and Commit.
Both views use the same [dialog](../../app/src/git_files.rs).
Project supplies one regular file. Commit uses the selected files, including files in selected groups and folders.
The application reviews paths before writing. Escape cancels. Space changes the checkbox. Ctrl+Enter confirms.

- Add stages the selected contents with literal path matching. Adding an ignored file requires an extra opt-in.
- Add to .gitignore chooses the nearest existing ignore file shared by the selection. Otherwise it creates one at the repository root.
- Add to .git/info/exclude writes local rules in the common Git directory. Git does not stage either ignore file.
- Remove from Git keeps local files by default. Clear Keep local files to request deletion from disk.
- Both removal choices use Git without force. Git can reject removal if a local or staged edit would be lost.

The [adapter](../../core/src/write_ops/files.rs) compares raw file hashes, index entries, ignored paths and the selected rules file before confirmation.
It rejects links, paths outside the worktree, directories, pending operations and unmerged selections.
Rules are anchored to the ignore file. Escaped wildcard characters match literal names.
Existing ignore files must be writable UTF-8 text supported by the project editor.

## Windows checks

The [tests](../../core/src/write_ops/tests/files.rs) cover literal brackets, leading hyphens, Unicode, nested rules, a UTF-8 BOM, Windows line endings and stale reviews.
The [window probe](../tools/probe_git_files.py) uses the [Project fixture](../samples/project-tabs/project-sample.manifest.json) in a private directory at 192 DPI.
The fixture contains an unrelated modification to src/main.rs. The [result](../samples/git-file-actions.json) records the Git checks.

| Step | Check |
| --- | --- |
| Cancel, then [add](../screenshots/git-file-actions/add.png) binary.dat. | Cancellation preserves Git state. All five bytes match the staged blob. |
| [Remove from Git](../screenshots/git-file-actions/untrack.png) and keep the local file. | The original index and file contents return. |
| Clear Keep local files for [README.md](../screenshots/git-file-actions/delete.png). | The file disappears from disk. Only its deletion is staged. |
| Add [local](../screenshots/git-file-actions/exclude.png) and [shared](../screenshots/git-file-actions/ignore.png) rules. | Git reports both files as ignored. Both files keep their original bytes. |

The release build and formatting check passed. The write suite passed 59 tests and skipped one network test.
The application suite passed 140 tests and skipped four. The test build retained the Windows .drectve linker warning.
The desktop shortcut targeted the tested release with SHA-256 `0974569E2572203DF0DD628F051F7F5A5D761E797087ED37EF3DA7B4A4D4EAA7`.
The comparison with Rebased, other platforms, and large selections remain open.

## Reproduction

Run from `native/rebased` with a fresh capture directory.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib write_ops:: -j 2 -- --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/git-files --git-files
```
