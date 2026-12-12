# Table and tool window tabs, 2026-12-12

## Reference

OpenIDEA is a Rust + Tauri IntelliJ-style IDE in `D:\repository\openidea`.
Its New UI is closer to the target than the first shell was. The Log work
follows these files:

| File | What it defines |
|---|---|
| `src/features/vcs/log/CommitList.tsx` | virtual rows, selection, keyboard entry, columns |
| `src/features/vcs/log/ColumnHeaders.tsx` | sticky header, reorder by pointer, context menu |
| `src/features/vcs/log/useColumnResize.ts` | 40..800 px clamp, pair resize, double-click reset |
| `src/features/vcs/log/CommitRow.tsx` | graph, refs, subject, author, date, hash cells |
| `src/features/vcs/log/FilterBar.tsx` | text filter plus branch, user, date and path filters |
| `src/features/vcs/GitLog.module.css` | 26 px rows, 32 px bars, hover and selected colours |
| `src/styles/tokens.css` | Islands light and dark palettes |

## What changed

### Table

- Fixed a real layout defect: the log list now has a definite height chain, so
  it fills the pane instead of stopping after eight rows.
- Added `ui::table_header`, `ui::table_row` and `ui::TableColumn`.
- Tags and Stash use the table header and the shared 24 px row.
- Log rows use the original column order and widths: graph, subject (flex),
  branch, author, date. The hash moved into the detail pane.
- Log row hover uses the palette hover colour; selection uses the accent
  selection colour.
- The first commit shows the current branch badge with the branch icon.
- Column dividers are eight pixel full-height strips with a resize cursor.
  Dragging changes the branch, author or date width in the 40..800 range; the
  subject column absorbs the remaining width.
- Dates use the original `YYYY/MM/DD HH:MM` form.

### Tool window tabs

- `ui::tool_window_tabs` draws the 40 px Log tab bar with the icon and trailing
  actions. The close action returns to Status.
- The Log filter bar now has the text field, `.*`, `Cc`, Branch, User, Date and
  Paths chips, the loaded range, refresh and the overflow action.
- The Log tool window layout now shows the branch pane, the log table, the
  commit details and the Git console together.
- The Git console uses interactive `Git` and `Console` tabs; the overflow
  action switches between them.
- The branch pane lists HEAD (Current Branch), Local branches and a branch
  search field.

### Commit details

- The detail pane lists the changed files with a file icon and the parent
  hashes, instead of one joined `changed paths` line.

## Remaining gaps

- Column headers are hidden in the Log, as the reference screenshots show.
  Header reorder, the header context menu and double-click width reset are not
  wired yet.
- The filter chips are visual. Branch, user, date and path popups are not
  implemented.
- The branch pane does not filter the log by the selected branch; clicking a
  local branch switches the worktree.
- Details file rows do not open a per-file diff yet.
- Keyboard focus, Home/End, page keys and the speed-search overlay still need
  the OpenIDEA Log behaviour.

## Verification

```text
cargo fmt --check                         clean
cargo test -p rebased-app                 14 passed, 1 ignored
```

Screenshots:

- `evidence/screenshots/rust-log-table-2026-12-12.png`
- `evidence/screenshots/rust-log-toolwindow-2026-12-12.png`
