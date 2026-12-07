# P0 frame-time report

Status: NOT MEASURED on this machine.

Guide 8 asks for a continuous scroll of the million-line virtual Log with an
open change tree and a visible diff. Frame time p95 must be at or below
16.7 ms and p99 at or below 33.4 ms.

The release app build was not completed and this machine has a virtual
display. No frame stream was captured. No frame time is invented here.

## What exists

- `probe-cadence-report.txt` proves the p95 and p99 analyser works on real
  captured intervals. Those intervals are the sampler cadence, not app
  frames.
- The analyser uses the nearest-rank method. See `core/src/bin/probe.rs`.
- `core` generates a deterministic one-million-line virtual Log. The app
  renders it with `uniform_list`.

## Reproduce

1. Build the app in release mode.
2. Open the Log in the editor area with 1,000,000 lines.
3. Open the change tree and keep a diff visible.
4. Record every frame delta in milliseconds to a text file, one number per
   line.
5. Run:
   `target/release/probe.exe frames --in <frame-deltas.txt> --out evidence/reports/p0.txt`
6. Check p95 at or below 16.7 and p99 at or below 33.4.
7. Store the raw frame deltas with the hardware and the `Cargo.lock` hash.

## Platforms

Windows: not measured. macOS and Linux: untested.
