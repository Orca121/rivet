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

The guide names 1,000,000 commits, 100,000 files and 5,000 refs. The full
fixture did not fit this run. The fixture below is ten times smaller and is
reported as measured.

Command:

```
target/release/m1_evidence generate --dir /tmp/rivet-m2-s2-100k \
  --commits 100000 --files-per-commit 1
```

| Field | Value |
|---|---:|
| Commits | to fill |
| Tracked files | to fill |
| Refs | to fill |
| `.git` bytes | to fill |
| `commit-graph` bytes | to fill |

## S2 measurements

to fill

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
{"diff_bytes":14637657,"parse_ms":30.341,"lines":239997,
 "model_lines":239997,"own_peak_kb":45324}
```

A full materialisation peaks at 45.3 MB. A row page peaks at 16.9 MB. Both
figures include the diff text; the row page does not build the other rows.

Screenshots:

| File | State |
|---|---|
| `evidence/screenshots/m2s3-diff-paged-first.png` | Commit diff of a 30,000 hunk diff: `rows 1–2000 of 269999 (paged)` |
| `evidence/screenshots/m2s3-diff-paged-next.png` | PageDown at the last row: `rows 2001–4000 of 269999 (paged)` |
| `evidence/screenshots/m2s3-single-hunk-paged.png` | One hunk of 300,000 lines: `rows 1–2000 of 300001 (paged)` |

## S4 measurements

to fill

## Verdict

to fill
