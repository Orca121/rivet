# Named changelists in Commit

POST-015 has a native implementation. Open View Options or the group context menu to create a list.
Use Move to Another Changelist on tracked files, groups or folders. A move can also create its destination.
The active list has a bold title. Newly detected tracked changes enter that list.
Unversioned files stay separate. Each group has its own directory expansion state.

List actions store local metadata next to the settings file, keyed by repository path.
The checkboxes still control Git staging. Commit includes staged changes across all lists.
Removing a list returns its files to Changes. The default group stays available.

## Windows check

The [probe](../tools/probe_settings.py) used the [Project fixture](../samples/project-tabs/project-sample.manifest.json), a private configuration and Islands Dark at 192 DPI.
The [record](../samples/named-changelists.json) contains list names, active group and assignments at each checkpoint.
Group zero is Changes. Group one is reserved for unversioned files. Named groups start at two.

| Action | Result |
| --- | --- |
| Open [Move to Another Changelist](../screenshots/named-changelists/new-targets.png) for src/main.rs. | The [dialog](../screenshots/named-changelists/prompt.png) created Backend and assigned the file. |
| Rename Backend to Changes. | The [error](../screenshots/named-changelists/duplicate.png) kept the saved name. |
| Rename Backend to Fixes and set it active. | The [Commit tree](../screenshots/named-changelists/active.png) showed the active group in bold. |
| Restart and move the file back. | The [restored list](../screenshots/named-changelists/reopened.png) retained the file until the move. |
| Cancel the [removal](../screenshots/named-changelists/confirm.png), then confirm it. | Escape preserved Fixes. Confirmation removed the empty list. |

Every checkpoint compared HEAD, index entries, Git status and the tracked diff to their initial values.
The probe checked the [selection](../screenshots/named-changelists/created.png) after each move.
The staging test moved one file into a collapsed directory list that already held a second file.
The test invoked the Space handler's staging operation. Git reported only the moved file as staged.
The window run used a single tracked file. Separate Rust tests cover duplicate names, folders, renames, list removal and per-repository recovery.
The paired review and other platforms remain open.

## Reproduction

Run from `native/rebased` with a new capture directory.

```powershell
cargo fmt --check
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/changelists --changelists
```

Formatting and the release build passed. The application suite passed 138 tests with four ignored.
The test build retained the Windows linker warning about a corrupt .drectve at the end of a definition file.
