# M5 Search Everywhere

Date: 2026-12-10 (Asia/Shanghai).
Host: Windows 11, x64.

## Scope

The Search surface shows four sections from the persistent index:

| Section | Source |
|---|---|
| Files | Tracked paths, matched against the file name and then the path |
| Symbols | Rust declarations extracted during the index build |
| Text | Text lines from the indexed files |
| Actions | The application surfaces, matched by name |

A query is split on whitespace. Every term must match. `c` toggles a case
match. The list is ordered by a score: exact match, prefix, word boundary,
then substring.

A selected row shows a preview: 200 lines for a file, or five lines before
and after a symbol or text hit. Enter on an action switches to that surface.

## Index change

The build writes one `S` record per Rust declaration:

| Record | Fields |
|---|---|
| `S` | kind, name, path, one-based line |

The scan recognizes `fn`, `struct`, `enum`, `trait`, `type`, `mod`, `const`,
`static`, `union`, `impl`, and `macro_rules!`. It skips comment lines. It is a
text scan, not a parser: a declaration inside a string can be reported, and a
declaration split across lines is missed.

The text index format keeps header version 1. An older reader ignores `S`
records, and an older index has no symbols.

## Evidence

```
cargo test -p rebased-core --lib
test result: ok. 185 passed; 0 failed

cargo test -p rebased-app
test result: ok. 4 passed; 0 failed
```

New tests:

- `build_reports_symbols_and_searches_them`
- `case_sensitive_search_requires_the_same_case`
- `symbols_skip_comments_and_handle_generics`

| Screenshot | Action |
|---|---|
| `evidence/screenshots/m5-search-everywhere.png` | Query `main`: one file, one symbol, one text hit; file preview |
| `evidence/screenshots/m5-search-symbol.png` | Down: the text hit is selected and its context is shown |
| `evidence/screenshots/m5-search-case.png` | `c`: the header shows `case: match` |
| `evidence/screenshots/m5-search-actions.png` | Query `settings`: one action |
| `evidence/screenshots/m5-search-action-opened.png` | Enter on the action opens Settings |

## Why this is not "complete" parity

The original Search Everywhere uses the IntelliJ index: class, file, symbol,
and action indexes with the platform ranking, plus regex and reference-aware
symbol search. That index format is not implemented, and P12 has no original
baseline on this host.

This implementation covers the four result classes and ranking within the
persistent text index. It does not use the IntelliJ index, does not match
IntelliJ ranking, and does not search references or implementations.

## Limits

- No regular expression and no fuzzy typo match.
- Symbols come from a line scan of Rust files.
- The index reads at most 1 MiB per file and skips binary files.
- A file rename requires a rebuild.
- P12 and the memory scenario are not measured.
