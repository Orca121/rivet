# M1 S1 commit log pagination beyond the residency window

Date: 2026-12-08 (Asia/Shanghai).

Host: Linux engineering box. Git `2.47.3`. Software Vulkan (Mesa lavapipe).
No GPU hardware and no original IDE runtime. This report has Rust-only
numbers. It does not compare with an invented original baseline.

## Change

`GitPanel` kept up to 10,000 `CommitSummary` rows and dropped older history.
It now keeps one page and reads a page on demand.

- `COMMIT_LOG_PAGE` is 2,000 rows.
- `GitPanel::load_log_page(start)` calls `RepositorySession::log(start, limit)`.
- `GitPanel::ensure_loaded(index)` reads the page that holds `index` when the
  row is absent. Up, Down, `j`, `k`, PageUp, PageDown, Home, and End all call
  it through `select_commit`.
- The header shows the loaded range and the history total:
  `Commit log (git) — showing 2001–4000 of 12000 commits (window 2000, paged)`.
- The diff detail of the selected commit reads from the same page, so a move
  across a page boundary also refreshes the detail.

The surface no longer holds the whole history of a large repository. A page
costs one `git log` call. The cost of a direct jump is a `--skip` walk in Git;
the section "Page cost" measures it.

## Fixture

Command:

```
target/release/m1_evidence generate --dir /tmp/rivet-m1-pagination \
  --commits 12000 --files-per-commit 1
```

| Field | Value |
|---|---:|
| Commits | 12,000 |
| Tracked files | 12,002 |
| `.git` bytes on disk | 204 MiB |
| Pack file bytes | 209,226,688 |
| HEAD | `9701cff95297fcc60f5845e885db7cc04229e604` |
| `commit-graph` | `.git/objects/info/commit-graph`, 721,112 bytes |

The fixture has a commit graph in the main run because `git commit-graph
write --reachable` was run on it. Git uses the graph automatically when the
file is present. The section "Page cost" also measures the same pages with the
graph moved aside.

## Page cost, core session

Command:

```
target/release/m1_evidence pages --repo /tmp/rivet-m1-pagination --page 2000 \
  --out evidence/samples/m1-pagination-pages-with-graph.jsonl
```

The runner asks `RepositorySession::log(start, 2000)` for each page start and
writes one JSON line per page. The two samples are
[m1-pagination-pages-with-graph.jsonl](../samples/m1-pagination-pages-with-graph.jsonl)
and
[m1-pagination-pages-no-graph.jsonl](../samples/m1-pagination-pages-no-graph.jsonl).
Both runs returned the same OIDs on every page, so the page boundary is stable.

| Page start | Rows | With commit graph (ms) | Without commit graph (ms) |
|---:|---:|---:|---:|
| 0 | 2000 | 21.8 | 20.4 |
| 2000 | 2000 | 21.7 | 27.9 |
| 4000 | 2000 | 23.9 | 45.8 |
| 6000 | 2000 | 31.2 | 55.9 |
| 8000 | 2000 | 20.5 | 51.6 |
| 10000 | 2000 | 21.2 | 59.6 |
| Total count | — | 6.6 | 59.0 |

These are Rust-side read times. They exclude GPUI and the GPU driver.

## Git child memory

`RepositorySession::log` runs one `git log` child. A child that walks 12,000
commits holds mapped pack pages. Measurement method: `fork` plus `execvp`,
then `wait4` for the child `ru_maxrss`.

| Command | With graph (KiB) | Without graph (KiB) |
|---|---:|---:|
| `git rev-list --count HEAD` | 7,316 | 198,572 |
| `git rev-list --skip=10000 --max-count=1 HEAD` | 7,328 | 192,740 |
| `git log --skip=0 --max-count=2000 HEAD` | 63,512 | 62,392 |
| `git log --skip=10000 --max-count=2000 HEAD` | 15,200 | 199,060 |

