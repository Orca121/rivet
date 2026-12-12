# Log filters, details tree and keyboard, 2026-12-12

The reference is OpenIDEA's `src/features/vcs/log`:
`FilterBar.tsx`, `CommitList.tsx`, `CommitDetails.tsx`, `ColumnHeaders.tsx`
and `useColumnResize.ts`, plus `GitLog.module.css`.

## Filters

`rebased_core::LogQuery` holds the filters. `RepositorySession::log_query`
and `log_query_count` pass them to `git log` and `git rev-list --count`:

| Filter | Git argument |
|---|---|
| text | `--grep`, `--fixed-strings` unless regex, `-i` unless case |
| branch | the log start revision |
| author | `--author` |
| date | `--since=<n> days ago` |
| paths | `-- <paths>` |

The Log toolbar opens one popup per chip. The popup has an All item and the
choices. Selecting an item reloads the count, the first page, the graph and
the first detail. Filter state survives paging because `load_log_page` uses the
same query. `.*` toggles regex; `Cc` toggles case. `/` opens the text filter.

## Commit details

The flat changed-path list became a tree:

- directories group nested paths and sort before files;
- a directory row has a disclosure marker and expands or collapses;
- a file row selects and asks Git for that one path's diff;
- the patch preview below the tree shows the selected file.

`build_detail_tree` is unit tested with nested paths.

## Keyboard

When the Log has focus:

- any printable key starts speed search over subject, author and short hash;
- Backspace edits the query, Escape clears it;
- Up/Down move one commit, PageUp/PageDown move twenty;
- Home/End go to the first or last commit;
- Left selects the first parent, Right selects the first child in the loaded
  window;
- Enter opens the commit diff;
- Escape also closes an open filter popup.

Speed search selects `0001990` in the fixture, which was checked on screen.

## Verification

```text
cargo fmt --check                            clean
cargo test -p rebased-app                    15 passed, 1 ignored
cargo test -p rebased-core --lib log_query    1 passed
```

Screenshots:

- `evidence/screenshots/rust-log-details-tree-2026-12-12.png`
- `evidence/screenshots/rust-log-filter-popup-2026-12-12.png`

## Remaining gaps

- The popup is placed by filter kind, not measured from the chip.
- The filters are single value. OpenIDEA supports several branches, authors and
  paths, recent values and keyboard navigation inside the popup.
- The path popup lists the selected commit's paths and the status paths, not
  the whole repository tree.
- The details tree is one level of the selected commit. Multi-commit selection,
  file stats and the combined diff are not implemented.
- `Right` searches only the loaded page, not the full history.
