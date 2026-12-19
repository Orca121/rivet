# Commit panel checks on Windows

The reference is [CommitLegendPanel.kt](../../../../platform/vcs-impl/src/com/intellij/openapi/vcs/changes/ui/CommitLegendPanel.kt) and the [original capture](../screenshots/original-ui/06-commit-dialog.png).
The [fixture manifest](../samples/project-tabs/project-sample.manifest.json) gives the initial files and their hashes.
The temporary repository started at d7c0638a563e6d723aad1cdb356ddfe6956700fc with Git 2.56.1.windows.1.

## Commands

From native/rebased, use the Windows SDK shader compiler and an unused output directory.
The local executable name override produced rivet.exe.
Its SHA-256 was 40A5815E13E8489A1888D7534DF34E98289FD2FB635584DE20A023DD884351F0.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test -p rebased-app --offline --locked -- --test-threads=3
cargo build --release --target-dir target/verify --offline --locked -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_project_actions.py target/verify/release/rivet.exe target/commit-actions
```

Formatting and the release build passed. The application suite passed 74 tests with four ignored.
The skipped tests require a GitLab connection, paired IntelliJ history, the large S2 fixture or original Rebased options.
The test build emitted a linker warning about a corrupt .drectve section.

## Coverage

The selection tests cover range extension, removing individual rows, directory overlap, path changes between groups and hidden files.
A temporary repository test checked the index blob after adding files beside a partially staged change.
The original staged line remained intact. A second toggle restored an empty index diff.

Recent messages retain the last 25 unique successful entries per repository.
Tests cover multiline text, duplicate removal, repository isolation, a failed commit and a successful local commit.
History starts with commits made in Rivet. It does not import the original IDE's message history.

## Window checks

The [event record](../samples/commit-panel.json) covers 27 captures in a disposable repository with private settings.
The probe checked the staged paths with Git and verified the index and tracked files after the round trip.
The capture helper retried one timeout. The probe also retries stale frames without repeating any Git action.

* [Message focus](../screenshots/commit-panel/message-focused.png) shows an inactive row and a right-aligned count. Escape restored tree focus.
* [Narrow dock](../screenshots/commit-panel/compact-count.png) shows `+2   *1`. [Wider dock](../screenshots/commit-panel/full-count.png) restores the full labels.
* [Directory view](../screenshots/commit-panel/hide-unversioned.png) shows the tracked directory alone. The probe checked both options in the settings file.

The Windows probe uses window messages. Modifier combinations and history storage have Rust tests only.
Physical keyboard input, other platforms and complete UI parity remain unverified.
