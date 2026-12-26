# Working tree rollback

POST-017 adds Rollback to the Commit toolbar and context menu. Select files, folders or changelists.
The [dialog](../../app/src/changes/rollback.rs) reviews unstaged changes in tracked files. Unstage remains available from the context menu.
The source is the Git index, including staged local edits. Untracked files and staged-only entries are excluded.
Close the review with Escape, click Rollback to confirm or use Ctrl+Enter.

The [adapter](../../core/src/write_ops/rollback.rs) reads a binary diff with literal paths and checks the reverse patch.
It reads the selected diff again before writing. It sends the selected changes to one native Git process without updating the index.
A concurrent external write after the last check remains possible.

For one regular UTF-8 file, move with the arrow keys and press Space to change a checkbox.
Partial rollback requires a text patch with LF endings, final newlines, unchanged mode, at most 4,096 lines and at most 1 MiB.
Larger patches, binary changes, multiple files and deletions have whole-file review only. The shared patch reader limits input to 32 MiB.

## Windows verification

The [core tests](../../core/src/write_ops/tests/rollback.rs) cover multiple hunks, Unicode and literal brackets, stale reviews, empty selections and intent-to-add entries.
The file test restores a deleted file, a binary file and a partially staged file together.
It compares the full index listing and checks an unrelated tracked file.

The [window probe](../tools/probe_settings.py) starts with the [Project fixture](../samples/project-tabs/project-sample.manifest.json) and a private profile at 192 DPI.
It stages a new line in src/main.rs and appends three unstaged lines.
See the [result](../samples/worktree-rollback.json) for the starting revision and file checks.

| Action | Observed result |
| --- | --- |
| Open [Rollback](../screenshots/worktree-rollback/review.png) and cancel. | HEAD, index entries, tracked diff and status stay unchanged. |
| Reopen, uncheck the first line and [review two selected lines](../screenshots/worktree-rollback/partial.png). | The first line stays in the file. The other two disappear. |
| Review the [remaining line](../screenshots/worktree-rollback/remaining.png) and confirm. | The [file](../screenshots/worktree-rollback/restored.png) matches the staged version. Both untracked files remain unchanged. |

The release build and formatting check passed. The write suite passed 56 tests and skipped one network test.
The application suite passed 140 tests and skipped four. The Windows test build retained the existing .drectve linker warning.
The desktop shortcut targeted the tested release with SHA-256 `D2A8393598BEAE8C60F1A71F6BEEF0C120B9A3973205BD764DC7A385059934BB`.
Other platforms, performance and the paired review remain open.

## Reproduction

Run from `native/rebased` with a new capture directory.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib write_ops:: -j 2 -- --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/rollback --rollback
```
