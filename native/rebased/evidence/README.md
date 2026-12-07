# Evidence for the M0 kill gate

This file records the machine, the build identity, the measurement method and the status of each evidence item. It does not claim a number that was not measured.

## Machine

- OS: Windows 11 Home China, 10.0.26300, build 26300, 64-bit.
- CPU: 13th Gen Intel Core i5-13500H, 12 cores, 16 logical processors.
- RAM: 34071240704 bytes, about 31.7 GiB.
- GPU: Intel Iris Xe Graphics and an OrayIddDriver virtual display.
- Display: 2880 by 1800. This is a remote session with a virtual display. Interactive GPU rendering, fixed-DPI screenshots, IME and accessibility inspection are not possible here.
- Toolchain: rustc 1.100.1, cargo 1.100.1, host x86_64-pc-windows-gnu.
- Git HEAD: `578a2c695f5f8696fbc2da4754474493e6e918eb`.
- Date: 2026-12-07.

## Build identity

- `Cargo.lock` SHA256: `311543F9B3C5BB2A3EC8FA481A8F2A955844A248BE6DD7D76B37EAEA6D91E24D`.
- `gpui`: 0.2.2, checksum `979b45cfa6ec723b6f42330915a1b3769b930d02b2d505f9697f8ca602bee707`.
- Lock packages: 713. The pin is frozen.

The compiler verifies `rebased-app`. The release build stops in the `gpui` build script, because the machine has no Windows SDK and no `fxc.exe`. See `reports/build-status.md`.

## Measurement method, guide 8.1

- The probe in `core/src/bin/probe.rs` is built in release mode.
- `probe sample --interval-ms 10` targets a 10 ms interval. A spin tail keeps the real interval within the target. Every raw sample records its actual interval.
- Each sample reads `K32GetProcessMemoryInfo` and records `WorkingSetSize`, `PeakWorkingSetSize`, `PagefileUsage`, `PeakPagefileUsage` and `PrivateUsage`. The peak fields are the OS high-water marks.
- `--tree` enumerates descendants with `Toolhelp32Snapshot` and sums their OS high-water marks. This is the conservative process tree bound of guide section 8.1. The process list refreshes every 100 ms, so the 10 ms cadence holds.
- GPU allocation is a separate field. The `--gpu` flag enables `IDXGIAdapter3::QueryVideoMemoryInfo`. On this virtual display it fails with `DXGI_ERROR_INVALID_CALL`, HRESULT `0x887a0001`.
- `probe frames` computes p50, p95 and p99 with the nearest-rank method.
- Raw samples are in `samples/`. No report here is derived from invented data.
- Linux uses `VmHWM` and `smaps_rollup` plus DRM fdinfo. macOS uses `phys_footprint` and `vmmap` plus IOAccelerator. Those paths are documented in `system-libraries.md` and are untested here.

## What was measured

| Evidence | Result |
|---|---|
| `samples/windows-probe-selftest.jsonl` | 201 raw samples of the probe process at the 10 ms target. |
| Tree self-test | 299 samples, p95 interval 10.000 ms, three processes in the tree. |
| `reports/git-subprocess-stress.md` | Pack, index pack and merges at 5,000, 10,000 and 20,000 conflicts. |
| `reports/licence-scan.md` and `cargo-deny.txt` | Advisories, bans, licences and sources pass. |

The peak figures are in `git-subprocess-stress.md`.

## What was not measured

- S0 app memory. See `reports/s0-memory.md`.
- P0 frame times. See `reports/p0-frame-time.md`.
- GPU allocation. The DXGI query fails on the virtual display.
- CJK and dead-key IME. See `reports/input-methods.md`.
- Accessibility tree and keyboard navigation. See `reports/accessibility.md`.
- Screenshots of the two Log layouts. See `reports/screenshots.md`.
- macOS and Linux. Both are untested.

## Platform status

| Item | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Pin and lock | done | n/a | n/a |
| Core tests | 25 pass | not run | not run |
| App compile check | pass | untested | untested |
| Release app build | blocked on `fxc.exe` | untested | untested |
| Licence scan | pass | untested | untested |
| Git subprocess stress | done | untested | untested |
| S0 memory | not measured | untested | untested |
| P0 frame time | not measured | untested | untested |
| GPU allocation | fails on the virtual display | untested | untested |
| CJK and dead keys | not measured | untested | untested |
| Accessibility | not measured | untested | untested |
| Screenshots | not captured | untested | untested |

## Limits

- The release build needs `fxc.exe` from the Windows SDK 10.0.26100, or the `GPUI_FXC_PATH` variable set to an existing copy.
- The GPU query needs a real display.
- The IME, accessibility and screenshot checks need an interactive session.
- macOS and Linux are untested.

Do not treat this slice as a passed kill gate.


## Linux session, 2026-12-07 Asia/Shanghai

- Host: Linux VM, `DISPLAY=:6`, no `/dev/dri`. Release `rebased-app` runs only
  with Mesa lavapipe (`VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`).
- Screenshots of Log (two layouts), 10 MB editor, Diff and Merge:
  `screenshots/` and `reports/screenshots.md`.
- Linux probe self-tests: `samples/linux-probe-selftest.jsonl` and
  `samples/linux-probe-tree-selftest.jsonl`. GPU DRM fdinfo has no client here.
- `cargo deny check` now passes advisories, bans, licenses and sources
  after a targeted `cargo update -p serde_json` (1.0.154 → 1.0.157).
  The `gpui = "=0.2.2"` pin is unchanged.
- Oracle commit for measurements: `578a2c695f5f8696fbc2da4754474493e6e918eb`.
- Windows IME / UIA and real-GPU S0/P0 remain open. Do not treat this session
  as a passed M0 kill gate.

