# S0 memory report

Status: NOT MEASURED on this machine.

Guide 8 asks for three cases. Each must stay at or below 90 MB and include a
GPU allocation:

- 1920x1080 at 100%.
- 2560x1440 at 150%.
- 1920x1080 at 200%.

This machine has a virtual display and the release app build was not
completed. The app could not be run at these scales. No memory number is
invented here.

## What exists

- `../samples/windows-probe-selftest.jsonl`: real raw OS high-water samples
  from the probe harness. It proves that the probe reads
  `PeakWorkingSetSize` and `PeakPagefileUsage` at an interval of 10 ms.
- `probe-cadence-report.txt`: the real sampling intervals.
- `../README.md`: the method, the hardware and the build hash.

## Reproduce

1. Build the app in release mode.
2. Start it at 1920x1080 with 100% scaling.
3. Find the app PID.
4. Run:
   `target/release/probe.exe sample --pid <PID> --interval-ms 10 --duration-ms 60000 --out evidence/samples/s0-100.jsonl --gpu`
5. Record the hardware, the `Cargo.lock` hash and the raw samples.
6. Repeat for 2560x1440 at 150% and 1920x1080 at 200%.
7. Report the peak working set, the peak pagefile and the GPU local current
   usage separately. The 90 MB limit applies to the app process.

## Platforms

Windows: harness ready, app measurement pending. macOS and Linux: untested.
Do not add macOS or Linux numbers.
