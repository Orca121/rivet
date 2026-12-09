# M5 local history, tier 1

Date: 2026-12-10 (Asia/Shanghai).
Host: Windows 11, x64. Git from the Windows installation. No remote network
calls in these tests.

## Scope

Tier 1 gives functional local history in the Rust application. It does not
read or write the IntelliJ Local VCS store. A file that the original IDE
recorded cannot be opened here.

The store holds these items for one repository:

| Item | Form |
|---|---|
| Snapshot | ID, UTC timestamp, label, path count |
| File revision | Snapshot ID, path, blob ID, size |
| Deletion | A revision with no blob |
| Content | A blob file named by an FNV-1a hash and the byte length |

An FNV match is checked against the stored bytes. A collision gets a numeric
suffix, so a collision cannot corrupt a revision.

## Location and format

| Item | Value |
|---|---|
| Directory | The parent of the settings file, then `local-history/<path hash>` |
| Index | `index.tsv`, append only, tab separated |
| Index rows | `S` snapshot, `F` file, `D` deletion |
| Blobs | `blobs/<hash>-<length>` |
| Escaping | Backslash, tab, newline and CR are escaped in paths and labels |

The path hash is FNV-1a over the repository path. The store is per user and
per repository path. It is not inside the work tree.

## Triggers

| Event | Label |
|---|---|
| Repository open | `open` |
| Commit | `pre-commit` |
| Key `s` on the Local surface | `manual` |
| Revert | `revert` |

A snapshot captures the paths in the current status list. A path that is
absent from the work tree becomes a deletion. Untracked paths enter the
snapshot by the same rule.

## UI

The Local surface shows the revisions of the selected Status path, newest
first. Keys:

| Key | Action |
|---|---|
| Up/Down | Select a revision |
| Enter | Write the selected revision back to the work tree |
| `s` | Snapshot the current status paths |
| Esc | Return to Status |

`l` opens the surface from any other surface. The toolbar has a `Local`
button.

## Evidence

`cargo test -p rebased-core --lib local_history::`:

```
running 4 tests
....
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 158 filtered out
```

Full runs are in `m5-2026-12-09.md`.

| Screenshot | Action |
|---|---|
| `evidence/screenshots/m5-local-history-snapshot.png` | Open a repository, press `l`, press `s`. The list shows the open and manual snapshots. |
| `evidence/screenshots/m5-local-history-revert.png` | Select an older revision and press Enter. The file returns to the older bytes, the list reloads, and the note shows the new snapshot. |

Both screenshots come from the same binary. The capture ran with a temporary
settings file and `REBASED_REPO` pointed at a scratch repository.

## Limits

- No IntelliJ Local VCS import. Tier 2 needs a sample of the original
  `LocalHistory` directory and the PersistentFS content store.
- No pruning, retention policy, or size budget.
- A snapshot reads every path in the status list. A very large dirty tree
  costs one read per path.
- Only the work tree changes are captured. A change that is committed between
  two snapshots without a `pre-commit` snapshot has no revision.
