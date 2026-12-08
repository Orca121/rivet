# M4 Rust performance notes, 2026-12-09

This report records Rust-side startup and memory numbers on Windows. It does
not pass P4 or P0. The original comparison stays blocked in
`BASELINE_DEBT.md`.

## Host and build

| Item | Value |
|---|---|
| OS | Windows x64 |
| Build | `cargo build -p rebased-app`, debug profile |
| Git | 2.56.1.windows.1 |
| Fixture | `D:/m0-baseline/fixtures/p4-repo`, 2,000 commits |
| Cache | warm file cache; a new process is not a cold cache |

## Method

The probe starts `rebased-app.exe` with the fixture. It polls every 10 ms for
the first visible window wider than 400 pixels. It reads working set and
private bytes with `GetProcessMemoryInfo` every 10 ms for 10 seconds. Five
runs, each a new process.

## Results

| Run | First window, ms | Peak working set, bytes | Peak private, bytes |
|---|---:|---:|---:|
| 1 | 447.2 | 86,179,840 | 153,927,680 |
| 2 | 433.8 | 86,396,928 | 154,025,984 |
| 3 | 450.1 | 86,290,432 | 154,681,344 |
| 4 | 428.9 | 98,365,440 | 153,595,904 |
| 5 | 437.1 | 93,556,736 | 154,058,752 |
| Median | 437.1 | 86,396,928 | 154,025,984 |

The private peak is 154 MB. The guide target is 192 MB steady state and
240 MB process-tree peak. This is a debug build. A release build should be
lower, but no release build exists on this host.

## Not measured

- Frame time. PresentMon needs an elevated trace session, and this session is
  not elevated.
- The original product on the same machine. See `BASELINE_DEBT.md`.
- A cold file cache. The host cannot clear the system cache safely.

These numbers explain the current state only. Do not use them as a P4 or P0
gate record.
