# M4 acceptance, 2026-12-09

Status: S1, S2 and S4 pass their memory targets. S3 passes memory with a
partial function set. S5 and S7 are blocked. P0 p95 misses its target in the
debug build.

## Host and build

| Item | Value |
|---|---|
| OS | Windows x64 |
| Build | `cargo build -p rebased-app`, debug profile |
| Rust | 1.100.1 |
| Git | 2.56.1.windows.1 |
| Window | 1280 by 800 |
| Cache | warm file cache; each run is a new process |

The debug build does not need `fxc.exe`. The release build still does.

## Scenario results

| Scenario | Result | Evidence |
|---|---|---|
| S1 small repository | Pass, memory | 1,000 commits, 10,000 files; peak private 153.5 MB; steady 153.5 MB |
| S2 large history | Pass, memory | 1,000,000 commits, 100,000 files, 5,000 refs; first window 550.7 ms; peak private 157.7 MB; steady 154.4 MB; `/` filter returns in 106.1 ms |
| S3 large change set | Memory pass, function partial | 50,000 changes; peak 167.7 MB, steady 166.0 MB; multi-select and multi-parent merge absent |
| S4 long run | Pass, memory | 20 opens: peak private 150.9 MB, last 150.6 MB. 30 minutes: peak 154.0 MB, steady 153.7 MB |
| S5 release matrix | Blocked | Only Windows x64 debug exists; no macOS, Linux or ARM build |
| S7 multiple repositories | Not implemented | The app opens one repository at a time |

S1 and S3 use the 192 MB steady target and the 240 MB peak target from the
guide. They pass both.

## Performance results

| Scenario | Rust result | Gate |
|---|---|---|
| P0 UI frame time | median 16.703 ms, p95 18.997 ms, p99 20.010 ms | p99 passes; p95 misses 16.7 ms by 2.3 ms |
| P4 cold start and first screen | median 437.1 ms to the first window; peak private 154.0 MB | No original number |
| P6 plain diff | 1.5 ms for 100 changed lines, core timing | No original number |
| P1 and P2 history reads | 2000-commit page 87.6 ms; subject filter over 1M commits 106.1 ms | No original number |
| P7 write operations | commit 487.8 ms, branch 197.3 ms, merge 339.5 ms | No original number |
| P8 local remote | push 462.3 ms, fetch 493.2 ms, pull 648.7 ms | No original number |
| P10 settings | three settings persist across restarts | Import from IntelliJ is absent |

P1 to P3, P5 and P9 to P12 are not measured. The original comparison stays
blocked in `BASELINE_DEBT.md`.

## Gaps

- S3 lacks multi-select commit and a multi-parent merge exercise.
- S5 needs six release targets and signing.
- S7 needs a combined log over three repositories.
- P0 p95 misses the target in the debug build.
- Settings import from an IntelliJ `.idea` directory is absent.

Do not mark M4 complete while S5 and S7 are blocked.
