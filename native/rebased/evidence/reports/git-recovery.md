# Recovery of paused Git operations

This Windows check uses Rivet and a local Git reference. Pair it with Rebased at the end of M5.
The project starts at [the Project fixture](../samples/project-tabs/project-sample.manifest.json).
The probe creates a second repository with a divergent edit to src/main.rs.
Only file transport is enabled.

## Run

```powershell
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/integrations-drop/release/rivet.exe target/recovery-final-02 --git-recovery
```

The [sample](../samples/git-recovery-windows.json) identifies the release, commits and checks.
The [captures](../screenshots/native-ui/git-recovery/) show the Commit dock and conflict editor.

1. Open Update Project with F7. Confirm the tracked branch and Rebase.
2. Check the conflict against a second repository after the same Git pull.
3. Request Abort and cancel. Confirm that the conflict remains intact.
4. Confirm Abort. Check main, its original commit, index, status and tracked file.
5. Use F7 again without a mouse focus reset. Restart Rivet during the conflict.
6. Preview the right side, restore the original conflict, then accept the left side.
7. Verify that the preview made no writes. Apply and stage the resolution.
8. Confirm that HEAD did not move. Continue and compare the result with native Git.

For rebase, the left pane shows the commit being replayed. The right pane shows the target.
The reference uses Git checkout with --theirs followed by add and rebase --continue.
This follows GitMergeProvider and GitRebaseMergeDialogCustomizer in plugins/git4idea.
Both repositories retain the two untracked files.

## Other checks

Core tests run both rebase backends, merge, cherry-pick and revert.
They reject unresolved continuations, stale operations, edits after review and index changes after review.
The app checks draft preservation and clears obsolete approval state.
Only text conflicts with both sides present use this three-pane editor.
Git supplies the prepared commit message when an operation continues.
Binary conflicts, signing, hooks and network credentials need separate checks.
