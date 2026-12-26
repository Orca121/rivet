# Log and Commit divider positions

Rivet stores six preferred dimensions in each dock layout. The editor and tool window retain separate values.
Old layouts keep their dock positions. A missing or invalid dimension falls back to its default.
The Log reserves 38 percent of its row for commits. The branch and detail panels shrink when the right preview needs space.

## Windows check

The [probe](../tools/probe_workspace.py) used a private configuration and the [Project fixture](../samples/project-tabs/project-sample.manifest.json).
The release ran six times at 2880 by 1704 pixels, 192 DPI, with Islands Dark.
The [measurements](../samples/pane-restore.json) use logical pixels from the top or left of the client area.

| Divider | Initial | After drag | After restart |
| --- | ---: | ---: | ---: |
| Commit message in editor layout | 526.5 | 470.5 | 470.5 |
| Branch tree | 619 | 647 | 647 |
| Log details | 1113 | 1059 | 1059 |
| Summary | 355 | 367 | 367 |
| Bottom preview | 578.5 | 618.5 | 618.5 |
| Right preview | 976 | 1036 | 1036 |
| Commit message in tool window layout | 526.5 | 562.5 | 562.5 |

Compare the [initial editor](../screenshots/pane-restore/bottom-start.png), [drag result](../screenshots/pane-restore/bottom-moved.png) and [restored editor](../screenshots/pane-restore/bottom-restart.png).
Dragging the summary up 28 pixels and the bottom preview down 40 pixels moved the summary divider down 12 pixels overall.
The [right preview](../screenshots/pane-restore/right-restart.png) left 238.5 pixels for commits after restart. Narrow columns can still truncate text.
The [tool window](../screenshots/pane-restore/tool-restart.png) restored its own message height.
HEAD, index entries, Git status and the tracked diff stayed unchanged.
Other scales and the final paired Rebased run remain open.

## Reproduction

Run from `native/rebased` with a new output directory.

```powershell
cargo fmt --check
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/pane-test --panes
```

The release build and formatting passed. The application suite passed 134 tests and ignored four.
The Windows test build retained the existing .drectve linker warning.
