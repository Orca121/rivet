# M1 Log DataTable, 2026-12-12

The Log list now uses `gpui_component::table::DataTable` with a
`TableDelegate` instead of the hand-written row and column code.

## Mapping

| Column | Width | Content |
|---|---|---|
| Graph | 56 | the existing graph canvas |
| Subject | 240 | commit subject |
| Branch | 90 | current branch badge on the first row |
| Author | 80 | author name |
| Date | 140 | `YYYY/MM/DD HH:MM` |

The delegate owns the current page of `CommitSummary` rows and the graph lanes.
When the page, filter, branch/author/path selection or total changes, the root
view rebuilds the `TableState` and resubscribes to `TableEvent::SelectRow`.
Keyboard movement also pushes the selected row back into the table, so the
table highlight and the detail pane stay in sync.

The old `uniform_list` row builder, custom header, column handle and click
helpers are deleted.

## Verification

```text
cargo build -p rebased-app          ok
cargo test -p rebased-app           15 passed, 1 ignored
cargo fmt --check                   clean
```

Screenshot: `evidence/screenshots/m1-datatable-2026-12-12.png`.

## Remaining

- DataTable uses its own header and fixed Subject width; the IntelliJ flex
  Subject and hidden header are not finished.
- Multi-select (`Ctrl`/`Shift` clicking) is not wired through DataTable.
- Dock is still the hand-written shell. The next M1 step is the GPUI Base
  DockArea with panels for Commit, Log and Console.
