# Rebased in a Windows Git project

On 1 January 2027, the [collector](../tools/inventory/collect.py) opened Rebased 1.1.24, build 263.7307.SNAPSHOT.
The product launcher hash matches the [P4 reference](original-p4-2026-12-11.md).
Each run used the installed product classpath, bundled JBR and a separate profile.
Only the temporary fixture was marked trusted in this profile.
Rivet ships without this probe.

## Fixture and command

The [sample](../samples/m0-project-context.json) includes the Git version, refs, index, worktree hashes, status and patch hash.
The root commit was `d391626560094e0c1dda1a4f79cfd9b4325260a3`.
The project had two changed files, one untracked file, two local branches and no remote.
The collector checked the same manifest again after each run.
The staged entries, refs and file contents matched their starting values.

Run from `native/rebased` on the English Windows installation.

```powershell
$env:GIT_OPTIONAL_LOCKS = '0'
python -B evidence/tools/inventory/collect.py D:/software/detachhead/Rebased target/reference.json --context
python -B evidence/tools/inventory/collect.py D:/software/detachhead/Rebased target/repeat.json --context
Get-FileHash target/reference.json,target/repeat.json
python -B evidence/tools/inventory/test_registry.py -v
```

Seven inventory tests passed. Both runs produced identical JSON and preview images.
JSON SHA-256 was `90C582BE28EE8827ED8A9C4738FEDEE0188CBAEB4416726EE6CE3CC0645CF1CD`.
The shared array contains 21 distinct toolbar states with 41 distinct registered action IDs.

## Observations

The collector reads the ordered settings model and the toolbar presentations from an open project.
Each state lists indices in the shared `toolbars` array. Button bounds and presentation flags have distinct meanings.
A custom control can have a visible presentation without a standard action button.
An absent action ID denotes an anonymous action. It is unsafe to infer its ID from the label.

| State | Operation | Observed result |
| --- | --- | --- |
| commit | Select the Changes group. | The Log table has no selection. Cherry-Pick is disabled. |
| log | Select the only row in the Log table. | Cherry-Pick becomes available. The changes toolbar adds `Vcs.ShowHistoryForRevision`. |
| project | Activate Project. | One Project tool window shows `ProjectViewPane$MyProjectViewTree`. |
| selected | Activate Commit and select `display.ini`. | The local change node supplies `Diff.ShowDiff`. |
| diff | Invoke `Diff.ShowDiff` on this tree. | Previous Difference is disabled. Next Difference and Next File are available. The file selector displays `1/2 files`. |
| git | Open Version Control. | The bottom Git window shows Console. Log was in the editor. |

The nine window IDs include six available windows.
Pull Requests, Merge Requests and Backup and Sync History are unavailable in this fixture.
The [default project](runtime-inventory.md) records both Project factories. The open project exposes one Project ID.

The model contains 97 distinct settings paths, including 10 top-level entries.
The original [Diff & Merge](../screenshots/m0-project-context/original-diff.base.png) page under Tools has six controls.
Its [External Diff Tools](../screenshots/m0-project-context/original-diff.external.png) child starts disabled.
The identically named color page is under Editor and Color Scheme.
These images use Swing component painting at double size. They are independent of the desktop capture checks.

## Limits

The [registration matrix](../../../../docs/rust-migration/FEATURE_INVENTORY.json) remains provisional.
These observations cover one local fixture and the default keymap.
Additional menus, conditional registrations, actions, alternate keymaps and write outcomes remain open.
The paired desktop review stays in the final M5 stage.
