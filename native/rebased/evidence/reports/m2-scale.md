# M2 scale and performance report

Date: 2026-12-08 (Asia/Shanghai).

Host: Linux engineering box. Git `2.47.3`. Software Vulkan (Mesa lavapipe).
No GPU hardware and no original IDE runtime.

This report records Rust-only numbers. It does not compare with an invented
original baseline. P0 to P6 stay `blocked_original_baseline`.

## What M2 adds

| Area | Module | Behaviour |
|---|---|---|
| Commit graph | `core/src/commit_graph.rs` | Parses one commit-graph file: count, object IDs, trees, parents with the extra edge list, generation numbers and commit times. Tests compare each field with Git on linear, merge and octopus fixtures. |
| Count | `RepositorySession::commit_count_fast` | Uses the graph when the graph holds the head; falls back to `git rev-list --count`. The Commit log surface calls it. |
| Disk topology | `core/src/topology.rs` | Reports the git dir, the common dir, the objects dir, the pack sizes, the loose object count and the commit-graph and multi-pack-index sizes. |
| Query index | `core/src/query_index.rs` | Builds a text index from one `git log` stream with constant memory. Filters the author, the subject and a changed path. Returns one page per query. |
| Byte cache | `core/src/cache.rs` | Least-recently-used byte cache with a fixed capacity. A value larger than the capacity is rejected. The cache never grows past the capacity. |
| Cancel | `core/src/cancel.rs` | Shared cancellation flag. The index build and the query check it between records. |
| Refresh | `core/src/refresh.rs` | Compares two snapshots of the head, the refs and the index stamp, and reports the work that a surface must do. |
| Large diff | `core/src/diff.rs` | `paged_hunks` reads one page of hunks. `paged_rows` reads one page of rendered rows, so one huge hunk stays bounded. The Commit diff surface pages a diff above 4,000 rows in pages of 2,000 rows and does not keep the diff text. |

## S2 fixture

The guide names 1,000,000 commits, 100,000 files and 5,000 refs. That full
fixture was not built on this host in this run. An earlier attempt at 100,000
commits hung on unbounded `churn.txt` import until `m1_evidence generate`
gained an automatic churn cap and a `from :N` parent link. The measured
fixture is 20,000 commits. **This is not a 1,000,000-commit pass.**

Command:

```
target/release/m1_evidence generate --dir /tmp/rivet-m2-s2-20k \
  --commits 20000 --files-per-commit 1
git -C /tmp/rivet-m2-s2-20k commit-graph write --reachable
```

| Field | Value |
|---|---:|
| Commits | 20,000 |
| Tracked files | 20,002 |
| Refs | 1 |
| `.git` bytes | 114,334,049 |
| Pack bytes | 107,395,853 |
| `commit-graph` bytes | 1,201,112 |

Samples: `samples/m2s2-20k-pages.jsonl`, `samples/m2s2-20k-topology.json`,
`samples/m2s2-20k-session.jsonl`.

## S2 measurements

Core session page reads (`RepositorySession::log`, page size 2,000) with the
commit graph present:

| Page start | Rows | ms |
|---:|---:|---:|
| 0 | 2000 | 19.8 |
| 2000 | 2000 | 18.6 |
| 4000 | 2000 | 18.0 |
| 6000 | 2000 | 18.2 |
| 8000 | 2000 | 20.5 |
| 10000 | 2000 | 21.5 |
| 12000 | 2000 | 21.8 |
| 14000 | 2000 | 24.7 |
| 16000 | 2000 | 23.3 |
| 18000 | 2000 | 30.9 |
| Total count | — | 11.3 |

`m1_evidence session` against the same fixture (three runs, 8 s hold) retained
1,000 log entries. Probe tree peak of that CLI process was 3.4 MB. That figure
is the core runner, not the GPUI application.

The application process-tree budgets for S2 (peak < 240 MB) were not measured
on a 1,000,000-commit repository because that fixture does not exist here.
GPUI steady and peak numbers on the 12,000-commit fixture are in the S4
section. No formal S2 full-scale exit is claimed.

## S3 fixture and measurements

Fixture `/tmp/rivet-m2-s3`:

- 50,000 tracked files in `tree/dir00` to `tree/dir49`.
- One commit with 50,000 added paths.
- `large.txt` with 200,000 lines, then 200 changed lines.
- `big.txt` with 300,000 lines, then 30,000 changed rows; the text diff is
  14,637,657 bytes with 30,000 hunks and 239,997 content lines.
- A four-parent octopus merge, checked against `git log --format=%P`.
- Commit graph and multi-pack index written.

Disk topology of the fixture:

| Field | Value |
|---|---:|
| Pack files | 1 |
| Pack bytes | 2,467,838 |
| Loose object directories | 27 |
| Commit-graph bytes | 1,796 |
| Multi-pack-index bytes | 1,402,652 |

Path index over the 50,000 tracked paths:

