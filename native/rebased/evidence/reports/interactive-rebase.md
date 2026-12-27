# POST-007 Interactive Rebase on Windows

In Git Log, select one commit and choose **Interactively Rebase from Here…** from the context menu.
The plan starts with that commit. It ends at the tip of the current branch.
Git > Interactive Rebase opens the latest page. **Load Earlier Commits** adds up to 20 preceding commits.
A page stops at a merge or the root. The dialog preserves edits when it loads earlier commits.

The [editor](../../app/src/rebase.rs) lists commits from oldest to newest.
Use the toolbar or P, D, S and F to pick, drop, squash or fix up a commit.
Press R to [edit the selected commit message](rebase-reword.md).
Use the arrow buttons or square brackets to move a commit with its action.
Home and End move to the first and last rows.
A or Enter opens the review. Use Back to edit the plan or Escape to cancel.
Start Rebasing or Ctrl+Enter on the review page runs the operation.

The [Git adapter](../../core/src/write_ops/rebase.rs) checks the current branch, tip, pending operations and tracked changes.
It checks untracked paths against files in the range. Each original commit must appear once.
At least one commit must remain. Squash and Fixup require an earlier retained commit.
The native Git CLI runs the reviewed sequence. Git can stop for [conflict recovery](git-recovery.md).

## Windows checks

The [probe](../tools/probe_rebase.py) uses the [Project fixture](../samples/project-tabs/project-sample.manifest.json) with a private configuration at 192 DPI.
It commits the sample lines in src/main.rs and adds 22 revisions of docs/notes.md.
The [result](../samples/interactive-rebase.json) records the base, selected commit, original tip and new tip.

| Action | Observed result |
| --- | --- |
| Select Add sample lines in the [Log menu](../screenshots/interactive-rebase/plan-menu.png) and press End. | The [last selected row](../screenshots/interactive-rebase/end.png) spans the 23rd commit and its author. |
| Mark the first commit Drop and open [Review](../screenshots/interactive-rebase/review.png). | The plan reports one drop. Git has not changed. |
| Click Back, [load earlier commits](../screenshots/interactive-rebase/earlier.png) and press Escape. | The root becomes the first row. Drop stays on the second row. Cancellation leaves the repository unchanged. |
| Edit README.md outside Rivet after opening Review. | [The warning](../screenshots/interactive-rebase/blocked.png) stops the rewrite. The new bytes, tip and index stay intact. |
| Restore README.md, open the original range and confirm Drop. | The [refreshed Log](../screenshots/interactive-rebase/finished.png) retains 22 revisions in order. Only src/main.rs differs from the original tip. |

The index stayed clean. ORIG_HEAD matched the previous tip. Both untracked files kept their contents.
The release build and formatting check passed. The write suite passed 64 tests and skipped one network test.
The application suite passed 142 tests and skipped four. The test build retained the Windows .drectve linker warning.
The long-range check used release SHA-256 `8EBE86E64F509378DB4F3C504E63B5EF74AEA6B2325C1D5EA760944F0FD4C115`.

The [adapter tests](../../core/src/write_ops/tests/rebase.rs) also cover root rebases, invalid plans, tip changes, branch switches and local changes.
They check merge boundaries and untracked file collisions. A conflict test checks that Git can abort and restore the original tip.

## Conflict recovery from Git Log

The [conflict sample](../samples/rebase-conflict.json) uses two successive edits to src/main.rs in the same Project fixture.
The probe drops the earlier edit. The second edit conflicts with the root version.
Git reports the root as HEAD and the second commit as REBASE_HEAD.

1. Open [Abort](../screenshots/rebase-conflict/abort-review.png) and cancel. Check that Git is still paused and the index and working files match the conflict.
2. Confirm Abort. Check the original branch, tip, index and file bytes.
3. Restart Rivet and repeat the same plan. Open [Resolve Conflicts](../screenshots/rebase-conflict/conflict-editor.png) and preview the replayed commit.
4. Check that preview leaves Git state unchanged. [Stage the resolution](../screenshots/rebase-conflict/staged.png) and verify that HEAD stays at the root.
5. [Continue](../screenshots/rebase-conflict/resumed.png) and check the new parent, message, tree, index, tracked files and untracked bytes.

The first capture showed Git progress text over the error in the status bar.
The updated build shows the conflict action. The status bar and notifications handle carriage returns in Git output.
The recovery check passed. The repeated long-range check produced the same JSON sample.
The application suite passed 143 tests and skipped four after the change. The release build and formatting check passed.
The desktop shortcut targeted this release with SHA-256 `D73242F8C333D37BE1710CAB763A2BADB7582B41D83CF718E76478527EE4AE4C`.

## Two successive conflicts

The [second Windows scenario](../samples/rebase-successive.json) uses the same Project fixture at 192 DPI.
Drop a commit that changed two files. Retain two later commits that each changed one of those files.
The first run checks Cancel and Abort. The next run checks both resolutions.

1. Resolve [src/main.rs](../screenshots/rebase-successive/conflict-1.png) and continue.
2. Verify that [docs/notes.md](../screenshots/rebase-successive/second-conflict.png) is the next conflict. Check the first resolution and its parent.
3. Preview the [second resolution](../screenshots/rebase-successive/second-conflict-editor.png). Verify that Git state did not change.
4. [Stage only that file](../screenshots/rebase-successive/second-staged.png) and continue. Check the [final log](../screenshots/rebase-successive/resumed.png).

Both resolutions passed. The new tip has the original tree. The index and tracked worktree are clean.
The script checked both subjects, parent links and untracked files. A window capture timed out once and succeeded on retry.

## Limits

The editor supports linear history. It does not edit merge topology.
Squash keeps the message Git prepares. Git requires a clean index and tracked worktree for this workflow.
Other platforms, the Rebased comparison and large-range performance still need checks.

## Reproduction

Run from `native/rebased` with a new capture directory.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib write_ops:: -j 2 -- --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/rebase --rebase
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/rebase-conflict --rebase-conflict
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/rebase-successive --rebase-successive
```
