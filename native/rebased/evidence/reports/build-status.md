# Build and tool status

Status: PARTIAL on the Windows machine. The crates fetch and the app compile check pass. Its release build stops in the `gpui` build script because `fxc.exe` is missing. The Linux release build passes; see the Linux section.

## Linux

Date: 2026-12-07 (Asia/Shanghai). Oracle commit: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

Command: `cargo build --release -p rebased-app`
Result: pass in 53.29 s. Produced `target/release/rebased-app`, 25,151,616 bytes, SHA-256 `1b7a6134ba0fe87242407e618919526203c5b2b3c331d703525c87b151ed36e2`.

Command: `cargo tree -i xattr`
Result: `xattr v0.2.3 (/home/box/repos/rivet/native/rebased/vendor/xattr-0.2.3)`, reached via `zed-async-tar v0.5.0-zed` -> `gpui_http_client v0.2.2` -> `gpui v0.2.2` -> `rebased-app`.

### xattr patch

`xattr 0.2.3` defines `ENOATTR` as `::libc::ENOATTR` on every platform. On Linux and Android, `libc 0.2.191` no longer exports `ENOATTR`; the equivalent errno is `ENODATA`, so the release build failed while compiling that crate.

Fix: the crates.io source is vendored at `vendor/xattr-0.2.3`, and `src/sys/mod.rs` maps `ENOATTR` to `::libc::ENODATA` on Linux/Android while macOS and the BSDs keep `::libc::ENOATTR`. The workspace `Cargo.toml` adds:

    [patch.crates-io]
    xattr = { path = "vendor/xattr-0.2.3" }

No `cargo update` was run. The `gpui = "=0.2.2"` pin is unchanged. `Cargo.lock` changed only for the patched package: its `source` and `checksum` lines are gone, and its version stays `0.2.3`. No further system packages or compile fixes were needed.

### Linux measurement probe

Date: 2026-12-07 (Asia/Shanghai). Oracle commit: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

The Linux sampler in `core/src/bin/probe.rs` reads `VmHWM`, `VmRSS`, `VmData` and `VmSwap` from `/proc/<pid>/status` and prefers `/proc/<pid>/smaps_rollup` (`Rss`, `Private_Clean`, `Private_Dirty`, `Swap`). `--tree` walks `/proc/*/status` `PPid` links with a 100 ms process-list cache. `--gpu` reads DRM fdinfo counters and returns a clear error when no DRM client is present. The field mapping is documented at the top of the Linux module.

Command: `cargo test -p rebased-core`
Result: pass, 20 core tests and 9 probe tests.

Command: `cargo build --release -p rebased-core --bin probe`
Result: pass.

Command: `target/release/probe sample --pid 0 --interval-ms 10 --duration-ms 2000 --out evidence/samples/linux-probe-selftest.jsonl`
Result: pass, 201 raw samples, p95 actual interval 10.000 ms. `working_set_bytes`, `peak_working_set_bytes` and `private_bytes` are non-null.

Command: `target/release/probe sample --pid 0 --interval-ms 10 --duration-ms 2000 --out evidence/samples/linux-probe-tree-selftest.jsonl --tree`
Result: pass, 201 raw samples, p95 actual interval 10.000 ms, one process in the tree (the probe has no descendants).

Command: `target/release/probe sample --pid 0 --interval-ms 10 --duration-ms 100 --out /tmp/gpu-probe.jsonl --gpu`
Result: no DRM client on this VM. Every sample records `gpu_error: "no DRM client in /proc/<pid>/fdinfo; no drm-driver or drm-engine lines"`. No GPU number is reported.

## Windows

### App compile check

Command: `cargo check -p rebased-app`
Result: pass in 1.72 s, after three explicit type annotations in the `cx.processor` closures (`app/src/main.rs`).
Date: 2026-12-07. Oracle commit: `578a2c695f5f`.

### Release build

Command: `cargo build --release -p rebased-app`
Result: fail in the `gpui v0.2.2` build script.

    thread 'main' panicked at ...gpui-0.2.2\build.rs:356:9:
    Failed to find fxc.exe

