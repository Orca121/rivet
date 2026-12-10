# M5 persistent text index

Date: 2026-12-10 (Asia/Shanghai).
Host: Windows 11, x64. Git from the Windows installation.

## Scope

The Search surface has two modes:

| Mode | Source |
|---|---|
| Default | `git grep` for text and `git ls-files` for names |
| Index | One persistent file per repository, built by key `i` |

The index is not the IntelliJ index format. The QueryIndex module still
serves the commit log; this file serves the work tree.

## Format

| Item | Value |
|---|---|
| Header | `# rebased-text-index 1` |
| Record | `F<TAB><escaped path><TAB><escaped text>` |
| Path | The settings file parent, then `text-index/<path hash>.txt` |
| Escaping | Backslash, tab, newline and CR, shared with local history |
| Build | `git ls-files -z`, streamed |
| Write | A temporary file, then a rename |
| Cancel | A cancel token removes the temporary file |

The build skips a file that contains a NUL byte in the first 8,192 bytes, and
a file over 1,048,576 bytes. A skipped file stays in `git grep` mode.

## Search

A query is a case-insensitive substring. It is split on whitespace, and every
term must appear in the path or in the same text line. A path match and a text
line match are separate lists. A line hit holds the path, the one-based line
number and the line text. The UI limits each list to 200 hits.

Memory stays bounded: the build reads one path and one file at a time, and a
search keeps the hits, not the index.

## UI

| Key | Action |
|---|---|
| `g` | Open the Search surface and the query field |
| Enter | Run the query |
| Esc | Leave the query field |
| `i` | Build or rebuild the index, then run the current query |
| Up/Down | Select a hit |

The header shows `index: on` or `index: off`. The note line shows the build
result. A failed build keeps the old index.

## Evidence

```
cargo test -p rebased-core --lib
test result: ok. 185 passed; 0 failed

cargo test -p rebased-app
test result: ok. 4 passed; 0 failed

cargo fmt --check
clean
```

New tests:

- `special_characters_round_trip`
- `build_indexes_text_and_skips_binary`
- `search_returns_file_name_and_text_hits`
- `search_is_case_insensitive_and_limited`
- `multi_term_search_requires_every_term`
- `cancelled_build_keeps_the_old_index`
- `old_index_without_symbols_still_searches`
- `malformed_records_are_ignored`

| Screenshot | Action |
|---|---|
| `evidence/screenshots/m5-search-git-grep.png` | Query `needle` with no index; two `git grep` hits |
| `evidence/screenshots/m5-search-index.png` | Press `Esc`, then `i`; the index reports 3 files and the same two hits |

Both screenshots come from the same binary and a scratch repository with
`a.txt`, `notes.txt` and `src/main.rs`.

## Limits

- P12 is not measured. No baseline exists for the original index.
- No incremental update. A build reads the full tracked file set.
- No regular expression, ranking, or symbol search. The complete Search
  Everywhere behavior is still open.
- The index does not follow a file rename. A rebuild is required.
- The 1 MiB cap and the binary skip leave some files to `git grep`.
- Symbols and case matching are in [m5-search-everywhere-2026-12-10.md](./m5-search-everywhere-2026-12-10.md).
