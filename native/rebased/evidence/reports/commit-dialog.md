# POST-019 Commit Changes on Windows

The Commit tool window remains the default. Open Settings > Version Control > Commit.
Select [Use the Commit Changes dialog](../screenshots/commit-dialog/opt-in.png) and press OK.
The Changes toolbar also offers this option under View Options.

Git > Commit and Ctrl+K open the selected interface. Alt+0 still toggles the tool window.
The [modal view](../../app/src/changes.rs) uses the [same message editor and Git actions](../../app/src/commit.rs).
Tab switches between the editor and the file list. Escape dismisses the dialog.
Show Diff opens the workspace viewer. Reopen Commit to continue editing the draft.
The local commit precedes a separate push review when a destination exists.

## Windows checks

The [window probe](../tools/probe_commit_dialog.py) uses the [Project fixture](../samples/project-tabs/project-sample.manifest.json) at 192 DPI.
The [sample](../samples/commit-dialog.json) records the original and final commit IDs.
The probe runs in a temporary repository with a separate settings file.

| Step | Result |
| --- | --- |
| Enable the option and restart Rivet. | The Commit tool window shows the dialog launcher. |
| Enter a [draft](../screenshots/commit-dialog/draft.png) and press Escape. | HEAD, index, status and unstaged diff stay unchanged. |
| Reopen and commit without a selection. | The [inline warning](../screenshots/commit-dialog/rejected.png) leaves the dialog open. |
| Select src/main.rs and press Cancel. | The warning clears. The index retains exactly that file. |
| Reopen and submit the original message. | [The dialog closes](../screenshots/commit-dialog/committed.png). One commit contains the expected file bytes and draft. Both untracked files keep their contents. |
| Clear the option and press OK. | The [tool window](../screenshots/commit-dialog/tool-window.png) restores its editor without changing Git state. |

The release build and formatting check passed. All 31 settings tests passed.
The application suite passed 141 tests and skipped four. The test build retained the Windows .drectve linker warning.
The desktop shortcut targeted the tested release with SHA-256 `B3F4DA04034CF6214EB22BD09B4587CA1DDFC6CB01ED862A709541350587EEDA`.

The probe covers the Windows release at one scale. It does not compare Rivet with Rebased.
Keyboard shortcuts other than Escape, hook failures, amend and push still need window checks.
Other platforms remain untested.

## Reproduction

Run from `native/rebased` with a fresh capture directory.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib settings:: -j 2 -- --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/commit-dialog --commit-dialog
```