Cause: this machine has no Windows SDK. `C:\Program Files (x86)\Windows Kits` holds only `8.1` and `NETFXSDK`. Visual Studio 2022 Community with MSVC 14.39 is at `D:\software\Microsoft Visual Studio\2022\Community`. `where.exe fxc.exe` finds nothing.

Fix: install the Windows SDK, or set `GPUI_FXC_PATH` to an existing `fxc.exe`.

    winget install --id Microsoft.WindowsSDK.10.0.26100 --accept-package-agreements --accept-source-agreements

The build script default path is `C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\fxc.exe`.

### Measurement probe

Command: `probe.exe sample --pid 0 --interval-ms 10 --duration-ms 2000 --out FILE --gpu`
Result: 201 raw samples. Working set, peak working set, pagefile and private bytes are read at 10 ms.
GPU: `QueryVideoMemoryInfo failed, HRESULT 0x887a0001` (DXGI_ERROR_INVALID_CALL). This machine has a virtual display. S0 cannot report a GPU allocation figure here.
Date: 2026-12-07.

### Dependency tree

`cargo tree --offline -e features` failed on the same missing crate. See
`dependency-tree.txt`. The full crate list is in `dependency-list.txt`.

### Duplicate versions

`duplicate-versions.txt` records 71 crate names that appear with more than one
version in `Cargo.lock`. `gpui` appears once, at 0.2.2. The `deny.toml` bans
section sets `multiple-versions = "warn"`, so a connected `cargo deny check`
will list them too. None is left unrecorded.

### Audit tools

cargo-deny and cargo-about were not installed. The install commands timed out
against the stalled CDN. Their configs (`deny.toml`, `about.toml` and
`about.hbs`) are in the tree. Placeholder outputs are in `cargo-deny.txt` and
`cargo-about.html`.

### Verified offline

- `cargo generate-lockfile`: done, 713 packages.
- `cargo fmt --check`: clean.
- `cargo test -p rebased-core`: 23 tests pass.
- `cargo build --release -p rebased-core --bin probe`: succeeds.
- `probe sample` and `probe frames`: run and produce real raw samples.


## Linux run

Date: 2026-12-07 (Asia/Shanghai). Oracle commit: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

Command without Vulkan ICD: `./target/release/rebased-app`
Result: panic `Failed to initialize X11 client` / `Unable to init GPU context` / `NoSupportedDeviceFound`. Cause: no `/dev/dri` on this VM.

Command with lavapipe: `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json ./target/release/rebased-app`
Result: window opens. Screenshots of Log (two layouts), 10 MB editor, Diff and Merge are in `evidence/screenshots/`. See `screenshots.md`.

This is a software-Vulkan path. It does not close Windows IME, UIA, or real-GPU S0/P0 gates.

### serde_json advisory update

Date: 2026-12-07 (Asia/Shanghai). Parent commit: `e48559c379631a1cac5d8f43e6351b35ec4a1fc2`.

Patrick authorized a targeted `cargo update -p serde_json` to clear `RUSTSEC-2026-0650`. Command: `cargo update -p serde_json`. Result: `serde_json` 1.0.154 → 1.0.157. Only that package version and checksum changed in `Cargo.lock`. Package count stays 713. The `gpui = "=0.2.2"` pin and checksum `979b45cfa6ec723b6f42330915a1b3769b930d02b2d505f9697f8ca602bee707` are unchanged.

Command: `cargo deny check`
Result: pass — advisories ok, bans ok, licenses ok, sources ok. Duplicate-version and unused `Unicode-DFS-2016` allowance warnings remain.

Command: `cargo test -p rebased-core`
Result: pass, 20 core tests and 9 probe tests.

Command: `cargo fmt --check`
Result: clean.

Command: `cargo build --release -p rebased-app`
Result: pass in 44.57 s. Produced `target/release/rebased-app`, 25,152,960 bytes, SHA-256 `7fef2334eecf01d61a5430f985b5e5060e9874b5fc107dc3dbd7fafda73b7f04`.
