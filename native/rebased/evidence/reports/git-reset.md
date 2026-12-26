# Git Reset from Log

POST-014 has a single-repository implementation. Right-click one [Log row](../screenshots/git-reset/mixed-menu.png) and choose Reset Current Branch to Here.
The [dialog](../../app/src/reset.rs) starts in Mixed mode and remembers each project's last successful mode.
Arrow keys change the selection. Escape cancels. Hard requires an extra checkbox before confirmation.
The [Git adapter](../../core/src/write_ops/reset.rs) compares HEAD, branch, index and tracked changes again before running native Git.
Hard and Keep also check for collisions with untracked and ignored paths. These checks do not lock out simultaneous external writes.

## Windows verification

The [window probe](../tools/probe_settings.py) used the [Project fixture](../samples/project-tabs/project-sample.manifest.json) and a private profile at 192 DPI.
It committed a README change and staged notes. The [result](../samples/git-reset.json) records both revisions.

| Action | Observation |
| --- | --- |
| Open [Mixed](../screenshots/git-reset/mixed.png), switch to [Hard](../screenshots/git-reset/hard-blocked.png), press Enter and cancel. | The index, HEAD, files and saved mode stayed unchanged. |
| Select [Soft](../screenshots/git-reset/soft.png) and confirm. | [HEAD moved](../screenshots/git-reset/after.png) to the selected commit. ORIG_HEAD retained the previous tip. The index and file contents matched their originals. |
| Restart and open Reset. | The [saved choice](../screenshots/git-reset/restored.png) was Soft. |
| Confirm discard in Hard mode, edit README externally and press Enter. | The [error](../screenshots/git-reset/stale.png) required another review. The late edit survived and Soft remained the saved mode. |

The [core tests](../../core/src/write_ops/tests/reset.rs) exercised all four modes, overlapping edits, detached HEAD, a branch switch, a pending operation and ignored file collisions.
The write suite passed 53 tests and skipped one. The settings test passed. The application passed 139 tests and skipped four.
Formatting and release compilation passed. The Windows test build retained the existing .drectve linker warning.
The shortcut and test build shared SHA-256 `4E9915A420F7747999109A62F371A30BA8A257C65099BE71B35C4A5455DBD956`.
Other platforms, performance and paired Rebased checks remain open.

## Reproduction

Run from `native/rebased` with a new capture directory.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib write_ops:: -j 2 -- --test-threads=3
cargo test --offline --locked -p rebased-core --lib settings::tests::m5_reset -j 2
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/reset-03 --reset
```
