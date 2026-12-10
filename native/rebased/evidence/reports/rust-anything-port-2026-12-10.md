# Rust Anything port: markdown code fences

Date: 2026-12-10 (Asia/Shanghai).
Host: Windows 11, x64.

## Tool

`rust-anything` 5.3.0 is installed with `cargo install rust-anything`. The npm
package has no published `rust-anything-win32-x64` binary, so the npm wrapper
cannot start. `rust-anything setup` registered the MCP server and skill for
Claude Code, Codex, Cursor, Gemini CLI, and OpenCode. `rust-anything doctor`
reports the required MCP server and agent entries as ok.

## Target

| Item | Value |
|---|---|
| Original | `python/helpers/docstring_formatter.py`, function `convert_markdown_code_blocks` |
| Unit status | `ready` in `rust-anything analyze python/helpers` |
| Workload | A 6.5 s loop over ten fenced-code samples, 400,000 calls |
| Profile | 85% of the workload in `convert_markdown_code_blocks` |
| Bridge | PyO3 crate `python/helpers/rust/convert-markdown-code-blocks-rs` |

`pycodestyle.py` was profiled first but is `blocked` because it uses dynamic
code. `format_rest` was bridged next, but every generated and captured case
threw without the bundled `docutils` on the path. The fence converter is pure
string logic, so it is a clean target.

## Port

`src/port.rs` implements the line scan:

- A fence line is an optional spaces/tabs indent, a run of at least three
  backticks or tildes, an optional info token, then only spaces/tabs.
- A closing fence is a run of at least the opening length of the same
  character, with only surrounding whitespace.
- A closed block becomes a `.. code-block:: <info>` directive with three
  spaces of content indent and a blank line after it.
- An unterminated fence and an inline fence stay unchanged.
- A non-string input raises `AttributeError`, as the original does.

The bridge crate needs three host changes:

- The generated `mimalloc` allocator dependency does not build with the
  Windows GNU toolchain on this host. The dependency and the
  `global-allocator` default feature are removed.
- `pyconv.rs` gets a module-level allow for a clippy false positive on its
  `thread_local!` initializer.
- The port uses the documented `Kind: message` error prefix so the bridge
  raises the same exception type.

## Gate

```
rust-anything gate python/helpers/rust/convert-markdown-code-blocks-rs
comparison: exact
progress: passing 29, known-failing 0, failing 0 of 29 cases
pass fmt, clippy, cargo test, unsafe, lockfile, advisories, ported, size,
     literals, runtime, spawns, tests, error cases, panics, build, recording,
     coverage, api, behavior, held-out
Gate passed.
```

The recording holds 29 cases; none threw. The held-out check compares nine
fresh inputs, including non-strings, against the original.

## Enable and disable

`rust-anything enable python/helpers/rust/convert-markdown-code-blocks-rs
--only convert_markdown_code_blocks` adds one marked block to
`docstring_formatter.py`. The block imports
`convert_markdown_code_blocks_rs` and rebinds the function.

Verification after the switch:

| Run | Module that runs | Workload checksum |
|---|---|---|
| Default | `convert_markdown_code_blocks_rs._native` | 14,000,000 |
| `RUST_ANYTHING_MODE=old` | `docstring_formatter` (Python) | 14,000,000 |
| `RUST_ANYTHING_MODE=new` | `convert_markdown_code_blocks_rs._native` | 14,000,000 |

The gate still passes 20/20 checks after the switch, and the audit log records
the enable at 2026-12-10T14:46:21Z.

`rust-anything bench` reports 49,066 ns per call with the crossing against
12,728 ns for the original: 3.9x slower. The unit is behaviorally correct but
not a speed win, so it was disabled again:

```
rust-anything disable python/helpers/rust/convert-markdown-code-blocks-rs
```

After the disable, the function resolves to `docstring_formatter`, the workload
checksum stays 14,000,000, and the audit log records the switch-off.

## Limits

- The switch covers one function. The rest of the unit stays in Python.
- Only one function is ported. The unit has 395 lines; the run covers 17% of
  the file.
- The crate is host-specific: the `mimalloc` removal and the clippy allow are
  edits to generated files.