The graph keeps the skip walk small. Without the graph, a direct jump to the
oldest page makes Git read the pack for every skipped commit, and the mapped
pack pages become resident.

## Memory of the application on lavapipe

Binary: `native/rebased/target/release/rebased-app`, SHA-256
`03faff0aecf537b10a22cac4a11d7451c811f059f3af5e0e0aaa951cc3e53dd1`.
Windows: 1920 by 1080 on `DISPLAY=:6` (Xvfb).

```
REBASED_REPO=/tmp/rivet-m1-pagination DISPLAY=:6 \
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
./target/release/rebased-app &
./target/release/probe sample --pid <pid> --interval-ms 10 \
  --duration-ms 42000 --tree \
  --out evidence/samples/m1s1-pagination-12000-tree.jsonl
```

`xdotool` drove the session while the probe sampled. The sequence was key `2`,
End, Home, PageDown 101 times, PageDown 101 times, Enter, Escape.

With the commit graph:

| Field | Bytes |
|---|---:|
| Samples | 4,201 |
| Working set, maximum | 166,477,824 |
| Working set, median | 165,015,552 |
| Peak working set (`VmHWM`) | 166,477,824 |
| Process tree working set, p95 | 165,339,136 |
| Process tree peak, maximum | 214,679,552 |
| Process tree count, maximum | 2 |

Without the commit graph, same fixture and same key sequence:

| Field | Bytes |
|---|---:|
| Samples | 3,994 |
| Working set, maximum | 166,498,304 |
| Peak working set (`VmHWM`) | 166,498,304 |
| Process tree peak, maximum | 368,140,288 |
| Process tree count, maximum | 2 |

Sample files:
[m1s1-pagination-12000-tree.jsonl](../samples/m1s1-pagination-12000-tree.jsonl)
and
[m1s1-pagination-12000-tree-no-graph.jsonl](../samples/m1s1-pagination-12000-tree-no-graph.jsonl).

166,477,824 bytes is 158.8 MiB or 166.5 MB. 214,679,552 bytes is 204.7 MiB or
214.7 MB. 368,140,288 bytes is 351.1 MiB or 368.1 MB. The steady limit is
192 MB and the peak limit is 240 MB.

## Screenshots

| File | State |
|---|---|
| `evidence/screenshots/m1s1-pagination-first-page.png` | Key `2`: `showing 1–2000 of 12000 commits` |
| `evidence/screenshots/m1s1-pagination-last-page.png` | End: `showing 10001–12000 of 12000 commits` |
| `evidence/screenshots/m1s1-pagination-page-2001.png` | PageDown 101 times: `showing 2001–4000 of 12000 commits` |
| `evidence/screenshots/m1s1-pagination-page-4001.png` | PageDown 101 times more: `showing 4001–6000 of 12000 commits` |

The images come from the binary above. Lavapipe is a software renderer. The
images show function, not GPU performance.

## Verdict

**Pagination works. Steady memory passes. Peak memory passes only with a
commit graph.**

- The Commit log surface reaches every one of 12,000 commits with the
  keyboard. A page boundary loads the page that holds the target row.
- Steady working set is 165.0 MB. It is below the 192 MB limit.
- Peak process-tree memory is 214.7 MB with a commit graph. It is below the
  240 MB limit.
- Peak process-tree memory is 368.1 MB without a commit graph. The extra
  memory is the mapped pack of the `git log` child, not application heap. The
  application working set is the same 166.5 MB in both runs.
- One page read costs 20 to 31 ms with a graph and 20 to 60 ms without a
  graph.
- Limit: the application does not write a commit graph. A repository gets one
  from `git maintenance`, `git gc`, or `git commit-graph write`. M2 must use
  the graph on purpose and must not rely on its presence.
- Limit: the numbers use lavapipe. They are functional memory evidence, not
  GPU hardware numbers.
- Limit: P4 and P6 remain `blocked_original_baseline` because the original
  JVM IDE does not run on this host.

Do not claim a full S1 close from this report.
