# M1 S1 commit log residency

Date: 2026-12-07 (Asia/Shanghai).

Host: Linux engineering box. Git `2.47.3`. Software Vulkan (Mesa lavapipe).
No GPU hardware and no original IDE runtime. This report records Rust-only
memory and interaction numbers. It does not compare with an invented original
baseline.

## Change

`GitPanel::refresh` requested `session.log(0, 100)`. It now reads the commit
count with `RepositorySession::commit_count` and requests up to
`COMMIT_LOG_LIMIT` rows. `COMMIT_LOG_LIMIT` is 10,000.

The S1 fixture has 1000 commits, so the Commit log surface now holds all 1000
`CommitSummary` rows. For a larger repository the surface keeps the newest
10,000 rows and the header shows `N of TOTAL commits kept`. The keyboard model
can visit every kept row: Up/Down, Home/End, PageUp/PageDown, and Enter to open
the selected commit. This is a residency policy, not a claim of unbounded
history.

The fixture repository is `/tmp/rivet-m1-s1`. It has 1000 commits and 10002
tracked files.

## Memory on lavapipe

Binary: `native/rebased/target/release/rebased-app`, SHA-256
`0a2d7b6fc516841fb68b2fcec24f744ed5c0b5522847b64adf64b6d0b9dec908`.

```
REBASED_REPO=/tmp/rivet-m1-s1 DISPLAY=:6 \
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
./target/release/rebased-app &
./target/release/probe sample --pid <pid> --interval-ms 10 \
  --duration-ms 6000 --tree \
  --out evidence/samples/m1s4-s1-app-log1000.jsonl
```

The app showed the Commit log surface with 1000 rows during the sample. The
process tree held one process.

| Field | Bytes |
|---|---:|
| Working set, maximum | 168,079,360 |
| Working set, median | 168,079,360 |
| Peak working set (`VmHWM`) | 168,079,360 |
| Process tree working set, maximum | 168,079,360 |
| Process tree peak, maximum | 168,079,360 |
| Process tree count, maximum | 1 |

168,079,360 bytes is 160.3 MiB or 168.1 MB. The S1 limits are 192 MB steady
and 240 MB peak. The app is below both limits with the full 1000-row log.

The earlier 100-row run measured 153,497,600 bytes (146.4 MiB). The 1000-row
retention adds about 14.6 MB to the process tree. The app also visited the
root-commit diff during this session, so the peak includes that surface.

## Residency of the core session

The existing core runner already kept 1000 rows in about 3 MB. See
[m1-s1-p4-p6.md](./m1-s1-p4-p6.md). That number excludes GPUI and the GPU
driver.

## Verdict

**Improved, still partial.**

- The Commit log surface holds 1000 of 1000 S1 commits. The earlier 100-row
  limit is gone.
- Every kept row is addressable without a mouse.
- Steady and peak process-tree memory are 168.1 MB. Both are below the S1
  limits.
- Limit: the numbers use lavapipe. They are functional memory evidence, not
  GPU hardware numbers.
- Limit: a repository above 10,000 commits shows only the newest 10,000 rows.
  Older rows are not paged in. The header states the total.
- Limit: P4 and P6 remain `blocked_original_baseline` because the original JVM
  IDE does not run on this host.
- Limit: the app start time is still not instrumented. Do not treat this
  report as a first-frame time.

Do not claim a full S1 close from this report.
