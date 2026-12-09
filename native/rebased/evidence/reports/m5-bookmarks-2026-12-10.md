# M5 bookmarks

Date: 2026-12-10 (Asia/Shanghai).
Host: Windows 11, x64.

## Scope

Bookmarks are per repository. The list holds work tree paths. It does not hold
a line, a column, or a symbol. The list is not the IntelliJ bookmark store.

## Store

| Item | Value |
|---|---|
| File | The settings parent, then `bookmarks/<path hash>.txt` |
| Format | One path per line; a `#` line and an empty line are ignored |
| Write | A temporary file, then a rename |
| Deduplicate | A path enters the list once |

## UI

| Key | Action |
|---|---|
| `q` | Open the Marks surface |
| `a` | Bookmark the selected Status path |
| `d` | Remove the selected bookmark |
| Up/Down | Select a bookmark |
| Enter | Show the file preview, up to 200 lines and 16 KiB |
| Esc | Return to Status |

The toolbar has a `Marks` button on the second row.

## Evidence

```
cargo test -p rebased-core --lib
test result: ok. 173 passed; 0 failed

cargo test -p rebased-app
test result: ok. 4 passed; 0 failed

cargo fmt --check
clean
```

New tests:

- `add_deduplicates_and_persists`
- `remove_at_rewrites_the_file`
- `comments_and_blank_lines_are_skipped`

The UI check used a scratch repository with three status entries:

| Screenshot | Action |
|---|---|
| `evidence/screenshots/m5-bookmarks.png` | Add `a.txt`, restart the app, open Marks: the path and its preview are still there |
| `evidence/screenshots/m5-bookmarks-empty.png` | Remove the bookmark, restart, open Marks: the list is empty |

## Limits

- A path only. No line, column, symbol, or label.
- No rename tracking. A moved file keeps a stale bookmark.
- No editor jump. Enter shows a read-only preview.
- The store is per repository path, so a clone gets a separate list.
