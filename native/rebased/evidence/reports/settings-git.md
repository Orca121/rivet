# Git executable, Update Project and Fetch

This check covers native Rivet on Windows at 192 DPI.
It does not establish parity with Rebased.
Use the paired desktop run at the end of M5 for that comparison.

## Reproduce

Use a new output directory per run.
Set REBASED_FRAME to the Windows frame helper.
Run from native/rebased with the release build.

```powershell
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/integrations-drop/release/rivet.exe target/gitcfg-05 --git-options
python -B evidence/tools/probe_settings.py target/integrations-drop/release/rivet.exe target/gitupdate-02 --git-update
```

Both runs start from [the Project fixture](../samples/project-tabs/project-sample.manifest.json).
The probe makes a local team remote. It permits only file transport.
No external service, credential or real repository is needed.

## Results

- [Settings and Fetch](../samples/git-windows.json) recorded the executable check, failure feedback, Apply, Cancel, restart and tag transfer.
- [Update](../samples/git-update-windows.json) recorded the selected upstream, local work, new commit and comparison with Git.
- [Captures](../screenshots/native-ui/git/) include the Git page, invalid path, menu, two reviews and results.

An empty path used Git on PATH. An invalid path did not replace the saved executable.
A tested absolute path, Rebase and Always survived Apply and restart.
Cancel discarded a subsequent switch to Merge.

The Git menu opened a Fetch review without changing tags.
Confirmation fetched team/updates and team-v1.
The tag points to a separate commit outside the branch history.
HEAD, staged entries, status and tracked changes stayed unchanged.

F7 opened Update Project for main tracking team/updates.
The review showed the incoming branch and Rebase.
A second fixture ran Git pull with --rebase despite pull.rebase=false.
Both repositories ended on main with the same commit, index, status and diff.
The existing local files survived. The repository configuration still selected merge.
Project showed team.txt after the update without a manual refresh.

## Scope

The core tests also cover Merge, Never, Sync with pruning, and changed remote, branch or upstream details.
Sync follows Git's --prune-tags behavior. The review warns about local tag deletion when pruning is enabled.
These checks do not exercise network authentication, external editors or non-Windows desktops.
