# Build and tool status

Status: PARTIAL on this machine. The crates fetch and the app compile check pass. The release build stops in the `gpui` build script because `fxc.exe` is missing.

## App compile check

Command: `cargo check -p rebased-app`
Result: pass in 1.72 s, after three explicit type annotations in the `cx.processor` closures (`app/src/main.rs`).
Date: 2026-12-07. Oracle commit: `578a2c695f5f`.

## Release build

Command: `cargo build --release -p rebased-app`
Result: fail in the `gpui v0.2.2` build script.

    thread 'main' panicked at ...gpui-0.2.2\build.rs:356:9:
    Failed to find fxc.exe

Cause: this machine has no Windows SDK. `C:\Program Files (x86)\Windows Kits` holds only `8.1` and `NETFXSDK`. Visual Studio 2022 Community with MSVC 14.39 is at `D:\software\Microsoft Visual Studio\2022\Community`. `where.exe fxc.exe` finds nothing.

Fix: install the Windows SDK, or set `GPUI_FXC_PATH` to an existing `fxc.exe`.

    winget install --id Microsoft.WindowsSDK.10.0.26100 --accept-package-agreements --accept-source-agreements

The build script default path is `C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\fxc.exe`.

## Measurement probe

Command: `probe.exe sample --pid 0 --interval-ms 10 --duration-ms 2000 --out FILE --gpu`
Result: 201 raw samples. Working set, peak working set, pagefile and private bytes are read at 10 ms.
GPU: `QueryVideoMemoryInfo failed, HRESULT 0x887a0001` (DXGI_ERROR_INVALID_CALL). This machine has a virtual display. S0 cannot report a GPU allocation figure here.
Date: 2026-12-07.

## Dependency tree

`cargo tree --offline -e features` failed on the same missing crate. See
`dependency-tree.txt`. The full crate list is in `dependency-list.txt`.

## Duplicate versions

`duplicate-versions.txt` records 71 crate names that appear with more than one
version in `Cargo.lock`. `gpui` appears once, at 0.2.2. The `deny.toml` bans
section sets `multiple-versions = "warn"`, so a connected `cargo deny check`
will list them too. None is left unrecorded.

## Audit tools

cargo-deny and cargo-about were not installed. The install commands timed out
against the stalled CDN. Their configs (`deny.toml`, `about.toml` and
`about.hbs`) are in the tree. Placeholder outputs are in `cargo-deny.txt` and
`cargo-about.html`.

## Verified offline

- `cargo generate-lockfile`: done, 713 packages.
- `cargo fmt --check`: clean.
- `cargo test -p rebased-core`: 23 tests pass.
- `cargo build --release -p rebased-core --bin probe`: succeeds.
- `probe sample` and `probe frames`: run and produce real raw samples.
