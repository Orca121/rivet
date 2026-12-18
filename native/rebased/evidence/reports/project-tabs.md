# Project file tabs on Windows

The test ran at 192 DPI with a 2880 × 1704 client area.
Git was 2.56.1.windows.1. The release binary used the local rivet.exe name override.
Its SHA-256 was E1DAC2E0DC7AEF097771E7FA9882E339CA11C339DF3288D47EFADF86D35E5772.

## Commands

Run from native/rebased with the Windows SDK shader compiler available.
The probes use temporary repositories and private settings. Choose new output folders for each run.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test -p rebased-app --offline --locked -- --test-threads=3
cargo build --release --locked --offline -p rebased-app -j 4
cargo build --locked --offline --manifest-path evidence/tools/windows-frame/Cargo.toml --target-dir target/frame
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_project_edit.py target/release/rivet.exe target/tabs-04
python -B evidence/tools/probe_project_actions.py target/release/rivet.exe target/tabs-actions-01
python -B evidence/tools/probe_project.py target/release/rivet.exe target/tabs-light-01 light
```

The format check and release build passed. The application suite passed 70 tests with four ignored.
The tab tests check file and worktree diff identity, reordering, active tab selection and bulk close ranges.

## Window checks

The [edit fixture manifest](../samples/project-tabs/edit.manifest.json) lists the starting files and their byte hashes.
The [event record](../samples/project-tabs/result.json) covers 28 captures from the dark theme run.
The probe opened two files, edited each, returned to the original caret and inserted more text.
It cancelled both native exit and Close All at the second prompt.
It reordered tabs, closed a dirty background tab with the middle button and saved the remaining file.
The saved bytes retained the BOM, CRLF and inserted text. A concurrent external edit blocked a later save.
The probe saved a scratch file on exit and checked the tracked files and index.

The [Project fixture](../samples/project-tabs/project-sample.manifest.json) also ran with the light theme and a legacy dock layout.
The [light capture record](../samples/project-tabs/capture.json) confirms tree expansion, scrolling, opening another file and resizing to 429 logical pixels.
The [action record](../samples/project-tabs/actions.json) covers staging, unstaging, opening a worktree diff, and creating project and scratch files.
The action run restored the index and left tracked files unchanged.

The probe uses window messages. It does not test physical keyboard shortcuts, IME composition or session restoration.
File tabs share one dock panel. The tab order and unsaved drafts live in memory for the current project session.
