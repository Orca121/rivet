# Windows core test status, 2026-12-09

The `rebased-core` test suite did not compile on Windows before this change.
It now compiles and passes.

## Before

`cargo test -p rebased-core --lib` failed on Windows with two errors:

- `std::os::unix::fs::PermissionsExt` was not behind `cfg(unix)`.
- `Permissions::set_mode` does not exist on Windows.

The first run also skipped the test result. No Windows number existed.

## Changes

| Area | Change |
|---|---|
| Unix-only tests | Gate the permission-bit test with `#[cfg(unix)]`; return before the symlink fixture on Windows |
| GC-040 fixture | Add `CON`, `aux.txt` and `trailing.` to the index with `-c core.protectNTFS=false`; do not write them to the work tree |
| GC-038 fixture | Add the case-colliding names to the index; a case-insensitive file system cannot hold both |
| Line endings | Pin `core.autocrlf=false` and `core.eol=lf` in the affected fixtures |
| Long paths | Set `core.longpaths=true` on Windows and compare a `/` path |
| Work trees | Compare with `git rev-parse --show-toplevel`, not `canonicalize()` |
| `ls_files` | Run `git -c core.quotepath=false ls-files -z`; a non-ASCII path stays literal |

`ls_files` is a product fix. With the default `core.quotepath`, Git returned
`"\344\275\240\345\245\275.txt"` instead of `你好.txt`.

## Result

```
cargo test -p rebased-core --lib
test result: ok. 143 passed; 0 failed; 0 ignored
```

Two tests are `cfg(unix)` only, so Windows runs 143 of the 145 library tests.

## GC-040 evidence

On Windows, `git checkout-index -a` fails for `CON`, `aux.txt` and
`trailing.` with `Invalid argument`. The GC-040 test asserts this failure on
Windows and asserts the index classification on every host.