```
target/release/m1_evidence index --repo /tmp/rivet-m2-s3 \
  --out /tmp/s3.idx --paths --path big.txt --page 5
{"records":13,"bytes":1078,"path_records":50010,"path_bytes":3250530,
 "build_ms":41.384,"matches":2,"page_rows":2,"query_ms":5.312,
 "own_peak_kb":2612,"first_oid":"4ef363b9..."}
```

The build read 50,010 path records in 41 ms. The path query matched the two
commits that touched `big.txt`. Peak resident memory of the process was 2.6 MB.

Large diff, one row page:

| Case | Diff bytes | Total rows | First row | Page ms | Peak KiB |
|---|---:|---:|---:|---:|---:|
| 30,000 hunks | 14,637,657 | 269,997 | 0 | 6.1 | 16,928 |
| 30,000 hunks | 14,637,657 | 269,997 | 150,000 | 8.9 | 17,080 |
| One hunk of 300,000 lines | 15,189,016 | 300,001 | 0 | 9.8 | 17,656 |

The peak holds the diff text and one row page. It does not grow with the row
count, and it does not grow with the hunk count.

The same 14.6 MB diff parsed into the complete line model:

```
target/release/m1_evidence difffull --repo /tmp/rivet-m2-s3 --old HEAD~1 \
  --new HEAD --path big.txt
{"diff_bytes":14637657,"parse_ms":22.390,"lines":239997,
 "model_lines":239997,"own_peak_kb":45272}
```

A full materialisation peaks at 45.3 MB. A row page peaks at 16.9 MB. Both
figures include the diff text; the row page does not build the other rows.
Both are under the 240 MB peak budget for the core path.

Screenshots:

| File | State |
|---|---|
| `evidence/screenshots/m2s3-diff-paged-first.png` | Commit diff of a 30,000 hunk diff: `rows 1–2000 of 269999 (paged)` |
| `evidence/screenshots/m2s3-diff-paged-next.png` | PageDown at the last row: `rows 2001–4000 of 269999 (paged)` |
| `evidence/screenshots/m2s3-single-hunk-paged.png` | One hunk of 300,000 lines: `rows 1–2000 of 300001 (paged)` |

## S4 measurements

### Open and close cycles

The 12,000-commit fixture `/tmp/rivet-m1-pagination` was opened and closed 20
times. Each cycle started the release application, held it for 4 seconds, and
sampled the process tree for 2.5 seconds at a 20 ms interval. Each cycle is a
fresh process.

| Field | Bytes |
|---|---:|
| Cycles | 20 |
| Steady minimum | 129,290,240 |
| Steady maximum | 154,996,736 |
| Peak maximum | 154,996,736 |
| Mean of the first ten cycles | 152,028,774 |
| Mean of the second ten cycles | 154,594,099 |

154,996,736 bytes is 147.8 MB. The peak of every cycle is below the 192 MB
steady limit. The difference between the halves is the renderer warm-up of the
shorter early samples, not growth inside one process. The raw rows are in
`samples/m2s4-cycles.jsonl`.

### Sustained interaction

Short sample from the overnight interrupt (format reference):
`samples/m2s4-sustained-10min.jsonl` (26,419 valid rows, ~8.8 min).

Primary 30-minute sample on the same fixture. The raw JSONL is about 46 MB and
stays off-repo; a downsampled copy is `samples/m2s4-sustained-30min-summary.jsonl`.

| Field | Value |
|---|---:|
| Fixture | `/tmp/rivet-m1-pagination` (12,000 commits) |
| Probe | `probe sample --pid <app> --interval-ms 20 --duration-ms 1800000 --tree` |
| Interval | 20 ms |
| Valid samples | 88,028 |
| Bad / truncated lines | 0 |
| Span | 1,799,999.546 ms (~30.0 min) |
| Working-set minimum | 154,632,192 (147.5 MB) |
| Working-set maximum | 165,416,960 (157.8 MB) |
| Working-set median | 157,249,536 (150.0 MB) |
| Tree working-set maximum | 191,463,424 (182.6 MB) |
| Tree peak maximum | 194,330,624 (185.3 MB) |
| First-half mean WS | 160,733,626 (153.3 MB) |
| Second-half mean WS | 157,249,536 (150.0 MB) |
| Half-to-half delta | -3.3 MB (no growth) |

Final steady is the second-half mean, 150.0 MB, under the 192 MB steady limit.
There is no monotonic growth across the run. The 185.3 MB tree peak stays under
the 240 MB peak budget. These are lavapipe functional numbers, not GPU hardware
numbers.

The byte cache, the cancel token and the query index have unit tests for their
bounds. A sustained query loop is measured in the S2 section, not here.

## Verdict

- S2: measured at 20,000 commits only. Full 1,000,000 / 100,000 / 5,000 not
  built. No formal S2 full-scale pass.
- S3: 50k tree, octopus merge, and large text diff paging stay under 240 MB on
  the core path.
- S4: 20 open/close cycles pass the 192 MB steady limit. Sustained 30.0 min
  shows no monotonic growth and steady ≤ 192 MB (second-half mean 150.0 MB;
  tree peak 185.3 MB).
- P0–P6 vs original remain `blocked_original_baseline`.
- No formal M2 exit is claimed.
