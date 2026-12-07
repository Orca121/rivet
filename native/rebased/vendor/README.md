# Vendored crates

## xattr 0.2.3

Source copied from crates.io (`xattr-0.2.3`) and patched in place.

Why: `zed-async-tar` -> `gpui_http_client` -> `gpui` depends on `xattr 0.2.3`.
That release defines `ENOATTR` as `::libc::ENOATTR` on every platform. On Linux
and Android, `libc 0.2.191` no longer exports `ENOATTR`; the equivalent errno
there is `ENODATA`. The result was a release build failure in `xattr`.

Fix: in `src/sys/mod.rs`, Linux and Android now map `ENOATTR` to
`::libc::ENODATA`. macOS and the BSDs keep `::libc::ENOATTR`.

The `gpui = "=0.2.2"` pin is locked and this workspace must not run
`cargo update`, so the crate is redirected with a workspace-level
`[patch.crates-io]` entry in `native/rebased/Cargo.toml` instead of upgrading
the dependency.
